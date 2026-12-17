use std::collections::HashSet;
use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, Uri},
    response::Response,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    auth::client_ip,
    error::AppError,
    routes::common::{content_equal, json_ok, qget, qint, qmap, quuid, with_header},
    routes::superadmin::{load_customer_api_state, query_customers, query_staff_directory_response},
    services::{secrets::decrypt_secret, settings::default_settings},
    state::AppState,
    util::{business_today, parse_date, ts},
};

fn raw_str(raw: &Map<String, Value>, key: &str) -> String {
    raw.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn raw_i64(raw: &Map<String, Value>, key: &str, default: i64) -> i64 {
    raw.get(key).and_then(|v| v.as_i64()).unwrap_or(default)
}

async fn authorize_external(
    state: &AppState,
    peer: std::net::IpAddr,
    headers: &HeaderMap,
    requested_limit: i64,
) -> Result<(Map<String, Value>, i64), AppError> {
    let x_api_key = headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let authorization = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut provided = x_api_key;
    if provided.is_empty() && authorization.to_ascii_lowercase().starts_with("bearer ") {
        provided = authorization[7..].trim().to_string();
    }
    if provided.is_empty() {
        return Err(AppError::unauthorized("Header X-API-Key wajib diisi"));
    }
    let (_updated_at, raw) = load_customer_api_state(state).await?;
    let saved_key = decrypt_secret(&state.config.secret_key, raw.get("api_key_encrypted").and_then(|v| v.as_str()))?;
    let enabled = raw.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    if !enabled || saved_key.as_deref().unwrap_or("").is_empty() {
        return Err(AppError::forbidden(
            "API Eksternal sedang nonaktif atau belum dikonfigurasi oleh Superadmin",
        ));
    }
    if !content_equal(&provided, saved_key.as_deref().unwrap_or("")) {
        return Err(AppError::unauthorized("API Key tidak valid"));
    }
    let allowed_raw = raw_str(&raw, "allowed_ips").trim().to_string();
    if !allowed_raw.is_empty() {
        let allowed: HashSet<String> = allowed_raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let caller_ip = client_ip(peer, headers);
        if !allowed.is_empty() && !allowed.contains(&caller_ip) {
            return Err(AppError::forbidden(format!(
                "IP {caller_ip} tidak terdaftar dalam whitelist API"
            )));
        }
    }
    let caller_ip = client_ip(peer, headers);
    let rpm = raw_i64(&raw, "rate_limit_per_minute", 60).max(1);
    state.rate.enforce("external-api", &caller_ip, rpm as u32, 60)?;
    let daily_quota = raw
        .get("daily_quota")
        .and_then(|v| v.as_i64())
        .unwrap_or(5000)
        .max(0);
    let today = business_today(&state.config).to_string();
    {
        let mut usage = state.external_usage.lock().unwrap();
        usage.roll(&today);
        if daily_quota > 0 && (usage.requests as i64) + 1 > daily_quota {
            return Err(AppError::too_many(format!(
                "Kuota harian API ({daily_quota} request/hari) telah tercapai"
            )));
        }
        usage.requests += 1;
    }
    let mut updated = raw.clone();
    updated.insert("last_used_at".to_string(), json!(ts(crate::util::now())));
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES ($1,$2,NOW()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind("superadmin_customer_api")
    .bind(Value::Object(updated.clone()))
    .execute(&state.pool)
    .await?;
    let max_rows = raw_i64(&raw, "max_limit_per_request", 100).clamp(1, 500);
    let effective_limit = requested_limit.min(max_rows);
    Ok((raw, effective_limit))
}

fn finalize_external(state: &AppState, raw: &Map<String, Value>, data: Value) -> Result<Response, AppError> {
    let encoded = serde_json::to_vec(&data).unwrap_or_default();
    let max_kb = raw_i64(raw, "max_response_kb", 512).max(32);
    if encoded.len() as i64 > max_kb * 1024 {
        return Err(AppError::payload_too_large(format!(
            "Ukuran response ({} KB) melebihi batas {max_kb} KB. Kurangi parameter limit.",
            encoded.len() / 1024
        )));
    }
    let today = business_today(&state.config).to_string();
    {
        let mut usage = state.external_usage.lock().unwrap();
        usage.roll(&today);
        usage.bytes += encoded.len() as u64;
    }
    let rpm = raw_i64(raw, "rate_limit_per_minute", 60).max(1);
    let quota = raw
        .get("daily_quota")
        .and_then(|v| v.as_i64())
        .unwrap_or(5000)
        .max(0);
    let mut resp = json_ok(data);
    resp = with_header(resp, "X-RateLimit-Limit", &rpm.to_string());
    resp = with_header(resp, "X-Daily-Quota-Limit", &quota.to_string());
    resp = with_header(resp, "X-Max-Response-KB", &max_kb.to_string());
    Ok(resp)
}

pub async fn external_list_customers(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let limit = qint(&q, "limit", 50, 1, 500)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let branch_id = quuid(&q, "branch_id")?;
    let search = qget(&q, "search").map(str::to_string);
    let date_from = match qget(&q, "date_from") {
        Some(v) => Some(parse_date(v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?),
        None => None,
    };
    let date_to = match qget(&q, "date_to") {
        Some(v) => Some(parse_date(v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?),
        None => None,
    };
    let outcome = qget(&q, "transaction_outcome").map(str::to_string);
    let (raw, effective_limit) = authorize_external(&state, addr.ip(), &headers, limit).await?;
    let data = query_customers(
        &state,
        branch_id,
        search.as_deref(),
        date_from,
        date_to,
        outcome.as_deref(),
        effective_limit,
        offset,
    )
    .await?;
    finalize_external(&state, &raw, data)
}

pub async fn external_list_staff(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let limit = qint(&q, "limit", 50, 1, 500)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let branch = qget(&q, "branch").map(str::to_string);
    let search = qget(&q, "search").map(str::to_string);
    let (raw, effective_limit) = authorize_external(&state, addr.ip(), &headers, limit).await?;
    let data = query_staff_directory_response(&state, branch.as_deref(), search.as_deref(), effective_limit, offset).await?;
    finalize_external(&state, &raw, data)
}

pub fn _unused(_: &Uuid) {
    let _ = default_settings();
}
