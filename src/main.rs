mod analysis;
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
    Json, Router,
    extract::{Path as RoutePath, Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use clap::{Args, Parser, Subcommand};
use project::Version;
use reader::Model;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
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
    #[arg(long, conflicts_with = "worktree")]
    target: Option<String>,
    #[arg(long)]
    worktree: bool,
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
        #[arg(long)]
        assets: Option<PathBuf>,
    },
    /// Explicitly build full MDX documents in an isolated snapshot directory.
    Mdx {
        #[arg(long, default_value = ".")]
        project: PathBuf,
        #[arg(long, default_value = "worktree")]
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
    let target_ref = input
        .target
        .as_deref()
        .unwrap_or(if input.worktree || publishing.is_none() {
            "worktree"
        } else {
            "HEAD"
        });
    ensure!(
        publishing.is_none() || target_ref != "worktree",
        "Static build requires a committed target"
    );
    let committed = (target_ref != "worktree")
        .then(|| git::Snapshot::open(&input.project, target_ref))
        .transpose()?;
    let root = match &committed {
        Some(snapshot) => snapshot.root.clone(),
        None => project::git_root(&input.project)?,
    };
    let (baseline, base_strategy) = match input.base.as_deref() {
        Some("empty") => (None, "explicit-empty"),
        Some(reference) => (Some(reference.to_owned()), "explicit"),
        None if publishing.is_some() => (None, "publication-empty"),
        None => {
            let tip = committed
                .as_ref()
                .map_or("HEAD", |snapshot| snapshot.commit.as_str());
            match project::baseline(&root, tip)? {
                Some(commit) => (Some(commit), "main-merge-base"),
                None => (None, "no-main-merge-base"),
            }
        }
    };
    ensure!(
        publishing.is_none_or(|scope| scope == "."),
        "Select a workspace with --project; a static bundle requires --scope ."
    );
    let prefix = workspace::location(&root, &input.project, |path| {
        committed
            .as_ref()
            .is_some_and(|snapshot| snapshot.entries.iter().any(|entry| entry.path == path))
    })?;
    let target = match committed {
        Some(snapshot) => Version::committed_in(snapshot, &prefix)?,
        None => Version::working_in(&root, &prefix)?,
    };
    let baseline = baseline
        .map(|reference| {
            git::Snapshot::open(&root, &reference)
                .and_then(|snapshot| Version::committed_in(snapshot, &prefix))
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
    model.target_selection = target_ref.into();
    model.base_strategy = base_strategy;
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
    if publishing.is_none() {
        model.refs = project::references(&root)?;
    }
    Ok((root, model))
}

struct App {
    input: Input,
    root: PathBuf,
    token: String,
    model: Model,
    changed: bool,
}
type Shared = Arc<Mutex<Option<App>>>;
type ApiError = (StatusCode, String);

#[derive(Serialize)]
struct View<'a> {
    token: &'a str,
    repository: &'a str,
    model: &'a Model,
    static_site: bool,
    changed: bool,
    tool_version: &'static str,
    mdx: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
}

impl App {
    fn open(input: Input) -> Result<Self> {
        let (root, model) = load(&input, None)?;
        Ok(Self {
            input,
            root,
            model,
            token: nonce()?,
            changed: false,
        })
    }

    fn has_changed(&self) -> Result<bool> {
        let (_, model) = load(&self.input, None)?;
        Ok(model.base != self.model.base
            || model.target != self.model.target
            || model.fingerprint != self.model.fingerprint
            || model.work_record != self.model.work_record)
    }

    fn view(&self) -> Response {
        Json(View {
            token: &self.token,
            repository: self
                .root
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Git repository"),
            model: &self.model,
            static_site: false,
            mdx: mdx::available(&self.root, &self.model),
            changed: self.changed,
            tool_version: env!("CARGO_PKG_VERSION"),
        })
        .into_response()
    }
}

fn nonce() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
fn error(error: impl std::fmt::Display) -> ApiError {
    (StatusCode::CONFLICT, error.to_string())
}

async fn work<T: Send + 'static>(
    app: Shared,
    run: impl FnOnce(&mut App) -> Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(move || {
        let mut app = app.lock().map_err(error)?;
        let app = app
            .as_mut()
            .ok_or((StatusCode::NOT_FOUND, "No repository is open".to_owned()))?;
        run(app).map_err(|e| error(format!("{e:#}")))
    })
    .await
    .map_err(error)?
}

async fn reader_view(State(app): State<Shared>) -> Result<Response, ApiError> {
    work(app, |app| Ok(app.view())).await
}

async fn mdx_frame(
    State(app): State<Shared>,
    RoutePath((side, fingerprint, key)): RoutePath<(String, String, String)>,
) -> Result<Response, ApiError> {
    work(app, move |app| {
        let expected = match side.as_str() {
            "target" => Some(app.model.fingerprint.as_str()),
            "base" => app.model.base_fingerprint.as_deref(),
            _ => None,
        };
        ensure!(expected == Some(&fingerprint), "The MDX snapshot changed");
        let path = mdx::artifact(&app.root, &app.model, &side, &key)?;
        Ok((
            [(header::CONTENT_SECURITY_POLICY, mdx::FRAME_POLICY)],
            axum::response::Html(fs::read_to_string(path)?),
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Action {
    Inspect,
    Refresh,
    Compare { base: String, target: String },
    Diff { path: Option<String> },
}

async fn reader_action(
    State(app): State<Shared>,
    RoutePath(token): RoutePath<String>,
    Json(action): Json<Action>,
) -> Result<Response, ApiError> {
    work(app, move |app| {
        ensure!(token == app.token, "Comparison changed. Reload the page");
        match action {
            Action::Inspect => app.changed = app.has_changed()?,
            Action::Refresh => *app = App::open(app.input.clone())?,
            Action::Compare { base, target } => {
                ensure!(
                    base.len() <= 256
                        && target.len() <= 256
                        && !base.trim().is_empty()
                        && !target.trim().is_empty(),
                    "Enter valid comparison references"
                );
                let mut input = app.input.clone();
                input.base = (base != "auto").then_some(base);
                input.worktree = target == "worktree";
                input.target = (!input.worktree).then_some(target);
                *app = App::open(input)?;
            }
            Action::Diff { path } => {
                if let Some(path) = path.as_deref() {
                    ensure!(
                        app.model
                            .files
                            .iter()
                            .any(|file| file.path == path && !file.excluded),
                        "Unknown path"
                    );
                }
                return Ok(
                    Json(reader::raw_diff(&app.root, &app.model, path.as_deref())?).into_response(),
                );
            }
        }
        Ok(app.view())
    })
    .await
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
    let frame = request.uri().path().starts_with("/api/mdx-frame/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    if !frame {
        headers.insert(header::CONTENT_SECURITY_POLICY,"frame-src 'self'; img-src data:; default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'".parse().unwrap());
    }
    headers.insert("x-dns-prefetch-control", "off".parse().unwrap());
    if api {
        headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    }
    response
}

async fn serve(input: Input, port: u16, assets: Option<PathBuf>) -> Result<()> {
    let app = App::open(input)?;
    let ui = frontend::Frontend::open(assets)?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| {
            format!("Cannot listen on port {port}. Choose another port or use --port 0")
        })?;
    let port = listener.local_addr()?.port();
    let routes = Router::new()
        .route("/api/reader.json", get(reader_view))
        .route("/api/mdx-frame/{side}/{fingerprint}/{key}", get(mdx_frame))
        .route("/api/reader/{token}", post(reader_action))
        .with_state(Arc::new(Mutex::new(Some(app))));
    println!("http://127.0.0.1:{port}/");
    axum::serve(
        listener,
        ui.serve(routes)
            .layer(middleware::from_fn(move |request, next| {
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
) -> Result<()> {
    ensure!(
        !input.worktree,
        "Static publication requires a committed target"
    );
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
    frontend::Frontend::open(assets)?.copy_to(temp.path())?;
    let index = temp.path().join("index.html");
    let html = fs::read_to_string(&index)?;
    fs::write(
        index,
        html.replacen("<html", "<html data-claristruct-static", 1),
    )?;
    fs::create_dir(temp.path().join("api"))?;
    let artifacts = if include_mdx {
        mdx::available(&root, &model)
    } else {
        Default::default()
    };
    if !artifacts.is_empty() {
        ensure!(
            scope == ".",
            "Executable MDX export requires explicit --scope . because its dependency contents cannot be restricted to a subtree"
        );
        let mdx_dir = temp.path().join("mdx");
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
        token: "",
        repository: &model.title,
        model: &model,
        static_site: true,
        changed: false,
        tool_version: env!("CARGO_PKG_VERSION"),
    };
    serde_json::to_writer(
        fs::File::create(temp.path().join("api/reader.json"))?,
        &data,
    )?;
    let mut diffs = std::collections::BTreeMap::new();
    for path in model
        .changes
        .iter()
        .map(|change| change.path.as_str())
        .collect::<std::collections::BTreeSet<_>>()
    {
        diffs.insert(path, reader::text_diff(&model, Some(path)));
    }
    serde_json::to_writer(fs::File::create(temp.path().join("api/diff.json"))?, &diffs)?;
    fs::rename(temp.path(), output)?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let command = Cli::parse().command.unwrap_or(Command::Launcher {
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
            assets,
        } => serve(input, port, assets).await,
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
        } => build(input, &output, &scope, assets, include_mdx),
        Command::Read {
            mut input,
            document,
            object,
            label,
            changes,
            json,
            record,
            no_record: _,
        } => {
            input.worktree |= input.target.is_none();
            let (root, model) = load(&input, None)?;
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
                    let workspace::Item::File {path, range} = item else { return None; };
                    let file = model.files.iter().find(|file| &file.path == path)?;
                    let source = file.after.as_ref().map(|source| range.as_ref().map_or_else(
                        || source.clone(), |range| source.lines().skip(range.start-1)
                            .take(range.end-range.start+1).collect::<Vec<_>>().join("\n")
                    ));
                    Some(serde_json::json!({"field":field.name,"path":path,"range":range,"source":source}))
                }).collect::<Vec<_>>();
                serde_json::json!({"object":current,"imports":imports,"contents":contents})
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
                    model.workspace.references.contains_key(path),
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
                serde_json::json!({"title":model.title,"base":model.base,"target":model.target,"objects":model.workspace.order,"order_valid":model.workspace.order_valid,"files":model.files.iter().map(|file|&file.path).collect::<Vec<_>>(),"change_count":model.changes.len(),"diagnostics":model.diagnostics})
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
                    model.target.as_deref().unwrap_or("worktree")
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
            mut input,
            json,
            record,
            no_record: _,
        } => {
            input.worktree |= input.target.is_none();
            let (root, model) = load(&input, None)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&model.diagnostics)?);
            } else {
                for item in &model.diagnostics {
                    println!("{} {} · {}", item.level, item.path, item.detail);
                }
            }
            if record {
                evidence::record(&root, &model, "check", "project", None)?;
            }
            ensure!(
                model.diagnostics.iter().all(|item| item.level != "error"),
                "Integrity checks reported errors"
            );
            if model.diagnostics.iter().any(|item| item.level == "unknown") {
                eprintln!(
                    "Analysis incomplete; deterministic checks did not establish full coverage"
                );
                std::process::exit(2);
            }
            Ok(())
        }
        Command::SelfCheck {
            mut input,
            submit,
            record,
            no_record,
        } => {
            input.worktree |= input.target.is_none();
            let (root, model) = load_with_record(&input, None, false)?;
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
