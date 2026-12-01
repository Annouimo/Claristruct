mod analysis;
mod distribution;
mod evidence;
mod frontend;
mod git;
mod grouping;
mod knowledge;
mod launcher;
mod project;
mod python;
mod review;
mod setup;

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
use review::Model;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Parser)]
#[command(version, about = "Read engineering knowledge and review Git changes")]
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
        #[arg(long)]
        label: Option<String>,
        #[arg(long)]
        changes: bool,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        no_record: bool,
    },
    Check {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        no_record: bool,
    },
    SelfCheck {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        submit: bool,
        #[arg(long)]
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
        #[arg(long)]
        read_only: bool,
        #[arg(long)]
        assets: Option<PathBuf>,
    },
    Build {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        scope: String,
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
    let head = git::Snapshot::open(&input.project, input.target.as_deref().unwrap_or("HEAD"))?;
    let root = head.root.clone();
    let baseline = if let Some(reference) = &input.base {
        Some(reference.clone())
    } else if publishing.is_none() {
        project::baseline(&root, &head.commit)?
    } else {
        None
    };
    let target = if input.worktree {
        Version::working(&root)?
    } else {
        Version::committed(head)?
    };
    if let Some(scope) = publishing {
        ensure!(
            scope == "."
                || !scope.starts_with('/')
                    && scope
                        .split('/')
                        .all(|part| !matches!(part, "" | "." | ".."))
                    && !scope.contains('\\'),
            "Use a relative path or '.' for the publication scope"
        );
        ensure!(
            scope == "."
                || target.files.keys().any(|path| path == scope
                    || path
                        .strip_prefix(scope)
                        .is_some_and(|rest| rest.starts_with('/'))),
            "Publication scope is empty"
        );
    }
    let baseline = baseline
        .map(|reference| git::Snapshot::open(&root, &reference).and_then(Version::committed))
        .transpose()?;
    let model = review::build(baseline.as_ref(), &target, include_record, publishing)?;
    Ok((root, model))
}

struct App {
    input: Input,
    root: PathBuf,
    token: String,
    model: Model,
    writable: bool,
    tag: Option<String>,
    changed: bool,
}
type Shared = Arc<Mutex<Option<App>>>;
type ApiError = (StatusCode, String);

#[derive(Serialize)]
struct View<'a> {
    token: &'a str,
    model: &'a Model,
    accepted: Vec<String>,
    writable: bool,
    tag: Option<&'a str>,
    base_trusted: bool,
    static_site: bool,
    changed: bool,
    tool_version: &'static str,
}

impl App {
    fn open(input: Input, readonly: bool) -> Result<Self> {
        let (root, model) = load(&input, None)?;
        let tag = model
            .target
            .as_deref()
            .filter(|target| project::trusted(&root, target))
            .map(|target| format!("claristruct/reviewed/{target}"));
        Ok(Self {
            input,
            root,
            model,
            token: nonce()?,
            writable: !readonly,
            tag,
            changed: false,
        })
    }

    fn has_changed(&self) -> Result<bool> {
        if self.input.worktree {
            let current = Version::working(&self.root)?;
            let record = current
                .files
                .get(project::RECORD)
                .and_then(|file| file.text.as_deref())
                .map(evidence::parse)
                .transpose()?
                .map(serde_json::to_value)
                .transpose()?;
            return Ok(
                current.fingerprint() != self.model.fingerprint || record != self.model.work_record
            );
        }
        let reference = self.input.target.as_deref().unwrap_or("HEAD");
        let head = git::Snapshot::open(&self.root, reference)?;
        Ok(Some(head.commit.as_str()) != self.model.target.as_deref())
    }

    fn view(&self) -> Result<Response> {
        let progress = review::progress(&self.root, &self.model.base)?;
        let base_trusted = self
            .model
            .base
            .as_ref()
            .is_none_or(|base| project::trusted(&self.root, base));
        Ok(Json(View {
            token: &self.token,
            model: &self.model,
            accepted: self
                .model
                .obligations
                .iter()
                .filter(|item| progress.accepted.contains(&item.id))
                .map(|item| item.id.clone())
                .collect(),
            writable: self.writable && !self.changed,
            tag: self.tag.as_deref(),
            base_trusted,
            static_site: false,
            changed: self.changed,
            tool_version: env!("CARGO_PKG_VERSION"),
        })
        .into_response())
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

async fn review_view(State(app): State<Shared>) -> Result<Response, ApiError> {
    work(app, |app| app.view()).await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Action {
    Mark {
        ids: Vec<String>,
        accepted: bool,
    },
    Finish {
        commit: String,
    },
    Inspect,
    Refresh,
    Open {
        target: String,
        #[serde(default)]
        worktree: bool,
    },
}

async fn review_action(
    State(app): State<Shared>,
    RoutePath(token): RoutePath<String>,
    Json(action): Json<Action>,
) -> Result<Response, ApiError> {
    work(app, move |app| {
        ensure!(token == app.token, "Stale review snapshot. Reload the page");
        if matches!(action, Action::Inspect) {
            app.changed = app.has_changed()?;
            return app.view();
        }
        if let Action::Open { target, worktree } = &action {
            ensure!(
                target.len() <= 160 && (!target.trim().is_empty() || *worktree),
                "Enter a target ref or select worktree"
            );
            let mut input = app.input.clone();
            input.worktree = *worktree;
            input.target = (!worktree).then_some(target.clone());
            *app = App::open(input, !app.writable)?;
            return app.view();
        }
        if matches!(action, Action::Refresh) {
            *app = App::open(app.input.clone(), !app.writable)?;
            return app.view();
        }
        ensure!(
            app.writable && app.tag.is_none() && !app.changed,
            "This review session is read-only. Refresh the snapshot before confirming"
        );
        let _lock = review::lock(&app.root)?;
        if app.input.worktree {
            ensure!(
                !app.has_changed()?,
                "Working snapshot changed. Refresh before confirming"
            );
        }
        let mut progress = review::progress(&app.root, &app.model.base)?;
        match action {
            Action::Mark { ids, accepted } => {
                ensure!(
                    !ids.is_empty()
                        && ids.iter().all(|id| app
                            .model
                            .obligations
                            .iter()
                            .any(|item| item.id == *id)),
                    "Unknown review obligation"
                );
                for id in ids {
                    if accepted {
                        progress.accepted.insert(id);
                    } else {
                        progress.accepted.remove(&id);
                    }
                }
                project::atomic_json(&review::progress_path(&app.root)?, &progress)?;
            }
            Action::Finish { commit } => {
                ensure!(
                    app.model.target.as_deref() == Some(&commit),
                    "Formal review must name the current committed target"
                );
                app.tag = Some(review::finalize(
                    &app.root,
                    &app.model,
                    &progress,
                    app.input.base.is_some(),
                )?);
            }
            Action::Open { .. } | Action::Inspect | Action::Refresh => unreachable!(),
        }
        app.view()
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
        || request.method() == Method::POST
            && origin != host.map(|host| format!("http://{host}")).as_deref()
    {
        return (
            StatusCode::FORBIDDEN,
            "Loopback same-origin request required",
        )
            .into_response();
    }
    let api = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(header::CONTENT_SECURITY_POLICY,"default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'".parse().unwrap());
    headers.insert("x-dns-prefetch-control", "off".parse().unwrap());
    if api {
        headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    }
    response
}

async fn serve(input: Input, port: u16, readonly: bool, assets: Option<PathBuf>) -> Result<()> {
    let app = App::open(input, readonly)?;
    let ui = frontend::Frontend::open(assets)?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| {
            format!("Cannot listen on port {port}. Choose another port or use --port 0")
        })?;
    let port = listener.local_addr()?.port();
    let routes = Router::new()
        .route("/api/review.json", get(review_view))
        .route("/api/review/{token}", post(review_action))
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

fn build(input: Input, output: &Path, scope: &str, assets: Option<PathBuf>) -> Result<()> {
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
        !parent.starts_with(root) && !output.exists(),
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
    let data = View {
        token: "",
        model: &model,
        accepted: vec![],
        writable: false,
        tag: None,
        base_trusted: false,
        static_site: true,
        changed: false,
        tool_version: env!("CARGO_PKG_VERSION"),
    };
    serde_json::to_writer(
        fs::File::create(temp.path().join("api/review.json"))?,
        &data,
    )?;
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
            let root = project::git_root(&project)?;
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
            let root = project::git_root(&project)?;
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
            read_only,
            assets,
        } => serve(input, port, read_only, assets).await,
        Command::Build {
            input,
            output,
            scope,
            assets,
        } => build(input, &output, &scope, assets),
        Command::Read {
            mut input,
            document,
            label,
            changes,
            json,
            no_record,
        } => {
            input.worktree |= input.target.is_none();
            let (root, model) = load(&input, None)?;
            let result = if let Some(key) = label.as_ref() {
                let range = model
                    .labels
                    .get(key)
                    .context("Unknown label. Use path.py#label")?;
                let file = model
                    .files
                    .iter()
                    .find(|file| file.path == range.path)
                    .and_then(|file| file.after.as_deref())
                    .context("Source unavailable")?;
                serde_json::json!({"range":range,"source":file.lines().skip(range.start-1).take(range.end-range.start+1).collect::<Vec<_>>().join("\n")})
            } else if let Some(path) = document.as_ref() {
                let foci = model
                    .foci
                    .iter()
                    .filter(|focus| focus.document.as_ref() == Some(path))
                    .collect::<Vec<_>>();
                ensure!(!foci.is_empty(), "Unknown document");
                serde_json::to_value(foci)?
            } else if changes {
                serde_json::to_value(&model.obligations)?
            } else {
                serde_json::json!({"title":model.title,"base":model.base,"target":model.target,"documents":model.foci.iter().filter_map(|focus| focus.document.as_ref()).collect::<std::collections::BTreeSet<_>>(),"files":model.files.iter().map(|file|&file.path).collect::<Vec<_>>(),"pending_obligations":model.obligations.len(),"diagnostics":model.diagnostics})
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if let Some(path) = document.as_ref() {
                println!(
                    "{}",
                    model
                        .foci
                        .iter()
                        .filter(|f| f.document.as_ref() == Some(path))
                        .map(|f| f.markdown.as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n")
                );
            } else if label.is_some() {
                println!(
                    "```python\n{}\n```",
                    result["source"].as_str().unwrap_or_default()
                );
            } else if changes {
                for item in &model.obligations {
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
                    model.base.as_deref().unwrap_or("first review"),
                    model.target.as_deref().unwrap_or("worktree")
                );
                for name in result["documents"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|item| item.as_str())
                {
                    println!("- {name}");
                }
            }
            if !no_record {
                evidence::record(
                    &root,
                    &model,
                    "read",
                    document
                        .as_deref()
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
            no_record,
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
            if !no_record {
                evidence::record(&root, &model, "check", "project", None)?;
            }
            ensure!(
                model.diagnostics.iter().all(|item| item.level != "error"),
                "Integrity checks reported errors"
            );
            Ok(())
        }
        Command::SelfCheck {
            mut input,
            submit,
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
                    &root,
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
                if !no_record {
                    evidence::record(&root, &model, "self-check", "tasks", None)?;
                }
            }
            Ok(())
        }
        Command::Status { input } => {
            let (root, model) = load(&input, None)?;
            let progress = review::progress(&root, &model.base)?;
            let pending = model
                .obligations
                .iter()
                .filter(|item| !progress.accepted.contains(&item.id))
                .count();
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"base":model.base,"target":model.target,"fingerprint":model.fingerprint,"pending":pending,"target_reviewed":model.target.as_deref().is_some_and(|target| project::trusted(&root,target)),"work_record":model.work_record})
                )?
            );
            Ok(())
        }
    }
}
