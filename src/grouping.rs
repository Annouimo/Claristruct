use crate::{
    knowledge::{Definition, Range},
    review::Obligation,
};
use std::collections::BTreeMap;

type Definitions = BTreeMap<String, Vec<Definition>>;
const MAX_GAP: usize = 4;
const SOFT_LINES: usize = 22;

pub fn owner<'a>(path: &str, line: usize, definitions: &'a Definitions) -> Option<&'a Definition> {
    definitions
        .get(path)?
        .iter()
        .filter(|item| item.start <= line && line <= item.end)
        .min_by_key(|item| item.end - item.start)
}

pub fn groups<'a>(
    ordinary: &[&'a Obligation],
    definitions: &Definitions,
) -> Vec<Vec<&'a Obligation>> {
    let mut groups: Vec<Vec<&Obligation>> = Vec::new();
    for &item in ordinary {
        if let Some(group) = groups
            .last_mut()
            .filter(|group| can_join(group, item, definitions))
        {
            group.push(item);
        } else {
            groups.push(vec![item]);
        }
    }
    groups
}

fn can_join(group: &[&Obligation], next: &Obligation, definitions: &Definitions) -> bool {
    let first = group[0];
    let previous = group[group.len() - 1];
    if first.path != next.path {
        return false;
    }
    let (Some(start), Some(end), Some(line)) = (
        first.target_anchor,
        previous.target_anchor,
        next.target_anchor,
    ) else {
        return false;
    };
    let adjacent_old = previous.side == "base"
        && next.side == "base"
        && previous
            .line
            .zip(next.line)
            .is_some_and(|(a, b)| a + 1 == b);
    let distance = line.saturating_sub(end);
    if adjacent_old {
        return distance <= 1;
    }
    if distance > MAX_GAP || (distance > 1 && line.saturating_sub(start) >= SOFT_LINES) {
        return false;
    }
    let boundary = |n| owner(&first.path, n, definitions).map(|item| (item.start, item.end));
    // Replacement rows sharing the same target anchor remain together. Other changes
    // respect the target's syntactic boundary, even when adjacent on screen.
    line == end || boundary(end) == boundary(line)
}

pub fn target_range(group: &[&Obligation]) -> Option<Range> {
    let mut target = group.iter().filter(|item| item.side == "target");
    let first = target.next()?;
    Some(Range {
        path: first.path.clone(),
        start: first.line?,
        end: target.last().unwrap_or(first).line?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn obligation(n: usize, anchor: usize, side: &'static str) -> Obligation {
        Obligation {
            id: format!("{side}{n}"),
            path: "module.py".into(),
            side,
            line: Some(n),
            text: String::new(),
            level: "ordinary",
            target_anchor: Some(anchor),
        }
    }

    #[test]
    fn joins_mixed_and_nearby_hunks_without_crossing_method_boundaries() {
        let changes = [
            obligation(2, 2, "base"),
            obligation(2, 2, "target"),
            obligation(5, 5, "target"),
            obligation(7, 7, "target"),
        ];
        let definitions = BTreeMap::from([(
            "module.py".into(),
            [(1, 6), (7, 10)]
                .into_iter()
                .map(|(start, end)| Definition {
                    name: "f".into(),
                    path: "module.py".into(),
                    start,
                    end,
                    signature: String::new(),
                    signature_start: start,
                    comment: None,
                })
                .collect(),
        )]);
        let all = changes.iter().collect::<Vec<_>>();
        let grouped = groups(&all, &definitions);
        assert_eq!(grouped.iter().map(Vec::len).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(
            grouped
                .concat()
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["base2", "target2", "target5", "target7"]
        );
        assert_eq!(target_range(&grouped[0]).unwrap().end, 5);
    }

    #[test]
    fn keeps_a_long_contiguous_edit_intact_but_splits_at_a_gap() {
        let mut changes = (1..=35)
            .map(|n| obligation(n, n, "target"))
            .collect::<Vec<_>>();
        changes.push(obligation(38, 38, "target"));
        let all = changes.iter().collect::<Vec<_>>();
        assert_eq!(
            groups(&all, &Definitions::new())
                .iter()
                .map(Vec::len)
                .collect::<Vec<_>>(),
            [35, 1]
        );
    }
}
