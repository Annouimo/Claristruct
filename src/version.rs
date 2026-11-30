use crate::git::{Entry, Snapshot, git};
use anyhow::{Context, Result, ensure};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Serialize;
use std::{collections::HashMap, path::Path};

pub const BASELINE_FILE: &str = ".claristruct-reading.json";

#[derive(Serialize, Debug, Clone)]
pub struct Change {
    pub kind: &'static str,
    pub old: Option<usize>,
    pub new: Option<usize>,
}

pub fn included(snapshot: &Snapshot) -> Result<Vec<bool>> {
    let mut rules = Vec::<(&str, Gitignore)>::new();
    for file in snapshot
        .entries
        .iter()
        .filter(|e| e.kind == "file" && e.name == ".readignore")
    {
        ensure!(file.valid_path, "A .readignore path is not UTF-8");
        let bytes = snapshot.read(file)?;
        let text = std::str::from_utf8(&bytes).context(".readignore must be UTF-8")?;
        let parent = file.path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let mut builder = GitignoreBuilder::new("");
        for line in text.lines() {
            builder
                .add_line(None, line)
                .with_context(|| format!("Invalid rule in {}", file.path))?;
        }
        rules.push((parent, builder.build()?));
    }
    Ok(snapshot
        .entries
        .iter()
        .map(|entry| {
            if entry.kind == "directory" || entry.path == BASELINE_FILE {
                return false;
            }
            if entry.name == ".readignore" {
                return true;
            }
            if !entry.valid_path {
                return true;
            }
            // Apply directory exclusions before leaf rules, as Git does.
            let ancestors = entry
                .path
                .match_indices('/')
                .map(|(i, _)| (&entry.path[..i], true));
            ancestors
                .chain(std::iter::once((entry.path.as_str(), false)))
                .all(|(path, directory)| {
                    let mut excluded = false;
                    for (prefix, matcher) in &rules {
                        let relative = if prefix.is_empty() {
                            path
                        } else if let Some(relative) =
                            path.strip_prefix(prefix).and_then(|p| p.strip_prefix('/'))
                        {
                            relative
                        } else {
                            continue;
                        };
                        let result = matcher.matched(Path::new(relative), directory);
                        if !result.is_none() {
                            excluded = result.is_ignore();
                        }
                    }
                    !excluded
                })
        })
        .collect())
}

pub fn changes(
    old: &Snapshot,
    new: &Snapshot,
    old_scope: &[bool],
    new_scope: &[bool],
) -> Result<Vec<Change>> {
    let diff = git(
        &new.root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--name-status",
            "-z",
            "-M100%",
            &old.commit,
            &new.commit,
            "--",
        ],
    )?;
    let paths = |entries: &[Entry]| -> HashMap<Vec<u8>, usize> {
        entries.iter().map(|e| (e.raw_path.clone(), e.id)).collect()
    };
    let old_paths = paths(&old.entries);
    let new_paths = paths(&new.entries);
    let counts = |entries: &[Entry]| -> HashMap<(String, String), usize> {
        let mut counts = HashMap::new();
        for entry in entries.iter().filter(|entry| entry.kind != "directory") {
            *counts
                .entry((entry.mode.clone(), entry.oid.clone()))
                .or_default() += 1;
        }
        counts
    };
    let old_counts = counts(&old.entries);
    let new_counts = counts(&new.entries);
    let mut fields = diff.strip_suffix(&[0]).unwrap_or(&diff).split(|b| *b == 0);
    let mut changes = Vec::new();
    while let Some(status) = fields.next() {
        if status.is_empty() {
            continue;
        }
        let path = fields.next().context("Incomplete Git diff record")?;
        let from = old_paths.get(path).copied();
        let (kind, to) = match status.first() {
            Some(b'R') => (
                "moved",
                new_paths
                    .get(fields.next().context("Missing rename destination")?)
                    .copied(),
            ),
            Some(b'A') => ("added", new_paths.get(path).copied()),
            Some(b'D') => ("deleted", None),
            _ => ("modified", new_paths.get(path).copied()),
        };
        if from.is_some_and(|id| old.entries[id].path == BASELINE_FILE)
            || to.is_some_and(|id| new.entries[id].path == BASELINE_FILE)
        {
            continue;
        }
        if let ("moved", Some(from), Some(to)) = (kind, from, to) {
            let a = &old.entries[from];
            let b = &new.entries[to];
            if a.oid != b.oid
                || a.mode != b.mode
                || old_counts.get(&(a.mode.clone(), a.oid.clone())) != Some(&1)
                || new_counts.get(&(b.mode.clone(), b.oid.clone())) != Some(&1)
            {
                changes.push(Change {
                    kind: "deleted",
                    old: Some(from),
                    new: None,
                });
                changes.push(Change {
                    kind: "added",
                    old: None,
                    new: Some(to),
                });
                continue;
            }
        }
        changes.push(Change {
            kind,
            old: if kind == "added" { None } else { from },
            new: to,
        });
    }
    for (path, &from) in &old_paths {
        let Some(&to) = new_paths.get(path) else {
            continue;
        };
        match (old_scope[from], new_scope[to]) {
            (true, false) => changes.push(Change {
                kind: "excluded",
                old: Some(from),
                new: Some(to),
            }),
            (false, true) => changes.push(Change {
                kind: "included",
                old: Some(from),
                new: Some(to),
            }),
            _ => {}
        }
    }
    changes.sort_by_key(|change| (change.new.unwrap_or(usize::MAX), change.old, change.kind));
    Ok(changes)
}

pub fn patch(old: &Snapshot, new: &Snapshot, change: &Change) -> Result<String> {
    let paths = [
        change.old.map(|id| &old.entries[id]),
        change.new.map(|id| &new.entries[id]),
    ];
    if paths.iter().all(Option::is_none) {
        return Ok(String::new());
    }
    if paths
        .iter()
        .flatten()
        .any(|e| !e.valid_path || e.size.is_some_and(|size| size > crate::git::MAX_BLOB))
    {
        return Ok(
            "Text diff unavailable for this path or blob size. See the original entries.".into(),
        );
    }
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-prefix",
        if change.kind == "moved" {
            "-M100%"
        } else {
            "--no-renames"
        },
        &old.commit,
        &new.commit,
        "--",
    ];
    args.extend(paths.into_iter().flatten().map(|entry| entry.path.as_str()));
    let out = git(&new.root, &args)?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn published(snapshot: &Snapshot, prefix: &str) -> Result<Vec<bool>> {
    ensure!(prefix != BASELINE_FILE, "Reading state cannot be published");
    ensure!(
        !prefix.is_empty()
            && !prefix.starts_with('/')
            && !prefix.contains('\\')
            && (prefix == "." || prefix.split('/').all(|p| !matches!(p, "" | "." | ".."))),
        "Use a committed file or directory path, or '.' for the entire snapshot"
    );
    let mut found = prefix == ".";
    let mask = snapshot
        .entries
        .iter()
        .map(|entry| {
            let within = prefix == "."
                || entry.path == prefix
                || entry
                    .path
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'));
            if within && entry.valid_path {
                found = true;
            }
            let ancestor = entry.kind == "directory"
                && prefix
                    .strip_prefix(&entry.path)
                    .is_some_and(|rest| rest.starts_with('/'));
            entry.path != BASELINE_FILE
                && (prefix == "." || (entry.valid_path && (within || ancestor)))
        })
        .collect();
    ensure!(
        found,
        "Publication scope does not exist in this snapshot: {prefix}"
    );
    Ok(mask)
}
