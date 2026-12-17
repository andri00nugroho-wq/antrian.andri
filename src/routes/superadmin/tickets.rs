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

struct GlobalTicketFilter {
    branch_id: Option<Uuid>,
    ticket_date: Option<NaiveDate>,
    status: Option<String>,
    service_id: Option<Uuid>,
    service_code: Option<String>,
    search: Option<String>,
}

async fn validate_global_filters(state: &AppState, filter: &GlobalTicketFilter) -> Result<(), AppError> {
    if let Some(bid) = filter.branch_id {
        let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM branches WHERE id = $1").bind(bid).fetch_optional(&state.pool).await?;
        if exists.is_none() {
            return Err(AppError::not_found("Cabang tidak ditemukan"));
        }
    }
    if let Some(sid) = filter.service_id {
        let exists: Option<Uuid> = if let Some(bid) = filter.branch_id {
            sqlx::query_scalar("SELECT id FROM services WHERE id = $1 AND branch_id = $2").bind(sid).bind(bid).fetch_optional(&state.pool).await?
        } else {
            sqlx::query_scalar("SELECT id FROM services WHERE id = $1").bind(sid).fetch_optional(&state.pool).await?
        };
        if exists.is_none() {
            return Err(AppError::not_found("Layanan tidak ditemukan"));
        }
    }
    Ok(())
}

fn push_ticket_filters(qb: &mut QueryBuilder<'_, Postgres>, f: &GlobalTicketFilter) {
    if let Some(bid) = f.branch_id {
        qb.push(" AND branch_id = ").push_bind(bid);
    }
    if let Some(dt) = f.ticket_date {
        qb.push(" AND ticket_date = ").push_bind(dt);
    }
    if let Some(st) = &f.status {
        qb.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(sid) = f.service_id {
        qb.push(" AND service_id = ").push_bind(sid);
    }
    if let Some(code) = &f.service_code {
        qb.push(" AND service_id IN (SELECT id FROM services WHERE code = ").push_bind(code.clone()).push(")");
    }
    if let Some(term) = &f.search {
        let like = format!("%{term}%");
        qb.push(" AND (ticket_code ILIKE ").push_bind(like.clone())
            .push(" OR customer_name ILIKE ").push_bind(like.clone())
            .push(" OR phone ILIKE ").push_bind(like).push(")");
    }
}

fn parse_filter_from_map(state: &AppState, q: &HashMap<String, String>, payload_mode: bool, payload: Option<&Value>) -> Result<GlobalTicketFilter, AppError> {
    let _ = state;
    let get = |key: &str| -> Option<String> {
        if payload_mode {
            let p = payload?;
            let v = p.get(key).or_else(|| if key == "ticket_date" { p.get("date") } else { None }).or_else(|| if key == "status" { p.get("ticket_status") } else { None })?;
            v.as_str().map(|s| s.to_string()).filter(|s| !s.is_empty())
        } else {
            qget(q, key).map(|s| s.to_string())
        }
    };
    let ticket_date = match get("ticket_date").or_else(|| if !payload_mode { qget(q, "date").map(str::to_string) } else { None }) {
        Some(v) => Some(parse_date(&v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?),
        None => None,
    };
    let status = get("status").map(|s| s.to_lowercase());
    if let Some(st) = &status {
        if !TICKET_STATUSES.contains(&st.as_str()) {
            return Err(AppError::unprocessable("Status tiket tidak valid"));
        }
    }
    let service_id = match get("service_id") {
        Some(v) => Some(Uuid::parse_str(v.trim()).map_err(|_| AppError::unprocessable("Format service_id tidak valid"))?),
        None => None,
    };
    let branch_id = match get("branch_id") {
        Some(v) => Some(Uuid::parse_str(v.trim()).map_err(|_| AppError::unprocessable("Format branch_id tidak valid"))?),
        None => None,
    };
    let service_code = get("service_code").map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty());
    let search = get("search").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(s) = &search {
        if s.chars().count() > 120 {
            return Err(AppError::unprocessable("Pencarian terlalu panjang"));
        }
    }
    Ok(GlobalTicketFilter { branch_id, ticket_date, status, service_id, service_code, search })
}

pub async fn list_global_tickets(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let filter = parse_filter_from_map(&state, &q, false, None)?;
    validate_global_filters(&state, &filter).await?;
    let limit = qint(&q, "limit", 100, 1, 500)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("SELECT * FROM tickets WHERE TRUE");
    push_ticket_filters(&mut qb, &filter);
    qb.push(" ORDER BY created_at DESC, id DESC LIMIT ").push_bind(limit).push(" OFFSET ").push_bind(offset);
    let rows: Vec<TicketRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let mut cq: QueryBuilder<Postgres> = QueryBuilder::new("SELECT COUNT(*) FROM tickets WHERE TRUE");
    push_ticket_filters(&mut cq, &filter);
    let total: i64 = cq.build_query_scalar().fetch_one(&state.pool).await?;
    let mut branch_cache: HashMap<Uuid, Option<BranchRow>> = HashMap::new();
    let mut items = Vec::with_capacity(rows.len());
    for t in &rows {
        let branch = match branch_cache.get(&t.branch_id) {
            Some(b) => b.clone(),
            None => {
                let b = load_branch(&state, t.branch_id).await?;
                branch_cache.insert(t.branch_id, b.clone());
                b
            }
        };
        items.push(ticket_global_json(&state, t, branch.as_ref()).await?);
    }
    Ok(json_ok(json!({ "items": items, "total": total })))
}

pub async fn get_global_ticket(
    State(state): State<AppState>,
    _u: SuperadminUser,
    Path(ticket_id): Path<String>,
) -> Result<Response, AppError> {
    let tid = Uuid::parse_str(ticket_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let ticket: Option<TicketRow> = sqlx::query_as("SELECT * FROM tickets WHERE id = $1").bind(tid).fetch_optional(&state.pool).await?;
    let Some(ticket) = ticket else {
        return Err(AppError::not_found("Tiket tidak ditemukan"));
    };
    let branch = load_branch(&state, ticket.branch_id).await?;
    let mut detail = ticket_global_json(&state, &ticket, branch.as_ref()).await?;
    let logs: Vec<ActivityRow> = sqlx::query_as(
        "SELECT * FROM activity_logs WHERE entity_type = 'ticket' AND entity_id = $1 ORDER BY created_at DESC, id DESC LIMIT 100",
    )
    .bind(ticket.id.to_string())
    .fetch_all(&state.pool)
    .await?;
    detail["activities"] = json!(activity_list_json(&state, &logs).await?);
    Ok(json_ok(detail))
}

pub(super) async fn delete_tickets_by_ids(state: &AppState, ids: &[Uuid]) -> Result<i64, AppError> {
    if ids.is_empty() {
        return Ok(0);
    }
    sqlx::query("UPDATE wa_messages SET ticket_id = NULL WHERE ticket_id = ANY($1)")
        .bind(ids)
        .execute(&state.pool)
        .await?;
    let res = sqlx::query("DELETE FROM tickets WHERE id = ANY($1)")
        .bind(ids)
        .execute(&state.pool)
        .await?;
    Ok(res.rows_affected() as i64)
}

pub async fn bulk_delete_global_tickets(
    State(state): State<AppState>,
    SuperadminUser(user): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let delete_all = payload.get("delete_all").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut ids: Vec<Uuid> = Vec::new();
    if let Some(arr) = payload.get("ticket_ids").and_then(|v| v.as_array()) {
        for item in arr {
            let s = item.as_str().ok_or_else(|| AppError::unprocessable("Format ticket_ids tidak valid"))?;
            ids.push(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format ticket_ids tidak valid"))?);
        }
    }
    if !delete_all && ids.is_empty() {
        return Err(AppError::unprocessable("Pilih minimal satu data antrian atau gunakan hapus semua."));
    }
    let filter = parse_filter_from_map(&state, &HashMap::new(), true, Some(&payload))?;
    let target_ids: Vec<Uuid> = if delete_all {
        validate_global_filters(&state, &filter).await?;
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("SELECT id FROM tickets WHERE TRUE");
        push_ticket_filters(&mut qb, &filter);
        qb.build_query_scalar::<Uuid>().fetch_all(&state.pool).await?
    } else {
        let mut seen = HashSet::new();
        let unique: Vec<Uuid> = ids.into_iter().filter(|u| seen.insert(*u)).collect();
        sqlx::query_scalar("SELECT id FROM tickets WHERE id = ANY($1)")
            .bind(&unique)
            .fetch_all(&state.pool)
            .await?
    };
    let deleted = delete_tickets_by_ids(&state, &target_ids).await?;
    if deleted > 0 {
        record_activity(
            &state,
            Some(&user),
            None,
            filter.branch_id,
            "superadmin.tickets.bulk_deleted",
            "ticket",
            None,
            &format!("Menghapus {deleted} data antrian pelanggan ({})", if delete_all { "semua sesuai filter" } else { "terpilih" }),
            json!({
                "deleted_count": deleted,
                "delete_all": delete_all,
                "branch_id": filter.branch_id.map(|b| b.to_string()),
            }),
        ).await?;
    }
    Ok(json_ok(json!({ "deleted_count": deleted })))
}

pub async fn delete_global_ticket(
    State(state): State<AppState>,
    SuperadminUser(user): SuperadminUser,
    Path(ticket_id): Path<String>,
) -> Result<Response, AppError> {
    let tid = Uuid::parse_str(ticket_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let ticket: Option<TicketRow> = sqlx::query_as("SELECT * FROM tickets WHERE id = $1").bind(tid).fetch_optional(&state.pool).await?;
    let Some(ticket) = ticket else {
        return Err(AppError::not_found("Tiket tidak ditemukan"));
    };
    let mut summary = format!("Menghapus data antrian {}", ticket.ticket_code);
    if let Some(name) = ticket.customer_name.as_deref().filter(|s| !s.is_empty()) {
        summary.push_str(&format!(" ({name})"));
    }
    let deleted = delete_tickets_by_ids(&state, &[ticket.id]).await?;
    record_activity(
        &state,
        Some(&user),
        None,
        Some(ticket.branch_id),
        "superadmin.ticket.deleted",
        "ticket",
        Some(ticket.id.to_string()),
        &summary,
        json!({ "ticket_code": ticket.ticket_code, "customer_name": ticket.customer_name }),
    ).await?;
    Ok(json_ok(json!({ "deleted_count": deleted })))
}

pub async fn list_activity(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let limit = qint(&q, "limit", 100, 1, 500)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let branch_id = quuid(&q, "branch_id")?;
    let actor_id = quuid(&q, "actor_id")?;
    let action = qget(&q, "action").map(str::to_string);
    let entity_type = qget(&q, "entity_type").map(str::to_string);
    let entity_id = qget(&q, "entity_id").map(str::to_string);
    let activity_date = match qget(&q, "date") {
        Some(v) => Some(parse_date(v).ok_or_else(|| AppError::unprocessable("Format tanggal tidak valid"))?),
        None => None,
    };
    let search = qget(&q, "search").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(bid) = branch_id {
        let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM branches WHERE id = $1").bind(bid).fetch_optional(&state.pool).await?;
        if exists.is_none() {
            return Err(AppError::not_found("Cabang tidak ditemukan"));
        }
    }
    let push = |qb: &mut QueryBuilder<'_, Postgres>| {
        if let Some(bid) = branch_id { qb.push(" AND branch_id = ").push_bind(bid); }
        if let Some(aid) = actor_id { qb.push(" AND actor_id = ").push_bind(aid); }
        if let Some(a) = &action { qb.push(" AND action = ").push_bind(a.clone()); }
        if let Some(e) = &entity_type { qb.push(" AND entity_type = ").push_bind(e.clone()); }
        if let Some(e) = &entity_id { qb.push(" AND entity_id = ").push_bind(e.clone()); }
        if let Some(dt) = activity_date { qb.push(" AND created_at::date = ").push_bind(dt); }
        if let Some(term) = &search {
            let like = format!("%{term}%");
            qb.push(" AND (summary ILIKE ").push_bind(like.clone())
                .push(" OR actor_name ILIKE ").push_bind(like.clone())
                .push(" OR actor_email ILIKE ").push_bind(like.clone())
                .push(" OR entity_id ILIKE ").push_bind(like.clone())
                .push(" OR action ILIKE ").push_bind(like).push(")");
        }
    };
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("SELECT * FROM activity_logs WHERE TRUE");
    push(&mut qb);
    qb.push(" ORDER BY created_at DESC, id DESC LIMIT ").push_bind(limit).push(" OFFSET ").push_bind(offset);
    let rows: Vec<ActivityRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let mut cq: QueryBuilder<Postgres> = QueryBuilder::new("SELECT COUNT(*) FROM activity_logs WHERE TRUE");
    push(&mut cq);
    let total: i64 = cq.build_query_scalar().fetch_one(&state.pool).await?;
    Ok(json_ok(json!({ "items": activity_list_json(&state, &rows).await?, "total": total })))
}

pub async fn list_dial_id_webhooks(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let limit = qint(&q, "limit", 50, 1, 200)?;
    let offset = qint(&q, "offset", 0, 0, i64::MAX)?;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM webhook_events WHERE event_type LIKE 'dial-id.%'")
        .fetch_one(&state.pool)
        .await?;
    let rows = sqlx::query(
        "SELECT id, event_type, provider_event_id, payload, created_at FROM webhook_events WHERE event_type LIKE 'dial-id.%' ORDER BY created_at DESC, id DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let payload: Value = row.try_get("payload").unwrap_or_else(|_| json!({}));
        let data = payload.get("data").and_then(|v| v.as_object());
        let extract = |key: &str, max: usize| -> Option<String> {
            let v = data?.get(key)?;
            match v {
                Value::String(s) => Some(s.chars().take(max).collect()),
                Value::Number(n) => Some(n.to_string().chars().take(max).collect()),
                _ => None,
            }
        };
        let content = data
            .and_then(|d| d.get("content"))
            .and_then(|v| v.as_str())
            .map(|s| s.chars().take(500).collect::<String>());
        let id: Uuid = row.try_get("id").unwrap_or_default();
        let event_type: String = row.try_get("event_type").unwrap_or_default();
        let provider_event_id: String = row.try_get("provider_event_id").unwrap_or_default();
        let created_at: DateTime<Utc> = row.try_get("created_at").unwrap_or_else(|_| now());
        items.push(json!({
            "id": id,
            "event_type": event_type,
            "provider_event_id": provider_event_id,
            "created_at": ts(created_at),
            "message_id": extract("message_id", 160),
            "customer_phone": extract("customer_phone", 32),
            "content": content,
        }));
    }
    Ok(json_ok(json!({ "items": items, "total": total, "limit": limit, "offset": offset })))
}

