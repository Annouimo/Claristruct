use crate::{
    git::{Entry, Snapshot, git},
    version::{BASELINE_FILE, Change},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Baseline {
    pub format: u32,
    pub commit: String,
}

#[derive(Default, Deserialize, Serialize)]
pub struct Progress {
    pub baseline: Option<String>,
    // Raw path identity, Git mode and blob ID are all part of the key.
    pub files: BTreeMap<String, BTreeSet<String>>,
    pub events: BTreeSet<String>,
}

pub fn identity(entry: &Entry) -> String {
    let path: String = entry
        .raw_path
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{path}:{}:{}", entry.mode, entry.oid)
}

pub fn event_key(old: &Snapshot, change: &Change, new: &Snapshot) -> String {
    let before = change
        .old
        .map_or(String::new(), |i| identity(&old.entries[i]));
    let after = change
        .new
        .map_or(String::new(), |i| identity(&new.entries[i]));
    format!("{}:{}:{before}:{after}", old.commit, change.kind)
}

pub struct Store {
    baseline: PathBuf,
    progress: PathBuf,
    lock: PathBuf,
    pub writable: bool,
}

pub struct Lock<'a>(&'a Path);

impl Drop for Lock<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0);
    }
}

impl Store {
    pub fn open(project: &Snapshot, read_only: bool) -> Result<Self> {
        let git_dir = git(&project.root, &["rev-parse", "--absolute-git-dir"])?;
        let git_dir =
            PathBuf::from(String::from_utf8(git_dir)?.trim_end_matches('\n')).canonicalize()?;
        let bare = git(&project.root, &["rev-parse", "--is-bare-repository"])? == b"true\n";
        Ok(Self {
            baseline: project.root.join(BASELINE_FILE),
            progress: git_dir.join("claristruct-progress.json"),
            lock: git_dir.join("claristruct-write.lock"),
            writable: !read_only && !bare,
        })
    }

    pub fn lock(&self) -> Result<Lock<'_>> {
        ensure!(
            self.writable,
            "Reading records are read-only for this instance"
        );
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.lock)
            .context("Cannot acquire the reading lock. Another writer may be active")?;
        Ok(Lock(&self.lock))
    }

    pub fn baseline(&self) -> Result<Option<Baseline>> {
        let value = read::<Baseline>(&self.baseline)?;
        if let Some(ref baseline) = value {
            ensure!(baseline.format == 1, "Unsupported reading baseline format");
            ensure!(
                [40, 64].contains(&baseline.commit.len())
                    && baseline.commit.bytes().all(|b| b.is_ascii_hexdigit()),
                "Reading baseline must contain an exact commit ID"
            );
        }
        Ok(value)
    }

    pub fn progress(&self) -> Result<Progress> {
        Ok(read(&self.progress)?.unwrap_or_default())
    }

    pub fn save(&self, state: &Progress) -> Result<()> {
        atomic(&self.progress, state)
    }

    pub fn advance(&self, commit: &str) -> Result<()> {
        atomic(
            &self.baseline,
            &Baseline {
                format: 1,
                commit: commit.into(),
            },
        )
    }
}

fn regular_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.is_file() && !metadata.file_type().is_symlink(),
                "Reading record is not a regular file: {}",
                path.display()
            );
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !regular_file(path)? {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    Ok(Some(serde_json::from_slice(&bytes).with_context(|| {
        format!("Invalid reading record {}", path.display())
    })?))
}

fn atomic(path: &Path, value: &impl Serialize) -> Result<()> {
    regular_file(path)?;
    let mut temp = tempfile::NamedTempFile::new_in(
        path.parent()
            .context("Reading record has no parent directory")?,
    )?;
    serde_json::to_writer_pretty(&mut temp, value)?;
    writeln!(temp)?;
    temp.as_file().sync_all()?;
    temp.persist(path)
        .with_context(|| format!("Cannot replace {}", path.display()))?;
    Ok(())
}
