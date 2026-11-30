mod export;
mod frontend;
mod git;
mod model;
mod python;
mod reading;
mod version;

use anyhow::{Context, Result};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use clap::{Args, Parser, Subcommand};
use frontend::Frontend;
use git::{Entry, Snapshot};
use model::{Action, ApiResult, Space};
use reading::Store;
use std::{
    net::Ipv4Addr,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Parser)]
#[command(about = "Explore and review committed Git knowledge")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Input {
    #[arg(long, default_value = ".")]
    project: PathBuf,
    #[arg(long, default_value = "HEAD")]
    r#ref: String,
    #[arg(long)]
    assets: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    Server {
        #[command(flatten)]
        input: Input,
        #[arg(long, default_value_t = 4173)]
        port: u16,
        #[arg(long)]
        read_only: bool,
    },
    Build {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        base: Option<String>,
    },
}

struct App {
    space: Mutex<Space>,
    store: Store,
}

type Shared = Arc<App>;

fn internal(error: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}

async fn work<T: Send + 'static>(
    app: Shared,
    token: Option<String>,
    f: impl FnOnce(&mut Space, &Store) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(move || {
        let mut space = app.space.lock().map_err(internal)?;
        if token.as_ref().is_some_and(|token| token != &space.token) {
            return Err((
                StatusCode::CONFLICT,
                "This page belongs to an older snapshot. Reopen or refresh it.".into(),
            ));
        }
        f(&mut space, &app.store)
    })
    .await
    .map_err(internal)?
}

fn manifest(space: &Space, store: &Store) -> ApiResult<Response> {
    // Invalid private state must not be silently replaced by an empty record.
    let progress = store.progress().map_err(internal)?;
    Ok(Json(space.manifest(Some(space.review(store, &progress)), None)).into_response())
}

async fn overview(State(app): State<Shared>) -> ApiResult<Response> {
    work(app, None, |space, store| manifest(space, store)).await
}

fn entry<'a>(space: &'a Space, side: &str, id: usize) -> ApiResult<(&'a Snapshot, &'a Entry)> {
    let snapshot = space
        .version(side)
        .ok_or((StatusCode::NOT_FOUND, "Unknown version".into()))?;
    let entry = snapshot
        .entries
        .get(id)
        .ok_or((StatusCode::NOT_FOUND, "Unknown entry in this commit".into()))?;
    Ok((snapshot, entry))
}

async fn raw(
    State(app): State<Shared>,
    Path((token, side, id)): Path<(String, String, usize)>,
) -> ApiResult<Response> {
    work(app, Some(token), move |space, _| {
        let (snapshot, entry) = entry(space, &side, id)?;
        let bytes = model::raw_blob(snapshot, entry)?;
        let kind = model::content_kind(entry, &bytes);
        let mime = if kind == "binary" {
            "application/octet-stream"
        } else {
            "text/plain; charset=utf-8"
        };
        let mut response = ([(header::CONTENT_TYPE, mime)], bytes).into_response();
        if kind == "binary" {
            response
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, "attachment".parse().unwrap());
        }
        Ok(response)
    })
    .await
}

async fn structure(
    State(app): State<Shared>,
    Path((token, side, id)): Path<(String, String, usize)>,
) -> ApiResult<Response> {
    work(app, Some(token), move |space, _| {
        let (snapshot, entry) = entry(space, &side, id)?;
        Ok(
            Json(model::structure(snapshot, entry).map_err(|error| error.to_string()))
                .into_response(),
        )
    })
    .await
}

async fn diff(
    State(app): State<Shared>,
    Path((token, id)): Path<(String, usize)>,
) -> ApiResult<Json<String>> {
    work(app, Some(token), move |space, _| {
        let change = space
            .changes
            .get(id)
            .ok_or((StatusCode::NOT_FOUND, "Unknown change".into()))?;
        let old = space
            .base
            .as_ref()
            .ok_or((StatusCode::NOT_FOUND, "No baseline".into()))?;
        version::patch(old, &space.target, change)
            .map(Json)
            .map_err(internal)
    })
    .await
}

async fn action(
    State(app): State<Shared>,
    Path(token): Path<String>,
    Json(action): Json<Action>,
) -> ApiResult<Response> {
    work(app, Some(token), move |space, store| {
        space
            .apply(store, action)
            .map_err(|error| (StatusCode::CONFLICT, format!("{error:#}")))?;
        manifest(space, store)
    })
    .await
}

async fn guard(request: Request, next: Next, port: u16) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    let valid_host = ["127.0.0.1", "localhost"].iter().any(|name| {
        host == Some(format!("{name}:{port}").as_str()) || (port == 80 && host == Some(*name))
    });
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    let expected_origin = host.map(|host| format!("http://{host}"));
    if !valid_host
        || request
            .headers()
            .get("sec-fetch-site")
            .is_some_and(|v| v == "cross-site")
        || (request.method() == Method::POST && origin != expected_origin.as_deref())
    {
        return (
            StatusCode::FORBIDDEN,
            "Expected a same-origin loopback request",
        )
            .into_response();
    }
    let api = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(header::CONTENT_SECURITY_POLICY, if api {
        "default-src 'none'; sandbox; frame-ancestors 'none'"
    } else {
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    }.parse().unwrap());
    headers.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    headers.insert("x-dns-prefetch-control", "off".parse().unwrap());
    headers.insert(
        "cross-origin-resource-policy",
        "same-origin".parse().unwrap(),
    );
    if api {
        headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    }
    response
}

async fn server(input: Input, port: u16, read_only: bool) -> Result<()> {
    let target = Snapshot::open(&input.project, &input.r#ref)?;
    let store = Store::open(&target, read_only)?;
    let space = Space::open(target, store.baseline())?;
    let ui = Frontend::open(input.assets)?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .context("Cannot bind loopback server")?;
    let port = listener.local_addr()?.port();
    println!(
        "{} @ {}\nhttp://127.0.0.1:{port}/",
        space.target.project, space.target.commit
    );
    let app = Router::new()
        .route("/api/snapshot.json", get(overview))
        .route(
            "/api/session/{token}/{side}/blob/{id}/content.bin",
            get(raw),
        )
        .route(
            "/api/session/{token}/{side}/structure/{id}/index.json",
            get(structure),
        )
        .route("/api/session/{token}/diff/{id}/patch.json", get(diff))
        .route("/api/session/{token}/action", post(action))
        .with_state(Arc::new(App {
            space: Mutex::new(space),
            store,
        }));
    let app = ui
        .serve(app)
        .layer(middleware::from_fn(move |request, next| {
            guard(request, next, port)
        }));
    axum::serve(listener, app).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Server {
            input,
            port,
            read_only,
        } => server(input, port, read_only).await,
        Command::Build {
            input,
            output,
            scope,
            base,
        } => {
            let target = Snapshot::open(&input.project, &input.r#ref)?;
            let base = base
                .map(|reference| Snapshot::open(&target.root, &reference))
                .transpose()?;
            export::build(
                target,
                base,
                &scope,
                &output,
                &Frontend::open(input.assets)?,
            )
        }
    }
}
