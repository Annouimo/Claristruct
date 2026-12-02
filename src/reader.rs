use crate::{
    knowledge::{self, Diagnostic, Range},
    project::{self, Version},
};
use anyhow::Result;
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
    pub target_anchor: Option<usize>,
    pub category: &'static str,
    pub objects: Vec<String>,
}

#[derive(Serialize)]
pub struct Model {
    pub title: String,
    pub base: Option<String>,
    pub target: Option<String>,
    pub fingerprint: String,
    pub base_fingerprint: Option<String>,
    pub workspace_prefix: String,
    pub workspace: crate::workspace::Workspace,
    pub baseline_workspace: Option<crate::workspace::Workspace>,
    pub files: Vec<DisplayFile>,
    pub changes: Vec<Change>,
    pub diagnostics: Vec<Diagnostic>,
    pub definitions: BTreeMap<String, Vec<knowledge::Definition>>,
    pub labels: BTreeMap<String, Range>,
    pub base_labels: BTreeMap<String, Range>,
    pub base_definitions: BTreeMap<String, Vec<knowledge::Definition>>,
    pub base_selection: String,
    pub target_selection: String,
    pub base_strategy: &'static str,
    pub refs: Vec<project::Reference>,
    pub renames: Vec<(String, String)>,
    pub source_analysis: BTreeMap<String, BTreeMap<String, crate::analysis::FileAnalysis>>,
    pub work_record: Option<serde_json::Value>,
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
    pub image_before: Option<String>,
    pub image_after: Option<String>,
}

pub fn build(
    base: Option<&Version>,
    target: &Version,
    include_record: bool,
    _publication: Option<&str>,
) -> Result<Model> {
    use crate::{workspace, workspace::Workspace};
    let empty = Version {
        commit: None,
        files: BTreeMap::new(),
    };
    let old = base.unwrap_or(&empty);
    let old_scope = project::scope(old);
    let new_scope = project::scope(target);
    let included = |old_side: bool, path: &str| {
        let scope = if old_side { &old_scope } else { &new_scope };
        scope.as_ref().is_ok_and(|scope| scope(path))
    };
    let scan = |version: &Version, old_side: bool| {
        let files = version
            .files
            .iter()
            .filter(|(path, _)| included(old_side, path))
            .map(|(path, file)| (path.clone(), file.clone()))
            .collect();
        let symbols = knowledge::analyze(&files);
        let mut model =
            workspace::inspect(version, &symbols.labels, &|path| !included(old_side, path));
        model.diagnostics.extend(symbols.diagnostics);
        let rules = if old_side { &old_scope } else { &new_scope };
        if let Err(error) = rules {
            model.diagnostics.push(knowledge::warning(
                "error",
                project::IGNORE,
                format!("{error:#}"),
            ));
        }
        (model, symbols.definitions, symbols.labels)
    };
    let (workspace, definitions, labels) = scan(target, false);
    let (baseline_workspace, base_definitions, base_labels) = if let Some(base) = base {
        let (ws, defs, labels) = scan(base, true);
        (Some(ws), defs, labels)
    } else {
        (None, Default::default(), Default::default())
    };
    let paths = old
        .files
        .keys()
        .chain(target.files.keys())
        .filter(|path| path.as_str() != project::RECORD)
        .collect::<BTreeSet<_>>();
    let mut files = Vec::new();
    let mut changes = Vec::new();
    for path in paths {
        let before = old.files.get(path);
        let after = target.files.get(path);
        let old_visible = before.is_some() && included(true, path);
        let new_visible = after.is_some() && included(false, path);
        let excluded = !old_visible && !new_visible;
        if !excluded {
            let before = before.filter(|_| old_visible);
            let after = after.filter(|_| new_visible);
            files.push(DisplayFile {
                path: path.clone(),
                excluded,
                present_before: before.is_some(),
                present_after: after.is_some(),
                before: before.and_then(|file| file.text.clone()),
                after: after.and_then(|file| file.text.clone()),
                identity: format!("{} → {}", identity(before), identity(after)),
                image_before: before.and_then(image),
                image_after: after.and_then(image),
            });
        }
        if before
            .zip(after)
            .is_some_and(|(a, b)| a.hash == b.hash && a.mode == b.mode)
            && (old_visible == new_visible || !old_visible && !new_visible)
        {
            continue;
        }
        let mut add = |side, line: Option<usize>, text, target_anchor| {
            let refs = |model: &Workspace| {
                let mut location = path.as_str();
                while let Some(via) = model
                    .coverage
                    .get(location)
                    .and_then(|record| record.via.as_deref())
                {
                    location = via;
                }
                model
                    .references
                    .get(location)
                    .into_iter()
                    .flatten()
                    .filter(|reference| {
                        location != path
                            || line.is_none_or(|n| {
                                reference
                                    .range
                                    .as_ref()
                                    .is_none_or(|range| (range.start..=range.end).contains(&n))
                            })
                    })
                    .map(|reference| reference.object.clone())
                    .collect::<BTreeSet<_>>()
            };
            let mut objects = BTreeSet::new();
            if side != "target" && old_visible {
                if let Some(base) = &baseline_workspace {
                    objects.extend(refs(base));
                }
            }
            if side != "base" && new_visible {
                objects.extend(refs(&workspace));
            }
            if path.rsplit('/').next() == Some(workspace::OBJECT) {
                let object = path.rsplit_once('/').map_or(".", |(dir, _)| dir);
                objects.insert(object.to_owned());
            }
            let category = if (side == "base" && !old_visible)
                || (side == "target" && !new_visible)
                || excluded
            {
                "excluded"
            } else if !objects.is_empty()
                || matches!(path.as_str(), project::CONFIG | project::IGNORE)
            {
                "associated"
            } else {
                "unassociated"
            };
            let text = if category == "excluded" {
                "Excluded by workspace scope".into()
            } else {
                text
            };
            changes.push(Change {
                id: project::digest(format!("{path}\0{side}\0{line:?}").as_bytes()),
                path: path.clone(),
                side,
                line,
                text,
                target_anchor,
                category,
                objects: objects.into_iter().collect(),
            });
        };
        if excluded {
            add("metadata", None, String::new(), None);
            continue;
        }
        let a = before
            .map_or(Some(""), |file| file.text.as_deref())
            .filter(|_| old_visible || before.is_none());
        let b = after
            .map_or(Some(""), |file| file.text.as_deref())
            .filter(|_| new_visible || after.is_none());
        let mut emitted = false;
        if let (Some(a), Some(b)) = (a, b) {
            let mut next_target = 1;
            for change in TextDiff::from_lines(a, b).iter_all_changes() {
                let anchor = change.new_index().map_or(next_target, |index| index + 1);
                if change.new_index().is_some() {
                    next_target = anchor + 1;
                }
                let (side, line) = match change.tag() {
                    ChangeTag::Equal => continue,
                    ChangeTag::Insert => ("target", change.new_index().unwrap() + 1),
                    ChangeTag::Delete => ("base", change.old_index().unwrap() + 1),
                };
                add(
                    side,
                    Some(line),
                    change.value().trim_end_matches(['\r', '\n']).into(),
                    Some(anchor),
                );
                emitted = true;
            }
        }
        if !emitted || before.zip(after).is_some_and(|(a, b)| a.mode != b.mode) {
            add(
                "metadata",
                None,
                format!(
                    "{} → {}",
                    identity(before.filter(|_| old_visible)),
                    identity(after.filter(|_| new_visible))
                ),
                None,
            );
        }
    }
    let diagnostics = workspace.diagnostics.clone();
    let title = workspace
        .schema
        .as_ref()
        .and_then(|schema| schema.title.clone())
        .unwrap_or_else(|| "Claristruct".into());
    let work_record = if include_record {
        target
            .files
            .get(project::RECORD)
            .and_then(|f| f.text.as_deref())
            .and_then(|text| crate::evidence::parse(text).ok())
            .and_then(|record| serde_json::to_value(record).ok())
    } else {
        None
    };
    Ok(Model {
        title,
        base: old.commit.clone(),
        target: target.commit.clone(),
        fingerprint: target.fingerprint(),
        base_fingerprint: base.map(Version::fingerprint),
        workspace_prefix: String::new(),
        workspace,
        baseline_workspace,
        files,
        changes,
        diagnostics,
        definitions,
        labels,
        base_definitions,
        base_labels,
        base_selection: String::new(),
        target_selection: String::new(),
        base_strategy: "",
        refs: vec![],
        renames: vec![],
        source_analysis: ["target", "base"]
            .into_iter()
            .map(|side| {
                let version = if side == "target" { target } else { old };
                (
                    side.into(),
                    crate::analysis::files(
                        version
                            .files
                            .values()
                            .filter(|f| included(side == "base", &f.path)),
                    ),
                )
            })
            .collect(),
        work_record,
    })
}

fn image(file: &project::File) -> Option<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if !file.mode.starts_with("100") {
        return None;
    }
    let mime = match file.path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return None,
    };
    let bytes = file
        .binary
        .as_deref()
        .or_else(|| file.text.as_deref().map(str::as_bytes))?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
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
    if model.changes.iter().any(|change| {
        change.category == "excluded"
            || model.files.iter().any(|file| {
                file.path == change.path
                    && (file.present_before != file.present_after)
                    && change.side == "metadata"
            })
    }) {
        return Ok(text_diff(model, path));
    }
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
            let paths = paths
                .into_iter()
                .map(|path| crate::workspace::joined(&model.workspace_prefix, path))
                .collect::<Vec<_>>();
            args.extend(paths.iter().map(String::as_str));
            let patch = crate::git::git(root, &args)?;
            if !patch.is_empty() {
                return Ok(String::from_utf8_lossy(&patch).into());
            }
        }
    }
    Ok(text_diff(model, path))
}
