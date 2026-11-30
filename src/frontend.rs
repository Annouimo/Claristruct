use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    extract::Request,
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tower_http::services::ServeDir;

const EMBEDDED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/frontend_assets.rs"));

pub enum Frontend {
    Embedded,
    Directory(PathBuf),
}

impl Frontend {
    pub fn open(path: Option<PathBuf>) -> Result<Self> {
        if path.is_none() && !EMBEDDED.is_empty() {
            return Ok(Self::Embedded);
        }
        let directory = path.unwrap_or_else(|| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/frontend/dist"))
        });
        ensure!(
            directory.join("index.html").is_file(),
            "Missing frontend at {}. Run npm --prefix frontend ci and npm --prefix frontend run build",
            directory.display()
        );
        Ok(Self::Directory(directory))
    }

    pub fn serve<S: Clone + Send + Sync + 'static>(self, router: Router<S>) -> Router<S> {
        match self {
            Self::Embedded => router.fallback(embedded),
            Self::Directory(directory) => router.fallback_service(ServeDir::new(directory)),
        }
    }

    pub fn copy_to(&self, to: &Path) -> Result<()> {
        match self {
            Self::Embedded => {
                for (name, data) in EMBEDDED {
                    let file = to.join(name);
                    fs::create_dir_all(file.parent().context("Missing asset parent")?)?;
                    fs::write(file, data)?;
                }
            }
            Self::Directory(from) => {
                fs::copy(from.join("index.html"), to.join("index.html"))?;
                let out = to.join("assets");
                fs::create_dir(&out)?;
                for file in fs::read_dir(from.join("assets"))? {
                    let file = file?;
                    ensure!(
                        file.file_type()?.is_file(),
                        "Unexpected non-file front-end asset"
                    );
                    fs::copy(file.path(), out.join(file.file_name()))?;
                }
            }
        }
        Ok(())
    }
}

async fn embedded(request: Request) -> Response {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let name = request.uri().path().strip_prefix('/').unwrap_or("");
    let name = if name.is_empty() { "index.html" } else { name };
    let Some((_, bytes)) = EMBEDDED.iter().find(|(path, _)| *path == name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        _ => "application/octet-stream",
    };
    let content: &[u8] = if request.method() == Method::HEAD {
        &[]
    } else {
        bytes
    };
    ([(header::CONTENT_TYPE, mime)], content).into_response()
}
