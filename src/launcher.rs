use crate::{
    ApiError, App, Input, Shared, error, frontend::Frontend, guard, mdx_frame, nonce, project,
    reader_action, reader_view, setup,
};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Path as RoutePath, State},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::{
    net::Ipv4Addr,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

#[derive(Clone)]
struct Launcher {
    reader: Shared,
    token: Arc<Mutex<String>>,
    exit: watch::Sender<bool>,
    assets: Option<PathBuf>,
}

#[derive(Serialize)]
struct Home {
    token: String,
    project: Option<PathBuf>,
    recent: Vec<PathBuf>,
    warning: Option<String>,
    picker: bool,
}

impl Launcher {
    fn home(&self, token: String) -> Result<Home> {
        let active = self
            .reader
            .lock()
            .map_err(|_| anyhow::anyhow!("Reading session is unavailable"))?;
        let (recent, warning) = match setup::preferences() {
            Ok(settings) => (settings.recent, None),
            Err(error) => (vec![], Some(error.to_string())),
        };
        Ok(Home {
            token,
            project: active.as_ref().map(|app| app.root.clone()),
            recent,
            warning,
            picker: setup::picker_available(),
        })
    }
}

async fn home(State(app): State<Launcher>) -> Result<Json<Home>, ApiError> {
    let token = app.token.lock().map_err(error)?.clone();
    app.home(token).map(Json).map_err(error)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Action {
    Select {
        path: PathBuf,
    },
    Forget {
        path: PathBuf,
    },
    Pick,
    Doctor {
        project: bool,
    },
    Guide {
        agent: bool,
    },
    Plan {
        operation: String,
        agent: bool,
    },
    Apply {
        operation: String,
        agent: bool,
        approval: String,
    },
    Exit,
}

async fn action(
    State(app): State<Launcher>,
    RoutePath(token): RoutePath<String>,
    Json(action): Json<Action>,
) -> Result<Json<serde_json::Value>, ApiError> {
    tokio::task::spawn_blocking(move || -> Result<_> {
        let mut lease = app
            .token
            .lock()
            .map_err(|_| anyhow::anyhow!("Launcher session is unavailable"))?;
        ensure!(
            *lease == token,
            "Stale launcher session. Reload the homepage"
        );
        let current = || -> Result<PathBuf> {
            app.reader
                .lock()
                .map_err(|_| anyhow::anyhow!("Reading session is unavailable"))?
                .as_ref()
                .map(|project| project.root.join(&project.model.workspace_prefix))
                .context("Open a repository first")
        };
        let result = match action {
            Action::Select { path } => {
                ensure!(
                    path.is_absolute(),
                    "Enter an absolute path to the repository"
                );
                let root = path.canonicalize()?;
                project::git_root(&root)?;
                let reader = App::open(Input {
                    project: root.clone(),
                    base: None,
                    target: None,
                    worktree: true,
                })?;
                let warning = setup::remember(&root, true).err().map(|e| e.to_string());
                *app.reader
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Reading session is unavailable"))? = Some(reader);
                *lease = nonce()?;
                let mut home = app.home(lease.clone())?;
                if warning.is_some() {
                    home.warning = warning;
                }
                serde_json::to_value(home)?
            }
            Action::Forget { path } => {
                setup::remember(&path, false)?;
                serde_json::to_value(app.home(lease.clone())?)?
            }
            Action::Pick => serde_json::json!({"path":setup::pick()?}),
            Action::Doctor { project } => {
                let path = if project { Some(current()?) } else { None };
                serde_json::to_value(setup::doctor(path.as_deref(), app.assets.clone()))?
            }
            Action::Guide { agent } => {
                serde_json::json!({"text": if agent {setup::GUIDE} else {setup::USER_GUIDE}})
            }
            Action::Plan { operation, agent } => {
                serde_json::to_value(setup::plan(&current()?, &operation, agent)?)?
            }
            Action::Apply {
                operation,
                agent,
                approval,
            } => {
                setup::apply(&current()?, &operation, agent, &approval)?;
                serde_json::json!({"applied":true})
            }
            Action::Exit => {
                let _ = app.exit.send(true);
                serde_json::json!({"stopping":true})
            }
        };
        Ok(Json(result))
    })
    .await
    .map_err(error)?
    .map_err(|e| error(format!("{e:#}")))
}

pub async fn run(port: Option<u16>, no_browser: bool, assets: Option<PathBuf>) -> Result<()> {
    let ui = Frontend::open(assets.clone())?;
    let preferences = setup::preferences().unwrap_or_else(|error| {
        eprintln!("Settings warning: {error}");
        setup::Preferences::default()
    });
    let port = port.unwrap_or(preferences.port);
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| {
            format!("Cannot listen on port {port}. Use launcher --port 0 for a free port")
        })?;
    let port = listener.local_addr()?.port();
    let (exit, mut shutdown) = watch::channel(false);
    let reader: Shared = Arc::new(Mutex::new(None));
    let app = Launcher {
        reader: reader.clone(),
        token: Arc::new(Mutex::new(nonce()?)),
        exit,
        assets,
    };
    let launch_routes = Router::new()
        .route("/api/launcher.json", get(home))
        .route("/api/launcher/{token}", post(action))
        .with_state(app);
    let reader_routes = Router::new()
        .route("/api/reader.json", get(reader_view))
        .route("/api/mdx-frame/{side}/{fingerprint}/{key}", get(mdx_frame))
        .route("/api/reader/{token}", post(reader_action))
        .with_state(reader);
    let url = format!("http://127.0.0.1:{port}/");
    println!("{url}");
    if preferences.browser && !no_browser {
        let launch_url = url.clone();
        tokio::task::spawn_blocking(move || {
            if open::that(launch_url).is_err() {
                eprintln!("Could not launch the default browser. Open the printed URL manually.");
            }
        });
    }
    axum::serve(
        listener,
        ui.serve(launch_routes.merge(reader_routes))
            .layer(axum::middleware::from_fn(move |request, next| {
                guard(request, next, port)
            })),
    )
    .with_graceful_shutdown(async move {
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = shutdown.changed() => {} }
    })
    .await?;
    Ok(())
}
