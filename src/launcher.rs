use crate::{ApiError, Input, build, error, frontend::Frontend, guard, nonce, project, setup};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Path as RoutePath, State},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::{net::Ipv4Addr, path::PathBuf, sync::Arc};
use tokio::sync::watch;
use tower_http::services::ServeDir;

#[derive(Clone)]
struct Launcher {
    token: String,
    directory: Arc<tempfile::TempDir>,
    assets: Option<PathBuf>,
    exit: watch::Sender<bool>,
}

#[derive(Serialize)]
struct Home {
    token: String,
    recent: Vec<PathBuf>,
    picker: bool,
}

async fn home(State(app): State<Launcher>) -> Json<Home> {
    Json(Home {
        token: app.token,
        recent: setup::preferences()
            .map(|settings| settings.recent)
            .unwrap_or_default(),
        picker: setup::picker_available(),
    })
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Action {
    Build {
        path: PathBuf,
        target: Option<String>,
        bases: Vec<String>,
    },
    References {
        path: PathBuf,
    },
    Pick,
    Exit,
}

async fn action(
    State(app): State<Launcher>,
    RoutePath(token): RoutePath<String>,
    Json(action): Json<Action>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if token != app.token {
        return Err(error("Stale launcher session"));
    }
    tokio::task::spawn_blocking(move || -> Result<_> {
        let result = match action {
            Action::Build {
                path,
                target,
                bases,
            } => {
                ensure!(
                    path.is_absolute() && bases.len() <= 32,
                    "Enter an absolute workspace path and at most 32 comparison bases"
                );
                let id = nonce()?;
                let out = app.directory.path().join(&id);
                let mut bases = bases.into_iter();
                build(
                    Input {
                        project: path.clone(),
                        target,
                        base: bases.next(),
                    },
                    &out,
                    ".",
                    app.assets.clone(),
                    true,
                    &bases.collect::<Vec<_>>(),
                )?;
                let _ = setup::remember(&path, true);
                serde_json::json!({"url": format!("./reading/{id}/")})
            }
            Action::References { path } => {
                ensure!(path.is_absolute(), "Enter an absolute workspace path");
                serde_json::to_value(project::references(&project::git_root(&path)?)?)?
            }
            Action::Pick => serde_json::json!({"path": setup::pick()?}),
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
    let preferences = setup::preferences().unwrap_or_default();
    let port = port.unwrap_or(preferences.port);
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| {
            format!("Cannot listen on port {port}. Use launcher --port 0 for a free port")
        })?;
    let port = listener.local_addr()?.port();
    let (exit, mut shutdown) = watch::channel(false);
    let directory = Arc::new(tempfile::tempdir()?);
    let app = Launcher {
        token: nonce()?,
        directory: directory.clone(),
        assets,
        exit,
    };
    let routes = Router::new()
        .route("/api/launcher.json", get(home))
        .route("/api/launcher/{token}", post(action))
        .nest_service("/reading", ServeDir::new(directory.path()))
        .with_state(app);
    let url = format!("http://127.0.0.1:{port}/");
    println!("{url}");
    if preferences.browser && !no_browser {
        tokio::task::spawn_blocking(move || {
            if open::that(url).is_err() {
                eprintln!("Open the printed URL manually.");
            }
        });
    }
    axum::serve(
        listener,
        ui.serve(routes)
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
