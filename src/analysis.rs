use crate::python::Span;

mod python_rules;
pub use python_rules::plain_string;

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
    #[test]
    fn class_shell_exemption_is_token_scoped_and_conservative() {
        let cases = [
            ("class A:\n    def f(self):\n        return 1\n", vec![2, 3]),
            ("class A: pass\n", vec![1]),
            ("class A: x = 1\n", vec![1]),
            ("@decorate\nclass A:\n    pass\n", vec![1, 2, 3]),
            ("class A(Base):\n    pass\n", vec![1, 2]),
            ("class A(metaclass=M):\n    pass\n", vec![1, 2]),
            ("class A[T]:\n    pass\n", vec![1, 2]),
            (
                "class A:\n    x = 1\n    def f(self, y=make()):\n        return y\n",
                vec![2, 3, 4],
            ),
        ];
        for (source, expected) in cases {
            assert_eq!(
                behavior_lines(source).into_iter().collect::<Vec<_>>(),
                expected,
                "{source}"
            );
        }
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
        if python_rules::skips_subtree(node, source) {
            continue;
        }
        if let Some(body) = python_rules::plain_class_body(node) {
            pending.push(body);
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
