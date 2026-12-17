use std::{net::SocketAddr, time::{Duration, Instant}};

use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, Uri},
    response::Response,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::{AuthUser, client_ip, require_counter_user, resolve_user_branch},
    error::AppError,
    models::BranchRow,
    routes::common::{ApiJson, json_created, json_ok, qget, qmap, ticket_public_json, with_header},
    services::{
        activity::{TicketActivityContext, record_ticket_activity},
        branch::resolve_branch_wa_config,
        jobs::{enqueue_branch_counter_updates, enqueue_realtime_event},
        queue::{create_ticket, enqueue_message, load_service, queue_metrics},
        settings::{get_settings_map, render, template_str},
        shortener::shorten_url,
        whatsapp::normalize_phone,
    },
    state::AppState,
    util::{now, ts},
};

pub const IDEM_TTL_SECS: u64 = 120;
const LOCK_TTL_SECS: u64 = 15;

pub async fn customer_lookup(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    uri: Uri,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let phone = qget(&q, "phone")
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 4 && s.len() <= 32)
        .ok_or_else(|| AppError::unprocessable("Parameter phone tidak valid"))?;
    let requested = qget(&q, "branch").map(|s| s.to_string()).filter(|s| s.len() >= 2 && s.len() <= 24);
    let branch = resolve_user_branch(&state, &user, requested.as_deref()).await?;
    let clean: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut found_name: Option<String> = None;
    if clean.len() >= 6 {
        let suffix: String = {
            let chars: Vec<char> = clean.chars().collect();
            let start = chars.len().saturating_sub(8);
            chars[start..].iter().collect()
        };
        let pattern = format!("%{suffix}%");
        let row: Option<String> = sqlx::query_scalar(
            "SELECT customer_name FROM tickets WHERE branch_id = $1 AND phone IS NOT NULL AND customer_name IS NOT NULL AND phone ILIKE $2 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(branch.id)
        .bind(&pattern)
        .fetch_optional(&state.pool)
        .await?;
        found_name = row.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if found_name.is_none() {
            found_name = crate::services::crm::lookup_and_cache_crm_customer_by_phone(&state, &clean).await;
        }
    }
    let body = json!({
        "found": found_name.is_some(),
        "customer_name": found_name,
    });
    Ok(with_header(json_ok(body), "Cache-Control", "private, no-store"))
}

pub async fn create_kiosk_ticket(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    AuthUser(user): AuthUser,
    uri: Uri,
    headers: HeaderMap,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let q = qmap(&uri);
    let requested = qget(&q, "branch").map(|s| s.to_string());
    let branch = resolve_user_branch(&state, &user, requested.as_deref()).await?;
    let idem_key = headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(128).collect::<String>());
    let ip = client_ip(addr.ip(), &headers);
    let _ = ip;
    let cache_key = idem_key
        .as_ref()
        .map(|k| format!("antrian:idem:kiosk:{}:{k}", branch.code));
    if let Some(key) = &cache_key {
        {
            let guard = state.idem_cache.lock().unwrap();
            if let Some((at, value)) = guard.get(key) {
                if at.elapsed() < Duration::from_secs(IDEM_TTL_SECS) {
                    return Ok(json_ok(value.clone()));
                }
            }
        }
        {
            let mut locks = state.idem_locks.lock().unwrap();
            if let Some(at) = locks.get(key) {
                if at.elapsed() < Duration::from_secs(LOCK_TTL_SECS) {
                    return Err(AppError::conflict(
                        "Permintaan tiket dengan kunci idempotensi yang sama sedang diproses. Silakan coba sesaat lagi.",
                    ));
                }
            }
            locks.insert(key.clone(), Instant::now());
        }
    }
    let result = async {
        let service_id = payload
            .get("service_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| AppError::unprocessable("service_id wajib diisi"))
            .and_then(crate::util::parse_uuid)?;
        let customer_name = payload
            .get("customer_name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(120).collect::<String>());
        let raw_phone = payload
            .get("phone")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(32).collect::<String>());
        let mut wa_phone: Option<String> = None;
        if let Some(phone) = raw_phone.as_deref() {
            if phone.chars().any(|c| !(c.is_ascii_digit() || c.is_whitespace() || matches!(c, '+' | '-' | '(' | ')'))) {
                return Err(AppError::unprocessable("Format nomor HP/WhatsApp tidak valid"));
            }
            match normalize_phone(phone) {
                Ok(p) => wa_phone = Some(p),
                Err(_) => {
                    return Err(AppError::unprocessable(
                        "Format nomor HP/WhatsApp tidak valid (gunakan 10-15 digit nomor Indonesia)",
                    ));
                }
            }
        }
        let ticket = create_ticket(
            &state,
            service_id,
            customer_name.as_deref(),
            wa_phone.as_deref().or(raw_phone.as_deref()),
            "kiosk",
            Some(branch.id),
            Some(&user),
        )
        .await?;
        let service = load_service(&state, ticket.service_id)
            .await?
            .ok_or_else(|| AppError::not_found("Layanan tidak tersedia"))?;
        if let (Some(phone), Some(_wa_cfg)) = (wa_phone.as_deref(), resolve_branch_wa_config(&state.config, &branch)) {
            let settings = get_settings_map(&state, Some(branch.id)).await?;
            let (position, estimate, _) = queue_metrics(&state, &ticket, &service).await?;
            let tracking_link = shorten_url(
                &state,
                &format!("{}/t/{}", state.config.effective_tracking_base_url(), ticket.token),
            )
            .await;
            let template = template_str(&settings, "wa_templates", "ticket");
            let nama = customer_name.clone().unwrap_or_else(|| phone.to_string());
            let text = render(
                &template,
                &[
                    ("nomor_antrian", ticket.ticket_code.clone()),
                    ("kode", ticket.ticket_code.clone()),
                    ("layanan", service.name.clone()),
                    ("nama", nama),
                    ("hp", phone.to_string()),
                    ("posisi", position.to_string()),
                    ("estimasi", estimate.to_string()),
                    ("link", tracking_link),
                ],
            );
            enqueue_message(
                &state,
                branch.id,
                phone,
                &text,
                "ticket",
                Some(ticket.id),
                Some(&format!("kiosk-ticket:{}", ticket.id)),
                None,
            )
            .await?;
        }
        enqueue_realtime_event(
            &state,
            &format!("queue.{}.{}", branch.code, service.code),
            "queue.updated",
            json!({ "ticket_code": ticket.ticket_code }),
        )
        .await;
        enqueue_realtime_event(
            &state,
            &format!("display.{}", branch.code),
            "display.updated",
            json!({ "ticket_code": ticket.ticket_code, "status": ticket.status }),
        )
        .await;
        enqueue_branch_counter_updates(
            &state,
            branch.id,
            json!({ "ticket_code": ticket.ticket_code, "status": ticket.status }),
        )
        .await;
        let receipt = json!({
            "ticket_code": ticket.ticket_code,
            "service_name": service.name,
            "branch_name": branch.name,
            "queued_at": ts(ticket.queued_at),
            "token": ticket.token,
            "customer_name": ticket.customer_name,
            "phone": ticket.phone,
        });
        Ok::<Value, AppError>(receipt)
    }
    .await;
    if let Some(key) = &cache_key {
        state.idem_locks.lock().unwrap().remove(key);
    }
    match result {
        Ok(receipt) => {
            if let Some(key) = &cache_key {
                let mut guard = state.idem_cache.lock().unwrap();
                guard.insert(key.clone(), (Instant::now(), receipt.clone()));
                if guard.len() > 500 {
                    guard.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(IDEM_TTL_SECS));
                }
            }
            Ok(json_created(receipt))
        }
        Err(e) => Err(e),
    }
}

pub fn _unused(_: &BranchRow, _: Uuid, _: &TicketActivityContext<'_>, _: &AppState, _: &crate::models::TicketRow) {
    let _ = ts(now());
    let _ = record_ticket_activity;
    let _ = require_counter_user;
    let _ = ticket_public_json;
}
