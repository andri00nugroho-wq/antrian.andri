use axum::{
    extract::{Path, State},
    response::Response,
};
use serde_json::{Value, json};

use crate::{
    auth::{AuthUser, require_counter_user},
    error::AppError,
    models::ticket_json,
    services::{
        activity::{TicketActivityContext, record_ticket_activity},
        jobs::{enqueue_branch_counter_updates, enqueue_realtime_event},
        queue::{
            create_ticket, expire_ticket_if_needed, get_ticket_by_token, is_ticket_expired,
            load_branch, load_counter, load_service, persist_ticket, queue_metrics, transition,
        },
    },
    state::AppState,
    util::{now, ts_opt},
};

use super::common::{ApiJson, OptionalJson, json_created, json_ok, ticket_relations};

pub async fn get_ticket_public(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    let mut ticket = get_ticket_by_token(&state, &token, false).await?;
    let _ = expire_ticket_if_needed(&state, &mut ticket, None).await?;
    if is_ticket_expired(&ticket, None) {
        let detail = if matches!(ticket.status.as_str(), "completed" | "skipped" | "cancelled")
            && ticket.transaction_outcome.as_deref() != Some("expired")
        {
            "Antrian sudah tidak aktif. Silakan ambil nomor antrian baru di cabang Raja Emas Indonesia."
        } else {
            "Tiket Anda sudah kedaluwarsa (melebihi batas 15 menit setelah panggilan ke-3). Silakan ambil nomor antrian baru dari awal."
        };
        return Err(AppError::gone(detail));
    }
    let service = load_service(&state, ticket.service_id)
        .await?
        .ok_or_else(|| AppError::not_found("Layanan tidak ditemukan"))?;
    let (counter, counter_service) = match ticket.counter_id {
        Some(cid) => {
            let counter = load_counter(&state, cid).await?;
            let cs = match &counter {
                Some(c) => match c.service_id {
                    Some(sid) => load_service(&state, sid).await?,
                    None => None,
                },
                None => None,
            };
            (counter, cs)
        }
        None => (None, None),
    };
    let (position, estimate, waiting) = queue_metrics(&state, &ticket, &service).await?;
    let current_serving_code: Option<String> = sqlx::query_scalar(
        "SELECT ticket_code FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND service_id = $3 AND status IN ('called','serving') ORDER BY called_at DESC NULLS LAST, started_at DESC NULLS LAST, id DESC LIMIT 1",
    )
    .bind(ticket.branch_id)
    .bind(ticket.ticket_date)
    .bind(ticket.service_id)
    .fetch_optional(&state.pool)
    .await?;
    let branch = load_branch(&state, ticket.branch_id).await?;
    let mut body = ticket_json(&ticket, &service, counter.as_ref(), counter_service.as_ref());
    body["position"] = json!(position);
    body["estimate_minutes"] = json!(estimate);
    body["waiting_count"] = json!(waiting);
    body["branch_name"] = json!(branch.map(|b| b.name));
    body["current_serving_code"] = json!(current_serving_code);
    Ok(json_ok(body))
}

pub async fn backup_ticket(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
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
        .map(|s| s.chars().take(120).collect::<String>())
        .ok_or_else(|| AppError::unprocessable("Nama customer wajib diisi"))?;
    let phone = payload
        .get("phone")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(32).collect::<String>());
    let ticket = create_ticket(
        &state,
        service_id,
        Some(&customer_name),
        phone.as_deref(),
        "backup",
        Some(branch_id),
        Some(&user),
    )
    .await?;
    let service = load_service(&state, ticket.service_id)
        .await?
        .ok_or_else(|| AppError::not_found("Layanan tidak ditemukan"))?;
    if let Some(branch) = load_branch(&state, branch_id).await? {
        enqueue_realtime_event(
            &state,
            &format!("queue.{}.{}", branch.code, service.code),
            "queue.updated",
            json!({ "ticket_code": ticket.ticket_code, "status": ticket.status }),
        )
        .await;
        enqueue_realtime_event(
            &state,
            &format!("display.{}", branch.code),
            "display.updated",
            json!({ "ticket_code": ticket.ticket_code, "status": ticket.status }),
        )
        .await;
    }
    enqueue_branch_counter_updates(
        &state,
        branch_id,
        json!({ "ticket_code": ticket.ticket_code, "status": ticket.status }),
    )
    .await;
    Ok(json_created(ticket_json(&ticket, &service, None, None)))
}

pub async fn cancel_ticket_public(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    let mut ticket = get_ticket_by_token(&state, &token, true).await?;
    if ticket.status != "waiting" {
        return Err(AppError::conflict("Hanya tiket yang masih menunggu dapat dibatalkan"));
    }
    transition(&mut ticket, "cancelled", None, None, None)?;
    persist_ticket(&state, &ticket).await?;
    let service = load_service(&state, ticket.service_id).await?;
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let ctx = TicketActivityContext { service_code, counter_name: None };
    record_ticket_activity(
        &state,
        &ticket,
        &ctx,
        None,
        Some("Pelanggan"),
        "ticket.cancelled",
        &format!("Tiket {} dibatalkan pelanggan", ticket.ticket_code),
        json!({}),
    )
    .await?;
    if let Some(branch) = load_branch(&state, ticket.branch_id).await? {
        enqueue_realtime_event(
            &state,
            &format!("ticket.{}", ticket.token),
            "ticket.status",
            json!({ "status": "cancelled" }),
        )
        .await;
        enqueue_realtime_event(
            &state,
            &format!("queue.{}.{}", branch.code, service_code),
            "queue.updated",
            json!({ "cancelled": ticket.ticket_code }),
        )
        .await;
        enqueue_realtime_event(
            &state,
            &format!("display.{}", branch.code),
            "display.updated",
            json!({ "ticket_code": ticket.ticket_code, "status": ticket.status }),
        )
        .await;
    }
    enqueue_branch_counter_updates(
        &state,
        ticket.branch_id,
        json!({ "ticket_code": ticket.ticket_code, "status": ticket.status }),
    )
    .await;
    let (svc, counter, cs) = ticket_relations(&state, &ticket).await?;
    let body = json!({
        "ticket": ticket_json(&ticket, &svc, counter.as_ref(), cs.as_ref()),
        "message": "Tiket berhasil dibatalkan",
    });
    Ok(json_ok(body))
}

pub async fn survey_page(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    let ticket = get_ticket_by_token(&state, &token, false).await?;
    if ticket.status != "completed" {
        if matches!(ticket.status.as_str(), "skipped" | "cancelled") || is_ticket_expired(&ticket, None) {
            return Err(AppError::gone(
                "Tautan penilaian tidak tersedia karena nomor antrian telah dilewati atau dibatalkan.",
            ));
        }
        return Err(AppError::conflict("Halaman penilaian hanya tersedia setelah pelayanan selesai."));
    }
    let service = load_service(&state, ticket.service_id).await?;
    let branch = load_branch(&state, ticket.branch_id).await?;
    let counter = match ticket.counter_id {
        Some(cid) => load_counter(&state, cid).await?,
        None => None,
    };
    let staff_name: Option<String> = match ticket.served_by {
        Some(uid) => sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
            .bind(uid)
            .fetch_optional(&state.pool)
            .await?
            .flatten(),
        None => None,
    };
    let body = json!({
        "ticket_code": ticket.ticket_code,
        "status": ticket.status,
        "branch_name": branch.map(|b| b.name).unwrap_or_else(|| "-".to_string()),
        "service_name": service.map(|s| s.name).unwrap_or_else(|| "-".to_string()),
        "counter_name": counter.map(|c| c.name),
        "staff_name": staff_name,
        "completed_at": ts_opt(ticket.completed_at),
        "satisfaction_rating": ticket.satisfaction_rating,
        "satisfaction_comment": ticket.satisfaction_comment,
    });
    Ok(json_ok(body))
}

pub async fn submit_survey(
    State(state): State<AppState>,
    Path(token): Path<String>,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let rating = payload
        .get("rating")
        .and_then(|v| v.as_i64())
        .filter(|r| (1..=5).contains(r))
        .ok_or_else(|| AppError::unprocessable("Rating harus antara 1 dan 5"))?;
    let comment = payload
        .get("comment")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(c) = &comment {
        if c.chars().count() > 1000 {
            return Err(AppError::unprocessable("Komentar maksimal 1000 karakter"));
        }
    }
    let mut ticket = get_ticket_by_token(&state, &token, true).await?;
    if ticket.status != "completed" {
        return Err(AppError::conflict("Penilaian tersedia setelah layanan selesai"));
    }
    if ticket.satisfaction_rating.is_some() {
        return Err(AppError::conflict("Penilaian sudah pernah dikirim"));
    }
    ticket.satisfaction_rating = Some(rating as i32);
    ticket.satisfaction_comment = comment;
    persist_ticket(&state, &ticket).await?;
    let service = load_service(&state, ticket.service_id).await?;
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let ctx = TicketActivityContext { service_code, counter_name: None };
    record_ticket_activity(
        &state,
        &ticket,
        &ctx,
        None,
        Some("Pelanggan"),
        "ticket.surveyed",
        &format!("Penilaian untuk tiket {} dikirim", ticket.ticket_code),
        json!({ "rating": rating }),
    )
    .await?;
    let (svc, counter, cs) = ticket_relations(&state, &ticket).await?;
    let _: Value = json!({});
    let _ = (OptionalJson(None), now());
    Ok(json_ok(ticket_json(&ticket, &svc, counter.as_ref(), cs.as_ref())))
}
