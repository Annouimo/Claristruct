use crate::{project, setup};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const REPO: &str = "Annouimo/Claristruct";
const MARKER: &str = ".claristruct-managed";
const SIGNATURE: &str = "Claristruct official installer v1";
const TARGET: &str = env!("CLARISTRUCT_TARGET");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn executable() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.canonicalize()?)
}

fn marker(executable: &Path) -> Result<PathBuf> {
    let expected = if cfg!(windows) {
        "claristruct.exe"
    } else {
        "claristruct"
    };
    ensure!(
        executable.file_name().is_some_and(|name| name == expected),
        "Only the official installer can manage this executable"
    );
    let marker = executable.with_file_name(MARKER);
    ensure!(
        project::regular(&marker)? && fs::read_to_string(&marker)?.trim_end() == SIGNATURE,
        "This installation is not managed by the official installer. Use the original installation channel"
    );
    Ok(marker)
}

struct InstallLock(PathBuf);
impl Drop for InstallLock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

fn lock(binary: &Path) -> Result<InstallLock> {
    let path = binary.with_file_name(".claristruct-install.lock");
    fs::create_dir(&path).context("Another install operation may be active. Close it before retrying; remove a stale lock only after verifying no writer is active")?;
    Ok(InstallLock(path))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(90)))
        .build()
        .into()
}

fn resolve(client: &ureq::Agent, selected: Option<&str>) -> Result<(Release, Version)> {
    let preview = selected.is_none()
        && matches!(
            setup::preferences()?.update_channel,
            setup::UpdateChannel::Preview
        );
    let endpoint = if let Some(selected) = selected {
        let version = Version::parse(selected.strip_prefix('v').unwrap_or(selected))
            .context("Use an explicit semantic version such as 0.1.0")?;
        format!("/tags/v{version}")
    } else if preview {
        "?per_page=20".into()
    } else {
        "/latest".into()
    };
    let mut response = client
        .get(&format!(
            "https://api.github.com/repos/{REPO}/releases{endpoint}"
        ))
        .header("User-Agent", "Claristruct-Updater")
        .call()
        .context(
            "Could not find an official GitHub release. The current installation was preserved",
        )?;
    let release: Release = if preview {
        let releases: Vec<Release> = response.body_mut().read_json()?;
        releases
            .into_iter()
            .filter(|release| !release.draft)
            .filter_map(|release| {
                let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
                Some((version, release))
            })
            .max_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, release)| release)
            .context("No official release is available")?
    } else {
        response.body_mut().read_json()?
    };
    let version = Version::parse(
        release
            .tag_name
            .strip_prefix('v')
            .context("Invalid official release tag")?,
    )?;
    ensure!(
        !release.draft
            && (selected.is_some() || preview || !release.prerelease && version.pre.is_empty()),
        "The stable channel does not select draft or pre-release builds"
    );
    if let Some(selected) = selected {
        ensure!(
            Version::parse(selected.strip_prefix('v').unwrap_or(selected))? == version,
            "GitHub returned a different release"
        );
    }
    Ok((release, version))
}

fn fetch(client: &ureq::Agent, release: &Release, name: &str, limit: u64) -> Result<Vec<u8>> {
    let url = format!(
        "https://github.com/{REPO}/releases/download/{}/{name}",
        release.tag_name
    );
    let assets = release
        .assets
        .iter()
        .filter(|item| item.name == name)
        .collect::<Vec<_>>();
    ensure!(
        assets.len() == 1 && assets[0].browser_download_url == url,
        "Official release asset missing or has an unexpected source: {name}"
    );
    let mut response = client
        .get(&url)
        .header("User-Agent", "Claristruct-Updater")
        .call()?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit && !bytes.is_empty(),
        "Unexpected release asset size"
    );
    Ok(bytes)
}

fn checksum<'a>(listing: &'a str, name: &str) -> Result<&'a str> {
    let matches = listing
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let hash = parts.next()?;
            let file = parts.next()?.trim_start_matches('*');
            (file == name
                && parts.next().is_none()
                && hash.len() == 64
                && hash.bytes().all(|c| c.is_ascii_hexdigit()))
            .then_some(hash)
        })
        .collect::<Vec<_>>();
    ensure!(
        matches.len() == 1,
        "Missing or ambiguous official checksum for {name}"
    );
    Ok(matches[0])
}

fn smoke(binary: &Path, version: &Version) -> Result<()> {
    let output = Command::new(binary)
        .arg("--version")
        .output()
        .context("New executable could not start")?;
    ensure!(
        output.status.success()
            && String::from_utf8_lossy(&output.stdout).trim() == format!("claristruct {version}"),
        "New executable did not report the selected version"
    );
    Ok(())
}

pub fn update(check: bool, version: Option<&str>, allow_downgrade: bool) -> Result<()> {
    let binary = executable()?;
    let _lease = if check {
        None
    } else {
        marker(&binary)?;
        let lease = lock(&binary)?;
        marker(&binary)?;
        Some(lease)
    };
    let client = agent();
    let (release, selected) = resolve(&client, version)?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    println!("Installed {current}; official release {selected}; target {TARGET}");
    if check || selected == current {
        return Ok(());
    }
    ensure!(
        selected > current || allow_downgrade,
        "Downgrade may affect configuration compatibility. Use --allow-downgrade to proceed"
    );
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let name = format!("claristruct-{TARGET}{suffix}");
    let checksums = String::from_utf8(fetch(&client, &release, "SHA256SUMS", 64 * 1024)?)?;
    let expected = checksum(&checksums, &name)?;
    let asset = fetch(&client, &release, &name, 64 * 1024 * 1024)?;
    ensure!(
        project::digest(&asset).eq_ignore_ascii_case(expected),
        "Checksum mismatch. The installed executable was preserved"
    );
    let temporary = tempfile::tempdir_in(binary.parent().unwrap())?;
    let staged = temporary.path().join(format!("claristruct{suffix}"));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&staged)?;
    file.write_all(&asset)?;
    file.set_permissions(fs::metadata(&binary)?.permissions())?;
    file.sync_all()?;
    drop(file);
    install_candidate(&binary, &staged, &selected, temporary, |path| {
        self_replace::self_replace(path)
    })?;
    println!("Updated to {selected}");
    Ok(())
}

fn install_candidate(
    binary: &Path,
    staged: &Path,
    selected: &Version,
    temporary: tempfile::TempDir,
    mut replace: impl FnMut(&Path) -> std::io::Result<()>,
) -> Result<()> {
    smoke(staged, selected)?;
    let backup = temporary.path().join("previous");
    fs::copy(binary, &backup)?;
    replace(staged).context("Could not replace the official installation")?;
    if let Err(error) = smoke(binary, selected) {
        if let Err(restore) = replace(&backup) {
            let saved = temporary.keep();
            anyhow::bail!(
                "The updated binary failed to start and automatic rollback failed: {restore}. Previous binary is in {}",
                saved.display()
            );
        }
        return Err(error.context("Rolled back to the previous executable"));
    }
    Ok(())
}

pub fn adopt() -> Result<()> {
    let binary = executable()?;
    let name = if cfg!(windows) {
        "claristruct.exe"
    } else {
        "claristruct"
    };
    ensure!(
        binary.file_name().is_some_and(|value| value == name),
        "Keep the official executable filename to register it"
    );
    let _lease = lock(&binary)?;
    let destination = binary.with_file_name(MARKER);
    if project::regular(&destination)? {
        marker(&binary)?;
        println!("Already managed: {}", binary.display());
        return Ok(());
    }
    let client = agent();
    let (release, _) = resolve(&client, Some(env!("CARGO_PKG_VERSION")))?;
    let asset = format!(
        "claristruct-{TARGET}{}",
        if cfg!(windows) { ".exe" } else { "" }
    );
    let checksums = String::from_utf8(fetch(&client, &release, "SHA256SUMS", 64 * 1024)?)?;
    ensure!(
        project::digest(&fs::read(&binary)?).eq_ignore_ascii_case(checksum(&checksums, &asset)?),
        "This executable does not match an official download. Use its original installer or package manager"
    );
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)?;
    writeln!(file, "{SIGNATURE}")?;
    Ok(())
}

pub fn uninstall(yes: bool) -> Result<()> {
    let binary = executable()?;
    let installed_marker = marker(&binary)?;
    ensure!(
        yes,
        "Review the managed executable path and rerun uninstall --yes: {}",
        binary.display()
    );
    let _lease = lock(&binary)?;
    marker(&binary)?;
    self_replace::self_delete().context("Unable to remove the managed executable")?;
    fs::remove_file(installed_marker)?;
    println!("Removed the managed executable. User settings and project data were preserved.");
    Ok(())
}

pub fn clean(settings: bool, yes: bool) -> Result<()> {
    let path = setup::config_path()?;
    println!(
        "No persistent download cache. User settings: {}",
        path.display()
    );
    if settings {
        ensure!(
            yes,
            "Use clean --settings --yes to remove settings and recent paths"
        );
        setup::clear_preferences()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksum_requires_a_unique_exact_asset() {
        let digest = "a".repeat(64);
        assert_eq!(
            checksum(&format!("{digest}  binary\n"), "binary").unwrap(),
            digest
        );
        assert!(checksum(&format!("{digest}  other-binary\n"), "binary").is_err());
        assert!(checksum(&format!("{digest}  binary\n{digest}  binary\n"), "binary").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn restores_previous_executable_if_candidate_fails_at_destination() {
        use std::os::unix::fs::PermissionsExt;

        let installation = tempfile::tempdir().unwrap();
        let temporary = tempfile::tempdir_in(installation.path()).unwrap();
        let binary = installation.path().join("installed");
        let staged = temporary.path().join("candidate");
        let previous = "#!/bin/sh\nprintf 'claristruct 0.1.0\\n'\n";
        let candidate = "#!/bin/sh\ncase \"$0\" in */candidate) printf 'claristruct 0.2.0\\n';; *) exit 1;; esac\n";
        for (path, contents) in [(&binary, previous), (&staged, candidate)] {
            fs::write(path, contents).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let error = install_candidate(
            &binary,
            &staged,
            &Version::new(0, 2, 0),
            temporary,
            |path| fs::copy(path, &binary).map(|_| ()),
        )
        .unwrap_err();
        assert!(error.to_string().contains("Rolled back"));
        smoke(&binary, &Version::new(0, 1, 0)).unwrap();
    }
}
