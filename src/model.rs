use crate::{
    git::{self, Entry, Snapshot},
    python,
    reading::{self, Baseline, Progress, Store},
    version::{self, Change},
};
use anyhow::{Context, Result, anyhow, ensure};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub type ApiResult<T> = std::result::Result<T, (StatusCode, String)>;
pub fn content_kind(entry: &Entry, bytes: &[u8]) -> &'static str {
    if bytes.contains(&0) || std::str::from_utf8(bytes).is_err() {
        "binary"
    } else if entry.kind == "symlink" {
        "symlink"
    } else if bytes.starts_with(b"version https://git-lfs.github.com/spec/v1\n") {
        "lfs"
    } else {
        "text"
    }
}

pub fn raw_blob(snapshot: &Snapshot, entry: &Entry) -> ApiResult<Vec<u8>> {
    if !matches!(entry.kind, "file" | "symlink") {
        return Err((
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("{} entries have no readable blob", entry.kind),
        ));
    }
    if entry.size.is_some_and(|size| size > git::MAX_BLOB) {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "Blob exceeds the 2 MiB reading limit".into(),
        ));
    }
    snapshot
        .read(entry)
        .map_err(|error| (StatusCode::UNPROCESSABLE_ENTITY, error.to_string()))
}

fn resolve(
    snapshot: &Snapshot,
    source: &Entry,
    module: &str,
    name: Option<&str>,
) -> Option<python::Target> {
    if !source.valid_path {
        return None;
    }
    let module_name = module.trim_start_matches('.');
    let levels = module.len() - module_name.len();
    let relative_path = module_name.replace('.', "/");
    let mut directory = source
        .path
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory);
    let mut verified_package = levels > 0;
    let prefixes = if levels == 0 {
        std::iter::successors(Some(directory), |path| {
            (!path.is_empty()).then(|| path.rsplit_once('/').map_or("", |(parent, _)| parent))
        })
        .collect::<Vec<_>>()
    } else {
        // A dot denotes the current package and each additional dot goes up one.
        for level in 0..levels {
            verified_package &= snapshot
                .file_id(&format!("{directory}/__init__.py"))
                .is_some();
            if level + 1 < levels {
                directory = directory.rsplit_once('/')?.0;
            }
        }
        if directory.is_empty() {
            return None;
        }
        vec![directory]
    };
    let mut target = None;
    for prefix in prefixes {
        let base = match (prefix, relative_path.as_str()) {
            ("", path) => path.to_owned(),
            (prefix, "") => prefix.to_owned(),
            (prefix, path) => format!("{prefix}/{path}"),
        };
        let module_file = (!module_name.is_empty())
            .then(|| snapshot.file_id(&format!("{base}.py")))
            .flatten();
        let package_file = snapshot.file_id(&format!("{base}/__init__.py"));
        for file in [module_file, package_file].into_iter().flatten() {
            if target.replace(file).is_some() {
                return None;
            }
        }
    }
    Some(python::Target {
        file: target?,
        name: name.map(str::to_owned),
        evidence: if verified_package {
            "relative import"
        } else {
            "repository candidate"
        },
    })
}

pub fn structure(snapshot: &Snapshot, entry: &Entry) -> Result<python::Structure> {
    ensure!(
        entry.kind == "file" && entry.name.ends_with(".py"),
        "Entry is not a Python source file"
    );
    let bytes = snapshot.read(entry)?;
    ensure!(
        content_kind(entry, &bytes) == "text",
        "Python structure requires a UTF-8 source blob"
    );
    python::extract(std::str::from_utf8(&bytes)?, |module, name| {
        resolve(snapshot, entry, module, name)
    })
}

pub struct Space {
    pub token: String,
    pub target: Snapshot,
    pub base: Option<Snapshot>,
    pub target_scope: Vec<bool>,
    pub base_scope: Vec<bool>,
    base_paths: HashMap<Vec<u8>, usize>,
    pub changes: Vec<Change>,
    pub baseline_error: Option<String>,
    pub baseline: Option<Baseline>,
    advanced: bool,
}

#[derive(Serialize)]
pub struct Manifest<'a> {
    pub token: &'a str,
    pub project: &'a str,
    pub commit: &'a str,
    pub entries: Vec<&'a Entry>,
    pub base: Option<Version<'a>>,
    pub changes: Vec<(usize, &'a Change)>,
    pub baseline_error: Option<&'a str>,
    pub reading: Option<ReviewState>,
    pub static_view: bool,
}

#[derive(Serialize)]
pub struct Version<'a> {
    pub commit: &'a str,
    pub entries: Vec<&'a Entry>,
}

#[derive(Serialize)]
pub struct ReviewState {
    pub writable: bool,
    pub advanced: bool,
    pub baseline: Option<String>,
    pub pending: Vec<usize>,
    pub excluded: Vec<usize>,
    pub events: Vec<usize>,
    pub parts: BTreeMap<usize, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Confirm { file: usize, part: Option<String> },
    ConfirmScope { directory: Option<usize> },
    ConfirmEvent { change: usize },
    Advance,
    Open { reference: String },
}

impl Space {
    pub fn open(target: Snapshot, baseline: Result<Option<Baseline>>) -> Result<Self> {
        let target_scope = version::included(&target)?;
        let mut baseline_error = None;
        let baseline = match baseline {
            Ok(value) => value,
            Err(error) => {
                baseline_error = Some(format!("{error:#}"));
                None
            }
        };
        let mut base = None;
        let mut base_scope = Vec::new();
        let mut changes = Vec::new();
        if let Some(record) = &baseline {
            match Snapshot::open(&target.root, &record.commit).and_then(|old| {
                let scope = version::included(&old)?;
                let changes = version::changes(&old, &target, &scope, &target_scope)?;
                Ok((old, scope, changes))
            }) {
                Ok((old, scope, diff)) => {
                    base = Some(old);
                    base_scope = scope;
                    changes = diff;
                }
                Err(error) => {
                    baseline_error =
                        Some(format!("Cannot read baseline {}: {error:#}", record.commit))
                }
            }
        }
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce)
            .map_err(|error| anyhow!("Cannot create snapshot ID: {error}"))?;
        let token = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        let base_paths = base
            .iter()
            .flat_map(|snapshot| &snapshot.entries)
            .map(|entry| (entry.raw_path.clone(), entry.id))
            .collect();
        Ok(Self {
            token,
            target,
            base,
            target_scope,
            base_scope,
            base_paths,
            changes,
            baseline_error,
            baseline,
            advanced: false,
        })
    }

    pub fn version(&self, side: &str) -> Option<&Snapshot> {
        match side {
            "target" => Some(&self.target),
            "base" => self.base.as_ref(),
            _ => None,
        }
    }

    pub fn manifest(
        &self,
        reading: Option<ReviewState>,
        publication: Option<(&[bool], &[bool])>,
    ) -> Manifest<'_> {
        let visible = |entry: &Entry, side: usize| {
            publication.is_none_or(|(target, base)| {
                if side == 0 {
                    target[entry.id]
                } else {
                    base[entry.id]
                }
            })
        };
        Manifest {
            token: &self.token,
            project: &self.target.project,
            commit: &self.target.commit,
            entries: self
                .target
                .entries
                .iter()
                .filter(|e| visible(e, 0))
                .collect(),
            base: self.base.as_ref().map(|base| Version {
                commit: &base.commit,
                entries: base.entries.iter().filter(|e| visible(e, 1)).collect(),
            }),
            changes: self
                .changes
                .iter()
                .enumerate()
                .filter(|(_, change)| {
                    change
                        .old
                        .is_none_or(|i| visible(&self.base.as_ref().unwrap().entries[i], 1))
                        && change
                            .new
                            .is_none_or(|i| visible(&self.target.entries[i], 0))
                })
                .collect(),
            baseline_error: self.baseline_error.as_deref(),
            reading,
            static_view: publication.is_some(),
        }
    }

    fn needs_file(&self, id: usize) -> bool {
        self.target_scope[id]
            && self.base.as_ref().is_none_or(|base| {
                let entry = &self.target.entries[id];
                !self.base_paths.get(&entry.raw_path).is_some_and(|&id| {
                    let old = &base.entries[id];
                    self.base_scope[id] && old.oid == entry.oid && old.mode == entry.mode
                })
            })
    }

    fn needs_event(&self, change: &Change) -> bool {
        change.old.is_some_and(|id| self.base_scope[id])
            && (matches!(change.kind, "deleted" | "excluded")
                || change.kind == "moved" && change.new.is_some_and(|id| !self.target_scope[id]))
    }

    pub fn review(&self, store: &Store, progress: &Progress) -> ReviewState {
        let excluded = self
            .target
            .entries
            .iter()
            .filter(|e| e.kind != "directory" && !self.target_scope[e.id])
            .map(|e| e.id)
            .collect();
        if self.advanced {
            return ReviewState {
                writable: store.writable,
                advanced: true,
                baseline: self.baseline.as_ref().map(|r| r.commit.clone()),
                pending: vec![],
                excluded,
                events: vec![],
                parts: BTreeMap::new(),
            };
        }
        let blank = Progress::default();
        let baseline = self.baseline.as_ref().map(|record| record.commit.clone());
        let progress = if progress.baseline == baseline {
            progress
        } else {
            &blank
        };
        let mut parts = BTreeMap::new();
        let mut pending = Vec::new();
        for entry in &self.target.entries {
            if !self.needs_file(entry.id) {
                continue;
            }
            match progress.files.get(&reading::identity(entry)) {
                Some(confirmed) => {
                    parts.insert(entry.id, confirmed.iter().cloned().collect());
                    if !confirmed.contains("file") {
                        pending.push(entry.id);
                    }
                }
                None => pending.push(entry.id),
            }
        }
        let events = if let Some(old) = &self.base {
            self.changes
                .iter()
                .enumerate()
                .filter(|(_, change)| {
                    self.needs_event(change)
                        && !progress
                            .events
                            .contains(&reading::event_key(old, change, &self.target))
                })
                .map(|(id, _)| id)
                .collect()
        } else {
            Vec::new()
        };
        ReviewState {
            writable: store.writable && self.baseline_error.is_none(),
            advanced: false,
            baseline,
            pending,
            excluded,
            events,
            parts,
        }
    }

    pub fn apply(&mut self, store: &Store, action: Action) -> Result<()> {
        if let Action::Open { reference } = action {
            ensure!(
                !reference.trim().is_empty() && reference.len() <= 200,
                "Enter a valid Git ref or commit"
            );
            let target = Snapshot::open(&self.target.root, &reference)?;
            *self = Self::open(target, store.baseline())?;
            return Ok(());
        }
        ensure!(
            !self.advanced,
            "The baseline has advanced. Open a target to start another review"
        );
        let _lock = store.lock()?;
        ensure!(
            self.baseline_error.is_none(),
            "Resolve the unavailable baseline before confirming"
        );
        ensure!(
            store.baseline()? == self.baseline,
            "The reading baseline changed in another session. Reopen this commit"
        );
        let mut progress = store.progress()?;
        let baseline = self.baseline.as_ref().map(|record| record.commit.clone());
        if progress.baseline != baseline {
            progress = Progress {
                baseline,
                ..Progress::default()
            };
        }
        match action {
            Action::Confirm { file, part } => {
                let entry = self
                    .target
                    .entries
                    .get(file)
                    .context("Unknown file in this snapshot")?;
                ensure!(
                    self.needs_file(file),
                    "This file does not require confirmation"
                );
                confirm_file(&self.target, entry, part.as_deref(), &mut progress)?;
            }
            Action::ConfirmScope { directory } => {
                if let Some(id) = directory {
                    ensure!(
                        self.target
                            .entries
                            .get(id)
                            .is_some_and(|entry| entry.kind == "directory"),
                        "Unknown scope"
                    );
                }
                let candidate = self.target.entries.iter().filter(|entry| {
                    self.needs_file(entry.id)
                        && directory.is_none_or(|id| descendant(&self.target, entry.id, id))
                });
                for entry in candidate {
                    if progress
                        .files
                        .get(&reading::identity(entry))
                        .is_some_and(|parts| parts.contains("file"))
                    {
                        continue;
                    }
                    confirm_file(&self.target, entry, None, &mut progress)?;
                }
            }
            Action::ConfirmEvent { change } => {
                let item = self.changes.get(change).context("Unknown change")?;
                ensure!(
                    self.needs_event(item),
                    "This change does not require independent confirmation"
                );
                let old = self.base.as_ref().context("No comparison baseline")?;
                let content = &old.entries[item.old.context("Change has no prior entry")?];
                ensure_readable(old, content)?;
                progress
                    .events
                    .insert(reading::event_key(old, item, &self.target));
            }
            Action::Advance => {
                let review = self.review(store, &progress);
                ensure!(
                    review.pending.is_empty() && review.events.is_empty(),
                    "Unread files or unresolved scope and deletion changes remain"
                );
                store.advance(&self.target.commit)?;
                self.baseline = Some(Baseline {
                    format: 1,
                    commit: self.target.commit.clone(),
                });
                self.advanced = true;
                return Ok(());
            }
            Action::Open { .. } => unreachable!(),
        }
        store.save(&progress)
    }
}

fn descendant(snapshot: &Snapshot, mut child: usize, directory: usize) -> bool {
    while let Some(parent) = snapshot.entries[child].parent {
        if parent == directory {
            return true;
        }
        child = parent;
    }
    false
}

fn ensure_readable(snapshot: &Snapshot, entry: &Entry) -> Result<()> {
    if entry.kind == "submodule" {
        return Ok(());
    } // The gitlink is the only committed object in this tree.
    snapshot
        .read(entry)
        .with_context(|| format!("Cannot review {}", entry.path))?;
    Ok(())
}

fn confirm_file(
    snapshot: &Snapshot,
    entry: &Entry,
    part: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    ensure_readable(snapshot, entry)?;
    let parts = progress.files.entry(reading::identity(entry)).or_default();
    let Some(part) = part else {
        parts.insert("file".to_owned());
        return Ok(());
    };
    let syntax = structure(snapshot, entry)?;
    ensure!(
        !syntax.partial,
        "Confirm the full original when Python parsing is incomplete"
    );
    let keys: BTreeSet<_> = syntax
        .symbols
        .iter()
        .map(|symbol| format!("{}:{}", symbol.span.start, symbol.span.end))
        .collect();
    ensure!(
        part == "remainder" || keys.contains(part),
        "Source interval is not a definition in this snapshot"
    );
    parts.insert(part.to_owned());
    if parts.contains("remainder")
        && syntax
            .symbols
            .iter()
            .filter(|symbol| symbol.parent.is_none())
            .all(|symbol| parts.contains(&format!("{}:{}", symbol.span.start, symbol.span.end)))
    {
        parts.insert("file".to_owned());
    }
    Ok(())
}
