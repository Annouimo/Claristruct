use crate::{git, project, reader};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const FRAME_POLICY: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'";
const BUILDER: &str = include_str!("../mdx-builder/build.mjs");
const LOCK: &[u8] = include_bytes!("../mdx-builder/package-lock.json");
const LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Serialize)]
struct Document<'a> {
    path: &'a str,
    key: String,
}

pub fn is_mdx(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("mdx"))
}

fn cache(root: &Path, fingerprint: &str) -> Result<PathBuf> {
    let settings = crate::setup::config_path()?;
    let namespace = project::digest(&serde_json::to_vec(&(
        root,
        BUILDER,
        project::digest(LOCK),
    ))?);
    Ok(settings
        .parent()
        .context("No configuration directory")?
        .join("mdx")
        .join(namespace)
        .join(fingerprint))
}

pub fn key(path: &str) -> String {
    project::digest(path.as_bytes())
}

fn side(model: &reader::Model, side: &str) -> Option<String> {
    match side {
        "base" => model.base_fingerprint.clone(),
        "target" => Some(model.fingerprint.clone()),
        _ => None,
    }
}

pub fn available(root: &Path, model: &reader::Model) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut available = BTreeMap::new();
    for name in ["target", "base"] {
        let Some(fingerprint) = side(model, name) else {
            continue;
        };
        let Ok(directory) = cache(&root.join(&model.workspace_prefix), &fingerprint) else {
            continue;
        };
        for file in model
            .files
            .iter()
            .filter(|file| !file.excluded && is_mdx(&file.path))
        {
            let key = key(&file.path);
            if project::regular(&directory.join(format!("{key}.html"))).unwrap_or(false) {
                available
                    .entry(file.path.clone())
                    .or_insert_with(BTreeMap::new)
                    .insert(name.into(), key);
            }
        }
    }
    available
}

pub fn artifact(root: &Path, model: &reader::Model, name: &str, key: &str) -> Result<PathBuf> {
    ensure!(
        key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid MDX artifact key"
    );
    ensure!(
        model
            .files
            .iter()
            .any(|f| !f.excluded && is_mdx(&f.path) && self::key(&f.path) == key),
        "Document outside current reading scope"
    );
    let fingerprint = side(model, name).context("No snapshot for the requested side")?;
    let path =
        cache(&root.join(&model.workspace_prefix), &fingerprint)?.join(format!("{key}.html"));
    ensure!(
        project::regular(&path)? && path.metadata()?.len() <= LIMIT,
        "MDX build unavailable for this snapshot"
    );
    Ok(path)
}

fn materialize(target: &project::Version, dest: &Path) -> Result<()> {
    let scope = project::scope(target)?;
    for file in target.files.values().filter(|file| {
        file.path != project::RECORD && file.mode.starts_with("100") && scope(&file.path)
    }) {
        let path = &file.path;
        if path.split('/').any(|part| {
            [".git", "node_modules", ".claristruct-build", ".astro"]
                .iter()
                .any(|skip| part.eq_ignore_ascii_case(skip))
        }) {
            continue;
        }
        ensure!(
            !path
                .split('/')
                .any(|part| part == "." || part == ".." || part.contains(['\\', ':'])),
            "Unsupported build input path: {path}"
        );
        let bytes = if let Some(source) = &file.text {
            source.as_bytes().to_vec()
        } else if let Some(bytes) = &file.binary {
            bytes.clone()
        } else {
            anyhow::bail!("Cannot materialize unavailable build input: {path}");
        };
        let output = dest.join(path);
        fs::create_dir_all(output.parent().unwrap())?;
        fs::write(output, bytes)?;
    }
    Ok(())
}

pub fn build(
    project_path: &Path,
    reference: &str,
    builder: &Path,
    dependencies: Option<&Path>,
    config: Option<&str>,
    authorized: bool,
) -> Result<()> {
    ensure!(
        authorized,
        "MDX build executes project code with your local permissions. Inspect the project and use --allow-build to authorize the printed Node/Astro build command"
    );
    let snapshot = (reference != "worktree")
        .then(|| git::Snapshot::open(project_path, reference))
        .transpose()?;
    let root = match &snapshot {
        Some(snapshot) => snapshot.root.clone(),
        None => project::git_root(project_path)?,
    };
    let prefix = crate::workspace::location(&root, project_path, |path| {
        snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.entries.iter().any(|entry| entry.path == path))
    })?;
    let target = match snapshot {
        Some(snapshot) => project::Version::committed_in(snapshot, &prefix)?,
        None => project::Version::working_in(&root, &prefix)?,
    };
    let root = root.join(prefix);
    let source = crate::knowledge::analyze(&target.files);
    let scope = project::scope(&target)?;
    let workspace = crate::workspace::inspect(&target, &source.labels, &|path| !scope(path));
    ensure!(
        workspace.schema.is_some(),
        "A workspace Schema is required to build MDX"
    );
    let paths = workspace
        .objects
        .values()
        .flat_map(|object| crate::workspace::values(&object.fields))
        .filter_map(|(field, item)| {
            use crate::workspace::{Item, Kind};
            match item {
                Item::File { path, .. }
                    if matches!(field.kind, Kind::Document | Kind::Interactive) =>
                {
                    Some(path.as_str())
                }
                _ => None,
            }
        })
        .collect::<std::collections::BTreeSet<_>>();
    let scope = project::scope(&target)?;
    let documents = target
        .files
        .values()
        .filter(|file| {
            is_mdx(&file.path)
                && scope(&file.path)
                && paths.contains(file.path.as_str())
                && file.text.is_some()
                && file.mode.starts_with("100")
        })
        .map(|file| Document {
            path: &file.path,
            key: key(&file.path),
        })
        .collect::<Vec<_>>();
    ensure!(
        !documents.is_empty(),
        "No MDX documents in the selected snapshot"
    );
    let builder = builder
        .canonicalize()
        .context("Locate the installed Claristruct mdx-builder")?;
    ensure!(
        fs::read(builder.join("build.mjs"))? == BUILDER.as_bytes()
            && fs::read(builder.join("package-lock.json"))? == LOCK,
        "The builder script or lockfile does not match the Claristruct binary"
    );
    let dependencies = dependencies
        .unwrap_or(&builder)
        .canonicalize()
        .context("Locate the dependency environment")?;
    let modules = dependencies.join("node_modules");
    ensure!(
        modules.join("astro/package.json").is_file(),
        "Install the locked dependencies explicitly before building"
    );
    if config.is_some() {
        ensure!(
            target
                .files
                .get("package-lock.json")
                .and_then(|file| file.text.as_ref())
                .is_some_and(|lock| fs::read(dependencies.join("package-lock.json"))
                    .is_ok_and(|input| input == lock.as_bytes())),
            "The existing dependency environment must use the selected snapshot's package-lock.json"
        );
    } else {
        ensure!(
            fs::read(dependencies.join("package-lock.json"))? == LOCK,
            "Default build dependencies must match the bundled lockfile"
        );
    }
    let version = Command::new("node")
        .arg("--version")
        .output()
        .context("MDX needs Node.js 24 or newer")?;
    ensure!(version.status.success(), "Cannot read Node.js version");
    let signature = project::digest(&serde_json::to_vec(&(
        version.stdout,
        &dependencies,
        config,
        project::digest(&fs::read(dependencies.join("package-lock.json"))?),
    ))?);
    let location = cache(&root, &target.fingerprint())?;
    if location.join("provenance").is_file() {
        ensure!(
            fs::read_to_string(location.join("provenance"))? == signature,
            "This snapshot already has a build from a different command or dependency environment; clear its cache entry to rebuild: {}",
            location.display()
        );
        println!(
            "Cached MDX snapshot {} ({})",
            target.fingerprint(),
            location.display()
        );
        return Ok(());
    }
    let parent = location.parent().unwrap();
    fs::create_dir_all(parent)?;
    let temporary = tempfile::tempdir_in(parent)?;
    let workspace = temporary.path().join("snapshot");
    fs::create_dir(&workspace)?;
    materialize(&target, &workspace)?;
    if let Some(config) = config {
        ensure!(
            project::regular(&project::safe_path(&workspace, config)?)?,
            "Config does not exist in the selected snapshot"
        );
    }
    let deps = workspace.join("node_modules");
    #[cfg(unix)]
    std::os::unix::fs::symlink(modules, &deps)?;
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(modules, &deps)
        .context("Windows requires permission to create a directory symlink")?;
    let manifest = temporary.path().join("manifest.json");
    fs::write(
        &manifest,
        serde_json::to_vec(&serde_json::json!({ "documents":documents }))?,
    )?;
    let output = temporary.path().join("output");
    let mut command = Command::new("node");
    command
        .arg(builder.join("build.mjs"))
        .arg(&workspace)
        .arg(&manifest)
        .arg(&output)
        .current_dir(&workspace)
        .env("ASTRO_TELEMETRY_DISABLED", "1")
        .env_remove("NODE_OPTIONS");
    if let Some(config) = config {
        command.arg(config);
    }
    eprintln!("Authorized external build (local process permissions): {command:?}");
    let status = command.status().context("Cannot start Node/Astro")?;
    ensure!(
        status.success(),
        "Astro build failed ({status}); original documents and Git Diff remain available"
    );
    for document in documents {
        let path = output.join(format!("{}.html", document.key));
        ensure!(
            project::regular(&path)? && path.metadata()?.len() <= LIMIT,
            "Invalid generated MDX document: {}",
            document.path
        );
    }
    fs::write(output.join("provenance"), signature)?;
    fs::rename(output, &location)
        .context("Could not publish the cache entry (another build may have completed)")?;
    println!(
        "Built MDX snapshot {} ({})",
        target.fingerprint(),
        location.display()
    );
    Ok(())
}
