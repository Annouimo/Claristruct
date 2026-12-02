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

pub(super) fn skips_subtree(node: Node<'_>, source: &str) -> bool {
    matches!(
        node.kind(),
        "comment" | "import_statement" | "import_from_statement" | "future_import_statement"
    ) || (matches!(node.kind(), "string" | "concatenated_string") && docstring(node, source))
}

/// An undecorated class with exactly the plain structural header needs no
/// independent knowledge reference. Its block still participates in coverage.
pub(super) fn plain_class_body(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() != "class_definition"
        || node.has_error()
        || node
            .parent()
            .is_some_and(|parent| parent.kind() == "decorated_definition")
    {
        return None;
    }
    let children = node
        .children(&mut node.walk())
        .filter(|child| child.kind() != "comment")
        .collect::<Vec<_>>();
    match children.as_slice() {
        [keyword, name, colon, body]
            if keyword.kind() == "class"
                && name.kind() == "identifier"
                && colon.kind() == ":"
                && body.kind() == "block" =>
        {
            Some(*body)
        }
        _ => None,
    }
}
