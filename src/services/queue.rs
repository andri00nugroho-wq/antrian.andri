use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::CurrentUser,
    error::AppError,
    models::{BranchRow, CounterRow, ServiceRow, TicketRow},
    services::{
        activity::{TicketActivityContext, record_ticket_activity},
        gold_price::{get_gold_price_history, get_gold_prices},
        jobs::{enqueue_job, enqueue_realtime_event},
        settings::{get_setting, get_settings_map, render, template_str},
    },
    state::AppState,
    util::{business_today, d, now, token_urlsafe},
};

pub const TICKET_EXPIRE_MINUTES_AFTER_THIRD_CALL: i64 = 15;
pub const TICKET_END_GRACE_MINUTES: i64 = 5;

pub const STATUS_WAITING: &str = "waiting";
pub const STATUS_CALLED: &str = "called";
pub const STATUS_SERVING: &str = "serving";
pub const STATUS_COMPLETED: &str = "completed";
pub const STATUS_SKIPPED: &str = "skipped";
pub const STATUS_CANCELLED: &str = "cancelled";

pub fn status_label(status: &str) -> &'static str {
    match status {
        STATUS_WAITING => "Menunggu",
        STATUS_CALLED => "Dipanggil",
        STATUS_SERVING => "Dilayani",
        STATUS_COMPLETED => "Selesai",
        STATUS_SKIPPED => "Dilewati",
        STATUS_CANCELLED => "Batal",
        _ => "",
    }
}

fn allowed_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        (STATUS_WAITING, STATUS_CALLED)
            | (STATUS_WAITING, STATUS_CANCELLED)
            | (STATUS_CALLED, STATUS_SERVING)
            | (STATUS_CALLED, STATUS_SKIPPED)
            | (STATUS_CALLED, STATUS_CANCELLED)
            | (STATUS_SERVING, STATUS_COMPLETED)
            | (STATUS_SERVING, STATUS_CANCELLED)
            | (STATUS_SKIPPED, STATUS_CALLED)
            | (STATUS_SKIPPED, STATUS_SERVING)
            | (STATUS_SKIPPED, STATUS_CANCELLED)
    )
}

pub fn transition(
    ticket: &mut TicketRow,
    target: &str,
    at: Option<DateTime<Utc>>,
    counter_id: Option<Uuid>,
    user_id: Option<Uuid>,
) -> Result<(), AppError> {
    if !allowed_transition(&ticket.status, target) {
        return Err(AppError::conflict(format!(
            "Perubahan status {} ke {} tidak diizinkan",
            status_label(&ticket.status),
            status_label(target)
        )));
    }
    let moment = at.unwrap_or_else(now);
    ticket.status = target.to_string();
    match target {
        STATUS_CALLED => {
            ticket.called_at = Some(moment);
            ticket.call_count += 1;
            if let Some(cid) = counter_id {
                ticket.counter_id = Some(cid);
            }
        }
        STATUS_SERVING => {
            ticket.started_at = Some(moment);
            if let Some(uid) = user_id {
                ticket.served_by = Some(uid);
            }
        }
        STATUS_COMPLETED => {
            ticket.completed_at = Some(moment);
        }
        STATUS_SKIPPED => {
            ticket.cancelled_at = None;
        }
        STATUS_CANCELLED => {
            ticket.cancelled_at = Some(moment);
        }
        _ => {}
    }
    Ok(())
}

pub async fn persist_ticket(state: &AppState, ticket: &TicketRow) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE tickets SET status = $2, counter_id = $3, served_by = $4, call_count = $5, called_at = $6, started_at = $7, completed_at = $8, cancelled_at = $9, transaction_outcome = $10, xrf_reference = $11, xrf_result = $12, satisfaction_rating = $13, satisfaction_comment = $14 WHERE id = $1",
    )
    .bind(ticket.id)
    .bind(&ticket.status)
    .bind(ticket.counter_id)
    .bind(ticket.served_by)
    .bind(ticket.call_count)
    .bind(ticket.called_at)
    .bind(ticket.started_at)
    .bind(ticket.completed_at)
    .bind(ticket.cancelled_at)
    .bind(&ticket.transaction_outcome)
    .bind(&ticket.xrf_reference)
    .bind(&ticket.xrf_result)
    .bind(ticket.satisfaction_rating)
    .bind(&ticket.satisfaction_comment)
    .execute(&state.pool)
    .await?;
    Ok(())
}

pub async fn load_service(state: &AppState, id: Uuid) -> Result<Option<ServiceRow>, AppError> {
    let row = sqlx::query_as::<_, ServiceRow>("SELECT * FROM services WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    Ok(row)
}

pub async fn load_counter(state: &AppState, id: Uuid) -> Result<Option<CounterRow>, AppError> {
    let row = sqlx::query_as::<_, CounterRow>("SELECT * FROM counters WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    Ok(row)
}

pub async fn load_branch(state: &AppState, id: Uuid) -> Result<Option<BranchRow>, AppError> {
    let row = sqlx::query_as::<_, BranchRow>("SELECT * FROM branches WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    Ok(row)
}

pub fn is_ticket_expired(ticket: &TicketRow, current_now: Option<DateTime<Utc>>) -> bool {
    if ticket.transaction_outcome.as_deref() == Some("expired") {
        return true;
    }
    let current_now = current_now.unwrap_or_else(now);
    if matches!(ticket.status.as_str(), STATUS_COMPLETED | STATUS_SKIPPED | STATUS_CANCELLED) {
        let ended_at = ticket
            .completed_at
            .or(ticket.cancelled_at)
            .or(ticket.called_at)
            .or(ticket.started_at)
            .or(Some(ticket.created_at));
        let Some(ended_at) = ended_at else {
            return true;
        };
        return ended_at + Duration::minutes(TICKET_END_GRACE_MINUTES) <= current_now;
    }
    if ticket.status == STATUS_CALLED && ticket.call_count >= 3 {
        if let Some(called_at) = ticket.called_at {
            return called_at + Duration::minutes(TICKET_EXPIRE_MINUTES_AFTER_THIRD_CALL) <= current_now;
        }
    }
    false
}

pub async fn expire_ticket_if_needed(
    state: &AppState,
    ticket: &mut TicketRow,
    current_now: Option<DateTime<Utc>>,
) -> Result<bool, AppError> {
    let current_now = current_now.unwrap_or_else(now);
    if ticket.status == STATUS_CALLED && ticket.call_count >= 3 {
        if let Some(called_at) = ticket.called_at {
            if called_at + Duration::minutes(TICKET_EXPIRE_MINUTES_AFTER_THIRD_CALL) <= current_now {
                transition(ticket, STATUS_CANCELLED, Some(current_now), None, None)?;
                ticket.transaction_outcome = Some("expired".to_string());
                persist_ticket(state, ticket).await?;
                let service = load_service(state, ticket.service_id).await?;
                let counter = match ticket.counter_id {
                    Some(cid) => load_counter(state, cid).await?,
                    None => None,
                };
                let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
                let counter_name = counter.as_ref().map(|c| c.name.as_str());
                let ctx = TicketActivityContext { service_code, counter_name };
                record_ticket_activity(
                    state,
                    ticket,
                    &ctx,
                    None,
                    Some("Sistem"),
                    "ticket.expired",
                    &format!("Tiket {} kedaluwarsa (15 menit setelah panggilan ke-3)", ticket.ticket_code),
                    json!({}),
                )
                .await?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub async fn get_active_service(
    state: &AppState,
    service_id: Uuid,
    branch_id: Option<Uuid>,
) -> Result<ServiceRow, AppError> {
    let service = load_service(state, service_id).await?;
    match service {
        Some(s) if s.active && branch_id.map(|b| b == s.branch_id).unwrap_or(true) => Ok(s),
        _ => Err(AppError::not_found("Layanan tidak tersedia")),
    }
}

pub async fn next_queue_number(state: &AppState, service_id: Uuid, ticket_date: NaiveDate) -> Result<i32, AppError> {
    let Some(service) = load_service(state, service_id).await? else {
        return Err(AppError::not_found("Layanan tidak tersedia"));
    };
    let lock_key = format!("queue:{}:{}:{}", service.branch_id, d(ticket_date), service_id);
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(&lock_key)
        .execute(&mut *tx)
        .await?;
    let max_number: Option<i32> = sqlx::query_scalar(
        "SELECT MAX(queue_number) FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND service_id = $3",
    )
    .bind(service.branch_id)
    .bind(ticket_date)
    .bind(service_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(max_number.unwrap_or(0) + 1)
}

pub async fn create_ticket(
    state: &AppState,
    service_id: Uuid,
    customer_name: Option<&str>,
    phone: Option<&str>,
    source: &str,
    branch_id: Option<Uuid>,
    actor: Option<&CurrentUser>,
) -> Result<TicketRow, AppError> {
    let service = get_active_service(state, service_id, branch_id).await?;
    let ticket_date = business_today(&state.config);
    let number = next_queue_number(state, service_id, ticket_date).await?;
    let queued_at: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&state.pool)
        .await
        .unwrap_or_else(|_| now());
    let id = Uuid::new_v4();
    let ticket_code = format!("{}-{:03}", service.code, number);
    let token = token_urlsafe(24);
    let row = sqlx::query_as::<_, TicketRow>(
        "INSERT INTO tickets (id, branch_id, ticket_date, service_id, queue_number, ticket_code, customer_name, phone, token, status, call_count, queued_at, message_wa, created_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,'waiting',0,$10,$11,$12) RETURNING *",
    )
    .bind(id)
    .bind(service.branch_id)
    .bind(ticket_date)
    .bind(service_id)
    .bind(number)
    .bind(&ticket_code)
    .bind(customer_name)
    .bind(phone)
    .bind(&token)
    .bind(queued_at)
    .bind(source)
    .bind(queued_at)
    .fetch_one(&state.pool)
    .await?;
    let ctx = TicketActivityContext { service_code: &service.code, counter_name: None };
    let actor_name = actor.map(|a| a.name.as_str()).unwrap_or("Pelanggan");
    record_ticket_activity(
        state,
        &row,
        &ctx,
        actor,
        Some(actor_name),
        "ticket.created",
        &format!("Tiket {} dibuat melalui {}", row.ticket_code, source),
        json!({ "source": source, "queue_number": row.queue_number }),
    )
    .await?;
    if state.config.monitor_cs_enabled {
        let _ = crate::services::monitor_cs::dispatch_ready_monitor_cs_counters(state, row.branch_id).await;
    }
    Ok(row)
}

pub async fn get_ticket_by_token(state: &AppState, token: &str, for_update: bool) -> Result<TicketRow, AppError> {
    let sql = if for_update {
        "SELECT * FROM tickets WHERE token = $1 FOR UPDATE"
    } else {
        "SELECT * FROM tickets WHERE token = $1"
    };
    sqlx::query_as::<_, TicketRow>(sql)
        .bind(token)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::not_found("Tiket tidak ditemukan"))
}

pub async fn queue_metrics(
    state: &AppState,
    ticket: &TicketRow,
    service: &ServiceRow,
) -> Result<(i32, i32, i32), AppError> {
    let waiting_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND service_id = $3 AND status = 'waiting'",
    )
    .bind(ticket.branch_id)
    .bind(ticket.ticket_date)
    .bind(ticket.service_id)
    .fetch_one(&state.pool)
    .await?;
    let waiting_count = waiting_count as i32;
    if ticket.status != STATUS_WAITING {
        return Ok((0, 0, waiting_count));
    }
    let ahead: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND service_id = $3 AND status = 'waiting' AND queue_number < $4",
    )
    .bind(ticket.branch_id)
    .bind(ticket.ticket_date)
    .bind(ticket.service_id)
    .bind(ticket.queue_number)
    .fetch_one(&state.pool)
    .await?;
    let ahead = ahead as i32;
    Ok((ahead + 1, (ahead + 1) * service.avg_duration_minutes, waiting_count))
}

pub async fn ticket_realtime_parts(
    state: &AppState,
    ticket: &TicketRow,
) -> (String, String, Option<String>) {
    let branch_code: Option<String> = sqlx::query_scalar("SELECT code FROM branches WHERE id = $1")
        .bind(ticket.branch_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    let service_code: Option<String> = sqlx::query_scalar("SELECT code FROM services WHERE id = $1")
        .bind(ticket.service_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    let counter_name: Option<String> = match ticket.counter_id {
        Some(cid) => sqlx::query_scalar("SELECT name FROM counters WHERE id = $1")
            .bind(cid)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten(),
        None => None,
    };
    (
        branch_code.unwrap_or_default(),
        service_code.unwrap_or_default(),
        counter_name,
    )
}

pub async fn call_next_ticket_for_counter(
    state: &AppState,
    branch_id: Uuid,
    counter: &CounterRow,
    service_id: Option<Uuid>,
    all_services: bool,
    actor: Option<&CurrentUser>,
) -> Result<Option<TicketRow>, AppError> {
    let mut tx = state.pool.begin().await?;
    let sql = if service_id.is_some() {
        "SELECT * FROM tickets WHERE branch_id = $1 AND status = 'waiting' AND service_id = $2 ORDER BY queue_number, queued_at, id FOR UPDATE SKIP LOCKED LIMIT 1"
    } else if all_services || counter.service_id.is_none() {
        "SELECT * FROM tickets WHERE branch_id = $1 AND status = 'waiting' ORDER BY queued_at, id FOR UPDATE SKIP LOCKED LIMIT 1"
    } else {
        "SELECT * FROM tickets WHERE branch_id = $1 AND status = 'waiting' AND service_id = $3 ORDER BY queue_number, queued_at, id FOR UPDATE SKIP LOCKED LIMIT 1"
    };
    let mut query = sqlx::query_as::<_, TicketRow>(sql).bind(branch_id);
    if let Some(sid) = service_id {
        query = query.bind(sid);
    } else if !(all_services || counter.service_id.is_none()) {
        query = query.bind(counter.service_id.unwrap_or(Uuid::nil()));
    }
    let mut ticket = query.fetch_optional(&mut *tx).await?;
    let Some(t) = ticket.as_mut() else {
        tx.commit().await?;
        return Ok(None);
    };
    transition(t, STATUS_CALLED, None, Some(counter.id), actor.map(|a| a.id))?;
    sqlx::query(
        "UPDATE tickets SET status = $2, counter_id = $3, call_count = $4, called_at = $5 WHERE id = $1",
    )
    .bind(t.id)
    .bind(&t.status)
    .bind(t.counter_id)
    .bind(t.call_count)
    .bind(t.called_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let ticket = ticket.expect("ticket present");

    let service = load_service(state, ticket.service_id).await?;
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let ctx = TicketActivityContext { service_code, counter_name: Some(&counter.name) };
    let actor_name = actor.map(|a| a.name.as_str()).unwrap_or("Monitor-CS");
    record_ticket_activity(
        state,
        &ticket,
        &ctx,
        actor,
        Some(actor_name),
        "ticket.called",
        &format!("Tiket {} dipanggil ke {}", ticket.ticket_code, counter.name),
        json!({}),
    )
    .await?;
    if let Some(phone) = ticket.phone.as_deref().filter(|p| !p.trim().is_empty()) {
        let settings = get_settings_map(state, Some(ticket.branch_id)).await?;
        let tpl = template_str(&settings, "wa_templates", "called");
        let nama = ticket
            .customer_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| ticket.phone.clone())
            .unwrap_or_else(|| ticket.ticket_code.clone());
        let text = render(
            &tpl,
            &[
                ("nomor_antrian", ticket.ticket_code.clone()),
                ("kode", ticket.ticket_code.clone()),
                ("nama", nama),
                ("loket", counter.name.clone()),
            ],
        );
        enqueue_message(
            state,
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
    enqueue_waiting_reminders(state, ticket.branch_id, Some(ticket.service_id)).await?;
    enqueue_ticket_realtime_updates(state, &ticket).await?;
    let branch = load_branch(state, ticket.branch_id).await?;
    if let Some(branch) = branch {
        enqueue_realtime_event(
            state,
            &format!("display.{}", branch.code),
            "ticket.called",
            json!({ "ticket_code": ticket.ticket_code, "counter_name": counter.name }),
        )
        .await;
    }
    crate::services::monitor_cs::push_call_to_monitor_cs(state, &ticket, false).await;
    Ok(Some(ticket))
}

pub async fn enqueue_waiting_reminders(
    state: &AppState,
    branch_id: Uuid,
    service_id: Option<Uuid>,
) -> Result<(), AppError> {
    let enabled = get_setting(state, "reminder_enabled", json!(true), Some(branch_id)).await?;
    if enabled.as_bool() != Some(true) {
        return Ok(());
    }
    let threshold_val = get_setting(state, "reminder_threshold", json!(2), Some(branch_id)).await?;
    let threshold = threshold_val.as_i64().unwrap_or(2);
    if threshold <= 0 {
        return Ok(());
    }
    let today = business_today(&state.config);
    let tickets: Vec<TicketRow> = match service_id {
        Some(sid) => {
            sqlx::query_as(
                "SELECT * FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND status = 'waiting' AND phone IS NOT NULL AND service_id = $3 ORDER BY queue_number ASC",
            )
            .bind(branch_id)
            .bind(today)
            .bind(sid)
            .fetch_all(&state.pool)
            .await?
        }
        None => {
            sqlx::query_as(
                "SELECT * FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND status = 'waiting' AND phone IS NOT NULL ORDER BY queue_number ASC",
            )
            .bind(branch_id)
            .bind(today)
            .fetch_all(&state.pool)
            .await?
        }
    };
    for ticket in tickets {
        let service = match load_service(state, ticket.service_id).await? {
            Some(s) => s,
            None => continue,
        };
        let (position, _, _) = queue_metrics(state, &ticket, &service).await?;
        if position >= 1 && (position as i64) <= threshold {
            enqueue_job(
                state,
                "ticket.remind",
                json!({ "ticket_id": ticket.id.to_string() }),
                branch_id,
                Some(&format!("reminder-job:{}:{}", d(ticket.ticket_date), ticket.id)),
                0,
                5,
            )
            .await?;
        }
    }
    Ok(())
}

pub async fn get_display_payload(state: &AppState, branch: &BranchRow) -> Result<Value, AppError> {
    let called: Vec<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND status IN ('called','serving') AND called_at IS NOT NULL ORDER BY called_at DESC LIMIT 12",
    )
    .bind(branch.id)
    .fetch_all(&state.pool)
    .await?;
    let serving: Vec<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND status = 'serving' AND started_at IS NOT NULL ORDER BY started_at DESC LIMIT 12",
    )
    .bind(branch.id)
    .fetch_all(&state.pool)
    .await?;
    let settings = get_settings_map(state, Some(branch.id)).await?;
    let gold_enabled = settings.get("gold_prices_enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let gold_prices = if gold_enabled {
        get_gold_prices(state, Some(&branch.gold_karat_region), Some(&branch.gold_buyback_region)).await
    } else {
        None
    };
    let gold_price_history = if gold_enabled {
        get_gold_price_history(state, Some(&branch.gold_buyback_region), Some(&branch.gold_karat_region), 7).await
    } else {
        Vec::new()
    };
    let services: Vec<ServiceRow> = sqlx::query_as(
        "SELECT * FROM services WHERE branch_id = $1 AND active = TRUE ORDER BY sort_order, code",
    )
    .bind(branch.id)
    .fetch_all(&state.pool)
    .await?;

    let mut serving_items = Vec::new();
    for t in &serving {
        let service = load_service(state, t.service_id).await?;
        let counter = match t.counter_id {
            Some(cid) => load_counter(state, cid).await?,
            None => None,
        };
        let service_code = service.as_ref().map(|s| s.code.clone()).unwrap_or_default();
        let service_name = service.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        serving_items.push(json!({
            "id": t.id,
            "ticket_code": t.ticket_code,
            "service_code": service_code,
            "service_name": service_name,
            "counter_name": counter.map(|c| c.name),
            "started_at": t.started_at.map(crate::util::ts),
        }));
    }
    let mut called_items = Vec::new();
    for t in &called {
        let service = load_service(state, t.service_id).await?;
        let counter = match t.counter_id {
            Some(cid) => load_counter(state, cid).await?,
            None => None,
        };
        let service_code = service.as_ref().map(|s| s.code.clone()).unwrap_or_default();
        let service_name = service.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        called_items.push(json!({
            "id": t.id,
            "ticket_code": t.ticket_code,
            "service_code": service_code,
            "service_name": service_name,
            "counter_name": counter.map(|c| c.name),
            "called_at": t.called_at.map(crate::util::ts),
            "call_count": t.call_count,
        }));
    }
    let mut next_items = Vec::new();
    for service in &services {
        let next_ticket: Option<TicketRow> = sqlx::query_as(
            "SELECT * FROM tickets WHERE branch_id = $1 AND service_id = $2 AND status = 'waiting' ORDER BY queue_number, queued_at LIMIT 1",
        )
        .bind(branch.id)
        .bind(service.id)
        .fetch_optional(&state.pool)
        .await?;
        if let Some(t) = next_ticket {
            next_items.push(json!({
                "ticket_code": t.ticket_code,
                "service_code": service.code,
                "service_name": service.name,
                "queue_number": t.queue_number,
            }));
        }
    }
    let mut tv_video_url = settings
        .get("tv_video_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if let Some(filename) = local_media_filename(&tv_video_url) {
        let asset: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT filename, playback_filename FROM media_assets WHERE filename = $1",
        )
        .bind(&filename)
        .fetch_optional(&state.pool)
        .await?;
        if let Some((fname, playback)) = asset {
            let v = playback.filter(|s| !s.is_empty()).unwrap_or(fname);
            tv_video_url = format!("{tv_video_url}?v={v}");
        }
    }
    let tv_video_enabled = settings.get("tv_video_enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let tv_video_title = settings
        .get("tv_video_title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(json!({
        "branch": {
            "id": branch.id,
            "code": branch.code,
            "name": branch.name,
            "active": branch.active,
        },
        "serving": serving_items,
        "called": called_items,
        "next": next_items,
        "tv_video": {
            "enabled": tv_video_enabled,
            "url": tv_video_url,
            "title": tv_video_title,
        },
        "gold_prices": gold_prices,
        "gold_price_history": gold_price_history,
        "services": services.iter().map(crate::models::service_json).collect::<Vec<_>>(),
        "server_time": crate::util::ts(now()),
    }))
}

pub fn local_media_filename(url: &str) -> Option<String> {
    let rest = url.strip_prefix("/api/media/")?;
    if rest.len() == 32 + 1 + 3 || rest.len() == 32 + 1 + 4 {
        let (stem, ext) = rest.split_once('.')?;
        if stem.len() == 32 && stem.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && (ext == "mp4" || ext == "webm")
        {
            return Some(rest.to_string());
        }
    }
    None
}

pub async fn update_service_average(state: &AppState, service_id: Uuid) -> Result<(), AppError> {
    let rows: Vec<(Option<DateTime<Utc>>, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT started_at, completed_at FROM tickets WHERE service_id = $1 AND status = 'completed' AND started_at IS NOT NULL AND completed_at IS NOT NULL ORDER BY completed_at DESC LIMIT 50",
    )
    .bind(service_id)
    .fetch_all(&state.pool)
    .await?;
    let durations: Vec<f64> = rows
        .into_iter()
        .filter_map(|(started, completed)| match (started, completed) {
            (Some(s), Some(c)) if c >= s => Some((c - s).num_milliseconds() as f64 / 60_000.0),
            _ => None,
        })
        .collect();
    if durations.is_empty() {
        return Ok(());
    }
    let avg = durations.iter().sum::<f64>() / durations.len() as f64;
    let value = (avg.round() as i64).max(1) as i32;
    sqlx::query("UPDATE services SET avg_duration_minutes = $2 WHERE id = $1")
        .bind(service_id)
        .bind(value)
        .execute(&state.pool)
        .await?;
    Ok(())
}

pub fn public_ticket_url(state: &AppState, token: &str) -> String {
    format!("{}/t/{}", state.config.effective_tracking_base_url(), token)
}

pub async fn enqueue_message(
    state: &AppState,
    branch_id: Uuid,
    phone: &str,
    text: &str,
    kind: &str,
    ticket_id: Option<Uuid>,
    unique_key: Option<&str>,
    buttons: Option<Value>,
) -> Result<Uuid, AppError> {
    if let Some(key) = unique_key {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM wa_messages WHERE branch_id = $1 AND dedupe_key = $2",
        )
        .bind(branch_id)
        .bind(key)
        .fetch_optional(&state.pool)
        .await?;
        if let Some(id) = existing {
            return Ok(id);
        }
    }
    let id = Uuid::new_v4();
    let payload = match &buttons {
        Some(b) if !b.is_null() => json!({ "text": text, "buttons": b }),
        _ => json!({ "text": text }),
    };
    let insert = sqlx::query(
        "INSERT INTO wa_messages (id, branch_id, ticket_id, direction, kind, delivery_status, dedupe_key, payload, created_at) VALUES ($1,$2,$3,'outbound',$4,'pending',$5,$6,$7)",
    )
    .bind(id)
    .bind(branch_id)
    .bind(ticket_id)
    .bind(kind)
    .bind(unique_key)
    .bind(&payload)
    .bind(now())
    .execute(&state.pool)
    .await;
    if let Err(err) = insert {
        if let Some(key) = unique_key {
            let existing: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM wa_messages WHERE branch_id = $1 AND dedupe_key = $2",
            )
            .bind(branch_id)
            .bind(key)
            .fetch_optional(&state.pool)
            .await?;
            if let Some(id) = existing {
                return Ok(id);
            }
        }
        return Err(err.into());
    }
    let job_payload = match &buttons {
        Some(b) if !b.is_null() => json!({ "message_id": id.to_string(), "phone": phone, "text": text, "buttons": b }),
        _ => json!({ "message_id": id.to_string(), "phone": phone, "text": text, "buttons": null }),
    };
    enqueue_job(state, "wa.send", job_payload, branch_id, unique_key, 0, 5).await?;
    Ok(id)
}

pub async fn enqueue_ticket_realtime_updates(state: &AppState, ticket: &TicketRow) -> Result<(), AppError> {
    let (branch_code, service_code, counter_name) = ticket_realtime_parts(state, ticket).await;
    if let Some(counter_id) = ticket.counter_id {
        enqueue_realtime_event(
            state,
            &format!("counter.{counter_id}"),
            "counter.updated",
            json!({
                "ticket_id": ticket.id.to_string(),
                "ticket_code": ticket.ticket_code,
                "status": ticket.status,
            }),
        )
        .await;
    }
    enqueue_realtime_event(
        state,
        &format!("queue.{branch_code}.{service_code}"),
        "queue.updated",
        json!({
            "ticket_code": ticket.ticket_code,
            "status": ticket.status,
            "counter_name": counter_name,
        }),
    )
    .await;
    enqueue_realtime_event(
        state,
        &format!("ticket.{}", ticket.token),
        "ticket.status",
        json!({
            "status": ticket.status,
            "ticket_code": ticket.ticket_code,
            "counter_name": counter_name,
        }),
    )
    .await;
    enqueue_realtime_event(
        state,
        &format!("display.{branch_code}"),
        "display.updated",
        json!({
            "ticket_code": ticket.ticket_code,
            "status": ticket.status,
            "counter_name": counter_name,
        }),
    )
    .await;
    Ok(())
}

pub async fn complete_ticket(
    state: &AppState,
    ticket: &mut TicketRow,
    outcome: &str,
    actor: Option<&CurrentUser>,
    summary: Option<&str>,
    metadata: Option<Value>,
) -> Result<(), AppError> {
    if ticket.status == STATUS_CALLED {
        transition(ticket, STATUS_SERVING, None, None, None)?;
    }
    transition(ticket, STATUS_COMPLETED, None, None, None)?;
    ticket.transaction_outcome = Some(outcome.to_string());
    persist_ticket(state, ticket).await?;
    let service = load_service(state, ticket.service_id).await?;
    let counter = match ticket.counter_id {
        Some(cid) => load_counter(state, cid).await?,
        None => None,
    };
    let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
    let counter_name = counter.as_ref().map(|c| c.name.as_str());
    let ctx = TicketActivityContext { service_code, counter_name };
    let default_summary = format!(
        "Pelayanan tiket {} selesai ({})",
        ticket.ticket_code,
        if outcome == "transacted" { "Jadi transaksi" } else { "Tidak transaksi" }
    );
    let summary = summary.map(str::to_string).unwrap_or(default_summary);
    let metadata = metadata.unwrap_or_else(|| json!({ "transaction_outcome": outcome }));
    record_ticket_activity(state, ticket, &ctx, actor, None, "ticket.completed", &summary, metadata).await?;
    update_service_average(state, ticket.service_id).await?;
    enqueue_ticket_realtime_updates(state, ticket).await?;
    Ok(())
}
