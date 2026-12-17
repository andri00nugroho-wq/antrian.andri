use std::collections::HashMap;

use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use chrono::Timelike;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::{AuthUser, BranchScope, client_ip, require_counter_user, resolve_user_branch},
    error::AppError,
    models::branch_identity_json,
    routes::common::{
        ApiJson, content_equal, json_ok, qbool, qget, qint, qmap, with_cache, with_header,
    },
    services::{
        branch::{DEFAULT_BRANCH_CODE, get_branch},
        gold_price::get_gold_prices,
        jobs::enqueue_realtime_event,
        lm_rei::{get_lm_rei_chart_history, get_lm_rei_prices},
        monitor_cs::process_monitor_cs_event,
        queue::get_display_payload,
        rei_branches::fetch_rei_branches_cached,
    },
    state::AppState,
    util::{business_now, business_today, d, now, parse_date, sha256_hex, tz_for},
    ws::create_ws_ticket,
};

pub async fn health(State(state): State<AppState>) -> Response {
    let db_ok = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    let database = if db_ok { "ok" } else { "error" };
    let body = json!({
        "status": if db_ok { "ok" } else { "degraded" },
        "app": state.config.app_name,
        "version": "1.0.0",
        "database": database,
        "redis": "ok",
    });
    if db_ok {
        json_ok(body)
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, axum::Json(body)).into_response()
    }
}

pub async fn public_branches(State(state): State<AppState>) -> Result<Response, AppError> {
    let branches: Vec<crate::models::BranchRow> =
        sqlx::query_as("SELECT * FROM branches WHERE active = TRUE ORDER BY name")
            .fetch_all(&state.pool)
            .await?;
    let rei = fetch_rei_branches_cached(&state).await;
    let mut by_code: HashMap<String, &crate::services::rei_branches::ReiBranch> = HashMap::new();
    let mut by_name: HashMap<String, &crate::services::rei_branches::ReiBranch> = HashMap::new();
    for item in &rei {
        by_code.insert(item.code.to_uppercase(), item);
        by_name.insert(item.name.to_lowercase(), item);
    }
    let mut items = Vec::with_capacity(branches.len());
    for b in &branches {
        let meta = by_code
            .get(&b.code.to_uppercase())
            .copied()
            .or_else(|| by_name.get(&b.name.to_lowercase()).copied());
        items.push(json!({
            "id": b.id,
            "code": b.code,
            "name": b.name,
            "active": b.active,
            "address": meta.map(|m| m.address.clone()),
            "city": meta.map(|m| m.city.clone()),
            "province": meta.map(|m| m.province.clone()),
            "hours": meta.map(|m| m.hours.clone()),
            "map_link": meta.map(|m| m.map_link.clone()),
            "latitude": meta.map(|m| m.latitude),
            "longitude": meta.map(|m| m.longitude),
        }));
    }
    Ok(with_cache(Value::Array(items), "public, max-age=30, stale-while-revalidate=60"))
}

pub async fn prices(
    State(state): State<AppState>,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let branch_code = qget(&q, "branch").map(|s| s.to_string());
    let all_regions = qbool(&q, "all_regions", false);
    let data = if all_regions && branch_code.is_none() {
        get_gold_prices(&state, None, None).await
    } else {
        let branch = get_branch(&state, branch_code.as_deref(), true).await?;
        get_gold_prices(
            &state,
            Some(&branch.gold_karat_region),
            Some(&branch.gold_buyback_region),
        )
        .await
    };
    let Some(data) = data else {
        return Err(AppError::service_unavailable(
            "Harga emas sementara tidak tersedia. Silakan coba beberapa saat lagi.",
        ));
    };
    Ok(with_cache(data, "public, max-age=30, s-maxage=300, stale-while-revalidate=60"))
}

pub async fn price_history(
    State(state): State<AppState>,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let branch_code = qget(&q, "branch").map(|s| s.to_string());
    let days = qint(&q, "days", 7, 1, 30)?;
    let _ = get_branch(&state, branch_code.as_deref(), true).await?;
    let data = get_lm_rei_chart_history(&state, days, None).await;
    Ok(with_cache(
        Value::Array(data),
        "public, max-age=30, s-maxage=300, stale-while-revalidate=60",
    ))
}

pub async fn lm_rei_prices(
    State(state): State<AppState>,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let refresh = qbool(&q, "refresh", false);
    let data = get_lm_rei_prices(&state, refresh).await;
    Ok(with_cache(
        data,
        "public, max-age=30, s-maxage=120, stale-while-revalidate=60",
    ))
}

pub async fn display(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let requested = qget(&q, "branch").map(|s| s.to_string()).filter(|s| s.len() >= 2 && s.len() <= 24);
    let branch = resolve_user_branch(&state, &user, requested.as_deref()).await?;
    let mut raw = get_display_payload(&state, &branch).await?;
    let lm = get_lm_rei_prices(&state, false).await;
    raw["lm_rei_prices"] = lm.clone();
    raw["gold_price_history"] = Value::Array(get_lm_rei_chart_history(&state, 7, Some(&lm)).await);
    Ok(with_header(json_ok(raw), "Cache-Control", "private, no-store"))
}

pub async fn video_playback(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    uri: Uri,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let requested = qget(&q, "branch").map(|s| s.to_string()).filter(|s| s.len() >= 2 && s.len() <= 24);
    let _ = resolve_user_branch(&state, &user, requested.as_deref()).await?;
    let client_id = payload
        .get("client_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::unprocessable("client_id wajib diisi"))
        .and_then(crate::util::parse_uuid)?;
    let release = payload.get("action").and_then(|v| v.as_str()).unwrap_or("acquire") == "release";
    let lease = state.video.update(user.id, client_id, release);
    Ok(json_ok(json!({ "granted": lease.granted, "position": lease.position })))
}

pub async fn display_tts(State(state): State<AppState>, uri: Uri) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let text = qget(&q, "text").ok_or_else(|| AppError::unprocessable("Teks pengumuman kosong"))?;
    if text.chars().count() < 2 || text.chars().count() > 280 {
        return Err(AppError::unprocessable("Teks pengumuman tidak valid"));
    }
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return Err(AppError::unprocessable("Teks pengumuman kosong"));
    }
    {
        let guard = state.tts_cache.lock().unwrap();
        if let Some(bytes) = guard.get(&clean) {
            return Ok(audio_response(bytes.clone()));
        }
    }
    let fetched = state
        .http
        .get("https://translate.google.com/translate_tts")
        .timeout(std::time::Duration::from_secs(10))
        .header("User-Agent", "Mozilla/5.0 (compatible; AntrianREI/1.0)")
        .query(&[("ie", "UTF-8"), ("client", "tw-ob"), ("tl", "id"), ("q", clean.as_str())])
        .send()
        .await;
    let Ok(resp) = fetched else {
        return Err(AppError::service_unavailable("Layanan suara sementara tidak tersedia"));
    };
    if !resp.status().is_success() {
        return Err(AppError::service_unavailable("Layanan suara sementara tidak tersedia"));
    }
    let bytes = match resp.bytes().await {
        Ok(b) if !b.is_empty() => std::sync::Arc::new(b.to_vec()),
        _ => return Err(AppError::service_unavailable("Layanan suara sementara tidak tersedia")),
    };
    {
        let mut guard = state.tts_cache.lock().unwrap();
        if guard.len() > 500 {
            guard.clear();
        }
        guard.insert(clean, bytes.clone());
    }
    Ok(audio_response(bytes))
}

fn audio_response(bytes: std::sync::Arc<Vec<u8>>) -> Response {
    let mut resp = (StatusCode::OK, bytes.as_ref().clone()).into_response();
    resp.headers_mut().insert(header::CONTENT_TYPE, header::HeaderValue::from_static("audio/mpeg"));
    resp.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("public, max-age=86400"));
    resp
}

pub async fn daily_report_data(
    state: &AppState,
    report_date: chrono::NaiveDate,
    branch_id: Uuid,
) -> Result<Value, AppError> {
    let services: Vec<crate::models::ServiceRow> = sqlx::query_as(
        "SELECT * FROM services WHERE branch_id = $1 ORDER BY sort_order, code",
    )
    .bind(branch_id)
    .fetch_all(&state.pool)
    .await?;
    let tickets: Vec<crate::models::TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND ticket_date = $2",
    )
    .bind(branch_id)
    .bind(report_date)
    .fetch_all(&state.pool)
    .await?;
    let mut items = Vec::new();
    let mut total_completed = 0i64;
    let mut total_cancelled = 0i64;
    let mut all_durations: Vec<f64> = Vec::new();
    for s in &services {
        let st: Vec<&crate::models::TicketRow> = tickets.iter().filter(|t| t.service_id == s.id).collect();
        let count = |status: &str| st.iter().filter(|t| t.status == status).count() as i64;
        let mut durations: Vec<f64> = Vec::new();
        for t in &st {
            if t.status == "completed" {
                if let (Some(started), Some(completed)) = (t.started_at, t.completed_at) {
                    if completed >= started {
                        durations.push((completed - started).num_milliseconds() as f64 / 60000.0);
                    }
                }
            }
        }
        all_durations.extend(durations.iter().copied());
        total_completed += count("completed");
        total_cancelled += count("cancelled");
        let avg = if durations.is_empty() {
            0.0
        } else {
            (durations.iter().sum::<f64>() / durations.len() as f64 * 10.0).round() / 10.0
        };
        items.push(json!({
            "service_id": s.id,
            "service_code": s.code,
            "service_name": s.name,
            "total": st.len(),
            "waiting": count("waiting"),
            "called": count("called"),
            "serving": count("serving"),
            "completed": count("completed"),
            "skipped": count("skipped"),
            "cancelled": count("cancelled"),
            "average_duration_minutes": avg,
        }));
    }
    let avg_all = if all_durations.is_empty() {
        0.0
    } else {
        (all_durations.iter().sum::<f64>() / all_durations.len() as f64 * 10.0).round() / 10.0
    };
    Ok(json!({
        "date": d(report_date),
        "items": items,
        "totals": {
            "total": tickets.len(),
            "completed": total_completed,
            "cancelled": total_cancelled,
            "average_duration_minutes": avg_all,
        },
    }))
}

async fn busy_hours_data(
    state: &AppState,
    report_date: chrono::NaiveDate,
    branch_id: Uuid,
) -> Result<Value, AppError> {
    let rows: Vec<(chrono::DateTime<chrono::Utc>,)> = sqlx::query_as(
        "SELECT queued_at FROM tickets WHERE branch_id = $1 AND ticket_date = $2",
    )
    .bind(branch_id)
    .bind(report_date)
    .fetch_all(&state.pool)
    .await?;
    let tz = tz_for(&state.config);
    let mut counts = [0i64; 24];
    for (queued_at,) in rows {
        let local = queued_at.with_timezone(&tz);
        let hour = local.hour() as usize;
        if hour < 24 {
            counts[hour] += 1;
        }
    }
    let items: Vec<Value> = counts
        .iter()
        .enumerate()
        .map(|(hour, count)| json!({ "hour": hour, "count": count }))
        .collect();
    let _ = (business_now(&state.config), now());
    Ok(json!({ "date": d(report_date), "items": items }))
}

pub async fn get_daily_report(
    State(state): State<AppState>,
    scope: BranchScope,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let date = match qget(&q, "date") {
        Some(v) => parse_date(v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?,
        None => business_today(&state.config),
    };
    Ok(json_ok(daily_report_data(&state, date, scope.branch.id).await?))
}

pub async fn get_busy_hours(
    State(state): State<AppState>,
    scope: BranchScope,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let date = match qget(&q, "date") {
        Some(v) => parse_date(v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?,
        None => business_today(&state.config),
    };
    Ok(json_ok(busy_hours_data(&state, date, scope.branch.id).await?))
}

pub async fn admin_dashboard(
    State(state): State<AppState>,
    scope: BranchScope,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let date = match qget(&q, "date") {
        Some(v) => parse_date(v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?,
        None => business_today(&state.config),
    };
    let waiting: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND status = 'waiting'",
    )
    .bind(scope.branch.id)
    .bind(date)
    .fetch_one(&state.pool)
    .await?;
    let serving: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND status = 'serving'",
    )
    .bind(scope.branch.id)
    .bind(date)
    .fetch_one(&state.pool)
    .await?;
    let pending: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM jobs WHERE branch_id = $1 AND status IN ('pending','queued')",
    )
    .bind(scope.branch.id)
    .fetch_one(&state.pool)
    .await?;
    let body = json!({
        "branch": branch_identity_json(&scope.branch),
        "daily": daily_report_data(&state, date, scope.branch.id).await?,
        "busy_hours": busy_hours_data(&state, date, scope.branch.id).await?,
        "active_waiting": waiting,
        "active_serving": serving,
        "pending_jobs": pending,
    });
    Ok(json_ok(body))
}

fn counter_channel_allowed(role: &str, counter_id: Option<Uuid>, channel: &str) -> bool {
    if !channel.starts_with("counter.") {
        return false;
    }
    role == "admin"
        || (role == "staff"
            && counter_id.map(|c| channel == format!("counter.{c}")).unwrap_or(false))
}

async fn counter_belongs(state: &AppState, branch_id: Option<Uuid>, channel: &str) -> bool {
    let Some(branch_id) = branch_id else {
        return false;
    };
    let active: Option<bool> = sqlx::query_scalar("SELECT active FROM branches WHERE id = $1")
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    if active != Some(true) {
        return false;
    }
    let Some(rest) = channel.strip_prefix("counter.") else {
        return false;
    };
    let Ok(cid) = Uuid::parse_str(rest) else {
        return false;
    };
    let row: Option<(bool, Uuid)> = sqlx::query_as("SELECT active, branch_id FROM counters WHERE id = $1")
        .bind(cid)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    matches!(row, Some((true, bid)) if bid == branch_id)
}

pub async fn websocket_ticket(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let channel = payload
        .get("channel")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 180)
        .ok_or_else(|| AppError::unprocessable("channel wajib diisi"))?;
    if !counter_channel_allowed(&user.role, user.counter_id, &channel)
        || !counter_belongs(&state, user.branch_id, &channel).await
    {
        return Err(AppError::forbidden("Akses kanal ditolak"));
    }
    let (ticket, expires_in) = create_ws_ticket(&user, &channel, &state.config.secret_key)?;
    Ok(json_ok(json!({ "ticket": ticket, "expires_in": expires_in })))
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

pub async fn webhook_dial_id(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let secret = state.config.dial_id_webhook_secret.trim().to_string();
    if secret.is_empty() {
        return Err(AppError::service_unavailable("Webhook Dial ID belum dikonfigurasi"));
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if content_type != "application/json" {
        return Err(AppError::unsupported_media("Content-Type harus application/json"));
    }
    let raw = body.as_ref();
    if raw.len() > 1_048_576 {
        return Err(AppError::payload_too_large("Payload webhook terlalu besar"));
    }
    let supplied = headers
        .get("X-Webhook-Signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut clean_sig = supplied.clone();
    if clean_sig.to_lowercase().starts_with("sha256=") {
        clean_sig = clean_sig[7..].trim().to_string();
    }
    let expected = crate::util::hmac_sha256_hex(secret.as_bytes(), raw);
    if secret.is_empty() || clean_sig.is_empty() || !content_equal(&expected, &clean_sig.to_lowercase()) {
        return Err(AppError::forbidden("Signature webhook tidak valid"));
    }
    let payload: Value = serde_json::from_slice(raw).map_err(|_| AppError::bad_request("JSON tidak valid"))?;
    if !payload.is_object() {
        return Err(AppError::bad_request("Payload harus berupa objek JSON"));
    }
    let event_type_val = if truthy(payload.get("event_type")) {
        payload.get("event_type")
    } else if truthy(payload.get("type")) {
        payload.get("type")
    } else {
        None
    };
    let event_type = match event_type_val {
        None => "event".to_string(),
        Some(Value::String(s)) => {
            let t = s.trim().to_string();
            if t.is_empty() || t.chars().count() > 52 {
                return Err(AppError::bad_request("Jenis event tidak valid"));
            }
            t
        }
        Some(_) => return Err(AppError::bad_request("Jenis event tidak valid")),
    };
    let provider_id = if truthy(payload.get("event_id")) {
        payload.get("event_id").cloned()
    } else if truthy(payload.get("id")) {
        payload.get("id").cloned()
    } else {
        None
    };
    let event_id = match provider_id {
        None => sha256_hex(raw),
        Some(Value::String(s)) => {
            let t = s.trim().to_string();
            if t.is_empty() { sha256_hex(raw) } else { t }
        }
        Some(Value::Number(n)) => n.to_string(),
        Some(_) => return Err(AppError::bad_request("ID event tidak valid")),
    };
    let mut provider_event_id = format!("dial-id:{event_type}:{event_id}");
    if provider_event_id.chars().count() > 180 {
        provider_event_id = format!("dial-id:{event_type}:{}", sha256_hex(event_id.as_bytes()));
    }
    let branch = get_branch(&state, Some(DEFAULT_BRANCH_CODE), true).await?;
    let insert = sqlx::query(
        "INSERT INTO webhook_events (id, branch_id, provider_event_id, event_type, payload, created_at) VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(Uuid::new_v4())
    .bind(branch.id)
    .bind(&provider_event_id)
    .bind(format!("dial-id.{event_type}"))
    .bind(&payload)
    .bind(now())
    .execute(&state.pool)
    .await;
    match insert {
        Ok(_) => Ok(json_ok(json!({ "received": true, "accepted": 1 }))),
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
            Ok(json_ok(json!({ "received": true, "accepted": 0 })))
        }
        Err(e) => Err(e.into()),
    }
}

pub async fn webhook_monitor_cs(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let expected_key = state.config.monitor_cs_api_key.trim().to_string();
    if expected_key.is_empty() {
        return Err(AppError::service_unavailable("Webhook Monitor-CS belum dikonfigurasi"));
    }
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let supplied = if auth_header.to_lowercase().starts_with("bearer ") {
        auth_header[7..].trim().to_string()
    } else {
        String::new()
    };
    if supplied.is_empty() || !content_equal(&supplied, &expected_key) {
        return Err(AppError::new(StatusCode::UNAUTHORIZED, "Kunci API tidak valid"));
    }
    let payload: Value = serde_json::from_slice(&body).map_err(|_| AppError::bad_request("JSON tidak valid"))?;
    if !payload.is_object() {
        return Err(AppError::bad_request("Payload harus berupa objek JSON"));
    }
    let result = process_monitor_cs_event(&state, &payload, None).await?;
    Ok(json_ok(result))
}

pub async fn _unused(_: ConnectInfo<std::net::SocketAddr>, _: &HeaderMap) {
    let _ = client_ip;
    let _ = enqueue_realtime_event;
}
