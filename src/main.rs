mod git;
mod python;

use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use clap::{Parser, Subcommand};
use git::{Entry, Snapshot};
use serde::Serialize;
use std::{net::Ipv4Addr, path::PathBuf, sync::Arc};
use tower_http::services::ServeDir;

#[derive(Parser)]
#[command(about = "Explore a committed Git snapshot")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Server {
        #[arg(long, default_value = ".")]
        project: PathBuf,
        #[arg(long, default_value = "HEAD")]
        r#ref: String,
        #[arg(long, default_value_t = 4173)]
        port: u16,
        #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/frontend/dist"))]
        assets: PathBuf,
    },
}

type Shared = Arc<Snapshot>;
type ApiResult<T> = std::result::Result<T, (StatusCode, String)>;

#[derive(Serialize)]
struct Overview<'a> {
    project: &'a str,
    commit: &'a str,
    entries: &'a [Entry],
}

async fn overview(State(snapshot): State<Shared>) -> Response {
    Json(Overview {
        project: &snapshot.project,
        commit: &snapshot.commit,
        entries: &snapshot.entries,
    })
    .into_response()
}

fn entry(snapshot: &Snapshot, id: usize) -> ApiResult<&Entry> {
    snapshot.entries.get(id).ok_or((
        StatusCode::NOT_FOUND,
        "Entry does not belong to this commit".into(),
    ))
}

async fn read_task<T: Send + 'static>(
    work: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(work).await.map_err(internal)?
}

fn internal(error: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}

fn content_kind(entry: &Entry, bytes: &[u8]) -> &'static str {
    if bytes.contains(&0) || std::str::from_utf8(bytes).is_err() {
        "binary"
    } else if entry.kind == "symlink" {
        "symlink"
    } else if bytes.starts_with(b"version https://git-lfs.github.com/spec/v1\n") {
        "lfs"
    } else {
        "text"
    }
}

fn raw_blob(snapshot: &Snapshot, entry: &Entry) -> ApiResult<Vec<u8>> {
    if !matches!(entry.kind, "file" | "symlink") {
        return Err((
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("{} entries have no readable blob", entry.kind),
        ));
    }
    if entry.size.is_some_and(|size| size > git::MAX_BLOB) {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "Blob exceeds the 2 MiB reading limit".into(),
        ));
    }
    snapshot
        .read(entry)
        .map_err(|error| (StatusCode::UNPROCESSABLE_ENTITY, error.to_string()))
}

async fn raw(State(snapshot): State<Shared>, Path(id): Path<usize>) -> ApiResult<Response> {
    read_task(move || {
        let entry = entry(&snapshot, id)?;
        let bytes = raw_blob(&snapshot, entry)?;
        let kind = content_kind(entry, &bytes);
        let mut response = (
            [
                (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
                (header::HeaderName::from_static("x-blob-kind"), kind),
            ],
            bytes,
        )
            .into_response();
        if kind == "binary" {
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                "application/octet-stream".parse().unwrap(),
            );
            response
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, "attachment".parse().unwrap());
        }
        Ok(response)
    })
    .await
}

fn resolve(
    snapshot: &Snapshot,
    source: &Entry,
    module: &str,
    name: Option<&str>,
) -> Option<python::Target> {
    if !source.valid_path {
        return None;
    }
    let module_name = module.trim_start_matches('.');
    let levels = module.len() - module_name.len();
    let relative_path = module_name.replace('.', "/");
    let mut directory = source
        .path
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory);
    let prefixes = if levels == 0 {
        std::iter::successors(Some(directory), |path| {
            (!path.is_empty()).then(|| path.rsplit_once('/').map_or("", |(parent, _)| parent))
        })
        .collect::<Vec<_>>()
    } else {
        // A dot denotes the current package and each additional dot goes up one.
        for _ in 1..levels {
            directory = directory.rsplit_once('/')?.0;
        }
        if directory.is_empty() {
            return None;
        }
        vec![directory]
    };
    let mut target = None;
    for prefix in prefixes {
        let base = match (prefix, relative_path.as_str()) {
            ("", path) => path.to_owned(),
            (prefix, "") => prefix.to_owned(),
            (prefix, path) => format!("{prefix}/{path}"),
        };
        let module_file = (!module_name.is_empty())
            .then(|| snapshot.file_id(&format!("{base}.py")))
            .flatten();
        let package_file = snapshot.file_id(&format!("{base}/__init__.py"));
        for file in [module_file, package_file].into_iter().flatten() {
            if target.replace(file).is_some() {
                return None;
            }
        }
    }
    Some(python::Target {
        file: target?,
        name: name.map(str::to_owned),
    })
}

async fn structure(
    State(snapshot): State<Shared>,
    Path(id): Path<usize>,
) -> ApiResult<Json<python::Structure>> {
    read_task(move || {
        let entry = entry(&snapshot, id)?;
        if entry.kind != "file" || !entry.name.ends_with(".py") {
            return Err((
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "Entry is not a Python source file".into(),
            ));
        }
        let bytes = raw_blob(&snapshot, entry)?;
        if content_kind(entry, &bytes) != "text" {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "Python structure requires a UTF-8 source blob".into(),
            ));
        }
        let source = std::str::from_utf8(&bytes).map_err(internal)?;
        python::extract(source, |module, name| {
            resolve(&snapshot, entry, module, name)
        })
        .map(Json)
        .map_err(internal)
    })
    .await
}

async fn guard(request: Request, next: Next, port: u16) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    if !["127.0.0.1", "localhost"].iter().any(|name| {
        host == Some(format!("{name}:{port}").as_str()) || (port == 80 && host == Some(*name))
    }) || request
        .headers()
        .get("sec-fetch-site")
        .is_some_and(|value| value == "cross-site")
    {
        return (
            StatusCode::FORBIDDEN,
            "Expected a same-site loopback request",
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
    headers.insert(
        "cross-origin-resource-policy",
        "same-origin".parse().unwrap(),
    );
    response
}

#[tokio::main]
async fn main() -> Result<()> {
    let Command::Server {
        project,
        r#ref,
        port,
        assets,
    } = Cli::parse().command;
    let snapshot = Arc::new(Snapshot::open(&project, &r#ref)?);
    ensure!(
        assets.join("index.html").is_file(),
        "Frontend build missing at {}. Run npm ci and npm run build in frontend/",
        assets.display()
    );
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .context("Cannot bind loopback server")?;
    let port = listener.local_addr()?.port();
    let app = Router::new()
        .route("/api/snapshot", get(overview))
        .route("/api/blob/{id}", get(raw))
        .route("/api/structure/{id}", get(structure))
        .fallback_service(ServeDir::new(assets))
        .with_state(snapshot.clone())
        .layer(middleware::from_fn(move |request, next| {
            guard(request, next, port)
        }));
    println!(
        "{} @ {}\nhttp://127.0.0.1:{port}/",
        snapshot.project, snapshot.commit
    );
    axum::serve(listener, app).await?;
    Ok(())
}
