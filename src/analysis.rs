use crate::python::Span;
use tree_sitter::Node;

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
    fn only_plain_docstrings_exclude_behavior() {
        let source = "def f():\n    f\"{unresolved}\"\n    # note\n    return 2\n\ndef g():\n    \"\"\"A contract.\n    Preserves UTF-8: 火.\n    \"\"\"\n    return None\n";
        let lines = behavior_lines(source);
        assert!(lines.contains(&2) && lines.contains(&4) && lines.contains(&10));
        assert!(
            !lines.contains(&3)
                && !lines.contains(&7)
                && !lines.contains(&8)
                && !lines.contains(&9)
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
