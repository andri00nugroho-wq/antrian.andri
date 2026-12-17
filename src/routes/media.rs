use axum::{
    extract::{Multipart, Path, State},
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::{BranchScope, SuperadminUser},
    error::AppError,
    models::MediaAssetRow,
    routes::common::{json_created, with_header},
    services::{
        media::{is_valid_media_filename, media_directory, save_uploaded_media_bytes},
        s3::presign_s3_get_url,
    },
    state::AppState,
};

async fn extract_video(multipart: &mut Multipart) -> Result<(String, Option<String>, Vec<u8>), AppError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| AppError::bad_request("Format upload tidak valid"))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let filename = field.file_name().unwrap_or("upload").to_string();
        let content_type = field.content_type().map(|s| s.to_string());
        let data = field
            .bytes()
            .await
            .map_err(|_| AppError::bad_request("Gagal membaca file upload"))?
            .to_vec();
        return Ok((filename, content_type, data));
    }
    Err(AppError::unprocessable("File video wajib diunggah"))
}

pub async fn upload_admin_media(
    State(state): State<AppState>,
    scope: BranchScope,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    let (filename, content_type, data) = extract_video(&mut multipart).await?;
    let branch_id = if scope.user.is_superadmin() {
        None
    } else {
        Some(scope.branch.id)
    };
    let value = save_uploaded_media_bytes(
        &state,
        &filename,
        content_type.as_deref(),
        data,
        &scope.user,
        branch_id,
    )
    .await?;
    Ok(json_created(value))
}

pub async fn upload_superadmin_media(
    State(state): State<AppState>,
    SuperadminUser(user): SuperadminUser,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    let (filename, content_type, data) = extract_video(&mut multipart).await?;
    let value = save_uploaded_media_bytes(
        &state,
        &filename,
        content_type.as_deref(),
        data,
        &user,
        None,
    )
    .await?;
    Ok(json_created(value))
}

pub async fn serve_media(
    State(state): State<AppState>,
    Path(filename): Path<String>,
    uri: Uri,
) -> Result<Response, AppError> {
    if !is_valid_media_filename(&filename) {
        return Err(AppError::not_found("Media tidak ditemukan"));
    }
    let asset: Option<MediaAssetRow> = sqlx::query_as("SELECT * FROM media_assets WHERE filename = $1")
        .bind(&filename)
        .fetch_optional(&state.pool)
        .await?;
    let Some(asset) = asset else {
        return Err(AppError::not_found("Media tidak ditemukan"));
    };
    let playback = asset
        .playback_filename
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| asset.filename.clone());
    let q: std::collections::HashMap<String, String> =
        serde_urlencoded::from_str(uri.query().unwrap_or("")).unwrap_or_default();
    let version_ok = q.get("v").map(|v| v == &playback).unwrap_or(false);
    let immutable = asset.transcode_status == "ready" && version_ok;
    let cache_control = if immutable {
        "public, max-age=31536000, immutable"
    } else {
        "private, no-store"
    };
    let directory = media_directory(&state)?;
    let path = directory.join(&playback);
    if let Ok(data) = tokio::fs::read(&path).await {
        let mut resp = (StatusCode::OK, data).into_response();
        let ct = if let Ok(v) = header::HeaderValue::from_str(&asset.content_type) {
            v
        } else {
            header::HeaderValue::from_static("application/octet-stream")
        };
        resp.headers_mut().insert(header::CONTENT_TYPE, ct);
        resp.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static(cache_control));
        return Ok(resp);
    }
    if state.config.s3_enabled() {
        let url = presign_s3_get_url(&state.config, &playback, None)
            .map_err(|e| AppError::internal(e.0))?;
        let mut resp = StatusCode::TEMPORARY_REDIRECT.into_response();
        if let Ok(v) = header::HeaderValue::from_str(&url) {
            resp.headers_mut().insert(header::LOCATION, v);
        }
        resp.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("private, no-store"));
        return Ok(resp);
    }
    Err(AppError::not_found("Media tidak ditemukan"))
}

pub async fn _unused(_: &Value) {
    let _ = json!({});
    let _ = with_header;
    let _ = Uuid::nil();
}
