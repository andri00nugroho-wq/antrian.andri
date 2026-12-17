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

// ---------- users ----------

pub async fn list_users(
    State(state): State<AppState>,
    _u: SuperadminUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let branch_id = quuid(&q, "branch_id")?;
    let role = qget(&q, "role").map(str::to_string);
    if let Some(r) = &role {
        if !matches!(r.as_str(), "superadmin" | "admin" | "staff") {
            return Err(AppError::unprocessable("Role tidak valid"));
        }
    }
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("SELECT * FROM users WHERE TRUE");
    if let Some(bid) = branch_id { qb.push(" AND branch_id = ").push_bind(bid); }
    if let Some(r) = &role { qb.push(" AND role = ").push_bind(r.clone()); }
    qb.push(" ORDER BY name, email");
    let rows: Vec<UserRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let branches: Vec<BranchRow> = sqlx::query_as("SELECT * FROM branches").fetch_all(&state.pool).await?;
    let map: HashMap<Uuid, BranchRow> = branches.into_iter().map(|b| (b.id, b)).collect();
    let items: Vec<Value> = rows.iter().map(|u| user_json(u, u.branch_id.and_then(|b| map.get(&b)))).collect();
    Ok(json_ok(Value::Array(items)))
}

async fn ensure_superadmin_remains(state: &AppState, user: &UserRow, resulting_role: &str, resulting_active: bool) -> Result<(), AppError> {
    if user.role == "superadmin" && (resulting_role != "superadmin" || !resulting_active) {
        let remaining: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users WHERE role = 'superadmin' AND active = TRUE AND id <> $1",
        )
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
        if remaining == 0 {
            return Err(AppError::conflict("Minimal satu SUPERADMIN aktif harus tersisa"));
        }
    }
    Ok(())
}

async fn ensure_admin_remains_super(state: &AppState, user: &UserRow, resulting_role: &str, resulting_branch: Option<Uuid>, resulting_active: bool) -> Result<(), AppError> {
    if user.role != "admin" {
        return Ok(());
    }
    if resulting_role == "admin" && resulting_branch == user.branch_id && resulting_active {
        return Ok(());
    }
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
    Ok(())
}

pub async fn create_user(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let name = payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| (2..=120).contains(&s.chars().count())).ok_or_else(|| AppError::unprocessable("Nama pengguna tidak valid"))?;
    let email = payload.get("email").and_then(|v| v.as_str()).map(|s| s.trim().to_lowercase()).filter(|s| crate::db::valid_email(s)).ok_or_else(|| AppError::unprocessable("Format email tidak valid"))?;
    let password = payload.get("password").and_then(|v| v.as_str()).filter(|s| (10..=200).contains(&s.len())).ok_or_else(|| AppError::unprocessable("Password minimal 10 karakter"))?;
    let role = payload.get("role").and_then(|v| v.as_str()).unwrap_or("staff").to_lowercase();
    if !matches!(role.as_str(), "superadmin" | "admin" | "staff") {
        return Err(AppError::unprocessable("Role tidak valid"));
    }
    let parse_opt_uuid = |key: &str| -> Result<Option<Uuid>, AppError> {
        match payload.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
            Some(Value::String(s)) => Uuid::parse_str(s.trim()).map(Some).map_err(|_| AppError::unprocessable(format!("Format {key} tidak valid"))),
            _ => Err(AppError::unprocessable(format!("Format {key} tidak valid"))),
        }
    };
    let branch_id_in = parse_opt_uuid("branch_id")?;
    let counter_id = parse_opt_uuid("counter_id")?;
    let branch_id = if role == "superadmin" {
        if branch_id_in.is_some() || counter_id.is_some() {
            return Err(AppError::unprocessable("SUPERADMIN tidak terikat cabang atau counter"));
        }
        None
    } else {
        let Some(bid) = branch_id_in else {
            return Err(AppError::unprocessable("Cabang wajib dipilih"));
        };
        if load_branch_opt(&state, bid).await?.is_none() {
            return Err(AppError::not_found("Cabang tidak ditemukan"));
        }
        Some(bid)
    };
    if role != "staff" && counter_id.is_some() {
        return Err(AppError::unprocessable("Hanya staff yang dapat ditugaskan ke counter"));
    }
    if let (Some(bid), Some(cid)) = (branch_id, counter_id) {
        validate_counter_for_branch(&state, bid, Some(cid)).await?;
    }
    let active = payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let id = Uuid::new_v4();
    let hash = hash_password(password)?;
    let insert = sqlx::query(
        "INSERT INTO users (id, branch_id, name, email, password_hash, role, counter_id, active, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(id).bind(branch_id).bind(&name).bind(&email).bind(&hash).bind(&role).bind(counter_id).bind(active).bind(now()).bind(now())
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
        Some(&actor),
        None,
        branch_id,
        "user.created",
        "user",
        Some(id.to_string()),
        &format!("Akun {role} {name} dibuat"),
        json!({ "name": name, "email": email, "role": role, "active": active }),
    ).await?;
    let row: UserRow = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(id).fetch_one(&state.pool).await?;
    let branch = match branch_id { Some(b) => load_branch_opt(&state, b).await?, None => None };
    Ok(json_created(user_json(&row, branch.as_ref())))
}

pub async fn update_user(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    Path(user_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let uid = Uuid::parse_str(user_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let row: Option<UserRow> = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(uid).fetch_optional(&state.pool).await?;
    let Some(mut user) = row else {
        return Err(AppError::not_found("Pengguna tidak ditemukan"));
    };
    let mut values = payload.as_object().cloned().ok_or_else(|| AppError::unprocessable("Payload tidak valid"))?;
    for k in values.keys() {
        if !matches!(k.as_str(), "name" | "password" | "role" | "branch_id" | "counter_id" | "active") {
            return Err(AppError::unprocessable("Field pengguna tidak dikenal"));
        }
    }
    let parse_uuid_val = |v: &Value, key: &str| -> Result<Option<Uuid>, AppError> {
        match v {
            Value::Null => Ok(None),
            Value::String(s) if s.trim().is_empty() => Ok(None),
            Value::String(s) => Uuid::parse_str(s.trim()).map(Some).map_err(|_| AppError::unprocessable(format!("Format {key} tidak valid"))),
            _ => Err(AppError::unprocessable(format!("Format {key} tidak valid"))),
        }
    };
    let role = match values.get("role") {
        Some(v) => v.as_str().ok_or_else(|| AppError::unprocessable("Role tidak valid"))?.to_string(),
        None => user.role.clone(),
    };
    if !matches!(role.as_str(), "superadmin" | "admin" | "staff") {
        return Err(AppError::unprocessable("Role tidak valid"));
    }
    let mut branch_id = match values.get("branch_id") {
        Some(v) => parse_uuid_val(v, "branch_id")?,
        None => user.branch_id,
    };
    let mut counter_id = match values.get("counter_id") {
        Some(v) => parse_uuid_val(v, "counter_id")?,
        None => user.counter_id,
    };
    let active = match values.get("active") {
        Some(v) => v.as_bool().ok_or_else(|| AppError::unprocessable("Field active tidak valid"))?,
        None => user.active,
    };
    if role == "superadmin" {
        if branch_id.is_some() || counter_id.is_some() {
            return Err(AppError::unprocessable("SUPERADMIN tidak terikat cabang atau counter"));
        }
        values.insert("branch_id".into(), Value::Null);
        values.insert("counter_id".into(), Value::Null);
        branch_id = None;
        counter_id = None;
    } else {
        let Some(bid) = branch_id else {
            return Err(AppError::unprocessable("Cabang wajib dipilih"));
        };
        if load_branch_opt(&state, bid).await?.is_none() {
            return Err(AppError::not_found("Cabang tidak ditemukan"));
        }
        if role != "staff" {
            if counter_id.is_some() {
                return Err(AppError::unprocessable("Hanya staff yang dapat ditugaskan ke counter"));
            }
            values.insert("counter_id".into(), Value::Null);
            counter_id = None;
        } else if counter_id.is_some() && Some(bid) != user.branch_id && !values.contains_key("counter_id") {
            return Err(AppError::unprocessable("Pilih counter untuk cabang baru"));
        }
    }
    if let (Some(bid), Some(cid)) = (branch_id, counter_id) {
        validate_counter_for_branch(&state, bid, Some(cid)).await?;
    }
    ensure_superadmin_remains(&state, &user, &role, active).await?;
    ensure_admin_remains_super(&state, &user, &role, branch_id, active).await?;
    let mut changed_fields: Vec<String> = values.keys().cloned().collect();
    changed_fields.sort();
    let password_changed = values.contains_key("password");
    if let Some(pw) = values.remove("password") {
        let pwd = pw.as_str().filter(|s| (10..=200).contains(&s.len())).ok_or_else(|| AppError::unprocessable("Password minimal 10 karakter"))?;
        user.password_hash = hash_password(pwd)?;
        user.password_change_count = 0;
    }
    if let Some(v) = values.get("name") {
        user.name = v.as_str().ok_or_else(|| AppError::unprocessable("Nama pengguna tidak valid"))?.trim().to_string();
        if !(2..=120).contains(&user.name.chars().count()) {
            return Err(AppError::unprocessable("Nama pengguna tidak valid"));
        }
    }
    if let Some(v) = values.get("email") {
        let email = v.as_str().ok_or_else(|| AppError::unprocessable("Format email tidak valid"))?.trim().to_string();
        if !crate::db::valid_email(&email) {
            return Err(AppError::unprocessable("Format email tidak valid"));
        }
        user.email = email;
    }
    user.role = role;
    user.branch_id = branch_id;
    user.counter_id = counter_id;
    user.active = active;
    let update = sqlx::query(
        "UPDATE users SET name=$2, email=$3, password_hash=$4, role=$5, branch_id=$6, counter_id=$7, active=$8, password_change_count=$9, updated_at=NOW() WHERE id=$1",
    )
    .bind(user.id).bind(&user.name).bind(&user.email).bind(&user.password_hash).bind(&user.role).bind(user.branch_id).bind(user.counter_id).bind(user.active).bind(user.password_change_count)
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
        Some(&actor),
        None,
        user.branch_id,
        "user.updated",
        "user",
        Some(user.id.to_string()),
        &format!("Akun {} diperbarui", user.name),
        json!({
            "changed_fields": changed_fields,
            "password_changed": password_changed,
            "name": user.name,
            "email": user.email,
            "role": user.role,
            "active": user.active,
            "branch_id": user.branch_id.map(|b| b.to_string()),
        }),
    ).await?;
    let updated: UserRow = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(user.id).fetch_one(&state.pool).await?;
    let branch = match updated.branch_id { Some(b) => load_branch_opt(&state, b).await?, None => None };
    Ok(json_ok(user_json(&updated, branch.as_ref())))
}

pub async fn unblock_user_login(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    Path(user_id): Path<String>,
) -> Result<Response, AppError> {
    let uid = Uuid::parse_str(user_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let row: Option<UserRow> = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(uid).fetch_optional(&state.pool).await?;
    let Some(user) = row else {
        return Err(AppError::not_found("Pengguna tidak ditemukan"));
    };
    if !user.login_blocked {
        return Err(AppError::conflict("Akun tidak sedang diblokir akibat percobaan login"));
    }
    sqlx::query("UPDATE users SET login_blocked = FALSE, login_failed_attempts = 0, login_locked_until = NULL, updated_at = NOW() WHERE id = $1")
        .bind(uid)
        .execute(&state.pool)
        .await?;
    record_activity(
        &state,
        Some(&actor),
        None,
        user.branch_id,
        "auth.account_unblocked",
        "user",
        Some(user.id.to_string()),
        &format!("Blokir login akun {} dibuka oleh SUPERADMIN", user.email),
        json!({}),
    ).await?;
    let updated: UserRow = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(uid).fetch_one(&state.pool).await?;
    let branch = match updated.branch_id { Some(b) => load_branch_opt(&state, b).await?, None => None };
    Ok(json_ok(user_json(&updated, branch.as_ref())))
}

pub async fn delete_user(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    Path(user_id): Path<String>,
) -> Result<Response, AppError> {
    let uid = Uuid::parse_str(user_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let row: Option<UserRow> = sqlx::query_as("SELECT * FROM users WHERE id = $1").bind(uid).fetch_optional(&state.pool).await?;
    let Some(user) = row else {
        return Err(AppError::not_found("Pengguna tidak ditemukan"));
    };
    if user.id == actor.id {
        return Err(AppError::conflict("Tidak dapat menghapus akun sendiri"));
    }
    ensure_superadmin_remains(&state, &user, &user.role, false).await?;
    ensure_admin_remains_super(&state, &user, &user.role, user.branch_id, false).await?;
    record_activity(
        &state,
        Some(&actor),
        None,
        user.branch_id,
        "user.deleted",
        "user",
        Some(user.id.to_string()),
        &format!("Akun {} dihapus", user.name),
        json!({ "name": user.name, "email": user.email, "role": user.role }),
    ).await?;
    sqlx::query("DELETE FROM users WHERE id = $1").bind(uid).execute(&state.pool).await?;
    Ok(empty_no_content())
}

// ---------- services ----------

fn validate_service_fields(code: &str, name: &str, avg: i64) -> Result<(), AppError> {
    let code_ok = !code.is_empty() && code.len() <= 8 && code.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    if !code_ok {
        return Err(AppError::unprocessable("Kode layanan tidak valid"));
    }
    if !(2..=120).contains(&name.chars().count()) {
        return Err(AppError::unprocessable("Nama layanan tidak valid"));
    }
    if !(1..=240).contains(&avg) {
        return Err(AppError::unprocessable("Durasi layanan tidak valid"));
    }
    Ok(())
}

pub async fn list_branch_services(
    State(state): State<AppState>,
    _u: SuperadminUser,
    Path(branch_id): Path<String>,
) -> Result<Response, AppError> {
    let bid = Uuid::parse_str(branch_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    if load_branch_opt(&state, bid).await?.is_none() {
        return Err(AppError::not_found("Cabang tidak ditemukan"));
    }
    let rows: Vec<ServiceRow> = sqlx::query_as("SELECT * FROM services WHERE branch_id = $1 ORDER BY sort_order, code")
        .bind(bid)
        .fetch_all(&state.pool)
        .await?;
    Ok(json_ok(Value::Array(rows.iter().map(service_json).collect())))
}

pub async fn create_branch_service(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    Path(branch_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let bid = Uuid::parse_str(branch_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let branch = load_branch_opt(&state, bid).await?.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))?;
    let code = payload.get("code").and_then(|v| v.as_str()).map(|s| s.trim().to_uppercase()).ok_or_else(|| AppError::unprocessable("Kode layanan tidak valid"))?;
    let name = payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).ok_or_else(|| AppError::unprocessable("Nama layanan tidak valid"))?;
    let avg = payload.get("avg_duration_minutes").and_then(|v| v.as_i64()).unwrap_or(10);
    validate_service_fields(&code, &name, avg)?;
    let active = payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let sort_order = payload.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let id = Uuid::new_v4();
    let insert = sqlx::query(
        "INSERT INTO services (id, branch_id, code, name, avg_duration_minutes, active, sort_order, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(id).bind(bid).bind(&code).bind(&name).bind(avg as i32).bind(active).bind(sort_order).bind(now()).bind(now())
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &insert {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Kode layanan sudah tersedia di cabang ini"));
        }
    }
    insert?;
    record_activity(
        &state, Some(&actor), None, Some(bid), "service.created", "service", Some(id.to_string()),
        &format!("Layanan {code} - {name} dibuat di cabang {}", branch.code),
        json!({ "code": code, "name": name, "branch_code": branch.code }),
    ).await?;
    let row = load_service(&state, id).await?.ok_or_else(|| AppError::internal("Layanan tidak ditemukan"))?;
    Ok(json_created(service_json(&row)))
}

pub async fn batch_create_services(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let code = payload.get("code").and_then(|v| v.as_str()).map(|s| s.trim().to_uppercase()).ok_or_else(|| AppError::unprocessable("Kode layanan tidak valid"))?;
    let name = payload.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).ok_or_else(|| AppError::unprocessable("Nama layanan tidak valid"))?;
    let avg = payload.get("avg_duration_minutes").and_then(|v| v.as_i64()).unwrap_or(10);
    validate_service_fields(&code, &name, avg)?;
    let active = payload.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let sort_order = payload.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let apply_all = payload.get("apply_all").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut branch_ids: Vec<Uuid> = Vec::new();
    if let Some(arr) = payload.get("branch_ids").and_then(|v| v.as_array()) {
        for item in arr {
            let s = item.as_str().ok_or_else(|| AppError::unprocessable("Format branch_ids tidak valid"))?;
            branch_ids.push(Uuid::parse_str(s.trim()).map_err(|_| AppError::unprocessable("Format branch_ids tidak valid"))?);
        }
    }
    let branches: Vec<BranchRow> = if apply_all {
        sqlx::query_as("SELECT * FROM branches ORDER BY name").fetch_all(&state.pool).await?
    } else {
        if branch_ids.is_empty() {
            return Err(AppError::unprocessable("Pilih minimal satu cabang"));
        }
        sqlx::query_as("SELECT * FROM branches WHERE id = ANY($1) ORDER BY name")
            .bind(&branch_ids)
            .fetch_all(&state.pool)
            .await?
    };
    if branches.is_empty() {
        return Err(AppError::not_found("Cabang tidak ditemukan"));
    }
    let ids: Vec<Uuid> = branches.iter().map(|b| b.id).collect();
    let existing: Vec<Uuid> = sqlx::query_scalar("SELECT branch_id FROM services WHERE branch_id = ANY($1) AND code = $2")
        .bind(&ids)
        .bind(&code)
        .fetch_all(&state.pool)
        .await?;
    let existing_set: HashSet<Uuid> = existing.into_iter().collect();
    let mut created = Vec::new();
    let mut created_ids = Vec::new();
    let mut skipped = Vec::new();
    for branch in &branches {
        if existing_set.contains(&branch.id) {
            skipped.push(branch.name.clone());
            continue;
        }
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO services (id, branch_id, code, name, avg_duration_minutes, active, sort_order, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(id).bind(branch.id).bind(&code).bind(&name).bind(avg as i32).bind(active).bind(sort_order).bind(now()).bind(now())
        .execute(&state.pool)
        .await?;
        record_activity(
            &state, Some(&actor), None, Some(branch.id), "service.created", "service", Some(id.to_string()),
            &format!("Layanan {code} - {name} dibuat di cabang {}", branch.code),
            json!({ "code": code, "name": name, "branch_code": branch.code }),
        ).await?;
        created_ids.push(id);
    }
    for id in created_ids {
        if let Some(row) = load_service(&state, id).await? {
            created.push(service_json(&row));
        }
    }
    Ok(json_status_created(json!({ "created": created, "skipped_branches": skipped })))
}

fn json_status_created(v: Value) -> Response {
    (StatusCode::CREATED, axum::Json(v)).into_response()
}

pub async fn update_service_super(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    Path(service_id): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let sid = Uuid::parse_str(service_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let row: Option<ServiceRow> = sqlx::query_as("SELECT * FROM services WHERE id = $1").bind(sid).fetch_optional(&state.pool).await?;
    let Some(mut row) = row else {
        return Err(AppError::not_found("Layanan tidak ditemukan"));
    };
    let obj = payload.as_object().ok_or_else(|| AppError::unprocessable("Payload tidak valid"))?;
    if obj.values().any(|v| v.is_null()) {
        return Err(AppError::unprocessable("Field layanan tidak boleh null"));
    }
    let mut changed: Vec<String> = Vec::new();
    for (k, v) in obj {
        changed.push(k.clone());
        match k.as_str() {
            "code" => row.code = v.as_str().ok_or_else(|| AppError::unprocessable("Kode layanan tidak valid"))?.trim().to_uppercase(),
            "name" => row.name = v.as_str().ok_or_else(|| AppError::unprocessable("Nama layanan tidak valid"))?.trim().to_string(),
            "avg_duration_minutes" => row.avg_duration_minutes = v.as_i64().ok_or_else(|| AppError::unprocessable("Durasi layanan tidak valid"))? as i32,
            "active" => row.active = v.as_bool().ok_or_else(|| AppError::unprocessable("Field layanan tidak valid"))?,
            "sort_order" => row.sort_order = v.as_i64().ok_or_else(|| AppError::unprocessable("Field layanan tidak valid"))? as i32,
            _ => return Err(AppError::unprocessable("Field layanan tidak dikenal")),
        }
    }
    validate_service_fields(&row.code, &row.name, row.avg_duration_minutes as i64)?;
    changed.sort();
    let update = sqlx::query(
        "UPDATE services SET code=$2, name=$3, avg_duration_minutes=$4, active=$5, sort_order=$6, updated_at=NOW() WHERE id=$1",
    )
    .bind(row.id).bind(&row.code).bind(&row.name).bind(row.avg_duration_minutes).bind(row.active).bind(row.sort_order)
    .execute(&state.pool)
    .await;
    if let Err(sqlx::Error::Database(db_err)) = &update {
        if db_err.code().as_deref() == Some("23505") {
            return Err(AppError::conflict("Kode layanan sudah digunakan di cabang ini"));
        }
    }
    update?;
    record_activity(
        &state, Some(&actor), None, Some(row.branch_id), "service.updated", "service", Some(row.id.to_string()),
        &format!("Layanan {} - {} diperbarui", row.code, row.name),
        json!({ "changed_fields": changed }),
    ).await?;
    let updated = load_service(&state, row.id).await?.ok_or_else(|| AppError::internal("Layanan tidak ditemukan"))?;
    Ok(json_ok(service_json(&updated)))
}

pub async fn delete_service_super(
    State(state): State<AppState>,
    SuperadminUser(actor): SuperadminUser,
    Path(service_id): Path<String>,
) -> Result<Response, AppError> {
    let sid = Uuid::parse_str(service_id.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))?;
    let row: Option<ServiceRow> = sqlx::query_as("SELECT * FROM services WHERE id = $1").bind(sid).fetch_optional(&state.pool).await?;
    let Some(row) = row else {
        return Err(AppError::not_found("Layanan tidak ditemukan"));
    };
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE service_id = $1").bind(sid).fetch_one(&state.pool).await?;
    if used > 0 {
        return Err(AppError::conflict("Layanan sudah memiliki riwayat tiket; nonaktifkan saja"));
    }
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM counters WHERE service_id = $1").bind(sid).fetch_one(&state.pool).await?;
    if assigned > 0 {
        return Err(AppError::conflict("Layanan masih digunakan loket; nonaktifkan saja"));
    }
    record_activity(
        &state, Some(&actor), None, Some(row.branch_id), "service.deleted", "service", Some(row.id.to_string()),
        &format!("Layanan {} - {} dihapus", row.code, row.name),
        json!({ "code": row.code, "name": row.name }),
    ).await?;
    sqlx::query("DELETE FROM services WHERE id = $1").bind(sid).execute(&state.pool).await?;
    Ok(empty_no_content())
}

