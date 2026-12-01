use crate::{
    knowledge::{self, Diagnostic, Focus, Range},
    project::{self, Version},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use similar::{ChangeTag, TextDiff};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
pub struct Change {
    pub id: String,
    pub path: String,
    pub side: &'static str,
    pub line: Option<usize>,
    pub text: String,
    /// Projected location for displaying deletions near their target context.
    pub target_anchor: Option<usize>,
}

#[derive(Serialize)]
pub struct Model {
    pub title: String,
    pub base: Option<String>,
    pub target: Option<String>,
    pub fingerprint: String,
    pub base_fingerprint: Option<String>,
    pub foci: Vec<Focus>,
    pub historical_mdx: Vec<Focus>,
    pub files: Vec<DisplayFile>,
    pub changes: Vec<Change>,
    pub diagnostics: Vec<Diagnostic>,
    pub definitions: BTreeMap<String, Vec<knowledge::Definition>>,
    pub labels: BTreeMap<String, Range>,
    pub base_labels: BTreeMap<String, Range>,
    pub base_definitions: BTreeMap<String, Vec<knowledge::Definition>>,
    pub base_imports: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub imports: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub base_selection: String,
    pub target_selection: String,
    pub base_strategy: &'static str,
    pub refs: Vec<project::Reference>,
    pub renames: Vec<(String, String)>,
    pub source_analysis: BTreeMap<String, BTreeMap<String, crate::analysis::FileAnalysis>>,
    pub context: BTreeMap<usize, Vec<crate::analysis::ContextFact>>,
    pub structure: BTreeMap<usize, StructureObservation>,
    pub work_record: Option<serde_json::Value>,
}

#[derive(Serialize)]
pub struct StructureObservation {
    ranges: usize,
    files: usize,
    directories: usize,
    direct_import_candidates: usize,
    changed_lines: usize,
}

#[derive(Serialize)]
pub struct DisplayFile {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub identity: String,
    pub excluded: bool,
    pub present_before: bool,
    pub present_after: bool,
}

pub fn build(
    base: Option<&Version>,
    target: &Version,
    include_record: bool,
    scope: Option<&str>,
) -> Result<Model> {
    let mut diagnostics = Vec::new();
    let config = project::config(target).unwrap_or_else(|error| {
        diagnostics.push(knowledge::warning(
            "error",
            project::CONFIG,
            format!("{error:#}"),
        ));
        project::Config::default()
    });
    let empty = Version {
        commit: None,
        files: BTreeMap::new(),
    };
    let old = base.unwrap_or(&empty);
    let old_matcher = scope_for(old, "baseline", &mut diagnostics);
    let new_matcher = scope_for(target, "target", &mut diagnostics);
    let old_scope = |path: &str| old_matcher.as_ref().is_none_or(|included| included(path));
    let new_scope = |path: &str| new_matcher.as_ref().is_none_or(|included| included(path));
    let visible = |path: &str| {
        (include_record || path != project::RECORD)
            && scope.is_none_or(|prefix| {
                prefix == "."
                    || path == prefix
                    || path
                        .strip_prefix(prefix)
                        .is_some_and(|part| part.starts_with('/'))
            })
    };
    let mut config = config;
    if scope.is_some() {
        config.documents = config
            .documents
            .take()
            .map(|docs| docs.into_iter().filter(|path| visible(path)).collect());
    }
    let scoped_files = target
        .files
        .iter()
        .filter(|(path, _)| visible(path))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut knowledge = knowledge::analyze(&scoped_files, &config);
    let old_files = old
        .files
        .iter()
        .filter(|(path, _)| visible(path))
        .map(|(path, file)| (path.clone(), file.clone()))
        .collect();
    let old_config = project::config(old).unwrap_or_default();
    let old_knowledge = knowledge::analyze(&old_files, &old_config);
    knowledge.diagnostics.extend(diagnostics);
    let paths = old
        .files
        .keys()
        .chain(target.files.keys())
        .filter(|path| visible(path))
        .collect::<BTreeSet<_>>();
    let mut files = Vec::new();
    let mut changes = Vec::new();
    for path in paths {
        let before = old.files.get(path);
        let after = target.files.get(path);
        let excluded = !new_scope(path) && (base.is_none() || !old_scope(path));
        files.push(DisplayFile {
            path: path.clone(),
            excluded,
            present_before: before.is_some(),
            present_after: after.is_some(),
            before: before.and_then(|file| file.text.clone()),
            after: after.and_then(|file| file.text.clone()),
            identity: format!("{} → {}", identity(before), identity(after)),
        });
        // The target applies its own exclusions on first reading. Otherwise take the union.
        if excluded {
            continue;
        }
        let newly_included = base.is_some() && !old_scope(path) && new_scope(path);
        if !newly_included
            && before
                .zip(after)
                .is_some_and(|(a, b)| a.hash == b.hash && a.mode == b.mode)
        {
            continue;
        }
        let old_text = before.map(|file| file.text.as_deref()).unwrap_or(Some(""));
        let new_text = after.map(|file| file.text.as_deref()).unwrap_or(Some(""));
        let mut found = false;
        if let (Some(a), Some(b)) = (old_text, new_text) {
            let diff = TextDiff::from_lines(a, b);
            let mut next_target = 1;
            for item in diff.iter_all_changes() {
                let target_anchor = item.new_index().map_or(next_target, |i| i + 1);
                if item.new_index().is_some() {
                    next_target = target_anchor + 1;
                }
                let (side, index) = match item.tag() {
                    ChangeTag::Equal if newly_included => ("target", item.new_index().unwrap()),
                    ChangeTag::Equal => continue,
                    ChangeTag::Insert => ("target", item.new_index().unwrap()),
                    ChangeTag::Delete => ("base", item.old_index().unwrap()),
                };
                let value = item.value();
                let id = id(path, side, &(index + 1).to_string());
                changes.push(Change {
                    id,
                    path: path.clone(),
                    side,
                    line: Some(index + 1),
                    text: value.trim_end_matches(['\r', '\n']).into(),
                    target_anchor: Some(target_anchor),
                });
                found = true;
            }
        }
        let mode_change = before.zip(after).is_some_and(|(a, b)| a.mode != b.mode);
        if !found || mode_change {
            let text = format!("{} → {}", identity(before), identity(after));
            changes.push(Change {
                id: id(path, "metadata", &text),
                path: path.clone(),
                side: "metadata",
                line: None,
                text,
                target_anchor: None,
            });
        }
    }

    for focus in &mut knowledge.foci {
        focus.changes = changes
            .iter()
            .filter(|item| {
                let line = if item.side == "base" {
                    item.target_anchor
                } else {
                    item.line
                };
                let document = focus.document.as_deref() == Some(&item.path);
                (document
                    && item.side == "target"
                    && line
                        .zip(focus.document_range)
                        .is_some_and(|(line, [start, end])| (start..=end).contains(&line)))
                    || (!document
                        && line.is_some_and(|line| {
                            focus.ranges.iter().any(|range| {
                                range.path == item.path && (range.start..=range.end).contains(&line)
                            })
                        }))
            })
            .map(|item| item.id.clone())
            .collect();
    }
    let mut historical_mdx = old_knowledge
        .foci
        .iter()
        .filter(|focus| focus.mdx_kind.is_some())
        .cloned()
        .collect::<Vec<_>>();
    // Keep changed old Markdown blocks next to their target location. Parsing the
    // complete old block preserves formulas, links and table structure.
    let mut deleted = BTreeMap::<usize, Vec<Focus>>::new();
    for focus in old_knowledge.foci {
        let (Some(path), Some([start, end])) = (&focus.document, focus.document_range) else {
            continue;
        };
        let removed = changes
            .iter()
            .filter(|item| {
                item.side == "base"
                    && &item.path == path
                    && item.line.is_some_and(|line| (start..=end).contains(&line))
            })
            .collect::<Vec<_>>();
        let Some(first) = removed.first() else {
            continue;
        };
        let anchor = first.target_anchor.unwrap_or(1);
        let insert = knowledge
            .foci
            .iter()
            .position(|next| {
                next.document.as_ref() == Some(path)
                    && next.document_range.is_some_and(|[_, end]| anchor <= end)
            })
            .or_else(|| {
                knowledge
                    .foci
                    .iter()
                    .rposition(|next| next.document.as_ref() == Some(path))
                    .map(|n| n + 1)
            })
            .unwrap_or(knowledge.foci.len());
        let mut old = focus;
        old.deleted = true;
        old.changes = removed.iter().map(|item| item.id.clone()).collect();
        deleted.entry(insert).or_default().push(old);
    }
    let mut foci = Vec::new();
    for (index, focus) in knowledge.foci.drain(..).enumerate() {
        foci.extend(deleted.remove(&index).into_iter().flatten());
        foci.push(focus);
    }
    foci.extend(deleted.into_values().flatten());
    let known = foci
        .iter()
        .flat_map(|focus| focus.changes.iter().cloned())
        .collect::<BTreeSet<_>>();
    let unlinked = changes
        .iter()
        .filter(|item| !known.contains(&item.id))
        .collect::<Vec<_>>();
    for group in crate::grouping::groups(&unlinked, &knowledge.definitions) {
        let first = group[0];
        foci.push(Focus {
            id: 0,
            title: first.path.clone(),
            document: None,
            markdown: String::new(),
            ranges: crate::grouping::target_range(&group).into_iter().collect(),
            changes: group.iter().map(|item| item.id.clone()).collect(),
            document_range: None,
            deleted: false,
            mdx_kind: None,
        });
    }
    for (id, focus) in foci.iter_mut().enumerate() {
        focus.id = id;
    }
    for (index, focus) in historical_mdx.iter_mut().enumerate() {
        focus.id = foci.len() + index;
        focus.deleted = true;
    }
    knowledge.foci = foci;
    for focus in knowledge.foci.iter().filter(|focus| !focus.deleted) {
        if config.design_feedback != Some(false)
            && !focus.changes.is_empty()
            && focus.document.as_ref().is_some_and(|path| {
                old.files
                    .get(path)
                    .zip(target.files.get(path))
                    .is_some_and(|(a, b)| a.hash == b.hash)
            })
        {
            knowledge.diagnostics.push(Diagnostic { level:"design",path:focus.document.clone().unwrap(),
                detail:"Associated implementation changed. Check whether the unchanged document still describes it precisely".into(),focus:Some(focus.id) });
        }
    }
    let covered = knowledge
        .foci
        .iter()
        .flat_map(|focus| &focus.changes)
        .collect::<BTreeSet<_>>();
    ensure!(
        covered.len() == changes.len() && changes.iter().all(|item| covered.contains(&item.id)),
        "Internal change coverage mismatch. Refusing to omit changes"
    );
    let work_record = if include_record {
        target.files.get(project::RECORD).and_then(|file| {
            let parsed = file
                .text
                .as_deref()
                .context("Work record must be readable UTF-8")
                .and_then(|text| crate::evidence::parse(text))
                .and_then(|record| Ok(serde_json::to_value(record)?));
            match parsed {
                Ok(record) => Some(record),
                Err(error) => {
                    knowledge.diagnostics.push(knowledge::warning(
                        "error",
                        project::RECORD,
                        format!("{error:#}"),
                    ));
                    None
                }
            }
        })
    } else {
        None
    };
    let target_analysis = crate::analysis::files(scoped_files.values());
    let context = knowledge
        .foci
        .iter()
        .filter(|focus| !focus.deleted && !focus.ranges.is_empty())
        .map(|focus| {
            (
                focus.id,
                crate::analysis::context(&focus.ranges, &target_analysis, &knowledge.definitions),
            )
        })
        .collect();
    let mut structure = BTreeMap::new();
    for focus in knowledge
        .foci
        .iter()
        .filter(|focus| !focus.deleted && !focus.ranges.is_empty())
    {
        let files = focus
            .ranges
            .iter()
            .map(|range| range.path.as_str())
            .collect::<BTreeSet<_>>();
        let folders = files
            .iter()
            .map(|path| path.rsplit_once('/').map_or("", |(directory, _)| directory))
            .collect::<BTreeSet<_>>();
        let direct_imports = files
            .iter()
            .filter_map(|path| knowledge.imports.get(*path))
            .flat_map(|imports| imports.values().flatten())
            .collect::<BTreeSet<_>>();
        let observation = StructureObservation {
            ranges: focus.ranges.len(),
            files: files.len(),
            directories: folders.len(),
            direct_import_candidates: direct_imports.len(),
            changed_lines: focus.changes.len(),
        };
        if config.design_feedback != Some(false)
            && observation.directories > 1
            && observation.changed_lines > 0
            && focus.document.as_ref().is_some_and(|path| {
                old.files
                    .get(path)
                    .zip(target.files.get(path))
                    .is_none_or(|(a, b)| a.hash != b.hash)
            })
        {
            knowledge.diagnostics.push(Diagnostic {level:"design",path:focus.document.clone().unwrap(),
                detail:format!("This changed lecture focus spans {} labeled ranges in {} files and {} directories. Confirm that the cross-directory relationship expresses one decision and that its ownership is clear.", observation.ranges,observation.files,observation.directories),
                focus:Some(focus.id)});
        }
        structure.insert(focus.id, observation);
    }
    let source_analysis = BTreeMap::from([
        ("target".into(), target_analysis),
        (
            "base".into(),
            crate::analysis::files(old.files.values().filter(|file| visible(&file.path))),
        ),
    ]);
    Ok(Model {
        title: config.title.unwrap_or_else(|| "Claristruct".into()),
        base: old.commit.clone(),
        target: target.commit.clone(),
        fingerprint: target.fingerprint(),
        base_fingerprint: base.map(Version::fingerprint),
        foci: knowledge.foci,
        historical_mdx,
        files,
        changes,
        diagnostics: knowledge.diagnostics,
        definitions: knowledge.definitions,
        labels: knowledge.labels,
        base_labels: old_knowledge.labels,
        base_definitions: old_knowledge.definitions,
        base_imports: old_knowledge.imports,
        imports: knowledge.imports,
        base_selection: String::new(),
        target_selection: String::new(),
        base_strategy: "",
        refs: vec![],
        renames: vec![],
        source_analysis,
        context,
        structure,
        work_record,
    })
}

fn scope_for(
    version: &Version,
    side: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<impl Fn(&str) -> bool + use<>> {
    match project::scope(version) {
        Ok(rule) => Some(rule),
        Err(error) => {
            diagnostics.push(knowledge::warning(
                "error",
                project::IGNORE,
                format!("Invalid {side} ignore rules: {error:#}"),
            ));
            None
        }
    }
}

fn id(path: &str, side: &str, anchor: &str) -> String {
    project::digest(&serde_json::to_vec(&(path, side, anchor)).unwrap())
}

fn identity(file: Option<&project::File>) -> String {
    file.map(|file| {
        format!(
            "{} · {} · {} bytes",
            file.mode,
            file.hash,
            file.size.map_or("?".into(), |size| size.to_string())
        )
    })
    .unwrap_or_else(|| "absent".into())
}

pub fn text_diff(model: &Model, path: Option<&str>) -> String {
    let changed = model
        .changes
        .iter()
        .map(|item| item.path.as_str())
        .collect::<BTreeSet<_>>();
    let mut result = String::new();
    for file in model.files.iter().filter(|file| {
        changed.contains(file.path.as_str()) && path.is_none_or(|path| path == file.path)
    }) {
        let before = if file.present_before {
            format!("a/{}", file.path)
        } else {
            "/dev/null".into()
        };
        let after = if file.present_after {
            format!("b/{}", file.path)
        } else {
            "/dev/null".into()
        };
        let original = file
            .before
            .as_deref()
            .or((!file.present_before).then_some(""));
        let current = file
            .after
            .as_deref()
            .or((!file.present_after).then_some(""));
        if let (Some(a), Some(b)) = (original, current) {
            result.push_str(
                &TextDiff::from_lines(a, b)
                    .unified_diff()
                    .header(&before, &after)
                    .to_string(),
            );
        }
        if original == current || original.is_none() || current.is_none() {
            result.push_str(&format!("{:?}  {}\n", file.path, file.identity));
        }
    }
    result
}

pub fn raw_diff(root: &std::path::Path, model: &Model, path: Option<&str>) -> Result<String> {
    if let (Some(base), Some(target)) = (&model.base, &model.target) {
        let rename = path.and_then(|path| {
            model
                .renames
                .iter()
                .find(|(from, to)| path == from || path == to)
        });
        let paths = model
            .changes
            .iter()
            .map(|item| item.path.as_str())
            .filter(|item| {
                path.is_none_or(|path| *item == path)
                    || rename.is_some_and(|(from, to)| *item == from || *item == to)
            })
            .collect::<BTreeSet<_>>();
        if paths.is_empty() {
            return Ok(String::new());
        }
        // Stay below platform argument limits. Exact snapshot diffs still cover
        // larger sets and the worktree/empty-base cases without consulting live files.
        if paths.iter().map(|path| path.len() + 3).sum::<usize>() < 20_000 {
            let mut args = vec![
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--color=never",
                "--find-renames",
                base.as_str(),
                target.as_str(),
                "--",
            ];
            args.extend(paths);
            let patch = crate::git::git(root, &args)?;
            if !patch.is_empty() {
                return Ok(String::from_utf8_lossy(&patch).into());
            }
        }
    }
    Ok(text_diff(model, path))
}
