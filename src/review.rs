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
    /// Position near this change in the target. Original line and identity stay independent.
    pub target_anchor: Option<usize>,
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
            let mut next_target = 1;
            for item in diff.iter_all_changes() {
                let target_anchor = item.new_index().map_or(next_target, |i| i + 1);
                if item.new_index().is_some() {
                    next_target = target_anchor + 1;
                }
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
                    target_anchor: Some(target_anchor),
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
                target_anchor: None,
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
    for group in crate::grouping::groups(&ordinary, &knowledge.definitions) {
        let first = group[0];
        let ranges = crate::grouping::target_range(&group).into_iter().collect();
        let markdown = first
            .target_anchor
            .and_then(|line| crate::grouping::owner(&first.path, line, &knowledge.definitions))
            .and_then(|symbol| symbol.comment.clone())
            .unwrap_or_default();
        let kind = if first.side == "metadata" {
            "文件变化"
        } else if group.iter().all(|item| item.side == "base") {
            "删除"
        } else {
            "变更"
        };
        let mut focus = Focus {
            id: knowledge.foci.len(),
            title: format!("{} · {kind}", first.path),
            document: None,
            markdown,
            ranges,
            obligations: group.iter().map(|item| item.id.clone()).collect(),
            estimate: 0,
        };
        focus.estimate = estimate(&focus, &files, &knowledge.definitions, &obligations);
        if config.design_feedback != Some(false) && focus.estimate > BUDGET {
            knowledge.diagnostics.push(Diagnostic { level:"design", path:first.path.clone(), detail:format!("Estimated source height {} px exceeds {} px. Retain context and hand this focus to the reviewer",focus.estimate,BUDGET),focus:Some(focus.id) });
        }
        knowledge.foci.push(focus);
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
        .filter(|focus| !focus.ranges.is_empty())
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
        .filter(|focus| !focus.ranges.is_empty())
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
            changed_lines: focus.obligations.len(),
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
        foci: knowledge.foci,
        files,
        obligations,
        diagnostics: knowledge.diagnostics,
        definitions: knowledge.definitions,
        labels: knowledge.labels,
        imports: knowledge.imports,
        budget: BUDGET,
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

#[derive(Deserialize, Serialize)]
pub struct Progress {
    #[serde(default = "project::schema_one")]
    schema: u32,
    pub base: Option<String>,
    pub accepted: BTreeSet<String>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            schema: 1,
            base: None,
            accepted: BTreeSet::new(),
        }
    }
}
pub fn progress_path(root: &Path) -> Result<PathBuf> {
    Ok(project::git_dir(root)?.join("claristruct-progress.json"))
}

pub fn progress(root: &Path, base: &Option<String>) -> Result<Progress> {
    let path = progress_path(root)?;
    let mut progress: Progress = if project::regular(&path)? {
        serde_json::from_slice(&fs::read(path)?).context(
            "Temporary progress is damaged. Preserve the file and repair it before reviewing",
        )?
    } else {
        Progress::default()
    };
    ensure!(
        progress.schema == 1,
        "Unsupported progress schema. Use a compatible version and preserve the file"
    );
    if &progress.base != base {
        progress = Progress {
            base: base.clone(),
            ..Progress::default()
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
        .context("Cannot acquire Claristruct write lock. Close other writers; remove the lock only after verifying no writer is active")?;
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
