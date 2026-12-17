#![allow(unused_imports)]
use std::collections::{BTreeMap, HashMap, HashSet};

use axum::{
    extract::{Path, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::{
    auth::{SuperadminUser, hash_password},
    error::AppError,
    models::{
        ActivityRow, BranchRow, ServiceRow, TicketRow, UserRow, branch_read_json,
        service_json, user_json,
    },
    routes::common::{
        ApiJson, activity_list_json, empty_no_content, json_created, json_ok,
        qget, qint, qmap, quuid, ticket_global_json,
    },
    services::{
        activity::record_activity,
        branch::{
            ensure_standard_counters, ensure_standard_services, get_branch_by_id,
            resolve_branch_wa_config,
        },
        crm::fetch_crm_customers_from_api,
        gold_price::infer_region_and_province,
        jobs::enqueue_realtime_event,
        queue::{load_branch, load_counter, load_service},
        rei_branches::{ReiBranchError, fetch_rei_branches},
        secrets::{decrypt_secret, encrypt_secret},
        settings::{
            default_settings, delete_branch_settings, get_settings_map, set_settings,
        },
        staff_directory::{
            DEFAULT_STAFF_SHEET_URL, StaffDirectoryError, ensure_staff_directory_synced,
            query_staff_directory, sync_branch_staff_from_sheet, sync_staff_directory_to_db,
        },
        video::{is_youtube_host, normalize_youtube_url},
    },
    state::AppState,
    util::{business_today, d, now, parse_date, token_urlsafe, ts, ts_opt},
};

use super::*;

// ---------- whatsapp overview & templates ----------

pub async fn whatsapp_overview(State(state): State<AppState>, _u: SuperadminUser) -> Result<Response, AppError> {
    let branches: Vec<BranchRow> = sqlx::query_as("SELECT * FROM branches ORDER BY name").fetch_all(&state.pool).await?;
    let ticket_rows = sqlx::query("SELECT branch_id, COUNT(*) AS cnt FROM tickets WHERE phone IS NOT NULL AND phone <> '' GROUP BY branch_id")
        .fetch_all(&state.pool)
        .await?;
    let mut wa_tickets: HashMap<Uuid, i64> = HashMap::new();
    for row in &ticket_rows {
        let bid: Uuid = row.try_get("branch_id").unwrap_or_default();
        let cnt: i64 = row.try_get("cnt").unwrap_or(0);
        wa_tickets.insert(bid, cnt);
    }
    let msg_rows = sqlx::query("SELECT branch_id, direction, delivery_status, kind, COUNT(*) AS cnt FROM wa_messages GROUP BY branch_id, direction, delivery_status, kind")
        .fetch_all(&state.pool)
        .await?;
    let mut total_outbound = 0i64;
    let mut total_inbound = 0i64;
    let mut outbound_sent = 0i64;
    let mut outbound_pending = 0i64;
    let mut outbound_failed = 0i64;
    let mut kind_stats: HashMap<String, (i64, i64, i64)> = HashMap::new();
    let mut branch_stats: HashMap<Uuid, (i64, i64, i64, i64)> = HashMap::new();
    for row in &msg_rows {
        let branch_id: Uuid = row.try_get("branch_id").unwrap_or_default();
        let direction: String = row.try_get("direction").unwrap_or_default();
        let status: String = row.try_get("delivery_status").unwrap_or_default();
        let kind: Option<String> = row.try_get("kind").ok();
        let cnt: i64 = row.try_get("cnt").unwrap_or(0);
        let b = branch_stats.entry(branch_id).or_insert((0, 0, 0, 0));
        if direction == "inbound" {
            total_inbound += cnt;
            b.3 += cnt;
        } else {
            total_outbound += cnt;
            b.0 += cnt;
            let k = kind_stats.entry(kind.filter(|s| !s.is_empty()).unwrap_or_else(|| "lainnya".into())).or_insert((0, 0, 0));
            k.0 += cnt;
            if matches!(status.as_str(), "sent" | "delivered" | "read") {
                outbound_sent += cnt;
                b.1 += cnt;
                k.1 += cnt;
            } else if matches!(status.as_str(), "pending" | "queued") {
                outbound_pending += cnt;
            } else if status == "failed" {
                outbound_failed += cnt;
                b.2 += cnt;
                k.2 += cnt;
            }
        }
    }
    let mut branch_items = Vec::new();
    for branch in &branches {
        let resolved = resolve_branch_wa_config(&state.config, branch);
        let b = branch_stats.get(&branch.id).copied().unwrap_or((0, 0, 0, 0));
        branch_items.push(json!({
            "branch_id": branch.id,
            "branch_code": branch.code,
            "branch_name": branch.name,
            "active": branch.active,
            "direct_configured": resolved.is_some(),
            "effective_wa_number": resolved.as_ref().map(|r| r.wa_number.clone()).unwrap_or_default(),
            "effective_phone_number_id": resolved.as_ref().map(|r| r.phone_number_id.clone()).unwrap_or_default(),
            "using_central_fallback": false,
            "wa_tickets": wa_tickets.get(&branch.id).copied().unwrap_or(0),
            "wa_sessions": 0,
            "outbound_total": b.0,
            "outbound_sent": b.1,
            "outbound_failed": b.2,
            "inbound_total": b.3,
        }));
    }
    let mut kinds: Vec<(String, (i64, i64, i64))> = kind_stats.into_iter().collect();
    kinds.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
    let by_kind: Vec<Value> = kinds.into_iter().map(|(k, (t, s, f))| json!({ "kind": k, "total": t, "sent": s, "failed": f })).collect();
    Ok(json_ok(json!({
        "server_enabled": false,
        "server_api_base_url": "",
        "server_wa_number": "",
        "server_phone_number_id": "",
        "total_wa_tickets": wa_tickets.values().sum::<i64>(),
        "total_wa_sessions": 0,
        "total_outbound": total_outbound,
        "total_inbound": total_inbound,
        "outbound_sent": outbound_sent,
        "outbound_pending": outbound_pending,
        "outbound_failed": outbound_failed,
        "by_kind": by_kind,
        "branches": branch_items,
    })))
}

async fn branch_has_settings(state: &AppState, branch_id: Uuid, keys: &[&str]) -> Result<bool, AppError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM branch_settings WHERE branch_id = $1 AND key = ANY($2)")
        .bind(branch_id)
        .bind(keys)
        .fetch_one(&state.pool)
        .await?;
    Ok(count > 0)
}

async fn build_wa_templates(state: &AppState, branch_id: Option<Uuid>) -> Result<Value, AppError> {
    let mut is_override = false;
    if let Some(bid) = branch_id {
        if load_branch_opt(state, bid).await?.is_none() {
            return Err(AppError::not_found("Cabang tidak ditemukan"));
        }
        is_override = branch_has_settings(state, bid, &["wa_templates", "wa_meta_templates"]).await?;
    }
    let map = get_settings_map(state, branch_id).await?;
    let defaults_map = default_settings();
    let defaults = defaults_map.get("wa_templates").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let meta_defaults = defaults_map.get("wa_meta_templates").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let mut templates = defaults.clone();
    if let Some(obj) = map.get("wa_templates").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            templates.insert(k.clone(), v.clone());
        }
    }
    let mut meta_templates = meta_defaults.clone();
    if let Some(obj) = map.get("wa_meta_templates").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            meta_templates.insert(k.clone(), v.clone());
        }
    }
    Ok(json!({
        "branch_id": branch_id,
        "is_branch_override": is_override,
        "templates": templates,
        "defaults": defaults,
        "meta_templates": meta_templates,
    }))
}

pub async fn get_wa_templates(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let branch_id = quuid(&q, "branch_id")?;
    Ok(json_ok(build_wa_templates(&state, branch_id).await?))
}

pub async fn update_wa_templates(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let branch_id = match payload.get("branch_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format branch_id tidak valid"))?),
        _ => return Err(AppError::unprocessable("Format branch_id tidak valid")),
    };
    let mut branch_code: Option<String> = None;
    if let Some(bid) = branch_id {
        let branch = load_branch_opt(&state, bid).await?.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))?;
        branch_code = Some(branch.code);
    }
    let defaults_map = default_settings();
    let defaults = defaults_map.get("wa_templates").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let meta_defaults = defaults_map.get("wa_meta_templates").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let reset = payload.get("reset_to_default").and_then(|v| v.as_bool()).unwrap_or(false);
    if reset {
        if let Some(bid) = branch_id {
            delete_branch_settings(&state, bid, &["wa_templates", "wa_meta_templates"]).await?;
        } else {
            let mut vals = Map::new();
            vals.insert("wa_templates".into(), Value::Object(defaults.clone()));
            vals.insert("wa_meta_templates".into(), Value::Object(meta_defaults.clone()));
            set_settings(&state, &vals, None).await?;
        }
    } else {
        let incoming = payload.get("templates").and_then(|v| v.as_object());
        let valid = incoming
            .map(|m| defaults.keys().all(|k| m.get(k).and_then(|v| v.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false)))
            .unwrap_or(false);
        if !valid {
            return Err(AppError::unprocessable("Semua template WhatsApp wajib diisi"));
        }
        let incoming = incoming.unwrap();
        let mut merged = Map::new();
        for key in defaults.keys() {
            merged.insert(key.clone(), json!(incoming.get(key).and_then(|v| v.as_str()).unwrap_or("").trim()));
        }
        let mut updates = Map::new();
        updates.insert("wa_templates".into(), Value::Object(merged));
        if let Some(meta) = payload.get("meta_templates").and_then(|v| v.as_object()) {
            let mut out = Map::new();
            for key in meta_defaults.keys() {
                let s = meta.get(key).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                out.insert(key.clone(), json!(s));
            }
            updates.insert("wa_meta_templates".into(), Value::Object(out));
        }
        set_settings(&state, &updates, branch_id).await?;
    }
    let summary = if let Some(code) = &branch_code {
        format!("Template WhatsApp cabang {code} diperbarui")
    } else {
        "Template WhatsApp global diperbarui".to_string()
    };
    record_activity(
        &state,
        Some(&actor),
        None,
        branch_id,
        "wa_templates.updated",
        "settings",
        branch_id.map(|b| b.to_string()),
        &summary,
        json!({ "branch_id": branch_id.map(|b| b.to_string()), "reset": reset }),
    ).await?;
    Ok(json_ok(build_wa_templates(&state, branch_id).await?))
}

// ---------- tv video & queue automation ----------

async fn media_asset_exists(state: &AppState, filename: &str) -> Result<bool, AppError> {
    let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM media_assets WHERE filename = $1")
        .bind(filename)
        .fetch_optional(&state.pool)
        .await?;
    Ok(exists.is_some())
}

fn local_media_filename(url: &str) -> Option<String> {
    let rest = url.strip_prefix("/api/media/")?;
    let (stem, ext) = rest.rsplit_once('.')?;
    if !matches!(ext, "mp4" | "webm") {
        return None;
    }
    if stem.len() != 32 || !stem.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)) {
        return None;
    }
    Some(rest.to_string())
}

async fn validate_super_video_url(state: &AppState, value: &str) -> Result<String, AppError> {
    let url = value.trim().to_string();
    if url.chars().count() > 2048 {
        return Err(AppError::unprocessable("URL video terlalu panjang"));
    }
    if url.is_empty() {
        return Ok(String::new());
    }
    if let Some(filename) = local_media_filename(&url) {
        if !media_asset_exists(state, &filename).await? {
            return Err(AppError::not_found("Video upload tidak ditemukan"));
        }
        return Ok(url);
    }
    if let Some(youtube) = normalize_youtube_url(&url) {
        return Ok(youtube);
    }
    if is_youtube_host(&url) {
        return Err(AppError::unprocessable("URL YouTube tidak valid"));
    }
    let parsed = url::Url::parse(&url).map_err(|_| AppError::unprocessable("URL video tidak valid"))?;
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let local_host = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");
    if host.is_empty() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::unprocessable("URL video tidak valid"));
    }
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && local_host) {
        return Err(AppError::unprocessable("URL video harus menggunakan HTTPS, YouTube, atau file video yang diunggah"));
    }
    Ok(url)
}

async fn build_tv_video(state: &AppState, branch_id: Option<Uuid>) -> Result<Value, AppError> {
    let mut is_override = false;
    if let Some(bid) = branch_id {
        if load_branch_opt(state, bid).await?.is_none() {
            return Err(AppError::not_found("Cabang tidak ditemukan"));
        }
        is_override = branch_has_settings(state, bid, &["tv_video_enabled", "tv_video_url", "tv_video_title"]).await?;
    }
    let map = get_settings_map(state, branch_id).await?;
    let defaults = default_settings();
    Ok(json!({
        "branch_id": branch_id,
        "is_branch_override": is_override,
        "enabled": map.get("tv_video_enabled").and_then(|v| v.as_bool()).unwrap_or(false),
        "url": map.get("tv_video_url").and_then(|v| v.as_str()).unwrap_or(""),
        "title": map.get("tv_video_title").and_then(|v| v.as_str()).unwrap_or_else(|| defaults.get("tv_video_title").and_then(|v| v.as_str()).unwrap_or("Informasi Raja Emas Indonesia")),
    }))
}

pub async fn get_tv_video(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let branch_id = quuid(&q, "branch_id")?;
    Ok(json_ok(build_tv_video(&state, branch_id).await?))
}

pub async fn update_tv_video(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let branch_id = match payload.get("branch_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format branch_id tidak valid"))?),
        _ => return Err(AppError::unprocessable("Format branch_id tidak valid")),
    };
    let mut branch_code: Option<String> = None;
    let targets: Vec<BranchRow> = if let Some(bid) = branch_id {
        let branch = load_branch_opt(&state, bid).await?.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))?;
        branch_code = Some(branch.code.clone());
        vec![branch]
    } else {
        sqlx::query_as("SELECT * FROM branches WHERE active = TRUE").fetch_all(&state.pool).await?
    };
    let defaults = default_settings();
    let default_title = defaults.get("tv_video_title").and_then(|v| v.as_str()).unwrap_or("Informasi Raja Emas Indonesia").to_string();
    let reset = payload.get("reset_to_default").and_then(|v| v.as_bool()).unwrap_or(false);
    if reset {
        if let Some(bid) = branch_id {
            delete_branch_settings(&state, bid, &["tv_video_enabled", "tv_video_url", "tv_video_title"]).await?;
        } else {
            let mut vals = Map::new();
            vals.insert("tv_video_enabled".into(), json!(false));
            vals.insert("tv_video_url".into(), json!(""));
            vals.insert("tv_video_title".into(), json!(default_title));
            set_settings(&state, &vals, None).await?;
        }
    } else {
        let raw_url = payload.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let clean_url = validate_super_video_url(&state, raw_url).await?;
        let clean_title = payload.get("title").and_then(|v| v.as_str()).unwrap_or(&default_title).trim().to_string();
        if clean_title.chars().count() > 120 {
            return Err(AppError::unprocessable("Judul video maksimal 120 karakter"));
        }
        let enabled = payload.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
        if enabled && clean_url.is_empty() {
            return Err(AppError::unprocessable("URL video wajib diisi jika video aktif"));
        }
        let mut vals = Map::new();
        vals.insert("tv_video_enabled".into(), json!(enabled));
        vals.insert("tv_video_url".into(), json!(clean_url));
        vals.insert("tv_video_title".into(), json!(if clean_title.is_empty() { default_title } else { clean_title }));
        set_settings(&state, &vals, branch_id).await?;
    }
    let summary = if let Some(code) = &branch_code {
        format!("Video TV cabang {code} diperbarui")
    } else {
        "Video TV global diperbarui".to_string()
    };
    record_activity(
        &state,
        Some(&actor),
        None,
        branch_id,
        "tv_video.updated",
        "settings",
        branch_id.map(|b| b.to_string()),
        &summary,
        json!({ "branch_id": branch_id.map(|b| b.to_string()), "reset": reset }),
    ).await?;
    for target in &targets {
        notify_display(&state, &target.code).await;
    }
    Ok(json_ok(build_tv_video(&state, branch_id).await?))
}

async fn build_queue_automation(state: &AppState, branch_id: Option<Uuid>) -> Result<Value, AppError> {
    let mut is_override = false;
    if let Some(bid) = branch_id {
        if load_branch_opt(state, bid).await?.is_none() {
            return Err(AppError::not_found("Cabang tidak ditemukan"));
        }
        is_override = branch_has_settings(state, bid, &["reminder_enabled", "reminder_threshold", "qr_ttl_seconds", "session_ttl_seconds"]).await?;
    }
    let map = get_settings_map(state, branch_id).await?;
    Ok(json!({
        "branch_id": branch_id,
        "is_branch_override": is_override,
        "reminder_enabled": map.get("reminder_enabled").and_then(|v| v.as_bool()).unwrap_or(true),
        "reminder_threshold": map.get("reminder_threshold").and_then(|v| v.as_i64()).unwrap_or(3),
        "qr_ttl_seconds": map.get("qr_ttl_seconds").and_then(|v| v.as_i64()).unwrap_or(300),
        "session_ttl_seconds": map.get("session_ttl_seconds").and_then(|v| v.as_i64()).unwrap_or(600),
    }))
}

pub async fn get_queue_automation(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let branch_id = quuid(&q, "branch_id")?;
    Ok(json_ok(build_queue_automation(&state, branch_id).await?))
}

pub async fn update_queue_automation(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let branch_id = match payload.get("branch_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format branch_id tidak valid"))?),
        _ => return Err(AppError::unprocessable("Format branch_id tidak valid")),
    };
    let mut branch_code: Option<String> = None;
    if let Some(bid) = branch_id {
        let branch = load_branch_opt(&state, bid).await?.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))?;
        branch_code = Some(branch.code);
    }
    let reset = payload.get("reset_to_default").and_then(|v| v.as_bool()).unwrap_or(false);
    if reset {
        if let Some(bid) = branch_id {
            delete_branch_settings(&state, bid, &["reminder_enabled", "reminder_threshold", "qr_ttl_seconds", "session_ttl_seconds"]).await?;
        } else {
            let mut vals = Map::new();
            vals.insert("reminder_enabled".into(), json!(true));
            vals.insert("reminder_threshold".into(), json!(2));
            vals.insert("qr_ttl_seconds".into(), json!(300));
            vals.insert("session_ttl_seconds".into(), json!(600));
            set_settings(&state, &vals, None).await?;
        }
    } else {
        let reminder_enabled = payload.get("reminder_enabled").and_then(|v| v.as_bool()).unwrap_or(true);
        let reminder_threshold = payload.get("reminder_threshold").and_then(|v| v.as_i64()).unwrap_or(3);
        let qr_ttl = payload.get("qr_ttl_seconds").and_then(|v| v.as_i64()).unwrap_or(300);
        let session_ttl = payload.get("session_ttl_seconds").and_then(|v| v.as_i64()).unwrap_or(600);
        for (label, val, min, max) in [
            ("Ambang pengingat", reminder_threshold, 1i64, 20i64),
            ("Masa berlaku QR", qr_ttl, 30, 3600),
            ("Masa berlaku sesi", session_ttl, 60, 3600),
        ] {
            if val < min || val > max {
                return Err(AppError::unprocessable(format!("{label} harus antara {min} dan {max}")));
            }
        }
        let mut vals = Map::new();
        vals.insert("reminder_enabled".into(), json!(reminder_enabled));
        vals.insert("reminder_threshold".into(), json!(reminder_threshold));
        vals.insert("qr_ttl_seconds".into(), json!(qr_ttl));
        vals.insert("session_ttl_seconds".into(), json!(session_ttl));
        set_settings(&state, &vals, branch_id).await?;
    }
    let summary = if let Some(code) = &branch_code {
        format!("Otomasi QR & pengingat cabang {code} diperbarui")
    } else {
        "Otomasi QR & pengingat global diperbarui".to_string()
    };
    record_activity(
        &state,
        Some(&actor),
        None,
        branch_id,
        "queue_automation.updated",
        "settings",
        branch_id.map(|b| b.to_string()),
        &summary,
        json!({ "branch_id": branch_id.map(|b| b.to_string()), "reset": reset }),
    ).await?;
    Ok(json_ok(build_queue_automation(&state, branch_id).await?))
}

