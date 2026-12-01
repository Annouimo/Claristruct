use crate::{
    git,
    knowledge::{self, Diagnostic, Focus, Range},
    project::{self, Version},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

pub const BUDGET: usize = 690;

#[derive(Serialize)]
pub struct Obligation {
    pub id: String,
    pub path: String,
    pub side: &'static str,
    pub line: Option<usize>,
    pub text: String,
    pub level: &'static str,
}

#[derive(Serialize)]
pub struct Model {
    pub title: String,
    pub base: Option<String>,
    pub target: Option<String>,
    pub fingerprint: String,
    pub foci: Vec<Focus>,
    pub files: Vec<DisplayFile>,
    pub obligations: Vec<Obligation>,
    pub diagnostics: Vec<Diagnostic>,
    pub definitions: BTreeMap<String, Vec<knowledge::Definition>>,
    pub labels: BTreeMap<String, Range>,
    pub imports: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub budget: usize,
    pub work_record: Option<serde_json::Value>,
}

#[derive(Serialize)]
pub struct DisplayFile {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub identity: String,
    pub excluded: bool,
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
    knowledge.diagnostics.extend(diagnostics);
    let paths = old
        .files
        .keys()
        .chain(target.files.keys())
        .filter(|path| visible(path))
        .collect::<BTreeSet<_>>();
    let mut files = Vec::new();
    let mut obligations = Vec::new();
    for path in paths {
        let before = old.files.get(path);
        let after = target.files.get(path);
        let excluded = !new_scope(path) && (base.is_none() || !old_scope(path));
        files.push(DisplayFile {
            path: path.clone(),
            excluded,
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
            let mut unique = BTreeMap::<&str, usize>::new();
            let lines = b.split_inclusive('\n').collect::<Vec<_>>();
            for &line in &lines {
                *unique.entry(line).or_default() += 1;
            }
            let diff = TextDiff::from_lines(a, b);
            for item in diff.iter_all_changes() {
                let (side, index, version) = match item.tag() {
                    ChangeTag::Equal if newly_included => {
                        ("target", item.new_index().unwrap(), after.unwrap())
                    }
                    ChangeTag::Equal => continue,
                    ChangeTag::Insert => ("target", item.new_index().unwrap(), after.unwrap()),
                    ChangeTag::Delete => ("base", item.old_index().unwrap(), before.unwrap()),
                };
                let value = item.value();
                // Unique exact lines carry over across intermediate commits. Ambiguous lines require the same file bytes and position.
                let anchor = if side == "target" && unique.get(value) == Some(&1) {
                    let neighbors = (
                        index.checked_sub(1).and_then(|i| lines.get(i)),
                        value,
                        lines.get(index + 1),
                    );
                    project::digest(&serde_json::to_vec(&neighbors)?)
                } else {
                    format!("{}:{index}", version.hash)
                };
                let id = id(path, side, &format!("{}:{anchor}", version.mode));
                obligations.push(Obligation {
                    id,
                    path: path.clone(),
                    side,
                    line: Some(index + 1),
                    text: value.trim_end_matches(['\r', '\n']).into(),
                    level: "ordinary",
                });
                found = true;
            }
        }
        let mode_change = before.zip(after).is_some_and(|(a, b)| a.mode != b.mode);
        if !found || mode_change {
            let text = format!("{} → {}", identity(before), identity(after));
            obligations.push(Obligation {
                id: id(path, "metadata", &text),
                path: path.clone(),
                side: "metadata",
                line: None,
                text,
                level: "ordinary",
            });
        }
    }

    for focus in &mut knowledge.foci {
        focus.obligations = obligations
            .iter_mut()
            .filter(|obligation| {
                obligation.side == "target"
                    && obligation.line.is_some_and(|line| {
                        focus.ranges.iter().any(|range| {
                            range.path == obligation.path
                                && range.start <= line
                                && line <= range.end
                        })
                    })
            })
            .map(|obligation| {
                obligation.level = "key";
                obligation.id.clone()
            })
            .collect();
        focus.estimate = estimate(focus, &files, &knowledge.definitions, &obligations);
        if config.design_feedback != Some(false) && focus.estimate > BUDGET {
            knowledge.diagnostics.push(Diagnostic { level:"design",path:focus.document.clone().unwrap_or_default(),detail:format!("Estimated source height {} px exceeds {} px. Review the focus and necessary context",focus.estimate,BUDGET),focus:Some(focus.id) });
        }
        if config.design_feedback != Some(false)
            && focus.obligations.len() > 0
            && focus.document.as_ref().is_some_and(|path| {
                old.files
                    .get(path)
                    .zip(target.files.get(path))
                    .is_some_and(|(a, b)| a.hash == b.hash)
            })
        {
            knowledge.diagnostics.push(Diagnostic { level:"design",path:focus.document.clone().unwrap(),detail:"Associated implementation changed. Check whether the unchanged lecture still describes it precisely".into(),focus:Some(focus.id) });
        }
    }
    let ordinary = obligations
        .iter()
        .filter(|item| item.level == "ordinary")
        .collect::<Vec<_>>();
    let mut index = 0;
    while index < ordinary.len() {
        let first = ordinary[index];
        let mut end = index + 1;
        while end < ordinary.len()
            && ordinary[end].path == first.path
            && ordinary[end].side == first.side
            && ordinary[end - 1]
                .line
                .zip(ordinary[end].line)
                .is_some_and(|(a, b)| a + 1 == b)
        {
            end += 1;
        }
        let last = ordinary[end - 1];
        let ranges = if first.side == "target" {
            first
                .line
                .zip(last.line)
                .map(|(start, end)| {
                    vec![Range {
                        path: first.path.clone(),
                        start,
                        end,
                    }]
                })
                .unwrap_or_default()
        } else {
            vec![]
        };
        let markdown = first
            .line
            .and_then(|line| {
                knowledge
                    .definitions
                    .get(&first.path)
                    .and_then(|symbols| {
                        symbols
                            .iter()
                            .filter(|symbol| symbol.start <= line && line <= symbol.end)
                            .min_by_key(|symbol| symbol.end - symbol.start)
                    })
                    .and_then(|symbol| symbol.comment.clone())
            })
            .unwrap_or_default();
        let mut focus = Focus {
            id: knowledge.foci.len(),
            title: format!(
                "{} · {}",
                first.path,
                match first.side {
                    "base" => "删除",
                    "metadata" => "文件变化",
                    _ => "变更",
                }
            ),
            document: None,
            markdown,
            ranges,
            obligations: ordinary[index..end]
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            estimate: 0,
        };
        focus.estimate = estimate(&focus, &files, &knowledge.definitions, &obligations);
        if config.design_feedback != Some(false) && focus.estimate > BUDGET {
            knowledge.diagnostics.push(Diagnostic { level:"design",path:first.path.clone(),detail:format!("Estimated source height {} px exceeds {} px. Retain context and hand this focus to the reviewer",focus.estimate,BUDGET),focus:Some(focus.id) });
        }
        knowledge.foci.push(focus);
        index = end;
    }
    let covered = knowledge
        .foci
        .iter()
        .flat_map(|focus| &focus.obligations)
        .collect::<BTreeSet<_>>();
    ensure!(
        covered.len() == obligations.len()
            && obligations.iter().all(|item| covered.contains(&item.id)),
        "Internal review coverage mismatch. Refusing an incomplete review"
    );
    let work_record = if include_record {
        target.files.get(project::RECORD).and_then(|file| {
            let parsed = file
                .text
                .as_deref()
                .context("Work record must be readable UTF-8")
                .and_then(|text| {
                    serde_json::from_str::<crate::evidence::Log>(text)
                        .context("Invalid AI work record schema")
                })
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
    Ok(Model {
        title: config.title.unwrap_or_else(|| "Claristruct".into()),
        base: old.commit.clone(),
        target: target.commit.clone(),
        fingerprint: target.fingerprint(),
        foci: knowledge.foci,
        files,
        obligations,
        diagnostics: knowledge.diagnostics,
        definitions: knowledge.definitions,
        labels: knowledge.labels,
        imports: knowledge.imports,
        budget: BUDGET,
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

fn estimate(
    focus: &Focus,
    files: &[DisplayFile],
    definitions: &BTreeMap<String, Vec<knowledge::Definition>>,
    obligations: &[Obligation],
) -> usize {
    let mut rows = BTreeSet::new();
    let mut folders = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for range in &focus.ranges {
        let file = files.iter().find(|file| file.path == range.path);
        if let Some(source) = file.and_then(|file| file.after.as_deref()) {
            for line in range.start..=range.end {
                rows.insert((&range.path, line));
            }
            if let Some(symbol) = definitions.get(&range.path).and_then(|symbols| {
                symbols
                    .iter()
                    .filter(|s| s.start <= range.start && s.end >= range.end)
                    .min_by_key(|s| s.end - s.start)
            }) {
                for line in symbol.start..symbol.start + symbol.signature.lines().count() {
                    rows.insert((&range.path, line));
                }
            }
            let _ = source;
        }
        paths.insert(&range.path);
    }
    for item in obligations
        .iter()
        .filter(|item| item.side != "target" && focus.obligations.contains(&item.id))
    {
        paths.insert(&item.path);
    }
    for path in paths.iter() {
        for (i, _) in path.match_indices('/') {
            folders.insert(&path[..i]);
        }
    }
    let collapsed = files
        .iter()
        .filter(|file| !paths.contains(&file.path))
        .filter_map(|file| file.path.split('/').next())
        .collect::<BTreeSet<_>>()
        .len();
    let mut wraps = 0;
    for (path, line) in rows {
        let length = files
            .iter()
            .find(|file| &file.path == path)
            .and_then(|file| file.after.as_deref())
            .and_then(|text| text.lines().nth(line - 1))
            .map_or(0, |line| {
                line.chars()
                    .map(|c| if c.is_ascii() { 1 } else { 2 })
                    .sum::<usize>()
            });
        wraps += length.div_ceil(77).max(1);
    }
    let old = obligations
        .iter()
        .filter(|item| item.side != "target" && focus.obligations.contains(&item.id))
        .map(|item| item.text.chars().count().div_ceil(77).max(1))
        .sum::<usize>();
    44 + (collapsed + folders.len()) * 25 + paths.len() * 26 + (wraps + old) * 22 + paths.len() * 14
}

#[derive(Default, Deserialize, Serialize)]
pub struct Progress {
    pub base: Option<String>,
    pub accepted: BTreeSet<String>,
}

pub fn progress_path(root: &Path) -> Result<PathBuf> {
    Ok(project::git_dir(root)?.join("claristruct-progress.json"))
}

pub fn progress(root: &Path, base: &Option<String>) -> Result<Progress> {
    let path = progress_path(root)?;
    let mut progress: Progress = if project::regular(&path)? {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        Progress::default()
    };
    if &progress.base != base {
        progress = Progress {
            base: base.clone(),
            accepted: BTreeSet::new(),
        };
    }
    Ok(progress)
}

pub struct Lock(PathBuf);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn lock(root: &Path) -> Result<Lock> {
    let path = project::git_dir(root)?.join("claristruct-write.lock");
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .context("Cannot acquire Claristruct write lock")?;
    Ok(Lock(path))
}

pub fn finalize(
    root: &Path,
    model: &Model,
    progress: &Progress,
    explicit_base: bool,
) -> Result<String> {
    let target = model
        .target
        .as_deref()
        .context("A working snapshot cannot receive a formal review tag")?;
    ensure!(
        model.diagnostics.iter().all(|item| item.level != "error"),
        "Resolve integrity errors before formal confirmation"
    );
    ensure!(
        model
            .obligations
            .iter()
            .all(|item| progress.accepted.contains(&item.id)),
        "Unreviewed obligations remain"
    );
    if let Some(base) = &model.base {
        ensure!(
            git::git(root, &["merge-base", "--is-ancestor", base, target]).is_ok(),
            "A formal review baseline must be an ancestor of the target"
        );
        ensure!(
            project::trusted(root, base),
            "The comparison base has no complete review tag. Open without --base to review from the first valid baseline"
        );
    }
    if !explicit_base {
        ensure!(
            project::baseline(root, target)? == model.base,
            "The review baseline changed. Reopen the target"
        );
    }
    let name = format!("{}{target}", project::TAG);
    if !project::trusted(root, target) {
        let zero = "0".repeat(target.len());
        git::git(root, &["update-ref", "--no-deref", &name, target, &zero])?;
    }
    Ok(name.trim_start_matches("refs/tags/").into())
}
