use axum::{
    extract::Path,
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use include_dir::{Dir, include_dir};

pub mod components;
pub mod icons;
pub mod layout;
pub mod pages;

static STATIC_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/static");

pub fn asset_response(path: &str, immutable: bool) -> Response {
    let clean = path.trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") || clean.contains('\\') {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(file) = STATIC_DIR.get_file(clean) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = mime_guess::from_path(file.path()).first_or_octet_stream();
    let cache = if immutable {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600, stale-while-revalidate=86400"
    };
    let mut resp = file.contents().to_vec().into_response();
    let headers = resp.headers_mut();
    if let Ok(ct) = header::HeaderValue::from_str(mime.as_ref()) {
        headers.insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cc) = header::HeaderValue::from_str(cache) {
        headers.insert(header::CACHE_CONTROL, cc);
    }
    resp
}

pub async fn serve_static(Path(path): Path<String>) -> Response {
    let full = format!("_next/static/{path}");
    asset_response(&full, true)
}

pub async fn serve_asset_path(Path(path): Path<String>) -> Response {
    asset_response(&path, false)
}

pub async fn serve_root_asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let immutable = path.ends_with(".ico") || path.starts_with("logo-rei");
    asset_response(path, immutable)
}
