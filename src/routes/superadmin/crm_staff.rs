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

// ---------- customer API config & external helpers ----------

pub(crate) async fn load_customer_api_state(state: &AppState) -> Result<(Option<DateTime<Utc>>, Map<String, Value>), AppError> {
    let row = sqlx::query("SELECT value, updated_at FROM settings WHERE key = $1")
        .bind(CUSTOMER_API_SETTING_KEY)
        .fetch_optional(&state.pool)
        .await?;
    match row {
        None => Ok((None, Map::new())),
        Some(r) => {
            let value: Value = r.try_get("value").unwrap_or_else(|_| json!({}));
            let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
            Ok((updated_at, value.as_object().cloned().unwrap_or_default()))
        }
    }
}

fn raw_str(raw: &Map<String, Value>, key: &str) -> String {
    raw.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn mask_api_key(value: Option<&str>) -> Option<String> {
    let v = value.filter(|s| !s.is_empty())?;
    if v.chars().count() <= 10 {
        let tail: String = v.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        Some(format!("••••{tail}"))
    } else {
        let head: String = v.chars().take(9).collect();
        let tail: String = {
            let chars: Vec<char> = v.chars().collect();
            let start = chars.len().saturating_sub(4);
            chars[start..].iter().collect()
        };
        Some(format!("{head}••••{tail}"))
    }
}

fn parse_iso_dt(value: Option<&str>) -> Option<DateTime<Utc>> {
    let s = value?.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .ok()
        .map(|n| n.and_utc())
}

fn external_usage_now(state: &AppState) -> (i64, i64) {
    let today = business_today(&state.config).to_string();
    let mut u = state.external_usage.lock().unwrap();
    u.roll(&today);
    (u.requests as i64, u.bytes as i64)
}

fn customer_api_response(
    raw: &Map<String, Value>,
    plain_key: Option<&str>,
    updated_at: Option<DateTime<Utc>>,
    req_used: i64,
    bytes_used: i64,
    plain_revealed: Option<String>,
) -> Value {
    json!({
        "enabled": raw.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false),
        "has_api_key": plain_key.map(|s| !s.is_empty()).unwrap_or(false),
        "api_key_masked": mask_api_key(plain_key),
        "api_key_label": if raw_str(raw, "api_key_label").is_empty() { "Integrasi Eksternal".to_string() } else { raw_str(raw, "api_key_label") },
        "notes": raw_str(raw, "notes"),
        "endpoint_path": "/api/external/customers",
        "staff_endpoint_path": "/api/external/staff",
        "staff_sheet_url": if raw_str(raw, "staff_sheet_url").is_empty() { DEFAULT_STAFF_SHEET_URL.to_string() } else { raw_str(raw, "staff_sheet_url") },
        "rate_limit_per_minute": raw.get("rate_limit_per_minute").and_then(|v| v.as_i64()).filter(|n| *n != 0).unwrap_or(60),
        "daily_quota": raw.get("daily_quota").and_then(|v| v.as_i64()).unwrap_or(5000),
        "max_limit_per_request": raw.get("max_limit_per_request").and_then(|v| v.as_i64()).filter(|n| *n != 0).unwrap_or(100),
        "max_response_kb": raw.get("max_response_kb").and_then(|v| v.as_i64()).filter(|n| *n != 0).unwrap_or(512),
        "allowed_ips": raw_str(raw, "allowed_ips"),
        "daily_requests_used": req_used,
        "daily_bytes_used": bytes_used,
        "updated_at": ts_opt(updated_at),
        "last_used_at": ts_opt(parse_iso_dt(Some(&raw_str(raw, "last_used_at")))),
        "plain_api_key": plain_revealed,
    })
}

pub async fn get_customer_api_config(
    State(state): State<AppState>,
    _u: SuperadminUser,
) -> Result<Response, AppError> {
    let (updated_at, raw) = load_customer_api_state(&state).await?;
    let plain = decrypt_secret(&state.config.secret_key, raw.get("api_key_encrypted").and_then(|v| v.as_str()))?;
    let (req_used, bytes_used) = external_usage_now(&state);
    Ok(json_ok(customer_api_response(&raw, plain.as_deref(), updated_at, req_used, bytes_used, None)))
}

pub async fn update_customer_api_config(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let (_, raw) = load_customer_api_state(&state).await?;
    let mut current_plain = decrypt_secret(&state.config.secret_key, raw.get("api_key_encrypted").and_then(|v| v.as_str()))?;
    let mut revealed: Option<String> = None;
    let clear_key = payload.get("clear_key").and_then(|v| v.as_bool()).unwrap_or(false);
    let generate = payload.get("generate_new_key").and_then(|v| v.as_bool()).unwrap_or(false);
    let provided_key = payload.get("api_key").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if clear_key {
        current_plain = None;
    } else if generate {
        let generated = format!("ant_cust_{}", token_urlsafe(24));
        current_plain = Some(generated.clone());
        revealed = Some(generated);
    } else if let Some(candidate) = provided_key {
        if candidate.len() < 16 {
            return Err(AppError::unprocessable("API Key minimal 16 karakter demi keamanan"));
        }
        current_plain = Some(candidate.clone());
        revealed = Some(candidate);
    }
    let enabled = payload.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    if enabled && current_plain.as_deref().unwrap_or("").is_empty() {
        return Err(AppError::unprocessable("Simpan atau generate API Key terlebih dahulu sebelum mengaktifkan akses API"));
    }
    let label = payload.get("api_key_label").and_then(|v| v.as_str()).unwrap_or("Integrasi Eksternal").trim().to_string();
    let label = if label.is_empty() { "Integrasi Eksternal".to_string() } else { label };
    let notes = payload.get("notes").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let staff_sheet_url = payload
        .get("staff_sheet_url")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| raw.get("staff_sheet_url").and_then(|v| v.as_str()).map(str::to_string).filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| DEFAULT_STAFF_SHEET_URL.to_string())
        .trim()
        .to_string();
    let rate = payload.get("rate_limit_per_minute").and_then(|v| v.as_i64()).unwrap_or(60);
    if !(1..=10000).contains(&rate) {
        return Err(AppError::unprocessable("rate_limit_per_minute di luar rentang"));
    }
    let daily_quota = payload.get("daily_quota").and_then(|v| v.as_i64()).unwrap_or(5000);
    if !(0..=1_000_000).contains(&daily_quota) {
        return Err(AppError::unprocessable("daily_quota di luar rentang"));
    }
    let max_limit = payload.get("max_limit_per_request").and_then(|v| v.as_i64()).unwrap_or(100);
    if !(1..=500).contains(&max_limit) {
        return Err(AppError::unprocessable("max_limit_per_request di luar rentang"));
    }
    let max_kb = payload.get("max_response_kb").and_then(|v| v.as_i64()).unwrap_or(512);
    if !(32..=10240).contains(&max_kb) {
        return Err(AppError::unprocessable("max_response_kb di luar rentang"));
    }
    let allowed_ips = payload.get("allowed_ips").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let encrypted = encrypt_secret(&state.config.secret_key, current_plain.as_deref())?;
    let new_value = json!({
        "enabled": enabled,
        "api_key_encrypted": encrypted,
        "api_key_label": label,
        "notes": notes,
        "staff_sheet_url": staff_sheet_url,
        "rate_limit_per_minute": rate,
        "daily_quota": daily_quota,
        "max_limit_per_request": max_limit,
        "max_response_kb": max_kb,
        "allowed_ips": allowed_ips,
        "last_used_at": raw.get("last_used_at").cloned().unwrap_or(Value::Null),
    });
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES ($1,$2,NOW()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(CUSTOMER_API_SETTING_KEY)
    .bind(&new_value)
    .execute(&state.pool)
    .await?;
    record_activity(
        &state,
        Some(&actor),
        None,
        None,
        "superadmin.customer_api.updated",
        "setting",
        Some(CUSTOMER_API_SETTING_KEY.to_string()),
        &format!("Pengaturan API diperbarui ({}, {rate} req/mnt)", if enabled { "Aktif" } else { "Nonaktif" }),
        json!({
            "enabled": enabled,
            "has_api_key": current_plain.as_deref().map(|s| !s.is_empty()).unwrap_or(false),
            "label": label,
            "rate_limit_per_minute": rate,
            "daily_quota": daily_quota,
            "max_response_kb": max_kb,
        }),
    ).await?;
    let (updated_at, saved_raw) = load_customer_api_state(&state).await?;
    let (req_used, bytes_used) = external_usage_now(&state);
    Ok(json_ok(customer_api_response(&saved_raw, current_plain.as_deref(), updated_at, req_used, bytes_used, revealed)))
}

// ---------- customers listing & bulk delete ----------

pub(crate) async fn query_customers(
    state: &AppState,
    branch_id: Option<Uuid>,
    search: Option<&str>,
    date_from: Option<NaiveDate>,
    date_to: Option<NaiveDate>,
    transaction_outcome: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Value, AppError> {
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT * FROM tickets WHERE (length(trim(coalesce(phone, ''))) > 0 OR length(trim(coalesce(customer_name, ''))) > 0)",
    );
    if let Some(bid) = branch_id {
        qb.push(" AND branch_id = ").push_bind(bid);
    }
    if let Some(df) = date_from {
        qb.push(" AND ticket_date >= ").push_bind(df);
    }
    if let Some(dt) = date_to {
        qb.push(" AND ticket_date <= ").push_bind(dt);
    }
    if let Some(outcome) = transaction_outcome.filter(|o| matches!(*o, "transacted" | "no_transaction")) {
        qb.push(" AND transaction_outcome = ").push_bind(outcome.to_string());
    }
    if let Some(term) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let like = format!("%{term}%");
        qb.push(" AND (customer_name ILIKE ").push_bind(like.clone()).push(" OR phone ILIKE ").push_bind(like).push(")");
    }
    qb.push(" ORDER BY queued_at DESC LIMIT 5000");
    let tickets: Vec<TicketRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let mut branches: HashMap<Uuid, Option<BranchRow>> = HashMap::new();
    let mut services: HashMap<Uuid, Option<ServiceRow>> = HashMap::new();
    let mut records: Vec<Value> = Vec::new();
    let mut index: HashMap<(Uuid, String), usize> = HashMap::new();
    for t in &tickets {
        let phone = t.phone.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let name = t.customer_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        if phone.is_none() && name.is_none() {
            continue;
        }
        let identity = match &phone {
            Some(p) => format!("phone:{p}"),
            None => format!("name:{}", name.as_deref().unwrap_or("").to_lowercase()),
        };
        let key = (t.branch_id, identity);
        if let Some(&idx) = index.get(&key) {
            let entry = &mut records[idx];
            entry["total_visits"] = json!(entry["total_visits"].as_i64().unwrap_or(0) + 1);
            if t.status == "completed" {
                entry["completed_visits"] = json!(entry["completed_visits"].as_i64().unwrap_or(0) + 1);
            }
            match t.transaction_outcome.as_deref() {
                Some("transacted") => entry["transacted_count"] = json!(entry["transacted_count"].as_i64().unwrap_or(0) + 1),
                Some("no_transaction") => entry["no_transaction_count"] = json!(entry["no_transaction_count"].as_i64().unwrap_or(0) + 1),
                _ => {}
            }
            if entry["customer_name"].is_null() {
                if let Some(n) = &name {
                    entry["customer_name"] = json!(n);
                }
            }
            if entry["phone"].is_null() {
                if let Some(p) = &phone {
                    entry["phone"] = json!(p);
                }
            }
            continue;
        }
        let branch = match branches.get(&t.branch_id) {
            Some(b) => b.clone(),
            None => {
                let b = load_branch(state, t.branch_id).await?;
                branches.insert(t.branch_id, b.clone());
                b
            }
        };
        let service = match services.get(&t.service_id) {
            Some(s) => s.clone(),
            None => {
                let s = load_service(state, t.service_id).await?;
                services.insert(t.service_id, s.clone());
                s
            }
        };
        let entry = json!({
            "branch_id": t.branch_id,
            "branch_code": branch.as_ref().map(|b| b.code.clone()).unwrap_or_else(|| "-".into()),
            "branch_name": branch.as_ref().map(|b| b.name.clone()).unwrap_or_else(|| "-".into()),
            "customer_name": name,
            "phone": phone,
            "total_visits": 1,
            "completed_visits": if t.status == "completed" { 1 } else { 0 },
            "transacted_count": if t.transaction_outcome.as_deref() == Some("transacted") { 1 } else { 0 },
            "no_transaction_count": if t.transaction_outcome.as_deref() == Some("no_transaction") { 1 } else { 0 },
            "last_visit_at": ts(t.queued_at),
            "last_ticket_code": t.ticket_code,
            "last_service_name": service.as_ref().map(|s| s.name.clone()),
            "last_status": t.status,
            "last_transaction_outcome": t.transaction_outcome,
            "last_xrf_result": t.xrf_result,
            "last_rating": t.satisfaction_rating,
            "last_rating_comment": t.satisfaction_comment,
        });
        index.insert(key, records.len());
        records.push(entry);
    }
    let total = records.len() as i64;
    let start = offset.max(0) as usize;
    let page: Vec<Value> = if start >= records.len() {
        Vec::new()
    } else {
        records.into_iter().skip(start).take(limit.max(0) as usize).collect()
    };
    Ok(json!({ "total": total, "limit": limit, "offset": offset, "items": page }))
}

pub async fn list_customers(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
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
    let limit = qint(&q, "limit", 50, 1, 500)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let body = query_customers(&state, branch_id, search.as_deref(), date_from, date_to, outcome.as_deref(), limit, offset).await?;
    Ok(json_ok(body))
}

pub async fn bulk_delete_customers(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let delete_all = payload.get("delete_all").and_then(|v| v.as_bool()).unwrap_or(false);
    let customers = payload.get("customers").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if !delete_all && customers.is_empty() {
        return Err(AppError::unprocessable("Pilih minimal satu data pelanggan atau gunakan hapus semua."));
    }
    let branch_id = match payload.get("branch_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format branch_id tidak valid"))?),
        _ => return Err(AppError::unprocessable("Format branch_id tidak valid")),
    };
    let ids: Vec<Uuid> = if delete_all {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT id FROM tickets WHERE (length(trim(coalesce(phone, ''))) > 0 OR length(trim(coalesce(customer_name, ''))) > 0)",
        );
        if let Some(bid) = branch_id { qb.push(" AND branch_id = ").push_bind(bid); }
        if let Some(o) = payload.get("transaction_outcome").and_then(|v| v.as_str()).filter(|o| matches!(*o, "transacted" | "no_transaction")) {
            qb.push(" AND transaction_outcome = ").push_bind(o.to_string());
        }
        if let Some(term) = payload.get("search").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            let like = format!("%{term}%");
            qb.push(" AND (customer_name ILIKE ").push_bind(like.clone()).push(" OR phone ILIKE ").push_bind(like).push(")");
        }
        qb.build_query_scalar::<Uuid>().fetch_all(&state.pool).await?
    } else {
        let mut clauses: QueryBuilder<Postgres> = QueryBuilder::new("SELECT id FROM tickets WHERE FALSE");
        for item in &customers {
            let bid = item.get("branch_id").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s.trim()).ok()).ok_or_else(|| AppError::unprocessable("Format branch_id tidak valid"))?;
            let phone = item.get("phone").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let name = item.get("customer_name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            if !phone.is_empty() {
                clauses.push(" OR (branch_id = ").push_bind(bid).push(" AND trim(coalesce(phone, '')) = ").push_bind(phone).push(")");
            } else if !name.is_empty() {
                clauses.push(" OR (branch_id = ").push_bind(bid)
                    .push(" AND length(trim(coalesce(phone, ''))) = 0 AND lower(trim(coalesce(customer_name, ''))) = ")
                    .push_bind(name.to_lowercase()).push(")");
            }
        }
        clauses.build_query_scalar::<Uuid>().fetch_all(&state.pool).await?
    };
    let deleted = delete_tickets_by_ids(&state, &ids).await?;
    if deleted > 0 {
        record_activity(
            &state,
            Some(&actor),
            None,
            branch_id,
            "superadmin.customers.bulk_deleted",
            "ticket",
            None,
            &format!("Menghapus {deleted} riwayat data customer ({})", if delete_all { "semua sesuai filter" } else { "terpilih" }),
            json!({
                "deleted_count": deleted,
                "delete_all": delete_all,
                "branch_id": branch_id.map(|b| b.to_string()),
            }),
        ).await?;
    }
    Ok(json_ok(json!({ "deleted_count": deleted })))
}

// ---------- staff directory & crm ----------

pub async fn sync_staff_directory(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
) -> Result<Response, AppError> {
    let res = sync_staff_directory_to_db(&state).await.map_err(staff_err)?;
    let total = res.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
    let created = res.get("created").and_then(|v| v.as_i64()).unwrap_or(0);
    let updated = res.get("updated").and_then(|v| v.as_i64()).unwrap_or(0);
    let deleted = res.get("deleted").and_then(|v| v.as_i64()).unwrap_or(0);
    record_activity(
        &state,
        Some(&actor),
        None,
        None,
        "superadmin.staff_directory.synced",
        "staff_directory",
        Some("sheet".to_string()),
        &format!("Sinkronisasi data staff ke PostgreSQL ({total} total, {created} baru, {updated} diperbarui)"),
        json!({ "total": total, "created": created, "updated": updated, "deleted": deleted }),
    ).await?;
    Ok(json_ok(res))
}

pub(crate) async fn query_staff_directory_response(
    state: &AppState,
    branch: Option<&str>,
    search: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Value, AppError> {
    let source = ensure_staff_directory_synced(state, 30).await.map_err(staff_err)?;
    let (total, rows) = query_staff_directory(state, branch, search, limit, offset).await;
    let items: Vec<Value> = rows.iter().map(|r| r.to_json()).collect();
    Ok(json!({
        "total": total,
        "limit": limit,
        "offset": offset,
        "source": source,
        "synced_at": Value::Null,
        "items": items,
    }))
}

pub async fn list_staff_directory(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let branch = qget(&q, "branch").map(str::to_string);
    let search = qget(&q, "search").map(str::to_string);
    let limit = qint(&q, "limit", 50, 1, 500)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let body = query_staff_directory_response(&state, branch.as_deref(), search.as_deref(), limit, offset).await?;
    Ok(json_ok(body))
}

pub async fn list_crm_customers(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let search = qget(&q, "search").map(str::to_string);
    let reviewed = qget(&q, "reviewed").map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"));
    let limit = qint(&q, "limit", 50, 1, 200)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let (total, rows, synced_at, last_error) = fetch_crm_customers_from_api(&state, search.as_deref(), reviewed, limit, offset).await;
    let cfg = &state.config;
    let configured = !cfg.crm_api_base_url.trim().is_empty() && !cfg.crm_api_key.trim().is_empty();
    let max_crm_id = rows.iter().filter_map(|r| r.get("crm_id").and_then(|v| v.as_i64())).max().unwrap_or(0);
    Ok(json_ok(json!({
        "total": total,
        "items": rows,
        "sync_status": {
            "enabled": cfg.crm_api_enabled,
            "configured": configured,
            "interval_seconds": cfg.crm_customer_sync_interval_seconds.max(60),
            "backfill_done": true,
            "last_synced_crm_id": max_crm_id,
            "last_synced_at": ts_opt(synced_at),
            "total_remote": if last_error.is_none() { json!(total) } else { Value::Null },
            "last_error": last_error,
        }
    })))
}
