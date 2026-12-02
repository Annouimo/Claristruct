pub fn schema_one() -> u32 {
    1
}
use crate::git::{self, Snapshot};
use anyhow::{Context, Result, ensure};
use ignore::gitignore::GitignoreBuilder;
use serde::Serialize;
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
    #[serde(skip)]
    pub binary: Option<Vec<u8>>,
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
        let (text, binary) = match bytes {
            Some(bytes) if bytes.contains(&0) => (None, Some(bytes)),
            Some(bytes) => match String::from_utf8(bytes) {
                Ok(text) => (Some(text), None),
                Err(error) => (None, Some(error.into_bytes())),
            },
            None => (None, None),
        };
        Self {
            path,
            mode,
            hash,
            size,
            text,
            binary,
        }
    }
}

pub struct Version {
    pub commit: Option<String>,
    pub files: BTreeMap<String, File>,
}

impl Version {
    pub fn committed(snapshot: Snapshot) -> Result<Self> {
        Self::committed_in(&snapshot, "")
    }

    pub fn committed_in(snapshot: &Snapshot, prefix: &str) -> Result<Self> {
        let mut files = BTreeMap::new();
        for entry in &snapshot.entries {
            let Some(path) = crate::workspace::relative(&entry.path, prefix) else {
                continue;
            };
            if let Some(mut file) = Self::read_file(snapshot, entry)? {
                file.path = path.clone();
                files.insert(path, file);
            }
        }
        Ok(Self {
            commit: Some(snapshot.commit.clone()),
            files,
        })
    }

    pub(crate) fn read_file(snapshot: &Snapshot, entry: &git::Entry) -> Result<Option<File>> {
        if entry.kind == "directory" {
            return Ok(None);
        }
        ensure!(
            entry.valid_path,
            "Repository contains a non-UTF-8 path. Refusing an incomplete comparison"
        );
        let bytes =
            if entry.kind == "submodule" || entry.size.is_some_and(|size| size > git::MAX_BLOB) {
                None
            } else {
                Some(
                    snapshot
                        .read(entry)
                        .with_context(|| format!("Cannot read {}", entry.path))?,
                )
            };
        let hash = bytes.is_none().then(|| entry.oid.clone());
        Ok(Some(File::new(
            entry.path.clone(),
            entry.mode.clone(),
            entry.size,
            bytes,
            hash,
        )))
    }

    pub fn fingerprint(&self) -> String {
        let mut digest = Sha256::new();
        for file in self
            .files
            .values()
            .filter(|file| file.path != RECORD && !file.path.starts_with("repo:/"))
        {
            digest.update(serde_json::to_vec(&(&file.path, &file.mode, &file.hash)).unwrap());
        }
        digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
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
            let shallow = git::git(root, &["rev-parse", "--is-shallow-repository"])? == b"true\n";
            let merged = git::git(root, &["merge-base", reference, target]);
            if shallow && merged.is_err() {
                anyhow::bail!(
                    "Cannot resolve the comparison base in this shallow clone. Fetch the required history separately or explicitly set --base to a local commit or empty"
                );
            }
            return Ok(merged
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
