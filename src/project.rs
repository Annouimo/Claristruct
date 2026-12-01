pub fn schema_one() -> u32 {
    1
}
use crate::git::{self, Snapshot};
use anyhow::{Context, Result, bail, ensure};
use ignore::gitignore::GitignoreBuilder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
};

pub const CONFIG: &str = "claristruct.toml";
pub const IGNORE: &str = ".claristructignore";
pub const RECORD: &str = ".claristruct/review.json";

pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|value| format!("{value:02x}"))
        .collect()
}

#[derive(Clone, Serialize)]
pub struct File {
    pub path: String,
    pub mode: String,
    pub hash: String,
    pub size: Option<usize>,
    pub text: Option<String>,
}

impl File {
    fn new(
        path: String,
        mode: String,
        size: Option<usize>,
        bytes: Option<Vec<u8>>,
        hash: Option<String>,
    ) -> Self {
        let hash = hash.unwrap_or_else(|| digest(bytes.as_deref().unwrap_or_default()));
        let text = bytes
            .filter(|data| !data.contains(&0))
            .and_then(|data| String::from_utf8(data).ok());
        Self {
            path,
            mode,
            hash,
            size,
            text,
        }
    }
}

pub struct Version {
    pub commit: Option<String>,
    pub files: BTreeMap<String, File>,
}

impl Version {
    pub fn committed(snapshot: Snapshot) -> Result<Self> {
        let mut files = BTreeMap::new();
        for entry in snapshot.entries.iter().filter(|e| e.kind != "directory") {
            ensure!(
                entry.valid_path,
                "Repository contains a non-UTF-8 path. Refusing an incomplete comparison"
            );
            let bytes = if entry.kind == "submodule"
                || entry.size.is_some_and(|size| size > git::MAX_BLOB)
            {
                None
            } else {
                Some(
                    snapshot
                        .read(entry)
                        .with_context(|| format!("Cannot read {}", entry.path))?,
                )
            };
            let hash = bytes.is_none().then(|| entry.oid.clone());
            files.insert(
                entry.path.clone(),
                File::new(
                    entry.path.clone(),
                    entry.mode.clone(),
                    entry.size,
                    bytes,
                    hash,
                ),
            );
        }
        Ok(Self {
            commit: Some(snapshot.commit),
            files,
        })
    }

    pub fn working(root: &Path) -> Result<Self> {
        let paths = git::git(
            root,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
        )?;
        let mut files = BTreeMap::new();
        for raw in paths.split(|b| *b == 0).filter(|path| !path.is_empty()) {
            let path = std::str::from_utf8(raw).context("Working tree path is not UTF-8")?;
            let full = safe_path(root, path)?;
            let info = match fs::symlink_metadata(&full) {
                Ok(info) => info,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            let (mode, bytes) = if info.file_type().is_symlink() {
                let target = fs::read_link(&full)?;
                let encoded = target.to_str().context("Symlink target is not UTF-8")?;
                ("120000", encoded.as_bytes().to_vec())
            } else if info.is_file() {
                let mode = file_mode(&info);
                // Large working files are rejected rather than silently omitted.
                ensure!(
                    info.len() <= git::MAX_BLOB as u64,
                    "Working file exceeds the 2 MiB snapshot limit: {path}"
                );
                (mode, fs::read(full)?)
            } else {
                bail!("Unsupported worktree entry {path}; use the committed snapshot for gitlinks");
            };
            files.insert(
                path.to_owned(),
                File::new(
                    path.to_owned(),
                    mode.into(),
                    Some(bytes.len()),
                    Some(bytes),
                    None,
                ),
            );
        }
        Ok(Self {
            commit: None,
            files,
        })
    }

    pub fn fingerprint(&self) -> String {
        let mut digest = Sha256::new();
        for file in self.files.values().filter(|file| file.path != RECORD) {
            digest.update(serde_json::to_vec(&(&file.path, &file.mode, &file.hash)).unwrap());
        }
        digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

#[cfg(unix)]
fn file_mode(info: &fs::Metadata) -> &'static str {
    use std::os::unix::fs::PermissionsExt;
    if info.permissions().mode() & 0o100 == 0 {
        "100644"
    } else {
        "100755"
    }
}
#[cfg(not(unix))]
fn file_mode(_: &fs::Metadata) -> &'static str {
    "100644"
}

pub fn safe_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let parts = Path::new(relative).components().collect::<Vec<_>>();
    ensure!(
        !parts.is_empty()
            && parts
                .iter()
                .all(|part| matches!(part, Component::Normal(_)))
            && !relative
                .split('/')
                .any(|part| part.eq_ignore_ascii_case(".git")),
        "Invalid project path {relative}"
    );
    let mut current = root.to_owned();
    for part in &parts[..parts.len() - 1] {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(info) => ensure!(
                info.is_dir() && !info.file_type().is_symlink(),
                "Unsafe project path {relative}"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(root.join(relative))
}

pub fn regular(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(info) => {
            ensure!(
                info.is_file() && !info.file_type().is_symlink(),
                "Expected a regular file: {}",
                path.display()
            );
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub fn atomic_json(path: &Path, data: &impl Serialize) -> Result<()> {
    regular(path)?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().context("No output parent")?)?;
    serde_json::to_writer_pretty(&mut temp, data)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub fn git_root(path: &Path) -> Result<PathBuf> {
    let output = git::git(path, &["rev-parse", "--show-toplevel"])?;
    Ok(PathBuf::from(
        String::from_utf8(output)?
            .strip_suffix('\n')
            .context("No project root")?,
    )
    .canonicalize()?)
}

pub fn git_dir(root: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(
        String::from_utf8(git::git(root, &["rev-parse", "--absolute-git-dir"])?)?
            .trim_end_matches('\n'),
    )
    .canonicalize()?)
}

pub fn baseline(root: &Path, target: &str) -> Result<Option<String>> {
    for reference in ["refs/heads/main", "refs/remotes/origin/main"] {
        if git::git(root, &["show-ref", "--verify", "--quiet", reference]).is_ok() {
            return Ok(git::git(root, &["merge-base", reference, target])
                .ok()
                .map(|out| String::from_utf8_lossy(&out).trim().to_owned()));
        }
    }
    Ok(None)
}

pub fn references(root: &Path) -> Result<Vec<Reference>> {
    let output = git::git(
        root,
        &["log", "-100", "--all", "HEAD", "--format=%H%x1f%s%x1f%D"],
    )
    .or_else(|_| git::git(root, &["log", "-100", "--all", "--format=%H%x1f%s%x1f%D"]))?;
    Ok(String::from_utf8_lossy(&output)
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '\x1f');
            let id = fields.next()?;
            is_commit_id(id).then_some(Reference {
                id: id.into(),
                subject: fields.next().unwrap_or_default().into(),
                names: fields.next().unwrap_or_default().into(),
            })
        })
        .collect())
}

#[derive(Serialize)]
pub struct Reference {
    id: String,
    subject: String,
    names: String,
}

pub fn is_commit_id(commit: &str) -> bool {
    [40, 64].contains(&commit.len()) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub title: Option<String>,
    pub documents: Option<Vec<String>>,
    pub design_feedback: Option<bool>,
}

pub fn config(version: &Version) -> Result<Config> {
    let Some(file) = version.files.get(CONFIG) else {
        return Ok(Config::default());
    };
    ensure!(
        file.mode.starts_with("100"),
        "claristruct.toml must be a regular file"
    );
    toml::from_str(
        file.text
            .as_deref()
            .context("claristruct.toml must be UTF-8")?,
    )
    .context("Invalid claristruct.toml")
}

pub fn scope(version: &Version) -> Result<impl Fn(&str) -> bool + use<>> {
    let mut builder = GitignoreBuilder::new("");
    if let Some(file) = version.files.get(IGNORE) {
        ensure!(
            file.mode.starts_with("100"),
            ".claristructignore must be a regular file"
        );
        for line in file
            .text
            .as_deref()
            .context(".claristructignore must be UTF-8")?
            .lines()
        {
            builder.add_line(None, line)?;
        }
    }
    let matcher = builder.build()?;
    Ok(move |path: &str| {
        if matches!(path, CONFIG | IGNORE | RECORD) {
            return true;
        }
        path.match_indices('/')
            .map(|(i, _)| (&path[..i], true))
            .chain([(path, false)])
            .all(|(prefix, directory)| !matcher.matched(prefix, directory).is_ignore())
    })
}

pub struct WriteLock(PathBuf);
impl Drop for WriteLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn lock(root: &Path) -> Result<WriteLock> {
    let path = git_dir(root)?.join("claristruct-write.lock");
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .context("Cannot acquire the project write lock. Close other writers before retrying")?;
    Ok(WriteLock(path))
}
