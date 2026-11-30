use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
};

pub const MAX_BLOB: usize = 2 * 1024 * 1024;

#[derive(Serialize, Clone)]
pub struct Entry {
    pub id: usize,
    pub parent: Option<usize>,
    pub path: String,
    pub name: String,
    pub kind: &'static str,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_commit: Option<String>,
    #[serde(skip)]
    pub oid: String,
    #[serde(skip)]
    pub raw_path: Vec<u8>,
    pub size: Option<usize>,
    pub valid_path: bool,
}

pub struct Snapshot {
    pub root: PathBuf,
    pub project: String,
    pub commit: String,
    pub entries: Vec<Entry>,
    files: HashMap<String, usize>,
}

pub fn git(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .args([
            "--no-replace-objects",
            "--no-lazy-fetch",
            "--literal-pathspecs",
            "-C",
        ])
        .arg(path)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .output()
        .context("Cannot start Git. Install Git 2.45 or newer and check PATH")?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

impl Snapshot {
    pub fn open(path: &Path, reference: &str) -> Result<Self> {
        let root_bytes = git(
            path,
            &["rev-parse", "--show-toplevel", "--path-format=absolute"],
        )
        .or_else(|error| {
            if git(path, &["rev-parse", "--is-bare-repository"]).is_ok_and(|out| out == b"true\n") {
                git(path, &["rev-parse", "--absolute-git-dir"])
            } else {
                Err(error)
            }
        })
        .context("Cannot locate the repository")?;
        let root = PathBuf::from(
            String::from_utf8(
                root_bytes
                    .strip_suffix(b"\n")
                    .unwrap_or(&root_bytes)
                    .to_vec(),
            )
            .context("Repository root is not UTF-8")?,
        );
        let project = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned();
        let commit = String::from_utf8(git(
            &root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{reference}^{{commit}}"),
            ],
        ).with_context(|| format!("Cannot resolve {reference:?} to a commit in {}. Verify the repository path and fetch the requested history", root.display()))?)?
        .trim()
        .to_owned();
        ensure!(
            (commit.len() == 40 || commit.len() == 64)
                && commit.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid commit ID from Git"
        );
        let tree = git(&root, &["ls-tree", "-rlzt", "--full-tree", &commit])?;
        let mut directories = HashMap::new();
        let mut entries = Vec::new();
        for record in tree.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            let tab = record
                .iter()
                .position(|&b| b == b'\t')
                .context("Invalid Git tree entry")?;
            let mut metadata = std::str::from_utf8(&record[..tab])?.split_whitespace();
            let mode = metadata.next().context("Missing mode")?;
            let object_type = metadata.next().context("Missing object type")?;
            let oid = metadata.next().context("Missing object ID")?.to_owned();
            let size = metadata.next().and_then(|value| value.parse().ok());
            let raw_path = &record[tab + 1..];
            let (parent, name) = match raw_path.iter().rposition(|&b| b == b'/') {
                Some(slash) => (
                    Some(
                        *directories
                            .get(&raw_path[..slash])
                            .context("Missing parent tree")?,
                    ),
                    &raw_path[slash + 1..],
                ),
                None => (None, raw_path),
            };
            let id = entries.len();
            let kind = match (mode, object_type) {
                (_, "tree") => {
                    directories.insert(raw_path, id);
                    "directory"
                }
                ("160000", _) => "submodule",
                ("120000", _) => "symlink",
                (_, "blob") => "file",
                _ => bail!("Unsupported Git entry mode {mode}"),
            };
            entries.push(Entry {
                id,
                parent,
                path: String::from_utf8_lossy(raw_path).into_owned(),
                name: String::from_utf8_lossy(name).into_owned(),
                kind,
                mode: mode.to_owned(),
                link_commit: (kind == "submodule").then(|| oid.clone()),
                oid,
                raw_path: raw_path.to_vec(),
                size,
                valid_path: std::str::from_utf8(raw_path).is_ok(),
            });
        }
        let files = entries
            .iter()
            .filter(|entry| entry.kind == "file" && entry.valid_path)
            .map(|entry| (entry.path.clone(), entry.id))
            .collect();
        Ok(Self {
            root,
            project,
            commit,
            entries,
            files,
        })
    }

    pub fn file_id(&self, path: &str) -> Option<usize> {
        self.files.get(path).copied()
    }

    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>> {
        ensure!(
            matches!(entry.kind, "file" | "symlink"),
            "Entry has no readable blob"
        );
        let size = entry
            .size
            .context("Git blob is missing or has an unknown size")?;
        ensure!(size <= MAX_BLOB, "Blob exceeds the 2 MiB reading limit");
        let bytes = git(&self.root, &["cat-file", "blob", &entry.oid])?;
        ensure!(bytes.len() == size, "Unexpected Git blob size");
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        git(path, &["init", "-q"]).unwrap();
        git(path, &["config", "user.email", "test@example.com"]).unwrap();
        git(path, &["config", "user.name", "Claristruct test"]).unwrap();
        dir
    }

    #[test]
    fn reads_only_the_pinned_commit_and_keeps_special_paths() {
        let dir = fixture();
        let path = dir.path();
        let file = "粒 子 # %.py";
        fs::write(path.join(file), "x = '粒'\r\n").unwrap();
        fs::create_dir(path.join("nested")).unwrap();
        fs::write(path.join("nested/--odd"), b"\0raw\xff").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/outside.txt", path.join("link")).unwrap();
        git(path, &["add", "--all"]).unwrap();
        git(path, &["commit", "-qm", "A"]).unwrap();
        let first = Snapshot::open(path, "HEAD").unwrap();
        let source = first
            .entries
            .iter()
            .find(|entry| entry.name == file)
            .unwrap();
        fs::write(path.join(file), "staged").unwrap();
        git(path, &["add", "--", file]).unwrap();
        fs::write(path.join(file), "worktree").unwrap();
        fs::write(path.join("untracked"), "worktree").unwrap();
        assert!(!first.entries.iter().any(|entry| entry.name == "untracked"));
        assert_eq!(first.read(source).unwrap(), "x = '粒'\r\n".as_bytes());
        let nested = first
            .entries
            .iter()
            .find(|entry| entry.name == "--odd")
            .unwrap();
        assert_eq!(first.entries[nested.parent.unwrap()].name, "nested");
        assert_eq!(first.read(nested).unwrap(), b"\0raw\xff");
        #[cfg(unix)]
        {
            let link = first
                .entries
                .iter()
                .find(|entry| entry.name == "link")
                .unwrap();
            assert_eq!(link.kind, "symlink");
            assert_eq!(first.read(link).unwrap(), b"/outside.txt");
        }
        git(path, &["commit", "-qm", "B"]).unwrap();
        assert_ne!(Snapshot::open(path, "HEAD").unwrap().commit, first.commit);
        assert_eq!(first.read(source).unwrap(), "x = '粒'\r\n".as_bytes());
    }

    #[test]
    fn rejects_nongit_unborn_invalid_and_option_like_refs() {
        let plain = tempfile::tempdir().unwrap();
        assert!(Snapshot::open(plain.path(), "HEAD").is_err());
        let repo = fixture();
        assert!(Snapshot::open(repo.path(), "HEAD").is_err());
        git(repo.path(), &["commit", "--allow-empty", "-qm", "A"]).unwrap();
        assert!(Snapshot::open(repo.path(), "nonexistent").is_err());
        assert!(Snapshot::open(repo.path(), "--help").is_err());
        assert!(
            Snapshot::open(repo.path(), "HEAD")
                .unwrap()
                .entries
                .is_empty()
        );
    }

    #[test]
    fn rejects_a_blob_removed_after_snapshot_creation() {
        let dir = fixture();
        let path = dir.path();
        fs::write(path.join("file"), b"committed").unwrap();
        git(path, &["add", "file"]).unwrap();
        git(path, &["commit", "-qm", "A"]).unwrap();
        let snapshot = Snapshot::open(path, "HEAD").unwrap();
        let entry = &snapshot.entries[0];
        fs::remove_file(
            path.join(".git/objects")
                .join(&entry.oid[..2])
                .join(&entry.oid[2..]),
        )
        .unwrap();
        assert!(snapshot.read(entry).is_err());
    }

    #[test]
    fn rejects_oversized_blobs_before_returning_content() {
        let dir = fixture();
        let path = dir.path();
        fs::write(path.join("big"), vec![b'a'; MAX_BLOB + 1]).unwrap();
        git(path, &["add", "big"]).unwrap();
        git(path, &["commit", "-qm", "A"]).unwrap();
        let snapshot = Snapshot::open(path, "HEAD").unwrap();
        assert!(
            snapshot
                .read(&snapshot.entries[0])
                .unwrap_err()
                .to_string()
                .contains("2 MiB")
        );
    }
}
