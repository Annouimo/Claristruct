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
    pub size: Option<usize>,
    pub valid_path: bool,
}

pub struct Snapshot {
    pub root: PathBuf,
    pub commit: String,
    pub entries: Vec<Entry>,
}

pub fn git(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .args([
            "--no-replace-objects",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-C",
        ])
        .arg(path)
        .args(args)
        // Also blocks implicit promisor fetches on Git versions before 2.45.
        .env("GIT_ALLOW_PROTOCOL", "")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .output()
        .context("Cannot start Git. Install Git 2.34 or newer and check PATH")?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

pub fn renames(root: &Path, base: &str, target: &str) -> Result<Vec<(String, String)>> {
    let output = git(
        root,
        &[
            "diff",
            "--name-status",
            "-z",
            "--find-renames",
            "--no-ext-diff",
            "--no-textconv",
            base,
            target,
            "--",
        ],
    )?;
    let mut fields = output
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty());
    let mut result = Vec::new();
    while let Some(status) = fields.next() {
        let path = fields.next().context("Incomplete Git name-status output")?;
        if status.starts_with(b"R") || status.starts_with(b"C") {
            let next = fields.next().context("Incomplete Git rename output")?;
            if status.starts_with(b"R") {
                result.push((
                    std::str::from_utf8(path)?.into(),
                    std::str::from_utf8(next)?.into(),
                ));
            }
        }
    }
    Ok(result)
}

/// Find an existing directory for Git while retaining a historical path that
/// might no longer exist in the checkout.
pub fn project_location(path: &Path) -> Result<(PathBuf, PathBuf)> {
    let absolute = std::path::absolute(path)?;
    let requested = if absolute
        .file_name()
        .is_some_and(|name| name == crate::project::CONFIG)
    {
        absolute.parent().context("Missing project directory")?
    } else {
        &absolute
    };
    let existing = requested
        .ancestors()
        .find(|part| part.is_dir())
        .context("No accessible project directory")?;
    let suffix = requested.strip_prefix(existing)?;
    ensure!(
        suffix
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_))),
        "Invalid historical project path"
    );
    let existing = existing.canonicalize()?;
    Ok((existing.clone(), existing.join(suffix)))
}

pub const COMMIT_ONLY: &str = "Working-tree snapshots were removed. Commit changes first, then read HEAD or use --target <commit>.";

pub fn resolve(root: &Path, reference: &str) -> Result<String> {
    let commit = String::from_utf8(git(
        root,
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
        (commit.len() == 40 || commit.len() == 64) && commit.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid commit ID from Git"
    );
    Ok(commit)
}

impl Snapshot {
    pub fn target(path: &Path, reference: &str) -> Result<Self> {
        ensure!(reference != "worktree", "{COMMIT_ONLY}");
        ensure!(
            reference != "empty",
            "empty is only valid for --base; select a target commit"
        );
        Self::open(path, reference)
    }

    pub fn open(path: &Path, reference: &str) -> Result<Self> {
        let (directory, _) = project_location(path)?;
        let path = directory.as_path();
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
        let commit = resolve(&root, reference)?;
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
                size,
                valid_path: std::str::from_utf8(raw_path).is_ok(),
            });
        }
        Ok(Self {
            root,
            commit,
            entries,
        })
    }

    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>> {
        ensure!(
            matches!(entry.kind, "file" | "symlink"),
            "Entry has no readable blob"
        );
        let size = entry.size.context(
            "Git blob is missing or has an unknown size; obtain the complete objects separately",
        )?;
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
        // Preserve fixture bytes regardless of Git for Windows or user EOL settings.
        git(path, &["config", "core.autocrlf", "false"]).unwrap();
        fs::write(path.join(".git/info/attributes"), "* -text\n").unwrap();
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

    #[cfg(unix)]
    #[test]
    fn blocks_transport_for_missing_promisor_blob() {
        let server = fixture();
        let local = tempfile::tempdir().unwrap();
        let probe = local.path().join("transport-probe");
        let clone = local.path().join("clone");
        let root = server.path();
        fs::write(root.join("article.md"), "committed blob").unwrap();
        git(root, &["add", "."]).unwrap();
        git(root, &["commit", "-qm", "Content"]).unwrap();
        git(root, &["config", "uploadpack.allowFilter", "true"]).unwrap();
        let url = format!("file://{}", root.display());
        assert!(
            Command::new("git")
                .env("GIT_ALLOW_PROTOCOL", "file")
                .args(["clone", "-q", "--no-checkout", "--filter=blob:none", &url])
                .arg(&clone)
                .status()
                .unwrap()
                .success()
        );
        let oid = String::from_utf8(git(root, &["rev-parse", "HEAD:article.md"]).unwrap()).unwrap();
        let oid = oid.trim();
        git(
            &clone,
            &["config", "remote.origin.url", "ssh://trap.invalid/repo"],
        )
        .unwrap();
        git(
            &clone,
            &[
                "config",
                "core.sshCommand",
                &format!("touch {}", probe.display()),
            ],
        )
        .unwrap();
        let error = git(&clone, &["cat-file", "blob", oid]).unwrap_err();
        assert!(
            error.to_string().contains("transport 'ssh' not allowed"),
            "{error:#}"
        );
        assert!(!probe.exists(), "Git invoked a transport helper");
        assert!(
            Snapshot::open(&clone, "HEAD")
                .and_then(crate::project::Version::committed)
                .is_err()
        );
        git(&clone, &["config", "remote.origin.url", &url]).unwrap();
        let fetched = Command::new("git")
            .env("GIT_ALLOW_PROTOCOL", "file")
            .arg("-C")
            .arg(&clone)
            .args(["cat-file", "blob", oid])
            .output()
            .unwrap();
        assert!(
            fetched.status.success(),
            "{}",
            String::from_utf8_lossy(&fetched.stderr)
        );
        assert_eq!(fetched.stdout, b"committed blob");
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

#[derive(Clone, serde::Serialize)]
pub struct CommitInfo {
    pub id: String,
    pub title: String,
    pub message: String,
    pub author: String,
    pub time: String,
    pub parents: Vec<String>,
    pub tags: Vec<String>,
}

pub fn commit_info(root: &Path, commit: &str) -> Result<CommitInfo> {
    let output = git(
        root,
        &[
            "show",
            "-s",
            "--no-notes",
            "--format=%H%x00%s%x00%an%x00%aI%x00%P%x00%B",
            commit,
            "--",
        ],
    )?;
    let text = String::from_utf8_lossy(&output);
    let fields = text.splitn(6, '\0').collect::<Vec<_>>();
    ensure!(
        fields.len() == 6 && fields[0] == commit,
        "Invalid commit metadata"
    );
    Ok(CommitInfo {
        id: fields[0].into(),
        title: fields[1].into(),
        author: fields[2].into(),
        time: fields[3].into(),
        parents: fields[4].split_whitespace().map(str::to_owned).collect(),
        tags: String::from_utf8_lossy(&git(root, &["tag", "--points-at", commit])?)
            .lines()
            .map(str::to_owned)
            .collect(),
        message: fields[5].trim_end_matches('\n').into(),
    })
}
