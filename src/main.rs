mod analysis;
mod budget;
mod distribution;
mod evidence;
mod frontend;
mod git;
mod knowledge;
mod launcher;
mod mdx;
mod project;
mod python;
mod reader;
mod setup;
mod workspace;

use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    extract::Request,
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use clap::{Args, Parser, Subcommand};
use reader::Model;
use serde::Serialize;
use std::{
    fs,
    io::{self, Read},
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(version, about = "Read engineering knowledge and compare Git versions")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args, Clone)]
struct Input {
    #[arg(long, default_value = ".")]
    project: PathBuf,
    #[arg(long)]
    base: Option<String>,
    #[arg(long)]
    target: Option<String>,
}
#[derive(Subcommand)]
enum Command {
    Update {
        #[arg(long, conflicts_with_all=["check","version","allow_downgrade"])]
        adopt: bool,
        #[arg(long)]
        check: bool,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        allow_downgrade: bool,
    },
    Uninstall {
        #[arg(long)]
        yes: bool,
    },
    Clean {
        #[arg(long)]
        settings: bool,
        #[arg(long)]
        yes: bool,
    },
    Launcher {
        #[arg(long)]
        port: Option<u16>,
        #[arg(long)]
        no_browser: bool,
        #[arg(long)]
        assets: Option<PathBuf>,
    },
    Doctor {
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        assets: Option<PathBuf>,
    },
    Guide {
        #[arg(long)]
        agent: bool,
    },
    Config {
        #[arg(long)]
        show: bool,
    },
    Agents {
        #[arg(value_parser=["status","update","remove"])]
        operation: String,
        #[arg(long, default_value = ".")]
        project: PathBuf,
        #[arg(long)]
        apply: bool,
    },
    Init {
        #[arg(long, default_value = ".")]
        project: PathBuf,
        #[arg(long)]
        agents: bool,
        #[arg(long)]
        preview: bool,
    },
    Read {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        document: Option<String>,
        /// Read one object and its direct knowledge interfaces.
        #[arg(long)]
        object: Option<String>,
        /// Include committed maintenance rules, direct neighbors and diagnostics.
        #[arg(long, requires = "object")]
        context: bool,
        #[arg(long)]
        label: Option<String>,
        #[arg(long)]
        changes: bool,
        #[arg(long)]
        json: bool,
        /// Save an optional Agent work record in the project.
        #[arg(long, conflicts_with = "no_record")]
        record: bool,
        #[arg(long, hide = true)]
        no_record: bool,
    },
    Check {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        json: bool,
        /// Require an exact candidate SHA and compare policy files against a trusted base SHA.
        #[arg(long, requires = "target")]
        gate_base: Option<String>,
        /// Save an optional Agent work record in the project.
        #[arg(long, conflicts_with = "no_record")]
        record: bool,
        #[arg(long, hide = true)]
        no_record: bool,
    },
    SelfCheck {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        submit: bool,
        /// Save an optional Agent work record in the project.
        #[arg(long, conflicts_with = "no_record")]
        record: bool,
        #[arg(long, hide = true)]
        no_record: bool,
    },
    Status {
        #[command(flatten)]
        input: Input,
    },
    Serve {
        #[command(flatten)]
        input: Input,
        #[arg(long, default_value_t = 4173)]
        port: u16,
        #[arg(long, hide = true)]
        read_only: bool,
        #[arg(long = "compare-base")]
        compare_bases: Vec<String>,
        #[arg(long)]
        assets: Option<PathBuf>,
    },
    /// Explicitly build full MDX documents in an isolated snapshot directory.
    Mdx {
        #[arg(long, default_value = ".")]
        project: PathBuf,
        #[arg(long, default_value = "HEAD")]
        target: String,
        #[arg(long)]
        builder: PathBuf,
        #[arg(long, requires = "project_config")]
        dependencies: Option<PathBuf>,
        #[arg(long, requires = "dependencies")]
        project_config: Option<String>,
        #[arg(long)]
        allow_build: bool,
    },
    Build {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long = "compare-base")]
        compare_bases: Vec<String>,
        /// Copy prebuilt executable MDX output after inspecting it for publication.
        #[arg(long)]
        include_mdx: bool,
        #[arg(long)]
        assets: Option<PathBuf>,
    },
}

fn load(input: &Input, publishing: Option<&str>) -> Result<(PathBuf, Model)> {
    load_with_record(input, publishing, publishing.is_none())
}

fn load_with_record(
    input: &Input,
    publishing: Option<&str>,
    include_record: bool,
) -> Result<(PathBuf, Model)> {
    load_input(input, publishing, include_record, false)
}

fn load_input(
    input: &Input,
    publishing: Option<&str>,
    include_record: bool,
    maintenance: bool,
) -> Result<(PathBuf, Model)> {
    let working = maintenance && input.target.is_none();
    let target_ref = input.target.as_deref().unwrap_or("HEAD");
    let (root, prefix, head, target) = capture(input, working)?;
    let (baseline, base_strategy) = match input.base.as_deref() {
        Some("empty") => (None, "explicit-empty"),
        Some(reference) => (Some(reference.to_owned()), "explicit"),
        None if publishing.is_some() => (None, "publication-empty"),
        None if working => (head, "working-head"),
        None => {
            match project::baseline(&root, head.as_deref().context("Missing target commit")?)? {
                Some(commit) => (Some(commit), "main-merge-base"),
                None => (None, "no-main-merge-base"),
            }
        }
    };
    ensure!(
        publishing.is_none_or(|scope| scope == "."),
        "Select a workspace with --project; a static bundle requires --scope ."
    );
    let baseline = baseline
        .map(|reference| {
            git::Snapshot::open(&root, &reference)
                .and_then(|snapshot| workspace::committed(snapshot, &prefix))
        })
        .transpose()?;
    let mut model = reader::build(baseline.as_ref(), &target, include_record, publishing)?;
    model.workspace_prefix = prefix;
    model.base_selection = input.base.clone().unwrap_or_else(|| {
        if publishing.is_some() {
            "empty".into()
        } else {
            "auto".into()
        }
    });
    model.target_selection = if working {
        "working-directory"
    } else {
        target_ref
    }
    .into();
    model.base_strategy = base_strategy;
    if publishing.is_some() {
        model.base_commit = model
            .base
            .as_deref()
            .map(|sha| git::commit_info(&root, sha))
            .transpose()?;
        model.target_commit = model
            .target
            .as_deref()
            .map(|sha| git::commit_info(&root, sha))
            .transpose()?;
    }
    if let (Some(base), Some(target)) = (&model.base, &model.target) {
        model.renames = git::renames(&root, base, target)?
            .into_iter()
            .filter_map(|(from, to)| {
                Some((
                    workspace::relative(&from, &model.workspace_prefix)?,
                    workspace::relative(&to, &model.workspace_prefix)?,
                ))
            })
            .filter(|(from, to)| {
                model.files.iter().any(|f| &f.path == from && !f.excluded)
                    && model.files.iter().any(|f| &f.path == to && !f.excluded)
            })
            .collect();
    }
    Ok((root, model))
}

fn capture(
    input: &Input,
    working: bool,
) -> Result<(PathBuf, String, Option<String>, project::Version)> {
    if working {
        let (directory, _) = git::project_location(&input.project)?;
        let root = project::git_root(&directory)?;
        let prefix = workspace::location(&root, &input.project, |path| {
            project::safe_path(&root, path)
                .ok()
                .and_then(|path| fs::symlink_metadata(path).ok())
                .is_some_and(|info| info.is_file())
        })?;
        let head = git::git(&root, &["rev-parse", "--verify", "HEAD^{commit}"])
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|sha| sha.trim().to_owned());
        let version = workspace::working(&root, &prefix)?;
        return Ok((root, prefix, head, version));
    }
    let reference = input.target.as_deref().unwrap_or("HEAD");
    let committed = git::Snapshot::target(&input.project, reference)?;
    let root = committed.root.clone();
    let head = committed.commit.clone();
    let prefix = workspace::location(&root, &input.project, |path| {
        committed.entries.iter().any(|entry| entry.path == path)
    })?;
    let target = workspace::committed(committed, &prefix)?;
    Ok((root, prefix, Some(head), target))
}

type ApiError = (StatusCode, String);

#[derive(Serialize)]
struct View<'a> {
    model: &'a Model,
    tool_version: &'static str,
    mdx: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
}

fn nonce() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
fn error(error: impl std::fmt::Display) -> ApiError {
    (StatusCode::CONFLICT, error.to_string())
}

async fn guard(request: Request, next: Next, port: u16) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    let hosts = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if !hosts.iter().any(|name| host == Some(name))
        || request
            .headers()
            .get("sec-fetch-site")
            .is_some_and(|value| value == "cross-site")
        || (request.method() == Method::POST || origin.is_some())
            && origin != host.map(|host| format!("http://{host}")).as_deref()
    {
        return (
            StatusCode::FORBIDDEN,
            "Loopback same-origin request required",
        )
            .into_response();
    }
    let api = request.uri().path().starts_with("/api/");
    let frame = request.uri().path().ends_with("/mdx/player.html");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    let policy = if frame {
        "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; frame-ancestors 'self'"
    } else {
        "frame-src 'self'; img-src data:; default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    };
    headers.insert(header::CONTENT_SECURITY_POLICY, policy.parse().unwrap());
    headers.insert("x-dns-prefetch-control", "off".parse().unwrap());
    if api {
        headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    }
    response
}

async fn serve(
    input: Input,
    compare_bases: Vec<String>,
    port: u16,
    assets: Option<PathBuf>,
) -> Result<()> {
    let directory = tempfile::tempdir()?;
    let site = directory.path().join("site");
    build(input, &site, ".", assets, true, &compare_bases)?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    let routes = frontend::Frontend::Directory(site).serve(Router::new());
    println!("http://127.0.0.1:{port}/");
    axum::serve(
        listener,
        routes.layer(middleware::from_fn(move |request, next| {
            guard(request, next, port)
        })),
    )
    .await?;
    Ok(())
}

fn build(
    input: Input,
    output: &Path,
    scope: &str,
    assets: Option<PathBuf>,
    include_mdx: bool,
    compare_bases: &[String],
) -> Result<()> {
    let (root, model) = load(&input, Some(scope))?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    ensure!(
        !parent.starts_with(&root) && !output.exists(),
        "Use a new output directory outside the input project"
    );
    let temp = tempfile::tempdir_in(parent)?;
    let ui = frontend::Frontend::open(assets)?;
    write_bundle(&ui, temp.path(), &root, &model, include_mdx)?;
    let mut comparisons = vec![Comparison {
        path: String::new(),
        base: model.base.clone(),
        commit: model.base_commit.clone(),
    }];
    if !compare_bases.is_empty() {
        let target = model
            .target
            .clone()
            .context("Build requires a target commit")?;
        for reference in compare_bases {
            let base = if reference == "empty" {
                None
            } else {
                Some(git::resolve(&root, reference)?)
            };
            if comparisons.iter().any(|choice| choice.base == base) {
                continue;
            }
            let mut comparison = input.clone();
            comparison.target = Some(target.clone());
            comparison.base = Some(base.unwrap_or_else(|| "empty".to_owned()));
            let (_, next) = load(&comparison, Some(scope))?;
            let folder = format!("comparison-{}", comparisons.len());
            let directory = temp.path().join(&folder);
            fs::create_dir(&directory)?;
            write_bundle(&ui, &directory, &root, &next, include_mdx)?;
            comparisons.push(Comparison {
                path: folder,
                base: next.base,
                commit: next.base_commit,
            });
        }
    }
    for choice in &comparisons {
        let directory = temp.path().join(&choice.path);
        serde_json::to_writer(
            fs::File::create(directory.join("api/comparisons.json"))?,
            &comparisons,
        )?;
    }
    fs::rename(temp.path(), output)?;
    Ok(())
}

#[derive(Serialize)]
struct Comparison {
    path: String,
    base: Option<String>,
    commit: Option<git::CommitInfo>,
}

fn write_bundle(
    ui: &frontend::Frontend,
    directory: &Path,
    root: &Path,
    model: &Model,
    include_mdx: bool,
) -> Result<()> {
    ui.copy_to(directory)?;
    let index = directory.join("index.html");
    let html = fs::read_to_string(&index)?;
    fs::write(
        index,
        html.replacen("<html", "<html data-claristruct-static", 1),
    )?;
    fs::create_dir(directory.join("api"))?;
    let artifacts = if include_mdx {
        mdx::available(&root, &model)
    } else {
        Default::default()
    };
    if !artifacts.is_empty() {
        let mdx_dir = directory.join("mdx");
        fs::create_dir(&mdx_dir)?;
        fs::write(
            mdx_dir.join("player.html"),
            include_str!("../mdx-builder/player.html"),
        )?;
        for (path, sides) in &artifacts {
            for (side, key) in sides {
                let parent = mdx_dir.join(side);
                fs::create_dir_all(&parent)?;
                let html = fs::read_to_string(mdx::artifact(&root, &model, side, key)?)
                    .with_context(|| format!("Cannot export {path}"))?;
                serde_json::to_writer(
                    fs::File::create(parent.join(format!("{key}.json")))?,
                    &html,
                )?;
            }
        }
    }
    let data = View {
        mdx: artifacts,
        model,
        tool_version: env!("CARGO_PKG_VERSION"),
    };
    serde_json::to_writer(fs::File::create(directory.join("api/reader.json"))?, &data)?;
    let mut diffs = std::collections::BTreeMap::new();
    for path in model
        .changes
        .iter()
        .map(|change| change.path.as_str())
        .collect::<std::collections::BTreeSet<_>>()
    {
        diffs.insert(path, reader::text_diff(&model, Some(path)));
    }
    serde_json::to_writer(fs::File::create(directory.join("api/diff.json"))?, &diffs)?;
    Ok(())
}

fn verify_gate(input: &Input, base: &str) -> Result<()> {
    let candidate = input
        .target
        .as_deref()
        .context("Gate requires an explicit candidate SHA")?;
    let exact = |reference: &str| -> Result<git::Snapshot> {
        let snapshot = git::Snapshot::target(&input.project, reference)?;
        ensure!(
            reference == snapshot.commit,
            "Gate requires a full commit SHA: {reference}"
        );
        Ok(snapshot)
    };
    let before = exact(base)?;
    let after = exact(candidate)?;
    let policy = |snapshot: &git::Snapshot| {
        snapshot
            .entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.path.rsplit('/').next(),
                    Some(".claristructignore" | ".claristructheight" | "claristruct.toml")
                ) || entry.path.starts_with(".github/workflows/")
            })
            .map(|entry| (entry.path.clone(), entry.mode.clone(), entry.oid.clone()))
            .collect::<std::collections::BTreeSet<_>>()
    };
    ensure!(
        policy(&before) == policy(&after),
        "Candidate changes trusted rules, ignore, deferral, height exceptions or CI. A researcher must authorize the policy update separately."
    );
    let lists = |snapshot: &git::Snapshot| -> Result<
        std::collections::BTreeMap<String, (String, std::collections::BTreeSet<String>)>,
    > {
        let mut lists = std::collections::BTreeMap::new();
        for entry in snapshot
            .entries
            .iter()
            .filter(|entry| entry.path.rsplit('/').next() == Some(workspace::DEFER))
        {
            let folder = entry.path.rsplit_once('/').map_or("", |(folder, _)| folder);
            ensure!(
                entry.valid_path
                    && entry.mode.starts_with("100")
                    && snapshot
                        .entries
                        .iter()
                        .any(|e| e.path == workspace::joined(folder, project::CONFIG)
                            && e.mode.starts_with("100")),
                "Invalid deferral list at {}; a researcher must authorize policy changes",
                entry.path
            );
            let mut policies = project::Version {
                commit: None,
                files: Default::default(),
            };
            let ignore = workspace::joined(folder, project::IGNORE);
            if let Some(rule) = snapshot.entries.iter().find(|e| e.path == ignore) {
                if let Some(file) = project::Version::read_file(snapshot, rule)? {
                    policies.files.insert(project::IGNORE.into(), file);
                }
            }
            let allowed = project::scope(&policies)?;
            let content = String::from_utf8(snapshot.read(entry)?)?;
            let mut paths = std::collections::BTreeSet::new();
            for (line, path, valid) in workspace::deferral_entries(&content) {
                let full = workspace::joined(folder, path);
                ensure!(
                    valid
                        && allowed(path)
                        && snapshot
                            .entries
                            .iter()
                            .any(|e| e.path == full && e.valid_path && e.mode.starts_with("100"))
                        && !path.match_indices('/').any(|(at, _)| {
                            let config = workspace::joined(
                                folder,
                                &format!("{}/claristruct.toml", &path[..at]),
                            );
                            snapshot.entries.iter().any(|e| e.path == config)
                        }),
                    "Invalid deferred path {}:{line}: {path}; a researcher must authorize policy changes",
                    entry.path
                );
                paths.insert(path.to_owned());
            }
            lists.insert(entry.path.clone(), (entry.mode.clone(), paths));
        }
        Ok(lists)
    };
    let trusted = lists(&before)?;
    for (file, (mode, entries)) in lists(&after)? {
        ensure!(
            trusted.get(&file).is_some_and(
                |(old_mode, old_entries)| mode == *old_mode && entries.is_subset(old_entries)
            ),
            "Candidate changes trusted rules by adding or expanding {file}; a researcher must authorize the policy update separately."
        );
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::try_parse().unwrap_or_else(|error| {
        if error.kind() == clap::error::ErrorKind::UnknownArgument
            && error
                .get(clap::error::ContextKind::InvalidArg)
                .is_some_and(|arg| arg.to_string() == "--worktree")
        {
            eprintln!("{}", git::COMMIT_ONLY);
        }
        error.exit()
    });
    let command = cli.command.unwrap_or(Command::Launcher {
        port: None,
        no_browser: false,
        assets: None,
    });
    match command {
        Command::Update {
            adopt,
            check,
            version,
            allow_downgrade,
        } => {
            if adopt {
                distribution::adopt()
            } else {
                distribution::update(check, version.as_deref(), allow_downgrade)
            }
        }
        Command::Uninstall { yes } => distribution::uninstall(yes),
        Command::Clean { settings, yes } => distribution::clean(settings, yes),
        Command::Launcher {
            port,
            no_browser,
            assets,
        } => launcher::run(port, no_browser, assets).await,
        Command::Doctor {
            project,
            json,
            assets,
        } => {
            let report = setup::doctor(project.as_deref(), assets);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                for item in &report {
                    println!(
                        "{} {} · {} {}",
                        item.level, item.item, item.detail, item.remedy
                    );
                }
            }
            if report.iter().any(|item| item.level == "error") {
                std::process::exit(1);
            }
            Ok(())
        }
        Command::Guide { agent } => {
            print!(
                "{}",
                if agent {
                    setup::GUIDE
                } else {
                    setup::USER_GUIDE
                }
            );
            Ok(())
        }
        Command::Config { show: _ } => {
            let path = setup::config_path()?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"source":path,"values":setup::preferences()?})
                )?
            );
            Ok(())
        }
        Command::Agents {
            operation,
            project,
            apply,
        } => {
            let root = project.canonicalize()?;
            project::git_root(&root)?;
            let plan = setup::plan(&root, &operation, true)?;
            if apply {
                setup::apply(&root, &operation, true, &plan.approval)?;
            } else {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            }
            Ok(())
        }
        Command::Init {
            project,
            agents,
            preview,
        } => {
            let root = project.canonicalize()?;
            project::git_root(&root)?;
            let plan = setup::plan(&root, "init", agents)?;
            if preview {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            } else {
                setup::apply(&root, "init", agents, &plan.approval)?;
            }
            Ok(())
        }
        Command::Serve {
            input,
            port,
            read_only: _,
            compare_bases,
            assets,
        } => serve(input, compare_bases, port, assets).await,
        Command::Mdx {
            project,
            target,
            builder,
            dependencies,
            project_config,
            allow_build,
        } => mdx::build(
            &project,
            &target,
            &builder,
            dependencies.as_deref(),
            project_config.as_deref(),
            allow_build,
        ),
        Command::Build {
            input,
            output,
            scope,
            assets,
            include_mdx,
            compare_bases,
        } => build(input, &output, &scope, assets, include_mdx, &compare_bases),
        Command::Read {
            input,
            document,
            object,
            context,
            label,
            changes,
            json,
            record,
            no_record: _,
        } => {
            let (root, model) = load_input(&input, None, true, true)?;
            let result = if let Some(path) = object.as_ref() {
                let path = path.strip_prefix('/').unwrap_or(path);
                let current = model
                    .workspace
                    .objects
                    .get(if path.is_empty() { "." } else { path })
                    .context("Unknown knowledge object")?;
                let imports = workspace::values(&current.fields).filter_map(|(field, item)| {
                    if field.kind != workspace::Kind::Import { return None; }
                    match item {
                        workspace::Item::Object { path } => model.workspace.objects.get(path).map(|target| serde_json::json!({
                            "path":target.path, "title":target.title, "interface":target.interface
                        })),
                        workspace::Item::External { id } => model.workspace.schema.as_ref().and_then(|schema| schema.external.get(id))
                            .map(|value| serde_json::json!({"external": id, "declaration":value})),
                        _ => None,
                    }
                }).collect::<Vec<_>>();
                let contents = workspace::values(&current.fields).filter_map(|(field, item)| {
                    let workspace::Item::File {path, range, ..} = item else { return None; };
                    let file = model.files.iter().find(|file| &file.path == path)?;
                    let source = file.after.as_ref().map(|source| range.as_ref().map_or_else(
                        || source.clone(), |range| source.lines().skip(range.start-1)
                            .take(range.end-range.start+1).collect::<Vec<_>>().join("\n")
                    ));
                    Some(serde_json::json!({"field":field.name,"path":path,"range":range,"source":source}))
                }).collect::<Vec<_>>();
                let mut result =
                    serde_json::json!({"object":current,"imports":imports,"contents":contents});
                if context {
                    result["context"] = reader::maintenance_context(&model, current);
                }
                result
            } else if let Some(key) = label.as_ref() {
                let (path, label) = key
                    .split_once("#label:")
                    .context("Use path.py#label:name")?;
                let range = model
                    .labels
                    .get(&format!("{path}#{label}"))
                    .context("Unknown label")?;
                let file = model
                    .files
                    .iter()
                    .find(|file| file.path == range.path)
                    .and_then(|file| file.after.as_deref())
                    .context("Source unavailable")?;
                serde_json::json!({"range":range,"source":file.lines().skip(range.start-1).take(range.end-range.start+1).collect::<Vec<_>>().join("\n")})
            } else if let Some(path) = document.as_ref() {
                ensure!(
                    model.workspace.references.contains_key(path)
                        || model.workspace.schema.as_ref().is_some_and(|schema| schema
                            .documents
                            .iter()
                            .any(|doc| &doc.path == path)),
                    "Unknown referenced document"
                );
                let file = model
                    .files
                    .iter()
                    .find(|file| &file.path == path)
                    .and_then(|file| file.after.as_deref())
                    .context("Document unavailable")?;
                serde_json::json!({"path":path,"source":file,"references":model.workspace.references[path]})
            } else if changes {
                serde_json::to_value(&model.changes)?
            } else {
                serde_json::json!({"title":model.title,"base":model.base,"target":model.target,"input":model.target_selection,"objects":model.workspace.order,"order_valid":model.workspace.order_valid,"files":model.files.iter().map(|file|&file.path).collect::<Vec<_>>(),"change_count":model.changes.len(),"checks":model.workspace.checks,"diagnostics":model.diagnostics})
            };
            if json || object.is_some() {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if let Some(path) = document.as_ref() {
                println!(
                    "{}",
                    model
                        .files
                        .iter()
                        .find(|file| &file.path == path)
                        .and_then(|file| file.after.as_deref().or(file.before.as_deref()))
                        .unwrap_or_default()
                );
            } else if label.is_some() {
                println!(
                    "```python\n{}\n```",
                    result["source"].as_str().unwrap_or_default()
                );
            } else if changes {
                for item in &model.changes {
                    println!(
                        "- {} {} {}: `{}`",
                        item.path,
                        item.side,
                        item.line.map_or("file".into(), |line| line.to_string()),
                        item.text
                    );
                }
            } else {
                println!(
                    "# {}\n\nBaseline: {}\n\nTarget: {}",
                    model.title,
                    model.base.as_deref().unwrap_or("empty tree"),
                    model.target.as_deref().unwrap_or("unknown commit")
                );
                for name in result["objects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|item| item.as_str())
                {
                    println!("- {name}");
                }
            }
            if record {
                evidence::record(
                    &root.join(&model.workspace_prefix),
                    &model,
                    "read",
                    object
                        .as_deref()
                        .or(document.as_deref())
                        .or(label.as_deref())
                        .unwrap_or(if changes { "changes" } else { "overview" }),
                    None,
                )?;
            }
            Ok(())
        }
        Command::Check {
            input,
            json,
            gate_base,
            record,
            no_record: _,
        } => {
            if let Some(base) = gate_base {
                verify_gate(&input, &base)?;
            }
            let (issues, deferred) = if record {
                let (root, model) = load_input(&input, None, true, true)?;
                evidence::record(&root, &model, "check", "project", None)?;
                (model.diagnostics, model.workspace.deferred.len())
            } else {
                let (_, _, _, candidate) = capture(&input, input.target.is_none())?;
                let (workspace, _, _) = reader::inspect(&candidate);
                (workspace.diagnostics, workspace.deferred.len())
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&issues)?);
            } else {
                eprintln!(
                    "Checking {}",
                    input.target.as_deref().unwrap_or("working directory")
                );
                for item in &issues {
                    println!("{} {} · {}", item.level, item.path, item.detail);
                }
            }
            if deferred != 0 {
                eprintln!("{deferred} file(s) explicitly deferred");
            }
            ensure!(
                issues.iter().all(|item| item.level != "error"),
                "Integrity checks reported errors"
            );
            if issues.iter().any(|item| item.level == "unknown") {
                eprintln!(
                    "Analysis incomplete; deterministic checks did not establish full coverage"
                );
                std::process::exit(2);
            }
            Ok(())
        }
        Command::SelfCheck {
            input,
            submit,
            record,
            no_record,
        } => {
            let (root, model) = load_input(&input, None, false, true)?;
            if submit {
                ensure!(!no_record, "--submit requires recording");
                let mut data = String::new();
                io::stdin().take(2_097_153).read_to_string(&mut data)?;
                ensure!(data.len() <= 2_097_152, "Response is too large");
                evidence::record(
                    &root.join(&model.workspace_prefix),
                    &model,
                    "self-check",
                    "submitted",
                    Some(serde_json::from_str(&data)?),
                )?;
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&evidence::tasks(&model))?
                );
                if record {
                    evidence::record(&root, &model, "self-check", "tasks", None)?;
                }
            }
            Ok(())
        }
        Command::Status { input } => {
            let (_, model) = load(&input, None)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "base":model.base, "target":model.target, "base_strategy":model.base_strategy,
                    "fingerprint":model.fingerprint, "change_count":model.changes.len(), "work_record":model.work_record
                }))?
            );
            Ok(())
        }
    }
}
