mod analysis;
mod distribution;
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
    /// Inspect committed repository metadata or read a scoped file.
    Read {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        path: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Compatibility entry point for descriptor syntax and reference diagnostics.
    Check {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        json: bool,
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
    ensure!(
        publishing.is_none_or(|scope| scope == "."),
        "Build requires --scope ."
    );
    let target_ref = input.target.as_deref().unwrap_or("HEAD");
    let (root, prefix, target) = capture(input)?;
    let baseline = input
        .base
        .as_ref()
        .filter(|reference| reference.as_str() != "empty");
    let baseline = baseline
        .map(|reference| {
            git::Snapshot::open(&root, &reference)
                .and_then(|snapshot| workspace::committed(snapshot, &prefix))
        })
        .transpose()?;
    let mut model = reader::build(baseline.as_ref(), &target)?;
    model.workspace_prefix = prefix;
    model.base_selection = input.base.clone().unwrap_or_else(|| {
        if publishing.is_some() {
            "empty".into()
        } else {
            "auto".into()
        }
    });
    model.target_selection = target_ref.into();
    model.base_strategy = if input.base.is_some() {
        "explicit"
    } else {
        "empty"
    };
    if model.title == "Claristruct" {
        model.title = root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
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

fn capture(input: &Input) -> Result<(PathBuf, String, project::Version)> {
    let reference = input.target.as_deref().unwrap_or("HEAD");
    let committed = git::Snapshot::target(&input.project, reference)?;
    let root = committed.root.clone();
    let prefix = workspace::location(&root, &input.project, |path| {
        committed.entries.iter().any(|entry| entry.path == path)
    })?;
    let target = workspace::committed(committed, &prefix)?;
    Ok((root, prefix, target))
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
    let mut manifest = serde_json::to_value(data)?;
    let payloads = directory.join("api/files");
    fs::create_dir(&payloads)?;
    let mut changes_by_path = std::collections::BTreeMap::<&str, Vec<_>>::new();
    for change in &model.changes {
        if change.category != "excluded" {
            changes_by_path
                .entry(&change.path)
                .or_default()
                .push(change);
        }
    }
    for (file, metadata) in model.files.iter().zip(
        manifest["model"]["files"]
            .as_array_mut()
            .context("Expected file catalog")?,
    ) {
        let key = project::digest(file.path.as_bytes());
        let changes = changes_by_path.get(file.path.as_str());
        let patch = if changes.is_some() {
            reader::text_diff(file)
        } else {
            String::new()
        };
        let links = [file.before.as_deref(), file.after.as_deref()].map(|source| {
            source
                .filter(|_| {
                    file.path.ends_with(".md")
                        || file.path.ends_with(".markdown")
                        || mdx::is_mdx(&file.path)
                })
                .and_then(|source| knowledge::native_links(source, &file.path).ok())
                .unwrap_or_default()
        });
        serde_json::to_writer(
            fs::File::create(payloads.join(format!("{key}.json")))?,
            &serde_json::json!({
                "file": file,
                "changes": changes.map_or(&[][..], Vec::as_slice),
                "patch": patch,
                "links": links,
            }),
        )?;
        if let Some(metadata) = metadata.as_object_mut() {
            for field in ["before", "after", "image_before", "image_after"] {
                metadata.remove(field);
            }
            metadata.insert("key".into(), key.into());
            metadata.insert("changed".into(), changes.is_some().into());
        }
    }
    manifest["model"]
        .as_object_mut()
        .context("Expected reader model")?
        .remove("changes");
    manifest["repository"] = root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
        .into();
    serde_json::to_writer(
        fs::File::create(directory.join("api/reader.json"))?,
        &manifest,
    )?;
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
        Command::Read { input, path, json } => {
            let (_, model) = load(&input, None)?;
            if let Some(path) = path {
                let file = model
                    .files
                    .iter()
                    .find(|file| file.path == path && file.present_after)
                    .context("File is not available in the committed scope")?;
                if json {
                    println!("{}", serde_json::to_string(file)?);
                } else {
                    print!(
                        "{}",
                        file.after
                            .as_deref()
                            .context("No readable text for this file")?
                    );
                }
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "target":model.target, "base":model.base, "workspace":model.workspace_prefix,
                        "files":model.files.iter().filter(|file| file.present_after).map(|file| &file.path).collect::<Vec<_>>()
                    }))?
                );
            }
            Ok(())
        }
        Command::Check { input, json } => {
            let (_, _, version) = capture(&input)?;
            let (workspace, _, _) = reader::inspect(&version);
            if json {
                println!("{}", serde_json::to_string_pretty(&workspace.diagnostics)?);
            } else {
                for item in &workspace.diagnostics {
                    println!("{} {} · {}", item.level, item.path, item.detail);
                }
            }
            ensure!(
                !workspace
                    .diagnostics
                    .iter()
                    .any(|item| item.level == "error"),
                "Repository descriptors contain errors"
            );
            Ok(())
        }
    }
}
