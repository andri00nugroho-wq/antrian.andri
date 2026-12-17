use std::collections::BTreeSet;

use axum::{
    extract::{Path, State},
    http::{StatusCode, Uri},
    response::Response,
};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    auth::{AdminUser, BranchScope, CurrentUser, hash_password},
    error::AppError,
    models::{
        BranchRow, CounterRow, JobRow, ServiceRow, TicketRow, UserRow, counter_json, job_json,
        service_json, ticket_admin_json, user_json,
    },
    routes::common::{
        ApiJson, empty_no_content, json_created, json_ok, qbool, qget, qint, qmap, quuid,
        ticket_admin_json as ticket_admin_json_state,
    },
    services::{
        activity::record_activity,
        branch::{get_branch_by_id, standard_service_names},
        gold_price::parse_time_minutes,
        jobs::retry_failed_job,
        jobs::enqueue_realtime_event,
        queue::{load_branch, load_counter, load_service},
        settings::{default_settings, get_settings_map, set_settings, template_keys},
        staff_directory::{get_staff_directory_entries, sync_branch_staff_from_sheet},
        video::{is_youtube_host, normalize_youtube_url},
    },
    state::AppState,
    util::{now, parse_date, ts_opt},
};

async fn ensure_locally_managed(state: &AppState) -> Result<(), AppError> {
    if state.config.monitor_cs_enabled {
        return Err(AppError::conflict(
            "Counter dikelola melalui Monitor-CS; perubahan lokal tidak diizinkan.",
        ));
    }
    Ok(())
}

fn validate_standard_service(code: &str, name: &str) -> Result<(), AppError> {
    let map = standard_service_names();
    if map.get(code.to_uppercase().as_str()) != Some(&name) {
        return Err(AppError::unprocessable(
            "Katalog hanya menerima BELI, JUAL, CEK BARANG, dan TANYA HARGA",
        ));
    }
    Ok(())
}

fn local_media_filename(url: &str) -> Option<String> {
    let rest = url.strip_prefix("/api/media/")?;
    let (stem, ext) = rest.rsplit_once('.')?;
    if !matches!(ext, "mp4" | "webm") {
        return None;
    }
    if stem.len() != 32 || !stem.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {
        return None;
    }
    Some(rest.to_string())
}

pub async fn validate_video_url(
    state: &AppState,
    value: &Value,
    user: &CurrentUser,
    branch: &BranchRow,
) -> Result<String, AppError> {
    let Value::String(raw) = value else {
        return Err(AppError::unprocessable("URL video harus berupa teks"));
    };
    let url = raw.trim().to_string();
    if url.chars().count() > 2048 {
        return Err(AppError::unprocessable("URL video terlalu panjang"));
    }
    if url.is_empty() {
        return Ok(String::new());
    }
    if let Some(filename) = local_media_filename(&url) {
        let asset: Option<crate::models::MediaAssetRow> =
            sqlx::query_as("SELECT * FROM media_assets WHERE filename = $1")
                .bind(&filename)
                .fetch_optional(&state.pool)
                .await?;
        let Some(asset) = asset else {
            return Err(AppError::not_found("Video upload tidak ditemukan"));
        };
        if !user.is_superadmin() {
            if let Some(owner) = asset.branch_id {
                if owner != branch.id {
                    return Err(AppError::forbidden("Video milik cabang lain"));
                }
            }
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
    let scheme = parsed.scheme();
    if scheme != "https" && !(scheme == "http" && local_host) {
        return Err(AppError::unprocessable(
            "URL video harus menggunakan HTTPS, atau HTTP hanya untuk localhost",
        ));
    }
    Ok(url)
}

pub async fn list_services(State(state): State<AppState>, scope: BranchScope) -> Result<Response, AppError> {
    let rows: Vec<ServiceRow> = sqlx::query_as(
        "SELECT * FROM services WHERE branch_id = $1 ORDER BY sort_order, code",
    )
    .bind(scope.branch.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(json_ok(Value::Array(rows.iter().map(service_json).collect())))
}

pub async fn create_service(
    State(state): State<AppState>,
    scope: BranchScope,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let code = payload.get("code").and_then(|v| v.as_str()).map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty() && s.len() <= 8).ok_or_else(|| AppError::unprocessable("Kode layanan tidak valid"))?;
    let name = payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| s.len() >= 2 && s.len() <= 120).ok_or_else(|| AppError::unprocessable("Nama layanan tidak valid"))?;
    validate_standard_service(&code, &name)?;
    let avg = payload.get("avg_duration_minutes").and_then(|v| v.as_i64()).unwrap_or(10);
    if !(1..=240).contains(&avg) {
        return Err(AppError::unprocessable("Durasi layanan tidak valid"));
    }
    let active = payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let sort_order = payload.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let id = Uuid::new_v4();
    let insert = sqlx::query(
        "INSERT INTO services (id, branch_id, code, name, avg_duration_minutes, active, sort_order, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(id)
    .bind(scope.branch.id)
    .bind(&code)
    .bind(&name)
    .bind(avg as i32)
    .bind(active)
    .bind(sort_order)
    .bind(now())
    .bind(now())
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &insert {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Layanan sudah tersedia di cabang"));
        }
    }
    insert?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "service.created",
        "service",
        Some(id.to_string()),
        &format!("Layanan {code} - {name} dibuat"),
        json!({ "code": code, "name": name }),
    )
    .await?;
    let row = load_service(&state, id).await?.ok_or_else(|| AppError::internal("Layanan tidak ditemukan"))?;
    Ok(json_created(service_json(&row)))
}

pub async fn update_service(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(service_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let sid = Uuid::parse_str(service_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let mut row: Option<ServiceRow> = sqlx::query_as("SELECT * FROM services WHERE id = $1 AND branch_id = $2")
        .bind(sid)
        .bind(scope.branch.id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(mut row) = row.take() else {
        return Err(AppError::not_found("Layanan tidak ditemukan"));
    };
    let obj = payload.as_object().ok_or_else(|| AppError::unprocessable("Payload tidak valid"))?;
    let mut changed: BTreeSet<String> = BTreeSet::new();
    for (k, v) in obj {
        if v.is_null() {
            return Err(AppError::unprocessable("Field layanan tidak boleh null"));
        }
        changed.insert(k.clone());
        match k.as_str() {
            "code" => row.code = v.as_str().ok_or_else(|| AppError::unprocessable("Field layanan tidak valid"))?.trim().to_uppercase(),
            "name" => row.name = v.as_str().ok_or_else(|| AppError::unprocessable("Field layanan tidak valid"))?.trim().to_string(),
            "avg_duration_minutes" => {
                let n = v.as_i64().ok_or_else(|| AppError::unprocessable("Field layanan tidak valid"))?;
                if !(1..=240).contains(&n) { return Err(AppError::unprocessable("Durasi layanan tidak valid")); }
                row.avg_duration_minutes = n as i32;
            }
            "active" => row.active = v.as_bool().ok_or_else(|| AppError::unprocessable("Field layanan tidak valid"))?,
            "sort_order" => row.sort_order = v.as_i64().ok_or_else(|| AppError::unprocessable("Field layanan tidak valid"))? as i32,
            _ => return Err(AppError::unprocessable("Field layanan tidak dikenal")),
        }
    }
    validate_standard_service(&row.code, &row.name)?;
    let update = sqlx::query(
        "UPDATE services SET code = $2, name = $3, avg_duration_minutes = $4, active = $5, sort_order = $6, updated_at = NOW() WHERE id = $1",
    )
    .bind(row.id)
    .bind(&row.code)
    .bind(&row.name)
    .bind(row.avg_duration_minutes)
    .bind(row.active)
    .bind(row.sort_order)
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &update {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Kode layanan sudah digunakan"));
        }
    }
    update?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "service.updated",
        "service",
        Some(row.id.to_string()),
        &format!("Layanan {} - {} diperbarui", row.code, row.name),
        json!({ "changed_fields": changed }),
    )
    .await?;
    let updated = load_service(&state, row.id).await?.ok_or_else(|| AppError::internal("Layanan tidak ditemukan"))?;
    Ok(json_ok(service_json(&updated)))
}

pub async fn delete_service(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(service_id): Path<String>,
) -> Result<Response, AppError> {
    let sid = Uuid::parse_str(service_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let row: Option<ServiceRow> = sqlx::query_as("SELECT * FROM services WHERE id = $1 AND branch_id = $2")
        .bind(sid)
        .bind(scope.branch.id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(row) = row else {
        return Err(AppError::not_found("Layanan tidak ditemukan"));
    };
    if standard_service_names().contains_key(row.code.as_str()) {
        return Err(AppError::conflict("Layanan standar tidak dapat dihapus; nonaktifkan jika perlu"));
    }
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE branch_id = $1 AND service_id = $2")
        .bind(scope.branch.id)
        .bind(sid)
        .fetch_one(&state.pool)
        .await?;
    if used > 0 {
        return Err(AppError::conflict("Layanan sudah memiliki riwayat tiket; nonaktifkan saja"));
    }
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM counters WHERE branch_id = $1 AND service_id = $2")
        .bind(scope.branch.id)
        .bind(sid)
        .fetch_one(&state.pool)
        .await?;
    if assigned > 0 {
        return Err(AppError::conflict("Layanan masih digunakan counter; nonaktifkan saja"));
    }
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "service.deleted",
        "service",
        Some(row.id.to_string()),
        &format!("Layanan {} - {} dihapus", row.code, row.name),
        json!({ "code": row.code, "name": row.name }),
    )
    .await?;
    sqlx::query("DELETE FROM services WHERE id = $1").bind(sid).execute(&state.pool).await?;
    Ok(empty_no_content())
}

pub async fn list_counters(State(state): State<AppState>, scope: BranchScope) -> Result<Response, AppError> {
    let rows: Vec<CounterRow> = if scope.user.is_superadmin() {
        sqlx::query_as("SELECT * FROM counters WHERE branch_id = $1 ORDER BY name")
            .bind(scope.branch.id)
            .fetch_all(&state.pool)
            .await?
    } else {
        sqlx::query_as("SELECT * FROM counters WHERE branch_id = $1 AND active = TRUE ORDER BY name")
            .bind(scope.branch.id)
            .fetch_all(&state.pool)
            .await?
    };
    let mut out = Vec::with_capacity(rows.len());
    for c in &rows {
        let svc = match c.service_id {
            Some(sid) => load_service(&state, sid).await?,
            None => None,
        };
        out.push(counter_json(c, svc.as_ref()));
    }
    Ok(json_ok(Value::Array(out)))
}

pub async fn counter_source(State(state): State<AppState>, _scope: BranchScope) -> Response {
    json_ok(json!({ "source": if state.config.monitor_cs_enabled { "monitor_cs" } else { "local" } }))
}

pub async fn create_counter(
    State(state): State<AppState>,
    scope: BranchScope,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    if !scope.user.is_superadmin() {
        return Err(AppError::forbidden("Akun cabang tidak dapat menambah counter"));
    }
    ensure_locally_managed(&state).await?;
    let name = payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s.len() <= 80).ok_or_else(|| AppError::unprocessable("Nama counter tidak valid"))?;
    let service_id = match payload.get("service_id") {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format service_id tidak valid"))?),
        _ => None,
    };
    if let Some(sid) = service_id {
        let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM services WHERE id = $1 AND branch_id = $2")
            .bind(sid)
            .bind(scope.branch.id)
            .fetch_optional(&state.pool)
            .await?;
        if exists.is_none() {
            return Err(AppError::not_found("Layanan tidak ditemukan"));
        }
    }
    let active = payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let id = Uuid::new_v4();
    let insert = sqlx::query(
        "INSERT INTO counters (id, branch_id, name, service_id, active, paused, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,FALSE,$6,$7)",
    )
    .bind(id)
    .bind(scope.branch.id)
    .bind(&name)
    .bind(service_id)
    .bind(active)
    .bind(now())
    .bind(now())
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &insert {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Nama counter sudah digunakan"));
        }
    }
    insert?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "counter.created",
        "counter",
        Some(id.to_string()),
        &format!("Counter {name} dibuat"),
        json!({ "service_id": service_id.map(|s| s.to_string()) }),
    )
    .await?;
    let counter = load_counter(&state, id).await?.ok_or_else(|| AppError::internal("Counter tidak ditemukan"))?;
    let svc = match service_id {
        Some(sid) => load_service(&state, sid).await?,
        None => None,
    };
    Ok(json_created(counter_json(&counter, svc.as_ref())))
}

pub async fn update_counter(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(counter_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    if !scope.user.is_superadmin() {
        return Err(AppError::forbidden("Akun cabang tidak dapat mengubah counter"));
    }
    ensure_locally_managed(&state).await?;
    let cid = Uuid::parse_str(counter_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let mut counter: Option<CounterRow> = sqlx::query_as("SELECT * FROM counters WHERE id = $1 AND branch_id = $2")
        .bind(cid)
        .bind(scope.branch.id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(mut counter) = counter.take() else {
        return Err(AppError::not_found("Counter tidak ditemukan"));
    };
    let obj = payload.as_object().ok_or_else(|| AppError::unprocessable("Payload tidak valid"))?;
    let mut changed: BTreeSet<String> = BTreeSet::new();
    for (k, v) in obj {
        changed.insert(k.clone());
        match k.as_str() {
            "name" => {
                let name = v.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s.len() <= 80).ok_or_else(|| AppError::unprocessable("Nama counter tidak valid"))?;
                counter.name = name;
            }
            "service_id" => {
                counter.service_id = match v {
                    Value::Null => None,
                    Value::String(s) if s.trim().is_empty() => None,
                    Value::String(s) => {
                        let sid = Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format service_id tidak valid"))?;
                        let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM services WHERE id = $1 AND branch_id = $2")
                            .bind(sid)
                            .bind(scope.branch.id)
                            .fetch_optional(&state.pool)
                            .await?;
                        if exists.is_none() {
                            return Err(AppError::not_found("Layanan tidak ditemukan"));
                        }
                        Some(sid)
                    }
                    _ => return Err(AppError::unprocessable("Field counter tidak valid")),
                };
            }
            "active" => counter.active = v.as_bool().ok_or_else(|| AppError::unprocessable("Field counter tidak valid"))?,
            "paused" => counter.paused = v.as_bool().ok_or_else(|| AppError::unprocessable("Field counter tidak valid"))?,
            _ => return Err(AppError::unprocessable("Field counter tidak dikenal")),
        }
    }
    let update = sqlx::query(
        "UPDATE counters SET name = $2, service_id = $3, active = $4, paused = $5, updated_at = NOW() WHERE id = $1",
    )
    .bind(counter.id)
    .bind(&counter.name)
    .bind(counter.service_id)
    .bind(counter.active)
    .bind(counter.paused)
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &update {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Nama counter sudah digunakan"));
        }
    }
    update?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "counter.updated",
        "counter",
        Some(counter.id.to_string()),
        &format!("Counter {} diperbarui", counter.name),
        json!({ "changed_fields": changed }),
    )
    .await?;
    let updated = load_counter(&state, counter.id).await?.ok_or_else(|| AppError::internal("Counter tidak ditemukan"))?;
    let svc = match updated.service_id {
        Some(sid) => load_service(&state, sid).await?,
        None => None,
    };
    Ok(json_ok(counter_json(&updated, svc.as_ref())))
}

pub async fn delete_counter(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(counter_id): Path<String>,
) -> Result<Response, AppError> {
    if !scope.user.is_superadmin() {
        return Err(AppError::forbidden("Akun cabang tidak dapat menghapus counter"));
    }
    ensure_locally_managed(&state).await?;
    let cid = Uuid::parse_str(counter_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let counter: Option<CounterRow> = sqlx::query_as("SELECT * FROM counters WHERE id = $1 AND branch_id = $2")
        .bind(cid)
        .bind(scope.branch.id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(counter) = counter else {
        return Err(AppError::not_found("Counter tidak ditemukan"));
    };
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE branch_id = $1 AND counter_id = $2")
        .bind(scope.branch.id)
        .bind(cid)
        .fetch_one(&state.pool)
        .await?;
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE branch_id = $1 AND counter_id = $2")
        .bind(scope.branch.id)
        .bind(cid)
        .fetch_one(&state.pool)
        .await?;
    if used > 0 || assigned > 0 {
        return Err(AppError::conflict("Counter masih digunakan; nonaktifkan saja"));
    }
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "counter.deleted",
        "counter",
        Some(counter.id.to_string()),
        &format!("Counter {} dihapus", counter.name),
        json!({}),
    )
    .await?;
    sqlx::query("DELETE FROM counters WHERE id = $1").bind(cid).execute(&state.pool).await?;
    Ok(empty_no_content())
}

pub async fn list_staff(State(state): State<AppState>, scope: BranchScope) -> Result<Response, AppError> {
    let _ = sync_branch_staff_from_sheet(&state, &scope.branch, false).await;
    let rows: Vec<UserRow> = sqlx::query_as(
        "SELECT * FROM users WHERE branch_id = $1 AND role IN ('admin','staff') ORDER BY name",
    )
    .bind(scope.branch.id)
    .fetch_all(&state.pool)
    .await?;
    let branch = get_branch_by_id(&state, scope.branch.id).await?;
    let items: Vec<Value> = rows.iter().map(|u| user_json(u, Some(&branch))).collect();
    Ok(json_ok(Value::Array(items)))
}

pub async fn staff_directory(
    State(state): State<AppState>,
    scope: BranchScope,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let refresh = qbool(&q, "refresh", false);
    let search = qget(&q, "search").map(|s| s.trim().to_lowercase());
    let (source, synced_at, rows) = match get_staff_directory_entries(&state, refresh, 30).await {
        Ok((s, at, rows)) => (s, at, rows),
        Err(_) => ("api_unavailable".to_string(), None, Vec::new()),
    };
    let matched: Vec<Value> = rows
        .iter()
        .filter(|row| {
            crate::services::staff_directory::branch_label_matches(&scope.branch.name, &row.branch_label)
                || crate::services::staff_directory::branch_label_matches(&scope.branch.code, &row.branch_label)
        })
        .filter(|row| match &search {
            None => true,
            Some(term) => [&row.nip, &row.name, &row.position, &row.sub_division, &row.company, &row.branch_label]
                .iter()
                .any(|v| v.to_lowercase().contains(term)),
        })
        .map(|row| row.to_json())
        .collect();
    let total = matched.len();
    let body = json!({
        "total": total,
        "limit": if total == 0 { 1 } else { total },
        "offset": 0,
        "source": source,
        "synced_at": ts_opt(synced_at),
        "items": matched,
    });
    Ok(json_ok(body))
}

fn required_str(payload: &Value, key: &str, min: usize, max: usize) -> Result<String, AppError> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= min && s.len() <= max)
        .ok_or_else(|| AppError::unprocessable(format!("Field {key} tidak valid")))
}

pub async fn create_staff(
    State(state): State<AppState>,
    scope: BranchScope,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let name = required_str(&payload, "name", 2, 120)?;
    let email = required_str(&payload, "email", 3, 255)?.to_lowercase();
    if !crate::db::valid_email(&email) {
        return Err(AppError::unprocessable("Format email tidak valid"));
    }
    let password = payload.get("password").and_then(|v| v.as_str()).filter(|s| s.len() >= 8 && s.len() <= 200).ok_or_else(|| AppError::unprocessable("Password minimal 8 karakter"))?;
    let role = payload.get("role").and_then(|v| v.as_str()).unwrap_or("staff").trim().to_lowercase();
    if !matches!(role.as_str(), "superadmin" | "admin" | "staff") {
        return Err(AppError::unprocessable("Role tidak valid"));
    }
    if role == "superadmin" {
        return Err(AppError::forbidden("SUPERADMIN hanya dibuat dari dashboard pusat"));
    }
    if let Some(v) = payload.get("branch_id") {
        if !v.is_null() {
            let bid = v.as_str().and_then(|s| Uuid::parse_str(s.trim()).ok());
            if bid != Some(scope.branch.id) {
                return Err(AppError::forbidden("Pengguna harus berada di cabang aktif"));
            }
        }
    }
    let counter_id = match payload.get("counter_id") {
        Some(Value::String(s)) if !s.trim().is_empty() => {
            let cid = Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format counter_id tidak valid"))?;
            let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM counters WHERE id = $1 AND branch_id = $2")
                .bind(cid)
                .bind(scope.branch.id)
                .fetch_optional(&state.pool)
                .await?;
            if exists.is_none() {
                return Err(AppError::not_found("Counter tidak ditemukan"));
            }
            Some(cid)
        }
        _ => None,
    };
    let active = payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let id = Uuid::new_v4();
    let hash = hash_password(password)?;
    let insert = sqlx::query(
        "INSERT INTO users (id, branch_id, name, email, password_hash, role, counter_id, active, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(id)
    .bind(scope.branch.id)
    .bind(&name)
    .bind(&email)
    .bind(&hash)
    .bind(&role)
    .bind(counter_id)
    .bind(active)
    .bind(now())
    .bind(now())
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &insert {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Email sudah digunakan"));
        }
    }
    insert?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "user.created",
        "user",
        Some(id.to_string()),
        &format!("Akun {role} {name} dibuat"),
        json!({ "name": name, "email": email, "role": role }),
    )
    .await?;
    let row: UserRow = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(id).fetch_one(&state.pool).await?;
    Ok(json_created(user_json(&row, Some(&scope.branch))))
}

async fn ensure_branch_admin_remains(
    state: &AppState,
    user: &UserRow,
    resulting_role: &str,
    resulting_active: bool,
) -> Result<(), AppError> {
    if user.role == "admin" && (resulting_role != "admin" || !resulting_active) {
        let remaining: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users WHERE branch_id = $1 AND role = 'admin' AND active = TRUE AND id <> $2",
        )
        .bind(user.branch_id)
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
        if remaining == 0 {
            return Err(AppError::conflict("Minimal satu admin aktif harus tersisa di cabang"));
        }
    }
    Ok(())
}

pub async fn update_staff(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(user_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let uid = Uuid::parse_str(user_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let user: Option<UserRow> = sqlx::query_as(
        "SELECT * FROM users WHERE id = $1 AND branch_id = $2 AND role IN ('admin','staff')",
    )
    .bind(uid)
    .bind(scope.branch.id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(mut user) = user else {
        return Err(AppError::not_found("Pengguna tidak ditemukan"));
    };
    let mut values = payload.as_object().cloned().ok_or_else(|| AppError::unprocessable("Payload tidak valid"))?;
    if values.get("role").and_then(|v| v.as_str()) == Some("superadmin") {
        return Err(AppError::forbidden("SUPERADMIN hanya dikelola dari dashboard pusat"));
    }
    if let Some(v) = values.remove("branch_id") {
        let requested = v.as_str().and_then(|s| Uuid::parse_str(s.trim()).ok());
        if requested != Some(scope.branch.id) {
            return Err(AppError::forbidden("Pemindahan cabang hanya dilakukan SUPERADMIN"));
        }
    }
    if values.get("active").and_then(|v| v.as_bool()) == Some(false) && user.id == scope.user.id {
        return Err(AppError::conflict("Tidak dapat menonaktifkan akun sendiri"));
    }
    if values.contains_key("role") && user.id == scope.user.id {
        return Err(AppError::conflict("Tidak dapat mengubah role akun sendiri"));
    }
    if let Some(v) = values.get("counter_id") {
        if !v.is_null() {
            if let Some(cid_str) = v.as_str().filter(|s| !s.trim().is_empty()) {
                let cid = Uuid::parse_str(cid_str.trim()).map_err(|_| AppError::unprocessable("Format counter_id tidak valid"))?;
                let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM counters WHERE id = $1 AND branch_id = $2")
                    .bind(cid)
                    .bind(scope.branch.id)
                    .fetch_optional(&state.pool)
                    .await?;
                if exists.is_none() {
                    return Err(AppError::not_found("Counter tidak ditemukan"));
                }
            }
        }
    }
    let changed_fields: Vec<String> = {
        let mut s: Vec<String> = values.keys().cloned().collect();
        s.sort();
        s
    };
    let joblike = values.remove("password").and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string));
    let resulting_role = values.get("role").and_then(|v| v.as_str()).unwrap_or(&user.role).to_string();
    let resulting_active = values.get("active").and_then(|v| v.as_bool()).unwrap_or(user.active);
    ensure_branch_admin_remains(&state, &user, &resulting_role, resulting_active).await?;
    if let Some(v) = values.get("name") {
        user.name = v.as_str().ok_or_else(|| AppError::unprocessable("Field pengguna tidak valid"))?.trim().to_string();
    }
    if let Some(v) = values.get("email") {
        user.email = v.as_str().ok_or_else(|| AppError::unprocessable("Field pengguna tidak valid"))?.trim().to_lowercase();
        if !crate::db::valid_email(&user.email) {
            return Err(AppError::unprocessable("Format email tidak valid"));
        }
    }
    if let Some(v) = values.get("role") {
        let r = v.as_str().ok_or_else(|| AppError::unprocessable("Field pengguna tidak valid"))?.to_string();
        if !matches!(r.as_str(), "admin" | "staff") {
            return Err(AppError::unprocessable("Role tidak valid"));
        }
        user.role = r;
    }
    if let Some(v) = values.get("counter_id") {
        user.counter_id = match v {
            Value::Null => None,
            Value::String(s) if s.trim().is_empty() => None,
            Value::String(s) => Some(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format counter_id tidak valid"))?),
            _ => return Err(AppError::unprocessable("Field counter_id tidak valid")),
        };
    }
    if let Some(v) = values.get("active") {
        user.active = v.as_bool().ok_or_else(|| AppError::unprocessable("Field pengguna tidak valid"))?;
    }
    if let Some(password) = joblike.as_deref() {
        if password.len() < 8 {
            return Err(AppError::unprocessable("Password minimal 8 karakter"));
        }
        user.password_hash = hash_password(password)?;
        user.password_change_count = 0;
    }
    let update = sqlx::query(
        "UPDATE users SET name = $2, email = $3, role = $4, counter_id = $5, active = $6, password_hash = $7, password_change_count = $8, updated_at = NOW() WHERE id = $1",
    )
    .bind(user.id)
    .bind(&user.name)
    .bind(&user.email)
    .bind(&user.role)
    .bind(user.counter_id)
    .bind(user.active)
    .bind(&user.password_hash)
    .bind(user.password_change_count)
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &update {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Email sudah digunakan"));
        }
    }
    update?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "user.updated",
        "user",
        Some(user.id.to_string()),
        &format!("Akun {} diperbarui", user.name),
        json!({
            "changed_fields": changed_fields,
            "password_changed": joblike.is_some(),
            "name": user.name,
            "email": user.email,
            "role": user.role,
            "active": user.active,
        }),
    )
    .await?;
    let updated: UserRow = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(user.id).fetch_one(&state.pool).await?;
    let branch = load_branch(&state, scope.branch.id).await?;
    Ok(json_ok(user_json(&updated, branch.as_ref())))
}

pub async fn delete_staff(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(user_id): Path<String>,
) -> Result<Response, AppError> {
    if !scope.user.is_superadmin() {
        return Err(AppError::forbidden("Akun cabang tidak dapat menghapus akun staf"));
    }
    let uid = Uuid::parse_str(user_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let user: Option<UserRow> = sqlx::query_as(
        "SELECT * FROM users WHERE id = $1 AND branch_id = $2 AND role IN ('admin','staff')",
    )
    .bind(uid)
    .bind(scope.branch.id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(user) = user else {
        return Err(AppError::not_found("Pengguna tidak ditemukan"));
    };
    if user.id == scope.user.id {
        return Err(AppError::conflict("Tidak dapat menghapus akun sendiri"));
    }
    ensure_branch_admin_remains(&state, &user, &user.role, false).await?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "user.deleted",
        "user",
        Some(user.id.to_string()),
        &format!("Akun {} dihapus", user.name),
        json!({ "name": user.name, "email": user.email, "role": user.role }),
    )
    .await?;
    sqlx::query("DELETE FROM users WHERE id = $1").bind(user.id).execute(&state.pool).await?;
    Ok(empty_no_content())
}

pub async fn list_jobs(
    State(state): State<AppState>,
    scope: BranchScope,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let limit = qint(&q, "limit", 200, 1, 500)?;
    let status = qget(&q, "status").map(|s| s.to_string());
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("SELECT * FROM jobs WHERE branch_id = ");
    qb.push_bind(scope.branch.id);
    if let Some(st) = &status {
        qb.push(" AND status = ").push_bind(st.clone());
    }
    qb.push(" ORDER BY created_at DESC LIMIT ").push_bind(limit);
    let rows: Vec<JobRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let mut cq: QueryBuilder<Postgres> = QueryBuilder::new("SELECT COUNT(*) FROM jobs WHERE branch_id = ");
    cq.push_bind(scope.branch.id);
    if let Some(st) = &status {
        cq.push(" AND status = ").push_bind(st.clone());
    }
    let total: i64 = cq.build_query_scalar().fetch_one(&state.pool).await?;
    let items: Vec<Value> = rows.iter().map(job_json).collect();
    Ok(json_ok(json!({ "items": items, "total": total })))
}

pub async fn retry_job(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(job_id): Path<String>,
) -> Result<Response, AppError> {
    let jid = Uuid::parse_str(job_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM jobs WHERE id = $1 AND branch_id = $2")
        .bind(jid)
        .bind(scope.branch.id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::not_found("Job tidak ditemukan"));
    }
    let job = retry_failed_job(&state, jid).await?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "job.retried",
        "job",
        Some(job.id.to_string()),
        &format!("Job {} diulang", job.job_type),
        json!({ "job_type": job.job_type }),
    )
    .await?;
    Ok(json_ok(job_json(&job)))
}

fn settings_array(map: &Map<String, Value>) -> Value {
    Value::Array(map.iter().map(|(k, v)| json!({ "key": k, "value": v })).collect())
}

pub async fn get_admin_settings(State(state): State<AppState>, scope: BranchScope) -> Result<Response, AppError> {
    let map = get_settings_map(&state, Some(scope.branch.id)).await?;
    Ok(json_ok(settings_array(&map)))
}

fn parse_numeric_setting(val: &Value) -> Option<i64> {
    if val.is_boolean() {
        return None;
    }
    if let Some(n) = val.as_i64() {
        return Some(n);
    }
    if let Some(f) = val.as_f64() {
        return Some(f as i64);
    }
    val.as_str().and_then(|s| s.trim().parse::<i64>().ok())
}

pub async fn update_admin_settings(
    State(state): State<AppState>,
    scope: BranchScope,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let current = get_settings_map(&state, Some(scope.branch.id)).await?;
    let raw_settings = payload
        .get("settings")
        .and_then(|v| v.as_object())
        .cloned()
        .ok_or_else(|| AppError::unprocessable("Field settings wajib berupa objek"))?;
    let mut updates = raw_settings;
    if updates.get("wa_templates").map(|v| v.is_object()).unwrap_or(false)
        && current.get("wa_templates").map(|v| v.is_object()).unwrap_or(false)
    {
        let mut merged = current.get("wa_templates").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        if let Some(incoming) = updates.get("wa_templates").and_then(|v| v.as_object()) {
            for (k, v) in incoming {
                merged.insert(k.clone(), v.clone());
            }
        }
        updates.insert("wa_templates".to_string(), Value::Object(merged));
    }
    let mut values = current.clone();
    for (k, v) in &updates {
        values.insert(k.clone(), v.clone());
    }
    let opening_raw = values.get("opening_time").map(|v| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }).unwrap_or_default();
    let closing_raw = values.get("closing_time").map(|v| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }).unwrap_or_default();
    let opening = parse_time_minutes(&opening_raw).ok_or_else(|| AppError::unprocessable("Format jam harus HH:MM"))?;
    let closing = parse_time_minutes(&closing_raw).ok_or_else(|| AppError::unprocessable("Format jam harus HH:MM"))?;
    if opening >= closing {
        return Err(AppError::unprocessable("Jam tutup harus setelah jam buka"));
    }
    for (key, min, max) in [
        ("reminder_threshold", 1i64, 20i64),
        ("qr_ttl_seconds", 30, 3600),
        ("session_ttl_seconds", 60, 3600),
        ("booking_slot_capacity", 1, 100),
    ] {
        if !updates.contains_key(key) {
            continue;
        }
        let val = updates.get(key).cloned().unwrap_or(Value::Null);
        if val.is_boolean() {
            return Err(AppError::unprocessable(format!("Nilai {key} harus angka")));
        }
        let Some(numeric) = parse_numeric_setting(&val) else {
            return Err(AppError::unprocessable(format!("Nilai {key} harus angka")));
        };
        if numeric < min || numeric > max {
            return Err(AppError::unprocessable(format!("Nilai {key} di luar rentang")));
        }
        updates.insert(key.to_string(), json!(numeric));
        values.insert(key.to_string(), json!(numeric));
    }
    if let Some(tpl) = updates.get("wa_templates") {
        let ok = tpl.as_object().map(|m| template_keys().iter().all(|k| m.get(*k).map(|v| v.is_string()).unwrap_or(false))).unwrap_or(false);
        if !ok {
            return Err(AppError::unprocessable("Template WhatsApp tidak lengkap"));
        }
    }
    for key in ["tv_video_enabled", "gold_prices_enabled"] {
        if let Some(v) = updates.get(key) {
            if !v.is_boolean() {
                return Err(AppError::unprocessable(format!("Nilai {key} harus benar atau salah")));
            }
        }
    }
    if let Some(v) = updates.get("tv_video_url").cloned() {
        let cleaned = validate_video_url(&state, &v, &scope.user, &scope.branch).await?;
        updates.insert("tv_video_url".to_string(), json!(cleaned.clone()));
        values.insert("tv_video_url".to_string(), json!(cleaned));
    }
    if let Some(v) = updates.get("tv_video_title").cloned() {
        let title = v.as_str().map(|s| s.trim().to_string()).ok_or_else(|| AppError::unprocessable("Judul video maksimal 120 karakter"))?;
        if title.chars().count() > 120 {
            return Err(AppError::unprocessable("Judul video maksimal 120 karakter"));
        }
        updates.insert("tv_video_title".to_string(), json!(title.clone()));
        values.insert("tv_video_title".to_string(), json!(title));
    }
    let video_url = updates
        .get("tv_video_url")
        .or_else(|| current.get("tv_video_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if values.get("tv_video_enabled").and_then(|v| v.as_bool()) == Some(true) && video_url.is_empty() {
        return Err(AppError::unprocessable("URL video wajib diisi jika video aktif"));
    }
    set_settings(&state, &updates, Some(scope.branch.id)).await?;
    let mut changed_fields: Vec<String> = updates.keys().cloned().collect();
    changed_fields.sort();
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "settings.updated",
        "settings",
        Some(scope.branch.id.to_string()),
        "Pengaturan cabang diperbarui",
        json!({ "changed_fields": changed_fields }),
    )
    .await?;
    let realtime_keys = ["tv_video_enabled", "tv_video_url", "tv_video_title", "gold_prices_enabled"];
    if updates.keys().any(|k| realtime_keys.contains(&k.as_str())) {
        enqueue_realtime_event(&state, &format!("display.{}", scope.branch.code), "display.updated", json!({})).await;
    }
    let map = get_settings_map(&state, Some(scope.branch.id)).await?;
    Ok(json_ok(settings_array(&map)))
}

pub async fn list_tickets(
    State(state): State<AppState>,
    scope: BranchScope,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let date = match qget(&q, "date") {
        Some(v) => Some(parse_date(v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?),
        None => None,
    };
    let status = qget(&q, "status").map(|s| s.to_string());
    let service_id = quuid(&q, "service_id")?;
    let search = qget(&q, "search").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let limit = qint(&q, "limit", 200, 1, 500)?;
    if let Some(sid) = service_id {
        let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM services WHERE id = $1 AND branch_id = $2")
            .bind(sid)
            .bind(scope.branch.id)
            .fetch_optional(&state.pool)
            .await?;
        if exists.is_none() {
            return Err(AppError::not_found("Layanan tidak ditemukan"));
        }
    }
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("SELECT * FROM tickets WHERE branch_id = ");
    qb.push_bind(scope.branch.id);
    if let Some(dt) = date {
        qb.push(" AND ticket_date = ").push_bind(dt);
    }
    if let Some(st) = &status {
        qb.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(sid) = service_id {
        qb.push(" AND service_id = ").push_bind(sid);
    }
    if let Some(term) = &search {
        let like = format!("%{term}%");
        qb.push(" AND (ticket_code ILIKE ").push_bind(like.clone())
            .push(" OR customer_name ILIKE ").push_bind(like.clone())
            .push(" OR phone ILIKE ").push_bind(like).push(")");
    }
    qb.push(" ORDER BY created_at DESC LIMIT ").push_bind(limit);
    let rows: Vec<TicketRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let mut cq: QueryBuilder<Postgres> = QueryBuilder::new("SELECT COUNT(*) FROM tickets WHERE branch_id = ");
    cq.push_bind(scope.branch.id);
    if let Some(dt) = date {
        cq.push(" AND ticket_date = ").push_bind(dt);
    }
    if let Some(st) = &status {
        cq.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(sid) = service_id {
        cq.push(" AND service_id = ").push_bind(sid);
    }
    if let Some(term) = &search {
        let like = format!("%{term}%");
        cq.push(" AND (ticket_code ILIKE ").push_bind(like.clone())
            .push(" OR customer_name ILIKE ").push_bind(like.clone())
            .push(" OR phone ILIKE ").push_bind(like).push(")");
    }
    let total: i64 = cq.build_query_scalar().fetch_one(&state.pool).await?;
    let mut items = Vec::with_capacity(rows.len());
    for t in &rows {
        items.push(ticket_admin_json_state(&state, t).await?);
    }
    Ok(json_ok(json!({ "items": items, "total": total })))
}

pub async fn update_xrf(
    State(state): State<AppState>,
    scope: BranchScope,
    Path(ticket_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let tid = Uuid::parse_str(ticket_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let mut ticket: Option<TicketRow> = sqlx::query_as("SELECT * FROM tickets WHERE id = $1 AND branch_id = $2")
        .bind(tid)
        .bind(scope.branch.id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(mut ticket) = ticket.take() else {
        return Err(AppError::not_found("Tiket tidak ditemukan"));
    };
    let obj = payload.as_object().ok_or_else(|| AppError::unprocessable("Payload tidak valid"))?;
    let mut changed = BTreeSet::new();
    for (k, v) in obj {
        match k.as_str() {
            "xrf_reference" => {
                let val = match v {
                    Value::Null => None,
                    Value::String(s) => {
                        let t = s.trim().to_string();
                        if t.chars().count() > 160 {
                            return Err(AppError::unprocessable("xrf_reference maksimal 160 karakter"));
                        }
                        if t.is_empty() { None } else { Some(t) }
                    }
                    _ => return Err(AppError::unprocessable("Field xrf_reference tidak valid")),
                };
                ticket.xrf_reference = val;
                changed.insert("xrf_reference".to_string());
            }
            "xrf_result" => {
                let val = match v {
                    Value::Null => None,
                    Value::String(s) => {
                        let t = s.trim().to_string();
                        if t.chars().count() > 5000 {
                            return Err(AppError::unprocessable("xrf_result maksimal 5000 karakter"));
                        }
                        if t.is_empty() { None } else { Some(t) }
                    }
                    _ => return Err(AppError::unprocessable("Field xrf_result tidak valid")),
                };
                ticket.xrf_result = val;
                changed.insert("xrf_result".to_string());
            }
            _ => return Err(AppError::unprocessable("Field tidak dikenal")),
        }
    }
    sqlx::query("UPDATE tickets SET xrf_reference = $2, xrf_result = $3 WHERE id = $1")
        .bind(ticket.id)
        .bind(&ticket.xrf_reference)
        .bind(&ticket.xrf_result)
        .execute(&state.pool)
        .await?;
    record_activity(
        &state,
        Some(&scope.user),
        None,
        Some(scope.branch.id),
        "ticket.xrf_updated",
        "ticket",
        Some(ticket.id.to_string()),
        &format!("Hasil XRF tiket {} diperbarui", ticket.ticket_code),
        json!({ "changed_fields": changed }),
    )
    .await?;
    let updated: TicketRow = sqlx::query_as("SELECT * FROM tickets WHERE id = $1 AND branch_id = $2")
        .bind(ticket.id)
        .bind(scope.branch.id)
        .fetch_one(&state.pool)
        .await?;
    let (service, counter, cs) = super::common::ticket_relations(&state, &updated).await?;
    Ok(json_ok(ticket_admin_json(&updated, &service, counter.as_ref(), cs.as_ref())))
}

pub fn _unused(_: &AdminUser, _: StatusCode, _: &Value) {
    let _ = (default_settings(), load_branch, load_counter, &qbool, &qint);
}
