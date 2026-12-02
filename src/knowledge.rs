use crate::{project::File, python};
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize)]
pub struct Range {
    pub path: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Serialize, Clone)]
pub struct Definition {
    pub name: String,
    pub qualified_name: String,
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub signature: String,
    pub signature_start: usize,
    pub comment: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct Diagnostic {
    pub level: &'static str,
    pub category: &'static str,
    pub field: Option<String>,
    pub object: Option<String>,
    pub path: String,
    pub detail: String,
    pub focus: Option<usize>,
}

pub fn warning(level: &'static str, path: &str, detail: impl Into<String>) -> Diagnostic {
    Diagnostic {
        level,
        category: "structure",
        field: None,
        object: None,
        path: path.into(),
        detail: detail.into(),
        focus: None,
    }
}

impl Diagnostic {
    pub fn field(mut self, name: &str) -> Self {
        self.field = Some(name.to_owned());
        self
    }
}

pub struct Knowledge {
    pub diagnostics: Vec<Diagnostic>,
    pub definitions: BTreeMap<String, Vec<Definition>>,
    pub labels: BTreeMap<String, Range>,
}

pub fn analyze(files: &BTreeMap<String, File>) -> Knowledge {
    let mut result = Knowledge {
        diagnostics: vec![],
        definitions: BTreeMap::new(),
        labels: BTreeMap::new(),
    };
    for file in files
        .values()
        .filter(|file| file.path.ends_with(".py") && file.mode.starts_with("100"))
    {
        let Some(source) = &file.text else {
            result.diagnostics.push(warning(
                "unknown",
                &file.path,
                "Python source unavailable. Review the file identity",
            ));
            continue;
        };
        match python::extract(source, |_, _| None) {
            Ok(index) if !index.partial => {
                let mut definitions = Vec::<Definition>::new();
                for symbol in index.symbols {
                    let qualified_name = symbol.parent.map_or_else(
                        || symbol.name.clone(),
                        |parent| format!("{}.{}", definitions[parent].qualified_name, symbol.name),
                    );
                    definitions.push(Definition {
                        name: symbol.name,
                        qualified_name,
                        path: file.path.clone(),
                        start: symbol.span.line,
                        end: symbol.span.end_line,
                        signature: symbol.signature,
                        signature_start: symbol.signature_start,
                        comment: symbol.docstring,
                    });
                }
                result.definitions.insert(file.path.clone(), definitions);
                labels(&file.path, source, &mut result);
            }
            _ => result.diagnostics.push(warning(
                "unknown",
                &file.path,
                "Python parsing is incomplete. Source text remains available",
            )),
        }
    }
    result
}

struct Block<'a> {
    text: &'a str,
    line: usize,
    kind: Option<String>,
    links: Vec<String>,
}

fn mdx_blocks(source: &str) -> Result<Vec<Block<'_>>, String> {
    use markdown::mdast::Node;
    let mut options = markdown::ParseOptions::mdx();
    options.mdx_esm_parse = Some(Box::new(|source| {
        let mut parser = tree_sitter::Parser::new();
        let grammar = tree_sitter_javascript::LANGUAGE.into();
        if parser.set_language(&grammar).is_ok()
            && parser.parse(source, None).is_some_and(|tree| {
                let root = tree.root_node();
                !root.has_error()
                    && root.named_children(&mut root.walk()).all(|node| {
                        matches!(
                            node.kind(),
                            "import_statement" | "export_statement" | "comment"
                        )
                    })
            })
        {
            markdown::MdxSignal::Ok
        } else {
            markdown::MdxSignal::Eof(
                "Unresolved JavaScript module declaration".into(),
                "claristruct".to_owned().into(),
                "mdx-module".to_owned().into(),
            )
        }
    }));
    options.constructs.frontmatter = true;
    options.constructs.gfm_table = true;
    options.constructs.math_flow = true;
    options.constructs.math_text = true;
    let ast = markdown::to_mdast(source, &options).map_err(|error| error.to_string())?;
    let Some(nodes) = ast.children() else {
        return Ok(vec![]);
    };
    let refs = nodes
        .iter()
        .filter_map(|node| match node {
            Node::Definition(reference) => {
                Some((reference.identifier.as_str(), reference.url.as_str()))
            }
            _ => None,
        })
        .collect::<BTreeMap<_, _>>();
    fn collect(node: &Node, refs: &BTreeMap<&str, &str>, result: &mut Vec<String>) {
        match node {
            Node::Link(link) => result.push(link.url.clone()),
            Node::Image(image) => result.push(image.url.clone()),
            Node::LinkReference(link) => {
                if let Some(url) = refs.get(link.identifier.as_str()) {
                    result.push((*url).into());
                }
            }
            _ => {}
        }
        if let Some(children) = node.children() {
            for child in children {
                collect(child, refs, result);
            }
        }
    }
    Ok(nodes
        .iter()
        .filter_map(|node| {
            let pos = node.position()?;
            let kind = match node {
                Node::MdxjsEsm(_) => "module",
                Node::MdxJsxFlowElement(_) => "component",
                Node::MdxFlowExpression(_) => "expression",
                Node::Yaml(_) => "frontmatter",
                _ => "markdown",
            };
            let mut links = vec![];
            collect(node, &refs, &mut links);
            let text = source.get(pos.start.offset..pos.end.offset)?;
            Some(Block {
                text,
                line: pos.start.line,
                kind: Some(kind.into()),
                links,
            })
        })
        .collect())
}

fn labels(path: &str, source: &str, knowledge: &mut Knowledge) {
    let language = tree_sitter_python::LANGUAGE.into();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language).is_err() {
        return;
    }
    let Some(tree) = parser.parse(source, None) else {
        return;
    };
    let mut stack = vec![tree.root_node()];
    let mut comments = Vec::new();
    while let Some(node) = stack.pop() {
        if node.kind() == "comment" {
            comments.push(node);
        } else {
            stack.extend(node.named_children(&mut node.walk()));
        }
    }
    comments.sort_by_key(|node| node.start_byte());
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    let mut open = None;
    for node in comments {
        let line = node.start_position().row + 1;
        let comment = &source[node.byte_range()];
        let marker = comment.trim_start_matches('#').trim();
        let mut parts = marker.split_whitespace();
        let Some(kind) = parts
            .next()
            .filter(|kind| matches!(*kind, "@label" | "@begin" | "@end"))
        else {
            continue;
        };
        let name = parts.next().unwrap_or_default();
        let line_start = node.start_byte() - node.start_position().column;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || parts.next().is_some()
            || !source[line_start..node.start_byte()].trim().is_empty()
        {
            knowledge.diagnostics.push(warning(
                "error",
                path,
                format!("Invalid standalone label marker at line {line}"),
            ));
            continue;
        }
        let key = format!("{path}#{name}");
        if kind != "@end" && !seen.insert(key.clone()) {
            duplicates.insert(key.clone());
            knowledge.diagnostics.push(warning(
                "error",
                path,
                format!("Duplicate label {name} at line {line}"),
            ));
            continue;
        }
        match kind {
            "@begin" if open.is_none() => {
                open = Some((key, name, line, node.start_position().column))
            }
            "@end"
                if open.as_ref().is_some_and(|(_, start, first, indent)| {
                    *start == name && line > *first + 1 && *indent == node.start_position().column
                }) =>
            {
                let (key, _, first, _) = open.take().unwrap();
                knowledge.labels.insert(
                    key,
                    Range {
                        path: path.into(),
                        start: first + 1,
                        end: line - 1,
                    },
                );
            }
            "@label" => {
                let mut sibling = node.next_named_sibling();
                while sibling.is_some_and(|next| next.kind() == "comment") {
                    sibling = sibling.unwrap().next_named_sibling();
                }
                if let Some(next) = sibling
                    .filter(|next| next.start_position().column == node.start_position().column)
                {
                    let span = python::Span::from(next);
                    knowledge.labels.insert(
                        key,
                        Range {
                            path: path.into(),
                            start: span.line,
                            end: span.end_line,
                        },
                    );
                } else {
                    knowledge.diagnostics.push(warning(
                        "error",
                        path,
                        format!("No complete next syntax node for {name} at line {line}"),
                    ));
                }
            }
            _ => knowledge.diagnostics.push(warning(
                "error",
                path,
                format!("Unmatched or nested range marker {name} at line {line}"),
            )),
        }
    }
    for key in duplicates {
        knowledge.labels.remove(&key);
    }
    if let Some((_, name, line, _)) = open {
        knowledge.diagnostics.push(warning(
            "error",
            path,
            format!("Unclosed range {name} at line {line}"),
        ));
    }
}

#[cfg(test)]
mod mdx_tests {
    use super::*;

    #[test]
    fn parses_mdx_positions_and_links_without_evaluating_expressions() {
        let source = "---\ntitle: Café\n---\n\nimport Widget from './Widget.astro'\n\nexport const value = (() => { throw Error('never executes') })()\n\n# 工程\n\n[标签](model.py#point)\n\n<Widget value={value} />\n";
        let blocks = mdx_blocks(source).unwrap();
        assert_eq!(blocks[0].kind.as_deref(), Some("frontmatter"));
        assert_eq!(blocks[1].kind.as_deref(), Some("module"));
        assert_eq!(blocks[1].line, 5);
        assert_eq!(blocks[2].kind.as_deref(), Some("module"));
        assert_eq!(blocks[4].links, ["model.py#point"]);
        assert_eq!(blocks[4].line, 11);
        assert_eq!(blocks[5].kind.as_deref(), Some("component"));
    }
}

/// Resolve author-written native links without running document code.
pub fn native_links(source: &str, path: &str) -> Result<Vec<String>, String> {
    if crate::mdx::is_mdx(path) {
        let mut links = Vec::new();
        for block in mdx_blocks(source)? {
            links.extend(block.links);
            if block.kind.as_deref() == Some("module") {
                links.extend(
                    module_links(block.text)
                        .map_err(|error| format!("Line {}: {error}", block.line))?,
                );
            }
        }
        return Ok(links);
    }
    if path.ends_with(".astro") {
        let mut lines = source.lines();
        if lines.next() != Some("---") {
            return Ok(vec![]);
        }
        let script = lines
            .take_while(|line| *line != "---")
            .collect::<Vec<_>>()
            .join("\n");
        return module_links(&script);
    }
    if path.ends_with(".js") || path.ends_with(".mjs") {
        return module_links(source);
    }
    Ok(Parser::new_ext(source, Options::all())
        .filter_map(|event| match event {
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                Some(dest_url.into_string())
            }
            _ => None,
        })
        .collect())
}

fn module_links(source: &str) -> Result<Vec<String>, String> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_javascript::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    let tree = parser
        .parse(source, None)
        .ok_or("JavaScript parser returned no tree")?;
    let root = tree.root_node();
    let links = root
        .named_children(&mut root.walk())
        .filter_map(|node| {
            let token = node.child_by_field_name("source")?;
            let name = source.get(token.start_byte() + 1..token.end_byte() - 1)?;
            (name.starts_with("./") || name.starts_with("../")).then(|| name.into())
        })
        .collect();
    Ok(links)
}
