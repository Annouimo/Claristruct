use crate::{frontend::Frontend, git, project};
use anyhow::{Context, Result, ensure};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::Command,
};

pub const GUIDE: &str = include_str!("../guides/agent.md");
pub const USER_GUIDE: &str = include_str!("../guides/user.md");
#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub schema: u32,
    pub recent: Vec<PathBuf>,
    pub browser: bool,
    pub port: u16,
    pub lsp_path: Option<PathBuf>,
    pub update_channel: UpdateChannel,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Preview,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            schema: 1,
            recent: vec![],
            browser: true,
            port: 0,
            lsp_path: None,
            update_channel: UpdateChannel::Stable,
        }
    }
}

pub fn config_path() -> Result<PathBuf> {
    let dirs = ProjectDirs::from("com", "Annouimo", "Claristruct")
        .context("Cannot locate a platform user configuration directory")?;
    Ok(dirs.config_dir().join("settings.json"))
}

pub fn preferences() -> Result<Preferences> {
    let path = config_path()?;
    if !project::regular(&path)? {
        return Ok(Preferences::default());
    }
    let data: Preferences = serde_json::from_slice(&fs::read(&path)?)
        .context("User settings are invalid. Repair or move settings.json and try again; its contents are preserved")?;
    ensure!(
        data.schema == 1,
        "Unsupported settings schema. Keep the file and use a compatible Claristruct version"
    );
    Ok(data)
}

fn with_settings<T>(operation: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let file = config_path()?;
    let directory = file.parent().unwrap();
    fs::create_dir_all(directory)?;
    let lock = directory.join("settings.lock");
    let lease = fs::OpenOptions::new().write(true).create_new(true).open(&lock)
        .context("User settings are locked. Close other writers; remove settings.lock only after checking no writer is active")?;
    let result = operation(&file);
    drop(lease);
    fs::remove_file(lock)?;
    result
}

pub fn remember(path: &Path, add: bool) -> Result<()> {
    with_settings(|file| {
        let mut settings = preferences()?;
        settings.recent.retain(|p| p != path);
        if add {
            settings.recent.insert(0, path.to_owned());
        }
        settings.recent.truncate(12);
        project::atomic_json(file, &settings)
    })
}

pub fn clear_preferences() -> Result<()> {
    with_settings(|file| {
        if project::regular(file)? {
            fs::remove_file(file)?;
        }
        Ok(())
    })
}

#[derive(Serialize)]
pub struct Check {
    pub item: &'static str,
    pub level: &'static str,
    pub detail: String,
    pub remedy: &'static str,
}

pub fn doctor(root: Option<&Path>, assets: Option<PathBuf>) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut add = |item, level, detail, remedy| {
        checks.push(Check {
            item,
            level,
            detail,
            remedy,
        })
    };
    add(
        "program",
        "info",
        format!(
            "{} · {} {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
        "",
    );
    let git = Command::new("git")
        .arg("--version")
        .output()
        .ok()
        .filter(|res| res.status.success())
        .map(|res| String::from_utf8_lossy(&res.stdout).trim().to_owned())
        .filter(|out| {
            out.strip_prefix("git version ")
                .and_then(|version| {
                    let mut parts = version.split('.');
                    Some((
                        parts.next()?.parse::<u64>().ok()?,
                        parts.next()?.parse::<u64>().ok()?,
                    ))
                })
                .is_some_and(|version| version >= (2, 34))
                && out.len() <= 80
                && out
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" .-()+".contains(&b))
        });
    add(
        "git",
        if git.is_some() { "info" } else { "error" },
        git.unwrap_or_else(|| "Compatible Git unavailable".into()),
        "Install Git 2.34 or newer and add it to PATH",
    );
    let ui = Frontend::open(assets).is_ok();
    add(
        "frontend",
        if ui { "info" } else { "error" },
        if ui {
            "Frontend available".into()
        } else {
            "Frontend assets missing".into()
        },
        "Use an embedded release or build frontend assets",
    );
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).is_ok();
    add(
        "loopback",
        if listener { "info" } else { "error" },
        "Ephemeral loopback bind probe".into(),
        "Allow local TCP listening and retry",
    );
    let config = preferences().is_ok() && config_path().is_ok_and(|path| writable_parent(&path));
    add(
        "settings",
        if config { "info" } else { "warning" },
        "Platform user configuration and read-only permission check".into(),
        "Check directory permissions or repair settings.json without deleting the original",
    );
    add(
        "browser",
        "unknown",
        "Default-browser launch is not attempted by doctor".into(),
        "Open the printed loopback address manually",
    );
    add(
        "picker",
        if picker_available() {
            "info"
        } else {
            "warning"
        },
        if picker_available() {
            "Platform picker command available".into()
        } else {
            "Native picker unavailable in this session".into()
        },
        "Enter the absolute repository path manually",
    );
    add(
        "parser",
        "info",
        "Python Tree-sitter; other source remains readable as text".into(),
        "",
    );
    add(
        "lsp",
        "warning",
        "Optional LSP integration is not enabled".into(),
        "Use labels and syntactic candidates",
    );
    if let Some(path) = root {
        match git::Snapshot::open(path, "HEAD").and_then(project::Version::committed) {
            Ok(version) => {
                let scoped = project::git_root(path)
                    .and_then(|root| {
                        crate::workspace::location(&root, path, |path| {
                            version.files.contains_key(path)
                        })
                    })
                    .map(|prefix| crate::workspace::restricted(version, &prefix));
                let scope = scoped
                    .as_ref()
                    .is_ok_and(|version| project::scope(version).is_ok());
                let config = scoped.is_ok_and(|version| {
                    crate::workspace::inspect(&version, &Default::default(), &|_| false)
                        .schema
                        .is_some()
                });
                let git_dir = project::git_root(path).and_then(|root| project::git_dir(&root));
                let writing = git_dir.is_ok_and(|path| {
                    path.is_dir()
                        && writable_parent(&path.join("probe"))
                        && !path.join("claristruct-write.lock").exists()
                });
                add(
                    "project",
                    if scope && config { "info" } else { "error" },
                    "Committed tree and project configuration were checked".into(),
                    "Run check for specific configuration diagnostics",
                );
                add(
                    "work-record-storage",
                    if writing { "info" } else { "warning" },
                    "Read-only permission and lock inspection".into(),
                    "Check project Git directory permissions and active writers",
                );
            }
            Err(_) => add(
                "project",
                "error",
                "Cannot read the project HEAD and required objects".into(),
                "Choose a Git checkout with a commit and fetch missing objects",
            ),
        }
    }
    checks
}

fn writable_parent(path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .find_map(|parent| fs::metadata(parent).ok())
        .is_some_and(|info| info.is_dir() && !info.permissions().readonly())
}

pub fn picker_available() -> bool {
    if cfg!(target_os = "macos") || cfg!(windows) {
        return true;
    }
    let display =
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some();
    display
        && std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|p| p.join("zenity").is_file()))
}

pub fn pick() -> Result<Option<String>> {
    ensure!(
        picker_available(),
        "Native directory picker unavailable. Enter the repository path manually"
    );
    let output = if cfg!(target_os="macos") {
        Command::new("osascript").args(["-e","POSIX path of (choose folder)"]).output()
    } else if cfg!(windows) {
        Command::new("powershell.exe").args(["-NoProfile","-STA","-Command","Add-Type -AssemblyName System.Windows.Forms; $d=New-Object Windows.Forms.FolderBrowserDialog; if($d.ShowDialog() -eq 'OK'){[Console]::OutputEncoding=[Text.Encoding]::UTF8; $d.SelectedPath}"]).output()
    } else {
        Command::new("zenity").args(["--file-selection","--directory"]).output()
    }.context("Unable to open the native picker. Enter the path manually")?;
    if !output.status.success() || output.stdout.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        String::from_utf8(output.stdout)?
            .trim_end_matches(['\r', '\n'])
            .to_owned(),
    ))
}
