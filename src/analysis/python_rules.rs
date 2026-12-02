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
