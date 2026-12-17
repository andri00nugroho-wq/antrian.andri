use axum::{
    extract::{Path, State},
    http::Uri,
    response::Response,
};
use serde_json::json;
use uuid::Uuid;

use crate::{
    auth::{AuthUser, require_counter_user},
    error::AppError,
    models::{CounterRow, TicketRow, counter_json, ticket_json},
    services::{
        activity::{TicketActivityContext, record_activity, record_ticket_activity},
        jobs::enqueue_realtime_event,
        monitor_cs::{
            cancel_call_in_monitor_cs, clear_counter_monitor_state, get_counter_monitor_staff_name,
            get_ticket_monitor_status, is_counter_paused, poll_monitor_cs_events,
            push_call_to_monitor_cs, set_counter_paused, start_call_in_monitor_cs,
        },
        queue::{
            call_next_ticket_for_counter, complete_ticket, enqueue_message,
            enqueue_ticket_realtime_updates, enqueue_waiting_reminders, load_branch, load_counter,
            load_service, persist_ticket, transition,
        },
        settings::{get_settings_map, render, template_str},
    },
    state::AppState,
    util::now,
};

use super::common::{ApiJson, OptionalJson, json_ok, qbool, qmap, quuid, ticket_public_json};

async fn load_ticket_for_branch(state: &AppState, ticket_id: Uuid, branch_id: Uuid) -> Result<TicketRow, AppError> {
    let ticket: Option<TicketRow> = sqlx::query_as("SELECT * FROM tickets WHERE id = $1 AND branch_id = $2")
        .bind(ticket_id)
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await?;
    ticket.ok_or_else(|| AppError::not_found("Tiket tidak ditemukan"))
}

fn authorize_ticket(user: &crate::auth::CurrentUser, ticket: &TicketRow) -> Result<(), AppError> {
    if user.branch_id != Some(ticket.branch_id) {
        return Err(AppError::forbidden("Tiket bukan milik cabang Anda"));
    }
    if !user.is_admin() && user.counter_id != ticket.counter_id {
        return Err(AppError::forbidden("Tiket bukan milik counter Anda"));
    }
    Ok(())
}

fn parse_ticket_id(raw: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(raw.trim()).map_err(|_| AppError::bad_request("Format UUID tidak valid"))
}

async fn ensure_counter_not_paused(state: &AppState, counter_id: Option<Uuid>) -> Result<(), AppError> {
    if let Some(cid) = counter_id {
        if is_counter_paused(state, cid).await {
            return Err(AppError::conflict("Counter sedang dijeda. Klik Lanjutkan untuk melayani kembali."));
        }
    }
    Ok(())
}

async fn ensure_no_other_active(state: &AppState, ticket: &TicketRow) -> Result<(), AppError> {
    let Some(counter_id) = ticket.counter_id else {
        return Ok(());
    };
    let others: Vec<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND counter_id = $2 AND status IN ('called','serving') AND id <> $3",
    )
    .bind(ticket.branch_id)
    .bind(counter_id)
    .bind(ticket.id)
    .fetch_all(&state.pool)
    .await?;
    for other in &others {
        let mut candidate = other.clone();
        if crate::services::queue::expire_ticket_if_needed(state, &mut candidate, None).await? {
            continue;
        }
        return Err(AppError::conflict("Counter masih memiliki tiket aktif"));
    }
    Ok(())
}

async fn load_counter_for_request(
    state: &AppState,
    user: &crate::auth::CurrentUser,
    counter_id: Uuid,
    require_own: bool,
) -> Result<CounterRow, AppError> {
    if require_own && !user.is_admin() && Some(counter_id) != user.counter_id {
        return Err(AppError::forbidden("Anda hanya dapat mengoperasikan counter sendiri"));
    }
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let counter: Option<CounterRow> = sqlx::query_as(
        "SELECT * FROM counters WHERE id = $1 AND branch_id = $2 AND active = TRUE",
    )
    .bind(counter_id)
    .bind(branch_id)
    .fetch_optional(&state.pool)
    .await?;
    counter.ok_or_else(|| AppError::not_found("Counter tidak tersedia"))
}

pub async fn mine(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    uri: Uri,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let q = qmap(&uri);
    let counter_id_param = quuid(&q, "counter_id")?;
    let service_id = quuid(&q, "service_id")?;
    let all_services = qbool(&q, "all_services", false);
    let selected_id = if user.is_superadmin() && counter_id_param.is_some() {
        counter_id_param
    } else if user.is_admin() && counter_id_param.is_some() {
        counter_id_param
    } else {
        user.counter_id
    };
    let counter_id = selected_id.ok_or_else(|| AppError::bad_request("Pilih counter terlebih dahulu"))?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let counter: Option<CounterRow> = sqlx::query_as(
        "SELECT * FROM counters WHERE id = $1 AND branch_id = $2 AND active = TRUE",
    )
    .bind(counter_id)
    .bind(branch_id)
    .fetch_optional(&state.pool)
    .await?;
    let counter = counter.ok_or_else(|| AppError::not_found("Counter tidak tersedia"))?;

    let active_ticket: Option<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND counter_id = $2 AND status IN ('called','serving') ORDER BY called_at DESC NULLS LAST LIMIT 1",
    )
    .bind(branch_id)
    .bind(counter.id)
    .fetch_optional(&state.pool)
    .await?;
    let waiting: Vec<TicketRow> = if let Some(sid) = service_id {
        sqlx::query_as(
            "SELECT * FROM tickets WHERE branch_id = $1 AND status = 'waiting' AND service_id = $2 ORDER BY queue_number ASC, queued_at ASC LIMIT 50",
        )
        .bind(branch_id)
        .bind(sid)
        .fetch_all(&state.pool)
        .await?
    } else if all_services || counter.service_id.is_none() {
        sqlx::query_as(
            "SELECT * FROM tickets WHERE branch_id = $1 AND status = 'waiting' ORDER BY queue_number ASC, queued_at ASC LIMIT 50",
        )
        .bind(branch_id)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            "SELECT * FROM tickets WHERE branch_id = $1 AND status = 'waiting' AND service_id = $2 ORDER BY queue_number ASC, queued_at ASC LIMIT 50",
        )
        .bind(branch_id)
        .bind(counter.service_id)
        .fetch_all(&state.pool)
        .await?
    };
    let counter_service = match counter.service_id {
        Some(sid) => load_service(&state, sid).await?,
        None => None,
    };
    let active_json = match &active_ticket {
        Some(t) => Some(ticket_public_json(&state, t).await?),
        None => None,
    };
    let mut waiting_json = Vec::with_capacity(waiting.len());
    for t in &waiting {
        waiting_json.push(ticket_public_json(&state, t).await?);
    }
    let paused = is_counter_paused(&state, counter.id).await;
    let staff_name = get_counter_monitor_staff_name(&state, counter.id).await;
    let body = json!({
        "counter": counter_json(&counter, counter_service.as_ref()),
        "active_ticket": active_json,
        "waiting": waiting_json,
        "paused": paused,
        "monitor_cs_staff_name": staff_name,
    });
    Ok(json_ok(body))
}

pub async fn pause_counter(
    State(state): State<AppState>,
    Path(counter_id): Path<String>,
    AuthUser(user): AuthUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let counter_id = parse_ticket_id(&counter_id)?;
    let paused = payload
        .get("paused")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| AppError::unprocessable("Field paused wajib diisi"))?;
    let counter = load_counter_for_request(&state, &user, counter_id, true).await?;
    let paused = set_counter_paused(&state, counter.id, paused).await?;
    let action = if paused { "counter.paused" } else { "counter.resumed" };
    let verb = if paused { "dijeda" } else { "dilanjutkan" };
    record_activity(
        &state,
        Some(&user),
        None,
        user.branch_id,
        action,
        "counter",
        Some(counter.id.to_string()),
        &format!("{} {verb} oleh {}", counter.name, user.name),
        json!({}),
    )
    .await?;
    let message = if paused {
        "Counter dijeda (auto-call dinonaktifkan sementara)"
    } else {
        "Counter aktif kembali"
    };
    Ok(json_ok(json!({
        "counter_id": counter.id,
        "paused": paused,
        "message": message,
    })))
}

pub async fn call_next(
    State(state): State<AppState>,
    Path(counter_id): Path<String>,
    AuthUser(user): AuthUser,
    uri: Uri,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let counter_id = parse_ticket_id(&counter_id)?;
    let q = qmap(&uri);
    let service_id = quuid(&q, "service_id")?;
    let all_services = qbool(&q, "all_services", false);
    let counter = load_counter_for_request(&state, &user, counter_id, true).await?;
    ensure_counter_not_paused(&state, Some(counter.id)).await?;
    let active: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM tickets WHERE branch_id = $1 AND counter_id = $2 AND status IN ('called','serving') LIMIT 1",
    )
    .bind(counter.branch_id)
    .bind(counter.id)
    .fetch_optional(&state.pool)
    .await?;
    if active.is_some() {
        return Err(AppError::conflict("Selesaikan atau lewati tiket aktif terlebih dahulu"));
    }
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let ticket = call_next_ticket_for_counter(
        &state,
        branch_id,
        &counter,
        service_id,
        all_services,
        Some(&user),
    )
    .await?;
    let Some(ticket) = ticket else {
        return Err(AppError::not_found("Belum ada antrian berikutnya"));
    };
    let service = load_service(&state, ticket.service_id)
        .await?
        .ok_or_else(|| AppError::not_found("Layanan tidak ditemukan"))?;
    let ticket_counter = load_counter(&state, ticket.counter_id.unwrap_or(counter.id)).await?;
    let ticket_counter_service = match ticket_counter.as_ref().and_then(|c| c.service_id) {
        Some(sid) => load_service(&state, sid).await?,
        None => None,
    };
    let body = json!({
        "ticket": ticket_json(&ticket, &service, ticket_counter.as_ref(), ticket_counter_service.as_ref()),
        "message": format!("Nomor {} dipanggil", ticket.ticket_code),
    });
    Ok(json_ok(body))
}

pub async fn recall_ticket(
    State(state): State<AppState>,
    Path(ticket_id): Path<String>,
    AuthUser(user): AuthUser,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let ticket_id = parse_ticket_id(&ticket_id)?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let mut ticket = load_ticket_for_branch(&state, ticket_id, branch_id).await?;
    authorize_ticket(&user, &ticket)?;
    ensure_counter_not_paused(&state, ticket.counter_id).await?;
    ensure_no_other_active(&state, &ticket).await?;
    if ticket.status == "called" {
        if ticket.call_count >= 3 {
            return Err(AppError::conflict("Batas pemanggilan maksimal 3 kali sudah tercapai"));
        }
        ticket.call_count += 1;
        ticket.called_at = Some(now());
    } else if ticket.status == "skipped" {
        transition(&mut ticket, "called", None, None, Some(user.id))?;
    } else {
        return Err(AppError::conflict("Tiket tidak dapat dipanggil ulang"));
    }
    persist_ticket(&state, &ticket).await?;
    let service = load_service(&state, ticket.service_id).await?;
    let counter = match ticket.counter_id {
        Some(cid) => load_counter(&state, cid).await?,
        None => None,
    };
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let counter_name = counter.as_ref().map(|c| c.name.as_str());
    let ctx = TicketActivityContext { service_code, counter_name };
    record_ticket_activity(
        &state,
        &ticket,
        &ctx,
        Some(&user),
        None,
        "ticket.recalled",
        &format!("Tiket {} dipanggil ulang", ticket.ticket_code),
        json!({}),
    )
    .await?;
    if let Some(phone) = ticket.phone.as_deref().filter(|p| !p.trim().is_empty()) {
        let settings = get_settings_map(&state, Some(ticket.branch_id)).await?;
        let tpl = template_str(&settings, "wa_templates", "called");
        let nama = ticket
            .customer_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| ticket.phone.clone().unwrap_or_else(|| ticket.ticket_code.clone()));
        let loket = counter.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| "counter".to_string());
        let text = render(
            &tpl,
            &[
                ("nomor_antrian", ticket.ticket_code.clone()),
                ("kode", ticket.ticket_code.clone()),
                ("nama", nama),
                ("loket", loket),
            ],
        );
        enqueue_message(
            &state,
            ticket.branch_id,
            phone,
            &text,
            "called",
            Some(ticket.id),
            Some(&format!("called:{}:{}", ticket.id, ticket.call_count)),
            None,
        )
        .await?;
    }
    enqueue_waiting_reminders(&state, ticket.branch_id, Some(ticket.service_id)).await?;
    enqueue_ticket_realtime_updates(&state, &ticket).await?;
    if let Some(branch) = load_branch(&state, ticket.branch_id).await? {
        if let Some(c) = &counter {
            enqueue_realtime_event(
                &state,
                &format!("display.{}", branch.code),
                "ticket.called",
                json!({ "ticket_code": ticket.ticket_code, "counter_name": c.name }),
            )
            .await;
        }
    }
    push_call_to_monitor_cs(&state, &ticket, false).await;
    let (svc, tcounter, cs) = super::common::ticket_relations(&state, &ticket).await?;
    let body = json!({
        "ticket": ticket_json(&ticket, &svc, tcounter.as_ref(), cs.as_ref()),
        "message": format!("Nomor {} dipanggil ulang", ticket.ticket_code),
    });
    Ok(json_ok(body))
}

pub async fn skip_ticket(
    State(state): State<AppState>,
    Path(ticket_id): Path<String>,
    AuthUser(user): AuthUser,
    OptionalJson(payload): OptionalJson,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let ticket_id = parse_ticket_id(&ticket_id)?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let mut ticket = load_ticket_for_branch(&state, ticket_id, branch_id).await?;
    authorize_ticket(&user, &ticket)?;
    let reason = payload
        .as_ref()
        .and_then(|p| p.get("reason"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    transition(&mut ticket, "skipped", None, None, Some(user.id))?;
    persist_ticket(&state, &ticket).await?;
    let service = load_service(&state, ticket.service_id).await?;
    let counter = match ticket.counter_id {
        Some(cid) => load_counter(&state, cid).await?,
        None => None,
    };
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let ctx = TicketActivityContext { service_code, counter_name: counter.as_ref().map(|c| c.name.as_str()) };
    let summary = match &reason {
        Some(r) => format!("Tiket {} dilewati ({r})", ticket.ticket_code),
        None => format!("Tiket {} dilewati", ticket.ticket_code),
    };
    let metadata = match &reason {
        Some(r) => json!({ "reason": r }),
        None => json!({}),
    };
    record_ticket_activity(&state, &ticket, &ctx, Some(&user), None, "ticket.skipped", &summary, metadata).await?;
    enqueue_waiting_reminders(&state, ticket.branch_id, Some(ticket.service_id)).await?;
    enqueue_ticket_realtime_updates(&state, &ticket).await?;
    if let Some(cid) = ticket.counter_id {
        clear_counter_monitor_state(&state, cid);
    }
    cancel_call_in_monitor_cs(&state, ticket.id).await;
    let (svc, tcounter, cs) = super::common::ticket_relations(&state, &ticket).await?;
    let body = json!({
        "ticket": ticket_json(&ticket, &svc, tcounter.as_ref(), cs.as_ref()),
        "message": "Tiket ditandai dilewati",
    });
    Ok(json_ok(body))
}

pub async fn start_ticket(
    State(state): State<AppState>,
    Path(ticket_id): Path<String>,
    AuthUser(user): AuthUser,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let ticket_id = parse_ticket_id(&ticket_id)?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let mut ticket = load_ticket_for_branch(&state, ticket_id, branch_id).await?;
    authorize_ticket(&user, &ticket)?;
    ensure_no_other_active(&state, &ticket).await?;
    transition(&mut ticket, "serving", None, None, Some(user.id))?;
    persist_ticket(&state, &ticket).await?;
    let service = load_service(&state, ticket.service_id).await?;
    let counter = match ticket.counter_id {
        Some(cid) => load_counter(&state, cid).await?,
        None => None,
    };
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let ctx = TicketActivityContext { service_code, counter_name: counter.as_ref().map(|c| c.name.as_str()) };
    record_ticket_activity(
        &state,
        &ticket,
        &ctx,
        Some(&user),
        None,
        "ticket.started",
        &format!("Pelayanan tiket {} dimulai", ticket.ticket_code),
        json!({}),
    )
    .await?;
    enqueue_waiting_reminders(&state, ticket.branch_id, Some(ticket.service_id)).await?;
    enqueue_ticket_realtime_updates(&state, &ticket).await?;
    start_call_in_monitor_cs(&state, &ticket).await;
    if let Some(cid) = ticket.counter_id {
        clear_counter_monitor_state(&state, cid);
    }
    let (svc, tcounter, cs) = super::common::ticket_relations(&state, &ticket).await?;
    let body = json!({
        "ticket": ticket_json(&ticket, &svc, tcounter.as_ref(), cs.as_ref()),
        "message": "Pelayanan dimulai",
    });
    Ok(json_ok(body))
}

pub async fn crm_status(
    State(state): State<AppState>,
    Path(ticket_id): Path<String>,
    AuthUser(user): AuthUser,
    uri: Uri,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let ticket_id = parse_ticket_id(&ticket_id)?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let ticket = load_ticket_for_branch(&state, ticket_id, branch_id).await?;
    authorize_ticket(&user, &ticket)?;
    let q = qmap(&uri);
    if qbool(&q, "sync", false) {
        let _ = poll_monitor_cs_events(&state, true).await;
    }
    let status = get_ticket_monitor_status(&state, &ticket).await;
    Ok(json_ok(status.to_json()))
}

pub async fn finish_ticket(
    State(state): State<AppState>,
    Path(ticket_id): Path<String>,
    AuthUser(user): AuthUser,
    OptionalJson(payload): OptionalJson,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let ticket_id = parse_ticket_id(&ticket_id)?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let mut ticket = load_ticket_for_branch(&state, ticket_id, branch_id).await?;
    authorize_ticket(&user, &ticket)?;
    let service = load_service(&state, ticket.service_id).await?;
    let is_price_inquiry = service
        .as_ref()
        .map(|s| s.name.to_lowercase().contains("tanya harga"))
        .unwrap_or(false);
    let crm = get_ticket_monitor_status(&state, &ticket).await;
    if crm.enabled && !crm.can_finish && !is_price_inquiry {
        let detail = if crm.message.trim().is_empty() {
            "Layanan di Monitor-CS belum selesai. Selesaikan transaksi di Monitor-CS, atau gunakan 'Customer tidak jadi / Batalkan' jika transaksi dibatalkan.".to_string()
        } else {
            crm.message.clone()
        };
        return Err(AppError::conflict(detail));
    }
    let outcome = payload
        .as_ref()
        .and_then(|p| p.get("transaction_outcome"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "transacted".to_string());
    complete_ticket(&state, &mut ticket, &outcome, Some(&user), None, None).await?;
    if let Some(cid) = ticket.counter_id {
        clear_counter_monitor_state(&state, cid);
    }
    let (svc, counter, cs) = super::common::ticket_relations(&state, &ticket).await?;
    let body = json!({
        "ticket": ticket_json(&ticket, &svc, counter.as_ref(), cs.as_ref()),
        "message": "Berhasil, pelayanan selesai.",
    });
    Ok(json_ok(body))
}

pub async fn cancel_service_ticket(
    State(state): State<AppState>,
    Path(ticket_id): Path<String>,
    AuthUser(user): AuthUser,
    OptionalJson(payload): OptionalJson,
) -> Result<Response, AppError> {
    require_counter_user(&state, &user).await?;
    let ticket_id = parse_ticket_id(&ticket_id)?;
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let mut ticket = load_ticket_for_branch(&state, ticket_id, branch_id).await?;
    authorize_ticket(&user, &ticket)?;
    let reason = payload
        .as_ref()
        .and_then(|p| p.get("reason"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Customer tidak jadi".to_string());
    ticket.transaction_outcome = Some("no_transaction".to_string());
    if ticket.xrf_result.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
        ticket.xrf_result = Some(format!("Tidak jadi: {reason}"));
    }
    transition(&mut ticket, "cancelled", None, None, Some(user.id))?;
    persist_ticket(&state, &ticket).await?;
    let service = load_service(&state, ticket.service_id).await?;
    let counter = match ticket.counter_id {
        Some(cid) => load_counter(&state, cid).await?,
        None => None,
    };
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let ctx = TicketActivityContext { service_code, counter_name: counter.as_ref().map(|c| c.name.as_str()) };
    record_ticket_activity(
        &state,
        &ticket,
        &ctx,
        Some(&user),
        None,
        "ticket.cancelled",
        &format!("Pelayanan tiket {} dibatalkan ({reason})", ticket.ticket_code),
        json!({ "reason": reason, "transaction_outcome": "no_transaction" }),
    )
    .await?;
    enqueue_waiting_reminders(&state, ticket.branch_id, Some(ticket.service_id)).await?;
    enqueue_ticket_realtime_updates(&state, &ticket).await?;
    if let Some(cid) = ticket.counter_id {
        clear_counter_monitor_state(&state, cid);
    }
    cancel_call_in_monitor_cs(&state, ticket.id).await;
    let (svc, tcounter, cs) = super::common::ticket_relations(&state, &ticket).await?;
    let body = json!({
        "ticket": ticket_json(&ticket, &svc, tcounter.as_ref(), cs.as_ref()),
        "message": format!("Pelayanan dibatalkan ({reason})"),
    });
    Ok(json_ok(body))
}
