use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::{
    auth::CurrentUser,
    error::AppError,
    services::{
        activity::record_activity,
        s3::{delete_s3_object, upload_file_to_s3},
    },
    state::AppState,
};

pub fn media_directory(state: &AppState) -> Result<PathBuf, AppError> {
    let path = state.config.media_directory();
    std::fs::create_dir_all(&path).map_err(|e| AppError::internal(format!("Gagal menyiapkan direktori media: {e}")))?;
    std::fs::canonicalize(&path).or(Ok::<PathBuf, AppError>(path))
}

pub fn media_type_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        ".mp4" => Some("video/mp4"),
        ".webm" => Some("video/webm"),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn media_ext_for_content_type(ct: &str) -> Option<&'static str> {
    match ct {
        "video/mp4" => Some(".mp4"),
        "video/webm" => Some(".webm"),
        _ => None,
    }
}

pub fn valid_media_signature(ext: &str, prefix: &[u8]) -> bool {
    if ext == ".mp4" {
        prefix.len() >= 12 && &prefix[4..8] == b"ftyp"
    } else {
        prefix.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
    }
}

pub fn is_valid_media_filename(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    stem.len() == 32
        && stem.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        && (ext == "mp4" || ext == "webm")
}

#[allow(dead_code)]
fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
                || o[0] >= 240
        }
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg0 & 0xffc0) == 0xfe80
                || (seg0 & 0xfe00) == 0xfc00
        }
    }
}

#[allow(dead_code)]
async fn ensure_safe_external_url(raw: &str) -> Result<(String, String), AppError> {
    let parsed = url::Url::parse(raw).map_err(|_| {
        AppError::unprocessable("URL video eksternal harus menggunakan HTTPS yang valid")
    })?;
    let hostname = parsed.host_str().unwrap_or("").trim().to_string();
    if parsed.scheme() != "https" || hostname.is_empty() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::unprocessable(
            "URL video eksternal harus menggunakan HTTPS yang valid",
        ));
    }
    let ips: Vec<IpAddr> = if let Ok(ip) = hostname.parse::<IpAddr>() {
        vec![ip]
    } else {
        let port = parsed.port().unwrap_or(443);
        let infos = tokio::net::lookup_host((hostname.as_str(), port))
            .await
            .map_err(|_| AppError::unprocessable("Host URL video eksternal tidak dapat diresolusi"))?;
        infos.map(|s| s.ip()).collect()
    };
    if ips.is_empty() || ips.iter().any(|ip| is_blocked_ip(*ip)) {
        return Err(AppError::unprocessable(
            "URL video eksternal mengarah ke alamat jaringan yang tidak diizinkan",
        ));
    }
    let path_ext = Path::new(parsed.path())
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_lowercase()))
        .unwrap_or_default();
    let ext = if media_type_for_ext(&path_ext).is_some() { path_ext } else { String::new() };
    Ok((raw.to_string(), ext))
}

async fn insert_media_asset(
    state: &AppState,
    filename: &str,
    branch_id: Option<Uuid>,
    uploaded_by: Option<Uuid>,
    content_type: &str,
    size_bytes: usize,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO media_assets (filename, playback_filename, branch_id, uploaded_by, content_type, size_bytes, transcode_status, created_at) VALUES ($1,$1,$2,$3,$4,$5,'ready',$6)",
    )
    .bind(filename)
    .bind(branch_id)
    .bind(uploaded_by)
    .bind(content_type)
    .bind(size_bytes.min(i32::MAX as usize) as i32)
    .bind(crate::util::now())
    .execute(&state.pool)
    .await?;
    Ok(())
}

#[allow(dead_code)]
pub async fn ingest_external_media_url(
    state: &AppState,
    url: &str,
    actor: &CurrentUser,
    branch_id: Option<Uuid>,
) -> Result<String, AppError> {
    let mut current_url = url.trim().to_string();
    let max_bytes = state.config.media_max_bytes;
    let directory = media_directory(state)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::internal(format!("Gagal menyiapkan HTTP client: {e}")))?;
    let mut temporary_path: Option<PathBuf> = None;
    let mut final_extension = String::new();
    let mut size: usize = 0;
    let mut prefix: Vec<u8> = Vec::new();

    let result: Result<String, AppError> = async {
        let mut done = false;
        for _ in 0..4 {
            let (safe_url, path_ext) = ensure_safe_external_url(&current_url).await?;
            let mut resp = client
                .get(&safe_url)
                .send()
                .await
                .map_err(|e| AppError::unprocessable(format!("Gagal mengunduh video dari URL eksternal ({e})")))?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let location = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                if location.is_empty() {
                    return Err(AppError::unprocessable("Redirect URL video eksternal tidak valid"));
                }
                current_url = location;
                continue;
            }
            if status >= 400 {
                return Err(AppError::unprocessable(format!(
                    "Gagal mengunduh video dari URL eksternal (HTTP {status})"
                )));
            }
            let content_type = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let ct_ext = media_ext_for_content_type(&content_type).unwrap_or("");
            final_extension = if !ct_ext.is_empty() { ct_ext.to_string() } else { path_ext.clone() };
            if media_type_for_ext(&final_extension).is_none() {
                return Err(AppError::unprocessable(
                    "URL eksternal harus mengarah ke file video MP4 atau WebM",
                ));
            }
            if let Some(cl) = resp.headers().get("content-length").and_then(|v| v.to_str().ok()) {
                if let Ok(n) = cl.trim().parse::<usize>() {
                    if n > max_bytes {
                        return Err(AppError::payload_too_large("Ukuran video eksternal melebihi batas"));
                    }
                }
            }
            let tmp_name = format!("ingest-{}.part", Uuid::new_v4().simple());
            let tmp_path = directory.join(tmp_name);
            let mut file = tokio::fs::File::create(&tmp_path)
                .await
                .map_err(|e| AppError::internal(format!("Gagal membuat file sementara: {e}")))?;
            loop {
                match resp.chunk().await {
                    Ok(Some(chunk)) => {
                        size += chunk.len();
                        if size > max_bytes {
                            let _ = tokio::fs::remove_file(&tmp_path).await;
                            return Err(AppError::payload_too_large("Ukuran video eksternal melebihi batas"));
                        }
                        if prefix.len() < 16 {
                            let take = (16 - prefix.len()).min(chunk.len());
                            prefix.extend_from_slice(&chunk[..take]);
                        }
                        file.write_all(&chunk)
                            .await
                            .map_err(|e| AppError::internal(format!("Gagal menulis file sementara: {e}")))?;
                    }
                    Ok(None) => break,
                    Err(e) => {
                        let _ = tokio::fs::remove_file(&tmp_path).await;
                        return Err(AppError::unprocessable(format!(
                            "Gagal mengunduh video dari URL eksternal ({e})"
                        )));
                    }
                }
            }
            file.flush().await.ok();
            file.sync_all().await.ok();
            drop(file);
            temporary_path = Some(tmp_path);
            done = true;
            break;
        }
        if !done {
            return Err(AppError::unprocessable("Terlalu banyak redirect pada URL video eksternal"));
        }
        if !valid_media_signature(&final_extension, &prefix) {
            return Err(AppError::unprocessable(
                "Isi file dari URL eksternal bukan video MP4 atau WebM yang valid",
            ));
        }
        let filename = format!("{}{}", Uuid::new_v4().simple(), final_extension);
        let destination = directory.join(&filename);
        if let Some(tmp) = temporary_path.take() {
            tokio::fs::rename(&tmp, &destination)
                .await
                .map_err(|e| AppError::internal(format!("Gagal memindahkan file media: {e}")))?;
        }
        let content_type = media_type_for_ext(&final_extension).unwrap_or("video/mp4");
        let mut uploaded_to_s3 = false;
        if state.config.s3_enabled() {
            let upload = upload_file_to_s3(&state.http, &state.config, &destination, &filename, content_type).await;
            let _ = tokio::fs::remove_file(&destination).await;
            match upload {
                Ok(_) => uploaded_to_s3 = true,
                Err(e) => return Err(AppError::bad_gateway(e.0)),
            }
        }
        let insert = insert_media_asset(state, &filename, branch_id, Some(actor.id), content_type, size).await;
        if let Err(err) = insert {
            if uploaded_to_s3 {
                let _ = delete_s3_object(&state.http, &state.config, &filename).await;
            }
            return Err(err);
        }
        let source_url: String = current_url.chars().take(500).collect();
        record_activity(
            state,
            Some(actor),
            None,
            branch_id,
            "media.ingested_url",
            "media",
            Some(filename.clone()),
            &format!("Video {content_type} diunduh dari URL eksternal tanpa konversi"),
            json!({
                "source_url": source_url,
                "content_type": content_type,
                "size_bytes": size,
                "storage": if uploaded_to_s3 { "s3" } else { "local" },
                "transcoded": false,
            }),
        )
        .await?;
        Ok(filename)
    }
    .await;
    if let Some(tmp) = temporary_path {
        let _ = tokio::fs::remove_file(tmp).await;
    }
    let filename = result?;
    Ok(format!("/api/media/{filename}"))
}

pub async fn save_uploaded_media_bytes(
    state: &AppState,
    original_name: &str,
    declared_content_type: Option<&str>,
    data: Vec<u8>,
    actor: &CurrentUser,
    branch_id: Option<Uuid>,
) -> Result<Value, AppError> {
    let extension = Path::new(original_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_lowercase()))
        .unwrap_or_default();
    if media_type_for_ext(&extension).is_none() {
        return Err(AppError::unprocessable("Hanya file MP4 atau WebM yang diizinkan"));
    }
    let declared = declared_content_type.unwrap_or("").trim().to_lowercase();
    if declared != "video/mp4" && declared != "video/webm" {
        return Err(AppError::unprocessable("Tipe file harus video MP4 atau WebM"));
    }
    let max_bytes = state.config.media_max_bytes;
    if data.len() > max_bytes {
        return Err(AppError::payload_too_large("Ukuran video melebihi batas"));
    }
    let prefix = &data[..16.min(data.len())];
    if !valid_media_signature(&extension, prefix) {
        return Err(AppError::unprocessable("Isi file bukan video MP4 atau WebM yang valid"));
    }
    let directory = media_directory(state)?;
    let filename = format!("{}{}", Uuid::new_v4().simple(), extension);
    let destination = directory.join(&filename);
    tokio::fs::write(&destination, &data)
        .await
        .map_err(|e| AppError::internal(format!("Gagal menyimpan file media: {e}")))?;
    let content_type = media_type_for_ext(&extension).unwrap_or("video/mp4");
    let mut uploaded_to_s3 = false;
    if state.config.s3_enabled() {
        let upload = upload_file_to_s3(&state.http, &state.config, &destination, &filename, content_type).await;
        let _ = tokio::fs::remove_file(&destination).await;
        match upload {
            Ok(_) => uploaded_to_s3 = true,
            Err(e) => return Err(AppError::bad_gateway(e.0)),
        }
    }
    let insert = insert_media_asset(state, &filename, branch_id, Some(actor.id), content_type, data.len()).await;
    if let Err(err) = insert {
        if uploaded_to_s3 {
            let _ = delete_s3_object(&state.http, &state.config, &filename).await;
        } else {
            let _ = tokio::fs::remove_file(&destination).await;
        }
        return Err(err);
    }
    record_activity(
        state,
        Some(actor),
        None,
        branch_id,
        "media.uploaded",
        "media",
        Some(filename.clone()),
        &format!("Video {content_type} diunggah"),
        json!({
            "content_type": content_type,
            "size_bytes": data.len(),
            "storage": if uploaded_to_s3 { "s3" } else { "local" },
        }),
    )
    .await?;
    Ok(json!({
        "url": format!("/api/media/{filename}"),
        "filename": filename,
        "content_type": content_type,
        "size_bytes": data.len(),
    }))
}
