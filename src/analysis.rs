use crate::{project::File, python::Span};
use serde::Serialize;
use std::collections::BTreeMap;
use tree_sitter::Node;

#[derive(Clone, Serialize)]
pub struct Annotation {
    pub span: Span,
    pub owner_line: Option<usize>,
    pub kind: &'static str,
    pub raw: String,
    pub plain: String,
}

#[derive(Default, Serialize)]
pub struct FileAnalysis {
    pub annotations: Vec<Annotation>,
    pub complete: bool,
}

pub fn files<'a>(files: impl Iterator<Item = &'a File>) -> BTreeMap<String, FileAnalysis> {
    files
        .filter(|file| file.path.ends_with(".py") && file.mode.starts_with("100"))
        .map(|file| {
            (
                file.path.clone(),
                file.text
                    .as_deref()
                    .map_or_else(FileAnalysis::default, python),
            )
        })
        .collect()
}

fn python(source: &str) -> FileAnalysis {
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return FileAnalysis::default();
    }
    let Some(tree) = parser.parse(source, None) else {
        return FileAnalysis::default();
    };
    let mut analysis = FileAnalysis {
        complete: !tree.root_node().has_error(),
        ..FileAnalysis::default()
    };
    let mut pending = vec![tree.root_node()];
    while let Some(node) = pending.pop() {
        let span = Span::from(node);
        let owner = enclosing(node);
        match node.kind() {
            "comment" => {
                let raw = &source[node.byte_range()];
                let plain = raw.trim_start_matches('#').trim();
                let kind = if ["@label", "@begin", "@end"]
                    .iter()
                    .any(|marker| plain.split_whitespace().next() == Some(marker))
                {
                    "label"
                } else if plain.starts_with('!')
                    || plain.starts_with("@")
                    || plain.starts_with("type:")
                    || plain.starts_with("noqa")
                    || plain.starts_with("fmt:")
                    || plain.starts_with("coding:")
                {
                    "directive"
                } else {
                    "comment"
                };
                analysis.annotations.push(Annotation {
                    span,
                    owner_line: owner,
                    kind,
                    raw: raw.into(),
                    plain: plain.into(),
                });
                continue;
            }
            "string" | "concatenated_string" if docstring(node, source) => {
                let raw = &source[node.byte_range()];
                // This remains source text, with indentation normalized for plain reading.
                // No Python evaluation or escape unescaping occurs.
                let plain = raw.lines().map(str::trim).collect::<Vec<_>>().join("\n");
                analysis.annotations.push(Annotation {
                    span,
                    owner_line: owner,
                    kind: "docstring",
                    raw: raw.into(),
                    plain,
                });
                continue;
            }
            _ => {}
        }
        pending.extend(node.named_children(&mut node.walk()));
    }
    analysis.annotations.sort_by_key(|item| item.span.start);
    analysis
}

fn enclosing(node: Node<'_>) -> Option<usize> {
    let mut parent = node.parent();
    while let Some(next) = parent {
        if matches!(next.kind(), "function_definition" | "class_definition") {
            let owner = next
                .parent()
                .filter(|parent| parent.kind() == "decorated_definition")
                .unwrap_or(next);
            return Some(owner.start_position().row + 1);
        }
        parent = next.parent();
    }
    None
}

pub fn plain_string(node: Node<'_>, source: &str) -> bool {
    match node.kind() {
        "string" => {
            let raw = &source[node.byte_range()];
            let prefix = raw.split(['\'', '"']).next().unwrap_or("");
            matches!(prefix.to_ascii_lowercase().as_str(), "" | "r" | "u")
        }
        "concatenated_string" => node
            .named_children(&mut node.walk())
            .all(|part| plain_string(part, source)),
        _ => false,
    }
}

fn docstring(node: Node<'_>, source: &str) -> bool {
    if !plain_string(node, source) {
        return false;
    }
    let Some(statement) = node
        .parent()
        .filter(|node| node.kind() == "expression_statement")
    else {
        return false;
    };
    let Some(container) = statement.parent() else {
        return false;
    };
    if container.kind() != "module"
        && !(container.kind() == "block"
            && container.parent().is_some_and(|node| {
                matches!(node.kind(), "function_definition" | "class_definition")
            }))
    {
        return false;
    }
    container
        .named_children(&mut container.walk())
        .find(|node| node.kind() != "comment")
        == Some(statement)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annotations_keep_raw_text_and_do_not_treat_fstrings_as_docstrings() {
        let source = "def f():\n    f\"{unresolved}\"\n    # @label example\n    # note for Café\n    value = 2\n\ndef g():\n    \"\"\"A contract.\n    Preserves UTF-8: 火.\n    \"\"\"\n    return None\n";
        let index = python(source);
        assert!(index.complete);
        assert_eq!(
            index.annotations.iter().map(|a| a.kind).collect::<Vec<_>>(),
            ["label", "comment", "docstring"]
        );
        assert_eq!(index.annotations[1].raw, "# note for Café");
        assert_eq!(index.annotations[2].owner_line, Some(7));
        assert_eq!(
            &source[index.annotations[2].span.start..index.annotations[2].span.end],
            index.annotations[2].raw
        );
    }
}

/// Syntax tokens with behavior; statement ranges of plain imports and docstrings
/// are handled separately, while declaration headers and decorators remain required.
pub fn behavior_lines(source: &str) -> std::collections::BTreeSet<usize> {
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return Default::default();
    }
    let Some(tree) = parser.parse(source, None) else {
        return Default::default();
    };
    let mut pending = vec![tree.root_node()];
    let mut lines = std::collections::BTreeSet::new();
    while let Some(node) = pending.pop() {
        if matches!(
            node.kind(),
            "comment" | "import_statement" | "import_from_statement" | "future_import_statement"
        ) || (matches!(node.kind(), "string" | "concatenated_string") && docstring(node, source))
        {
            continue;
        }
        if node.child_count() == 0 && node.end_byte() > node.start_byte() {
            let span = Span::from(node);
            lines.extend(span.line..=span.end_line);
        } else {
            pending.extend(node.children(&mut node.walk()));
        }
    }
    lines
}
