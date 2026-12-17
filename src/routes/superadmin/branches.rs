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

fn traffic_summary(branch: &BranchRow, tickets: &[TicketRow]) -> Value {
    let (mut waiting, mut called, mut serving, mut completed, mut skipped, mut cancelled) = (0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
    let mut waits: Vec<f64> = Vec::new();
    for t in tickets {
        match t.status.as_str() {
            "waiting" => waiting += 1,
            "called" => called += 1,
            "serving" => serving += 1,
            "completed" => completed += 1,
            "skipped" => skipped += 1,
            "cancelled" => cancelled += 1,
            _ => {}
        }
        if let Some(ref_time) = t.started_at.or(t.called_at) {
            let diff = (ref_time - t.queued_at).num_seconds() as f64 / 60.0;
            if diff >= 0.0 {
                waits.push(diff);
            }
        }
    }
    let avg = if waits.is_empty() {
        Value::Null
    } else {
        let v = waits.iter().sum::<f64>() / waits.len() as f64;
        json!((v * 10.0).round() / 10.0)
    };
    let active_queue = waiting + called + serving;
    json!({
        "branch_id": branch.id,
        "branch_code": branch.code,
        "branch_name": branch.name,
        "active": branch.active,
        "waiting_count": waiting,
        "called_count": called,
        "serving_count": serving,
        "completed_count": completed,
        "skipped_count": skipped,
        "cancelled_count": cancelled,
        "total_today": tickets.len() as i64,
        "active_queue_count": active_queue,
        "avg_wait_minutes": avg,
    })
}

pub async fn dashboard(State(state): State<AppState>, _u: SuperadminUser) -> Result<Response, AppError> {
    let today = business_today(&state.config);
    let branches_rows: Vec<BranchRow> = sqlx::query_as("SELECT * FROM branches ORDER BY name").fetch_all(&state.pool).await?;
    let active_branches = branches_rows.iter().filter(|b| b.active).count() as i64;
    let branch_admins: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM users WHERE role = 'admin' AND active = TRUE AND branch_id IS NOT NULL",
    ).fetch_one(&state.pool).await?;
    let staff: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'staff' AND active = TRUE").fetch_one(&state.pool).await?;
    let tickets: Vec<TicketRow> = sqlx::query_as("SELECT * FROM tickets WHERE ticket_date = $1")
        .bind(today)
        .fetch_all(&state.pool)
        .await?;
    let pending_jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE status IN ('pending','queued')")
        .fetch_one(&state.pool)
        .await?;
    let mut by_branch: HashMap<Uuid, Vec<TicketRow>> = HashMap::new();
    for t in &tickets {
        by_branch.entry(t.branch_id).or_default().push(t.clone());
    }
    let mut busiest: Vec<(i64, i64, String, Value)> = branches_rows
        .iter()
        .map(|b| {
            let list = by_branch.get(&b.id).cloned().unwrap_or_default();
            let summary = traffic_summary(b, &list);
            let active_q = summary["active_queue_count"].as_i64().unwrap_or(0);
            let total = summary["total_today"].as_i64().unwrap_or(0);
            (active_q, total, b.name.to_lowercase(), summary)
        })
        .collect();
    busiest.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.cmp(&b.2)));
    let busiest_branches: Vec<Value> = busiest.into_iter().map(|x| x.3).collect();
    Ok(json_ok(json!({
        "branches": branches_rows.len() as i64,
        "active_branches": active_branches,
        "branch_admins": branch_admins,
        "staff": staff,
        "tickets_today": tickets.len() as i64,
        "pending_jobs": pending_jobs,
        "busiest_branches": busiest_branches,
    })))
}

pub async fn branch_traffic(
    State(state): State<AppState>,
    _u: SuperadminUser,
    Path(branch_id): Path<String>,
) -> Result<Response, AppError> {
    let bid = Uuid::parse_str(branch_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let branch = load_branch_opt(&state, bid).await?.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))?;
    let today = business_today(&state.config);
    let services: Vec<ServiceRow> = sqlx::query_as("SELECT * FROM services WHERE branch_id = $1 ORDER BY code")
        .bind(bid)
        .fetch_all(&state.pool)
        .await?;
    let tickets: Vec<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND ticket_date = $2 ORDER BY queued_at ASC",
    )
    .bind(bid)
    .bind(today)
    .fetch_all(&state.pool)
    .await?;
    let summary = traffic_summary(&branch, &tickets);
    let mut by_service: HashMap<Uuid, Vec<TicketRow>> = HashMap::new();
    for t in &tickets {
        by_service.entry(t.service_id).or_default().push(t.clone());
    }
    let mut svc_items = Vec::new();
    for svc in &services {
        let list = by_service.get(&svc.id).cloned().unwrap_or_default();
        let count = |st: &str| list.iter().filter(|t| t.status == st).count() as i64;
        svc_items.push(json!({
            "service_id": svc.id,
            "service_code": svc.code,
            "service_name": svc.name,
            "waiting_count": count("waiting"),
            "called_count": count("called"),
            "serving_count": count("serving"),
            "completed_count": count("completed"),
            "total_today": list.len() as i64,
        }));
    }
    let mut active: Vec<(i64, DateTime<Utc>, Value)> = Vec::new();
    for t in &tickets {
        let rank = match t.status.as_str() {
            "serving" => Some(0i64),
            "called" => Some(1),
            "waiting" => Some(2),
            _ => None,
        };
        let Some(rank) = rank else { continue };
        let svc = match load_service(&state, t.service_id).await? {
            Some(s) => s,
            None => continue,
        };
        let counter_name = match t.counter_id {
            Some(cid) => load_counter(&state, cid).await?.map(|c| c.name),
            None => None,
        };
        active.push((
            rank,
            t.queued_at,
            json!({
                "id": t.id,
                "ticket_code": t.ticket_code,
                "customer_name": t.customer_name,
                "phone": t.phone,
                "status": t.status,
                "service_code": svc.code,
                "service_name": svc.name,
                "counter_name": counter_name,
                "call_count": t.call_count,
                "queued_at": ts(t.queued_at),
                "called_at": ts_opt(t.called_at),
                "started_at": ts_opt(t.started_at),
            }),
        ));
    }
    active.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let active_tickets: Vec<Value> = active.into_iter().map(|x| x.2).collect();
    Ok(json_ok(json!({
        "summary": summary,
        "services": svc_items,
        "active_tickets": active_tickets,
    })))
}

pub async fn list_branches(State(state): State<AppState>, _u: SuperadminUser) -> Result<Response, AppError> {
    let rows: Vec<BranchRow> = sqlx::query_as("SELECT * FROM branches ORDER BY name, code").fetch_all(&state.pool).await?;
    Ok(json_ok(json!({ "items": rows.iter().map(branch_read_json).collect::<Vec<_>>() })))
}

pub async fn list_rei_branches(State(state): State<AppState>, _u: SuperadminUser) -> Result<Response, AppError> {
    let remote = fetch_rei_branches(&state.http, &state.config).await.map_err(|e: ReiBranchError| {
        AppError::new(StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY), e.message)
    })?;
    let local: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, code FROM branches")
        .fetch_all(&state.pool)
        .await?;
    let local_map: HashMap<String, Uuid> = local.into_iter().map(|(id, code)| (code, id)).collect();
    let items: Vec<Value> = remote
        .iter()
        .map(|b| {
            json!({
                "source_id": b.source_id,
                "code": b.code,
                "name": b.name,
                "local_branch_id": local_map.get(&b.code),
                "linked": local_map.contains_key(&b.code),
            })
        })
        .collect();
    Ok(json_ok(json!({ "items": items })))
}

async fn auto_sync_branch_staff(state: &AppState, branch: &BranchRow, actor: &crate::auth::CurrentUser) {
    match sync_branch_staff_from_sheet(state, branch, false).await {
        Ok(res) => {
            let created = res.get("created_count").and_then(|v| v.as_i64()).unwrap_or(0);
            if created > 0 {
                let _ = record_activity(
                    state,
                    Some(actor),
                    None,
                    Some(branch.id),
                    "branch.staff_synced",
                    "branch",
                    Some(branch.id.to_string()),
                    &format!("{created} staf ditambahkan (Nonaktif) ke cabang {}", branch.code),
                    res,
                ).await;
            }
        }
        Err(err) => tracing::warn!(branch = %branch.code, error = %err.detail, "Auto-sync staff gagal"),
    }
}

fn parse_branch_code(value: Option<&Value>) -> Result<String, AppError> {
    let raw = value.and_then(|v| v.as_str()).map(|s| s.trim().to_uppercase()).unwrap_or_default();
    let ok_chars = raw.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '-');
    let first_ok = raw.chars().next().map(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).unwrap_or(false);
    if raw.len() < 2 || raw.len() > 24 || !ok_chars || !first_ok {
        return Err(AppError::unprocessable("Format kode cabang tidak valid"));
    }
    Ok(raw)
}

pub async fn create_branch(
    State(state): State<AppState>,
    SuperadminUser(user): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let code = parse_branch_code(payload.get("code"))?;
    let name = payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| s.len() >= 2 && s.len() <= 120).ok_or_else(|| AppError::unprocessable("Nama cabang tidak valid"))?;
    let karat = payload.get("gold_karat_region").and_then(|v| v.as_str()).unwrap_or("jawa").to_string();
    let buyback = payload.get("gold_buyback_region").and_then(|v| v.as_str()).unwrap_or("jawa").to_string();
    validate_regions(&karat, &buyback)?;
    let active = payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let (region, province) = infer_region_and_province(Some(&code), Some(&name));
    let id = Uuid::new_v4();
    let ts_now = now();
    let insert = sqlx::query(
        "INSERT INTO branches (id, code, name, active, gold_karat_region, gold_buyback_region, region, province, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(id).bind(&code).bind(&name).bind(active).bind(&karat).bind(&buyback).bind(&region).bind(&province).bind(ts_now).bind(ts_now)
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &insert {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Kode cabang sudah digunakan"));
        }
    }
    insert?;
    ensure_standard_services(&state, id).await?;
    ensure_standard_counters(&state, id).await?;
    let branch = get_branch_by_id(&state, id).await?;
    auto_sync_branch_staff(&state, &branch, &user).await;
    record_activity(
        &state,
        Some(&user),
        None,
        Some(id),
        "branch.created",
        "branch",
        Some(id.to_string()),
        &format!("Cabang {} - {} dibuat", branch.code, branch.name),
        json!({
            "code": branch.code,
            "name": branch.name,
            "gold_karat_region": branch.gold_karat_region,
            "gold_buyback_region": branch.gold_buyback_region,
        }),
    )
    .await?;
    Ok(json_created(branch_read_json(&branch)))
}

pub async fn onboard_branch_admin(
    State(state): State<AppState>,
    SuperadminUser(user): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let branch_payload = payload.get("branch").cloned().ok_or_else(|| AppError::unprocessable("Data cabang wajib diisi"))?;
    let admin_payload = payload.get("admin").cloned().ok_or_else(|| AppError::unprocessable("Data admin wajib diisi"))?;
    let code = parse_branch_code(branch_payload.get("code"))?;
    let name = branch_payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| s.len() >= 2 && s.len() <= 120).ok_or_else(|| AppError::unprocessable("Nama cabang tidak valid"))?;
    let karat = branch_payload.get("gold_karat_region").and_then(|v| v.as_str()).unwrap_or("jawa").to_string();
    let buyback = branch_payload.get("gold_buyback_region").and_then(|v| v.as_str()).unwrap_or("jawa").to_string();
    validate_regions(&karat, &buyback)?;
    let branch_active = branch_payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let admin_name = admin_payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| s.len() >= 2 && s.len() <= 120).ok_or_else(|| AppError::unprocessable("Nama admin tidak valid"))?;
    let email = admin_payload.get("email").and_then(|v| v.as_str()).map(|s| s.trim().to_lowercase()).filter(|s| crate::db::valid_email(s)).ok_or_else(|| AppError::unprocessable("Format email tidak valid"))?;
    let password = admin_payload.get("password").and_then(|v| v.as_str()).filter(|s| (10..=200).contains(&s.len())).ok_or_else(|| AppError::unprocessable("Password minimal 10 karakter"))?;
    let admin_active = admin_payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);

    let existing_branch: Option<BranchRow> = sqlx::query_as("SELECT * FROM branches WHERE code = $1")
        .bind(&code)
        .fetch_optional(&state.pool)
        .await?;
    let (branch, branch_created) = match existing_branch {
        Some(b) => (b, false),
        None => {
            let (region, province) = infer_region_and_province(Some(&code), Some(&name));
            let id = Uuid::new_v4();
            let ts_now = now();
            sqlx::query(
                "INSERT INTO branches (id, code, name, active, gold_karat_region, gold_buyback_region, region, province, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            )
            .bind(id).bind(&code).bind(&name).bind(branch_active).bind(&karat).bind(&buyback).bind(&region).bind(&province).bind(ts_now).bind(ts_now)
            .execute(&state.pool)
            .await?;
            ensure_standard_services(&state, id).await?;
            ensure_standard_counters(&state, id).await?;
            (get_branch_by_id(&state, id).await?, true)
        }
    };
    let email_exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await?;
    if email_exists.is_some() {
        return Err(AppError::conflict("Email sudah digunakan"));
    }
    let uid = Uuid::new_v4();
    let hash = hash_password(password)?;
    let insert = sqlx::query(
        "INSERT INTO users (id, branch_id, name, email, password_hash, role, counter_id, active, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,'admin',NULL,$6,$7,$8)",
    )
    .bind(uid).bind(branch.id).bind(&admin_name).bind(&email).bind(&hash).bind(admin_active).bind(now()).bind(now())
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &insert {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Email sudah digunakan atau kode cabang bentrok"));
        }
    }
    insert?;
    if branch_created {
        auto_sync_branch_staff(&state, &branch, &user).await;
    }
    record_activity(
        &state,
        Some(&user),
        None,
        Some(branch.id),
        "branch.onboarded",
        "branch",
        Some(branch.id.to_string()),
        &format!("Admin {admin_name} ditambahkan ke cabang {}", branch.code),
        json!({ "branch_created": branch_created, "user_id": uid.to_string() }),
    ).await?;
    record_activity(
        &state,
        Some(&user),
        None,
        Some(branch.id),
        "user.created",
        "user",
        Some(uid.to_string()),
        &format!("Akun admin {admin_name} dibuat untuk cabang {}", branch.code),
        json!({ "name": admin_name, "email": email, "role": "admin" }),
    ).await?;
    let user_row: UserRow = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(uid).fetch_one(&state.pool).await?;
    Ok(json_created(json!({
        "branch": branch_read_json(&branch),
        "user": user_json(&user_row, Some(&branch)),
        "branch_created": branch_created,
    })))
}

pub async fn update_branch(
    State(state): State<AppState>,
    SuperadminUser(user): SuperadminUser,
    Path(branch_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let bid = Uuid::parse_str(branch_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let mut branch = load_branch_opt(&state, bid).await?.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))?;
    let obj = payload.as_object().ok_or_else(|| AppError::unprocessable("Payload tidak valid"))?;
    let mut changed: Vec<String> = Vec::new();
    if let Some(v) = obj.get("name") {
        let name = v.as_str().map(|s| s.trim().to_string()).filter(|s| s.len() >= 2 && s.len() <= 120).ok_or_else(|| AppError::unprocessable("Nama cabang tidak valid"))?;
        branch.name = name;
        changed.push("name".into());
    }
    if let Some(v) = obj.get("gold_karat_region") {
        branch.gold_karat_region = v.as_str().ok_or_else(|| AppError::unprocessable("Wilayah harga emas tidak valid"))?.trim().to_string();
        changed.push("gold_karat_region".into());
    }
    if let Some(v) = obj.get("gold_buyback_region") {
        branch.gold_buyback_region = v.as_str().ok_or_else(|| AppError::unprocessable("Wilayah harga emas tidak valid"))?.trim().to_string();
        changed.push("gold_buyback_region".into());
    }
    if let Some(v) = obj.get("active") {
        branch.active = v.as_bool().ok_or_else(|| AppError::unprocessable("Field active tidak valid"))?;
        changed.push("active".into());
    }
    validate_regions(&branch.gold_karat_region, &branch.gold_buyback_region)?;
    changed.sort();
    sqlx::query("UPDATE branches SET name = $2, gold_karat_region = $3, gold_buyback_region = $4, active = $5, updated_at = NOW() WHERE id = $1")
        .bind(branch.id).bind(&branch.name).bind(&branch.gold_karat_region).bind(&branch.gold_buyback_region).bind(branch.active)
        .execute(&state.pool).await?;
    record_activity(
        &state,
        Some(&user),
        None,
        Some(branch.id),
        "branch.updated",
        "branch",
        Some(branch.id.to_string()),
        &format!("Cabang {} - {} diperbarui", branch.code, branch.name),
        json!({ "changed_fields": changed }),
    ).await?;
    let updated = load_branch_opt(&state, branch.id).await?.unwrap_or(branch);
    Ok(json_ok(branch_read_json(&updated)))
}

pub async fn sync_branch_staff(
    State(state): State<AppState>,
    SuperadminUser(user): SuperadminUser,
    Path(branch_id): Path<String>,
) -> Result<Response, AppError> {
    let bid = Uuid::parse_str(branch_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let branch = load_branch_opt(&state, bid).await?.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))?;
    let res = sync_branch_staff_from_sheet(&state, &branch, true).await?;
    let created = res.get("created_count").and_then(|v| v.as_i64()).unwrap_or(0);
    if created > 0 {
        record_activity(
            &state,
            Some(&user),
            None,
            Some(branch.id),
            "branch.staff_synced",
            "branch",
            Some(branch.id.to_string()),
            &format!("{created} staf dari Google Sheets ditambahkan (Nonaktif) ke cabang {}", branch.code),
            res.clone(),
        ).await?;
    }
    Ok(json_ok(json!({
        "branch_id": branch.id,
        "branch_code": branch.code,
        "branch_name": branch.name,
        "created_count": created,
        "skipped_count": res.get("skipped_count").and_then(|v| v.as_i64()).unwrap_or(0),
        "matched_branch_labels": res.get("matched_branch_labels").cloned().unwrap_or_else(|| json!([])),
        "default_password": res.get("default_password").and_then(|v| v.as_str()).unwrap_or(""),
    })))
}

// ---------- global tickets ----------

