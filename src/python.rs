use anyhow::{Context, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tree_sitter::{Node, Parser, Query, QueryCursor, StreamingIterator};

#[derive(Serialize, Debug, Clone)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub end_line: usize,
}

impl From<Node<'_>> for Span {
    fn from(node: Node<'_>) -> Self {
        let end = node.end_position();
        Self {
            start: node.start_byte(),
            end: node.end_byte(),
            line: node.start_position().row + 1,
            end_line: end.row + usize::from(end.column != 0),
        }
    }
}

#[derive(Serialize)]
pub struct Symbol {
    pub id: usize,
    pub parent: Option<usize>,
    pub kind: &'static str,
    pub name: String,
    pub signature: String,
    pub signature_start: usize,
    pub decorators: Vec<String>,
    pub docstring: Option<String>,
    pub span: Span,
    pub preview: Option<String>,
    pub digest: String,
}

#[derive(Serialize)]
pub struct Import {
    pub statement: String,
    pub span: Span,
    pub targets: Vec<Target>,
    pub requests: Vec<(String, Option<String>)>,
}

#[derive(Serialize)]
pub struct Target {
    pub file: usize,
    pub name: Option<String>,
    pub evidence: &'static str,
}

#[derive(Serialize)]
pub struct Call {
    pub expression: String,
    pub span: Span,
}

#[derive(Serialize)]
pub struct Structure {
    pub partial: bool,
    pub symbols: Vec<Symbol>,
    pub imports: Vec<Import>,
    pub calls: Vec<Call>,
}

fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

pub fn extract(
    source: &str,
    resolve: impl Fn(&str, Option<&str>) -> Option<Target>,
) -> Result<Structure> {
    let language = tree_sitter_python::LANGUAGE.into();
    let mut parser = Parser::new();
    parser.set_language(&language)?;
    let tree = parser
        .parse(source, None)
        .context("Python parser returned no tree")?;
    let query = Query::new(
        &language,
        "
        (class_definition) @definition
        (function_definition) @definition
        (import_statement) @import
        (import_from_statement) @import
        (call function: (_) @call)
    ",
    )?;
    let mut structure = Structure {
        partial: tree.root_node().has_error(),
        symbols: vec![],
        imports: vec![],
        calls: vec![],
    };
    let mut definitions = std::collections::HashMap::new();
    let mut cursor = QueryCursor::new();
    let mut captures = cursor.captures(&query, tree.root_node(), source.as_bytes());
    while let Some((matched, index)) = captures.next() {
        let capture = matched.captures[*index];
        let node = capture.node;
        match query.capture_names()[capture.index as usize] {
            "definition" => {
                let Some(name) = node.child_by_field_name("name") else {
                    continue;
                };
                let Some(body) = node.child_by_field_name("body") else {
                    continue;
                };
                let mut ancestors = node.parent();
                let mut parent = None;
                while let Some(ancestor) = ancestors {
                    if let Some(&id) = definitions.get(&ancestor.id()) {
                        parent = Some(id);
                        break;
                    }
                    ancestors = ancestor.parent();
                }
                let expression = body
                    .named_children(&mut body.walk())
                    .find(|child| child.kind() != "comment");
                let docstring = expression
                    .filter(|child| child.kind() == "expression_statement")
                    .and_then(|child| child.named_child(0))
                    .filter(|child| crate::analysis::plain_string(*child, source))
                    .map(|child| text(child, source).to_owned());
                let wrapper = node
                    .parent()
                    .filter(|p| p.kind() == "decorated_definition")
                    .unwrap_or(node);
                let decorators = wrapper
                    .named_children(&mut wrapper.walk())
                    .filter(|child| child.kind() == "decorator")
                    .map(|child| text(child, source).to_owned())
                    .collect();
                let id = structure.symbols.len();
                let kind = if node.kind() == "class_definition" {
                    "class"
                } else if parent.is_some_and(|id: usize| structure.symbols[id].kind == "class") {
                    "method"
                } else {
                    "function"
                };
                let signature_end = node
                    .children(&mut node.walk())
                    .filter(|child| child.kind() == ":")
                    .map(|child| child.end_byte())
                    .last()
                    .unwrap_or(body.start_byte());
                structure.symbols.push(Symbol {
                    id,
                    parent,
                    kind,
                    name: text(name, source).to_owned(),
                    signature: source[node.start_byte()..signature_end]
                        .trim_end()
                        .to_owned(),
                    signature_start: node.start_position().row + 1,
                    decorators,
                    docstring,
                    span: wrapper.into(),
                    digest: Sha256::digest(text(wrapper, source).as_bytes())
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect(),
                    preview: (kind != "class"
                        && wrapper.end_position().row - wrapper.start_position().row <= 8
                        && wrapper.byte_range().len() <= 640)
                        .then(|| text(wrapper, source).to_owned()),
                });
                definitions.insert(node.id(), id);
            }
            "import" => {
                let module = node
                    .child_by_field_name("module_name")
                    .map(|m| text(m, source));
                let requests = node
                    .children_by_field_name("name", &mut node.walk())
                    .filter_map(|name| {
                        let name = name.child_by_field_name("name").unwrap_or(name);
                        if name.kind() != "dotted_name" {
                            return None;
                        }
                        let name = text(name, source);
                        Some(match module {
                            Some(module) => (module.to_owned(), Some(name.to_owned())),
                            None => (name.to_owned(), None),
                        })
                    })
                    .collect::<Vec<_>>();
                let targets = requests
                    .iter()
                    .filter_map(|(module, name)| resolve(module, name.as_deref()))
                    .collect();
                structure.imports.push(Import {
                    statement: text(node, source).to_owned(),
                    span: node.into(),
                    targets,
                    requests,
                });
            }
            "call" => structure.calls.push(Call {
                expression: text(node, source).to_owned(),
                span: node.into(),
            }),
            _ => unreachable!(),
        }
    }
    Ok(structure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unicode_crlf_decorators_and_nesting() {
        let source = concat!(
            "# 粒子\r\n",
            "@注册\r\n",
            "class 粒子:\r\n",
            "    \"\"\"说明\"\"\"\r\n",
            "    @property\r\n",
            "    def 位置(\r\n",
            "        self,\r\n",
            "    ) -> str:\r\n",
            "        def inner():\r\n",
            "            return '粒'\r\n",
            "        return inner()\r\n",
        );
        let index = extract(source, |_, _| None).unwrap();
        assert!(!index.partial);
        let [class, method, inner] = index.symbols.as_slice() else {
            panic!("Expected three definitions")
        };
        assert_eq!(class.name, "粒子");
        assert_eq!(class.docstring.as_deref(), Some("\"\"\"说明\"\"\""));
        assert_eq!(class.decorators, ["@注册"]);
        assert_eq!(method.kind, "method");
        assert_eq!(method.parent, Some(class.id));
        assert_eq!(inner.parent, Some(method.id));
        assert_eq!(method.span.line, 5);
        assert_eq!(method.span.end_line, 11);
        assert!(source[method.span.start..method.span.end].starts_with("@property\r\n"));
        assert_eq!(
            method.signature,
            "def 位置(\r\n        self,\r\n    ) -> str:"
        );
        assert_eq!(index.calls[0].expression, "inner");
    }

    #[test]
    fn records_partial_syntax_and_explicit_imports() {
        let index = extract(
            "from .kernel import drift as advance\nimport a, b as c\ndef broken(\n",
            |module, name| {
                (module == ".kernel").then(|| Target {
                    file: 4,
                    evidence: "relative import",
                    name: name.map(str::to_owned),
                })
            },
        )
        .unwrap();
        assert!(index.partial);
        assert_eq!(
            index.imports[0].statement,
            "from .kernel import drift as advance"
        );
        assert_eq!(index.imports[0].targets[0].name.as_deref(), Some("drift"));
        assert_eq!(index.imports[1].targets.len(), 0);
    }
}
