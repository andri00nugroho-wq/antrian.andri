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

pub(super) const CUSTOMER_API_SETTING_KEY: &str = "superadmin_customer_api";
pub(super) const KARAT_REGIONS: [&str; 4] = ["jawa", "bali-sumatera-lombok-bangka", "kalimantan-sulawesi-indonesia-timur", "batam"];
pub(super) const BUYBACK_REGIONS: [&str; 4] = ["jawa", "sumatera-bali", "kalimantan-sulawesi-lombok", "batam"];
pub(super) const TICKET_STATUSES: [&str; 6] = ["waiting", "called", "serving", "completed", "skipped", "cancelled"];

pub(super) fn staff_err(e: StaffDirectoryError) -> AppError {
    AppError::new(
        StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY),
        e.message,
    )
}

pub(super) fn validate_regions(karat: &str, buyback: &str) -> Result<(), AppError> {
    if !KARAT_REGIONS.contains(&karat) || !BUYBACK_REGIONS.contains(&buyback) {
        return Err(AppError::unprocessable("Wilayah harga emas tidak valid"));
    }
    Ok(())
}

pub(super) async fn validate_counter_for_branch(state: &AppState, branch_id: Uuid, counter_id: Option<Uuid>) -> Result<(), AppError> {
    let Some(cid) = counter_id else { return Ok(()) };
    let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM counters WHERE id = $1 AND branch_id = $2")
        .bind(cid)
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::unprocessable("Counter bukan milik cabang ini"));
    }
    Ok(())
}

pub(super) async fn load_branch_opt(state: &AppState, id: Uuid) -> Result<Option<BranchRow>, AppError> {
    sqlx::query_as("SELECT * FROM branches WHERE id = $1").bind(id).fetch_optional(&state.pool).await.map_err(Into::into)
}

pub(super) async fn notify_display(state: &AppState, branch_code: &str) {
    enqueue_realtime_event(state, &format!("display.{branch_code}"), "display.updated", json!({})).await;
}

// ---------- dashboard & branches ----------


pub mod branches;
pub mod crm_staff;
pub mod settings;
pub mod tickets;
pub mod users_services;

pub use branches::*;
pub use crm_staff::*;
pub use settings::*;
pub use tickets::*;
pub use users_services::*;
