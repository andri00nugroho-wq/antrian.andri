use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use chrono::{Duration as ChronoDuration, NaiveDate, Timelike};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::{
    error::AppError,
    models::{JobRow, TicketRow},
    services::{
        activity::{TicketActivityContext, record_ticket_activity},
        gold_price::{get_gold_prices, parse_time_minutes},
        jobs::{
            complete_job, enqueue_branch_counter_updates, enqueue_job, enqueue_realtime_event, fail_job,
        },
        lm_rei::get_lm_rei_prices,
        media::{media_directory, media_type_for_ext},
        monitor_cs::{poll_monitor_cs_events, sync_monitor_cs_counters},
        queue::{
            STATUS_WAITING, enqueue_message, enqueue_ticket_realtime_updates, expire_ticket_if_needed,
            load_branch, load_counter, load_service, public_ticket_url, queue_metrics,
        },
        s3::{delete_s3_object, presign_s3_get_url, upload_file_to_s3},
        settings::{ensure_defaults, get_setting, get_settings_map, load_settings_by_branch, render, template_str},
        shortener::shorten_url,
        staff_directory::{ensure_staff_directory_synced, sync_all_active_branches_staff},
        whatsapp::{WaGatewayError, send_dial_template},
    },
    state::AppState,
    util::{business_now, business_today, d, now, uuid5},
};

#[derive(Debug, Clone)]
pub struct JobError {
    pub message: String,
    pub non_retryable: bool,
    pub type_name: &'static str,
}

impl JobError {
    fn other(message: impl Into<String>) -> Self {
        Self { message: message.into(), non_retryable: false, type_name: "RuntimeError" }
    }
    fn value(message: impl Into<String>) -> Self {
        Self { message: message.into(), non_retryable: false, type_name: "ValueError" }
    }
    fn wa(err: WaGatewayError) -> Self {
        Self {
            message: err.message,
            non_retryable: !err.retryable,
            type_name: "WaGatewayError",
        }
    }
}

impl From<AppError> for JobError {
    fn from(err: AppError) -> Self {
        let type_name = if err.status.is_client_error() { "ValueError" } else { "RuntimeError" };
        Self { message: err.detail, non_retryable: false, type_name }
    }
}

impl From<sqlx::Error> for JobError {
    fn from(err: sqlx::Error) -> Self {
        Self::other(err.to_string())
    }
}

const DIAL_DEFAULT_TEMPLATES: [(&str, &str); 4] = [
    ("ticket", "tiketditerbitkan"),
    ("called", "nomordipanggil"),
    ("completed", "re_minta_ulasan"),
    ("reminder", "pengingatantrian"),
];

async fn resolve_dial_template_name(state: &AppState, branch_id: Uuid, kind: &str) -> Result<String, AppError> {
    let meta = get_setting(state, "wa_meta_templates", json!({}), Some(branch_id)).await?;
    let custom = meta
        .get(kind)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if !custom.is_empty() {
        return Ok(custom);
    }
    Ok(DIAL_DEFAULT_TEMPLATES
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, v)| v.to_string())
        .unwrap_or_default())
}

fn status_rank(status: &str) -> i32 {
    match status {
        "pending" => 0,
        "queued" => 1,
        "sent" => 2,
        "delivered" => 3,
        "read" => 4,
        "failed" => 5,
        _ => -1,
    }
}

pub async fn handle_status(state: &AppState, data: &Value, branch_id: Uuid) -> Result<(), JobError> {
    let Some(provider_id) = data
        .get("provider_message_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(());
    };
    let raw_status = data.get("status").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    let mapped = match raw_status.as_str() {
        "sent" | "accepted" => "sent",
        "delivered" => "delivered",
        "read" => "read",
        "failed" | "error" => "failed",
        _ => return Ok(()),
    };
    let existing: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, delivery_status FROM wa_messages WHERE branch_id = $1 AND provider_message_id = $2 LIMIT 1",
    )
    .bind(branch_id)
    .bind(provider_id)
    .fetch_optional(&state.pool)
    .await?;
    if let Some((id, current)) = existing {
        if status_rank(mapped) >= status_rank(&current) {
            if mapped == "failed" {
                let err_text = data
                    .get("error")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Pengiriman gagal");
                let err_text: String = err_text.chars().take(1000).collect();
                sqlx::query("UPDATE wa_messages SET delivery_status = $2, error = $3 WHERE id = $1")
                    .bind(id)
                    .bind(mapped)
                    .bind(err_text)
                    .execute(&state.pool)
                    .await?;
            } else if mapped != "sent" {
                sqlx::query("UPDATE wa_messages SET delivery_status = $2, error = NULL WHERE id = $1")
                    .bind(id)
                    .bind(mapped)
                    .execute(&state.pool)
                    .await?;
            } else {
                sqlx::query("UPDATE wa_messages SET delivery_status = $2 WHERE id = $1")
                    .bind(id)
                    .bind(mapped)
                    .execute(&state.pool)
                    .await?;
            }
        }
    }
    Ok(())
}

pub async fn process_wa_send(state: &AppState, payload: &Value, branch_id: Uuid) -> Result<(), JobError> {
    let message_id = payload
        .get("message_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| JobError::value("message_id tidak valid"))?;
    let message: Option<(Uuid, Option<Uuid>, String, String)> = sqlx::query_as(
        "SELECT id, ticket_id, kind, delivery_status FROM wa_messages WHERE id = $1 AND branch_id = $2 LIMIT 1",
    )
    .bind(message_id)
    .bind(branch_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((id, ticket_id, kind, delivery_status)) = message else {
        return Ok(());
    };
    if matches!(delivery_status.as_str(), "sent" | "delivered" | "read") {
        return Ok(());
    }
    let branch = load_branch(state, branch_id).await?.ok_or_else(|| JobError::other("Cabang tidak ditemukan"))?;
    if !branch.active {
        return Err(JobError::wa(WaGatewayError::new("Cabang nonaktif", false)));
    }
    let config = &state.config;
    let use_tiket_workers = config.tiket_workers_enabled && !config.dial_api_enabled;
    if !use_tiket_workers && !config.dial_api_enabled {
        return Err(JobError::wa(WaGatewayError::new(
            "Dial.id WhatsApp API belum diaktifkan (DIAL_API_ENABLED=false)",
            false,
        )));
    }
    let template_name = resolve_dial_template_name(state, branch_id, &kind).await?;
    if template_name.is_empty() {
        return Err(JobError::wa(WaGatewayError::new(
            format!("Template Dial.id untuk jenis '{kind}' belum dikonfigurasi"),
            false,
        )));
    }
    let phone = payload.get("phone").and_then(|v| v.as_str()).unwrap_or("");
    let text = payload.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let mut body_params = serde_json::Map::new();
    if let Some(tid) = ticket_id {
        if let Some(ticket) = sqlx::query_as::<_, TicketRow>("SELECT * FROM tickets WHERE id = $1")
            .bind(tid)
            .fetch_optional(&state.pool)
            .await?
        {
            let customer_label = ticket
                .customer_name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Customer".to_string());
            if kind == "ticket" {
                let tracking_url = shorten_url(state, &public_ticket_url(state, &ticket.token)).await;
                let service = load_service(state, ticket.service_id).await.ok().flatten();
                body_params.insert("{{1}}".into(), json!(ticket.ticket_code));
                body_params.insert("{{2}}".into(), json!(customer_label));
                body_params.insert(
                    "{{3}}".into(),
                    json!(ticket.phone.clone().unwrap_or_else(|| {
                        let p = phone.to_string();
                        if p.is_empty() { "-".to_string() } else { p }
                    })),
                );
                body_params.insert(
                    "{{4}}".into(),
                    json!(service.map(|s| s.name).unwrap_or_else(|| "-".to_string())),
                );
                body_params.insert("{{5}}".into(), json!(tracking_url));
            } else if kind == "called" {
                let counter = match ticket.counter_id {
                    Some(cid) => load_counter(state, cid).await.ok().flatten(),
                    None => None,
                };
                body_params.insert("{{1}}".into(), json!(ticket.ticket_code));
                body_params.insert(
                    "{{2}}".into(),
                    json!(counter.map(|c| c.name).unwrap_or_else(|| "Counter".to_string())),
                );
            } else if kind == "completed" {
                let rating_url = shorten_url(
                    state,
                    &format!("{}/r/{}", config.effective_tracking_base_url(), ticket.token),
                )
                .await;
                body_params.insert("{{1}}".into(), json!(ticket.ticket_code));
                body_params.insert("{{2}}".into(), json!(rating_url));
            } else if kind == "reminder" {
                let service = load_service(state, ticket.service_id).await.ok().flatten();
                let rem_pos = match service {
                    Some(s) => queue_metrics(state, &ticket, &s).await.map(|(p, _, _)| p).unwrap_or(0),
                    None => 0,
                };
                let tracking_url = shorten_url(state, &public_ticket_url(state, &ticket.token)).await;
                body_params.insert("{{1}}".into(), json!(ticket.ticket_code));
                body_params.insert("{{2}}".into(), json!(customer_label));
                body_params.insert("{{3}}".into(), json!(rem_pos.to_string()));
                body_params.insert("{{4}}".into(), json!(tracking_url));
            }
        }
    }
    if use_tiket_workers {
        let api_url = config.tiket_workers_api_url.trim().trim_end_matches('/').to_string();
        if api_url.is_empty() {
            return Err(JobError::wa(WaGatewayError::new("TIKET_WORKERS_API_URL belum diisi", false)));
        }
        let tw_key = config.tiket_workers_api_key.trim().to_string();
        let mut req = state
            .http
            .post(format!("{api_url}/api/wa/send"))
            .timeout(Duration::from_secs(10));
        if !tw_key.is_empty() {
            req = req.header("X-API-Key", tw_key);
        }
        let resp = req
            .json(&json!({
                "no_wa": phone,
                "message": text,
                "template_name": template_name,
                "body_params": Value::Object(body_params),
                "ref_id": id.simple().to_string(),
            }))
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    JobError::wa(WaGatewayError::new("Timeout menghubungi tiket-workers API", true))
                } else {
                    JobError::wa(WaGatewayError::new(
                        format!("Gagal menghubungi tiket-workers API: {e}"),
                        true,
                    ))
                }
            })?;
        if !resp.status().is_success() {
            return Err(JobError::wa(WaGatewayError::new(
                format!("Gagal menghubungi tiket-workers API: HTTP {}", resp.status().as_u16()),
                true,
            )));
        }
        let resp_data: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        let task_id = resp_data
            .get("task_id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        let provider = if task_id.is_empty() { None } else { Some(task_id) };
        sqlx::query(
            "UPDATE wa_messages SET delivery_status = 'sent', provider_message_id = $2, sent_at = $3, error = NULL WHERE id = $1",
        )
        .bind(id)
        .bind(provider)
        .bind(now())
        .execute(&state.pool)
        .await?;
        return Ok(());
    }
    let provider_id = send_dial_template(
        &state.http,
        config,
        phone,
        &template_name,
        Value::Object(body_params),
        &id.simple().to_string(),
    )
    .await
    .map_err(JobError::wa)?;
    sqlx::query(
        "UPDATE wa_messages SET delivery_status = 'sent', provider_message_id = $2, sent_at = $3, error = NULL WHERE id = $1",
    )
    .bind(id)
    .bind(provider_id)
    .bind(now())
    .execute(&state.pool)
    .await?;
    Ok(())
}

pub async fn process_ticket_reminder(state: &AppState, payload: &Value, branch_id: Uuid) -> Result<(), JobError> {
    let ticket_id = payload
        .get("ticket_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| JobError::value("ticket_id tidak valid"))?;
    let ticket: Option<TicketRow> =
        sqlx::query_as("SELECT * FROM tickets WHERE id = $1 AND branch_id = $2")
            .bind(ticket_id)
            .bind(branch_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some(ticket) = ticket else { return Ok(()) };
    let Some(phone) = ticket.phone.clone().filter(|p| !p.trim().is_empty()) else {
        return Ok(());
    };
    if ticket.status != STATUS_WAITING {
        return Ok(());
    }
    if state.config.dial_api_enabled && resolve_dial_template_name(state, branch_id, "reminder").await?.is_empty() {
        return Ok(());
    }
    let Some(service) = load_service(state, ticket.service_id).await? else {
        return Ok(());
    };
    let (position, _, _) = queue_metrics(state, &ticket, &service).await?;
    let threshold_val = get_setting(state, "reminder_threshold", json!(2), Some(branch_id)).await?;
    let threshold = threshold_val.as_i64().unwrap_or(2);
    if (position as i64) > threshold {
        return Ok(());
    }
    let settings = get_settings_map(state, Some(branch_id)).await?;
    let tpl = template_str(&settings, "wa_templates", "reminder");
    let nama = ticket
        .customer_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Customer".to_string());
    let text = render(
        &tpl,
        &[
            ("nama", nama),
            ("posisi", position.to_string()),
            ("kode", ticket.ticket_code.clone()),
        ],
    );
    enqueue_message(
        state,
        branch_id,
        &phone,
        &text,
        "reminder",
        Some(ticket.id),
        Some(&format!("reminder:{}:{}", d(ticket.ticket_date), ticket.id)),
        None,
    )
    .await?;
    Ok(())
}

pub async fn process_survey(state: &AppState, payload: &Value, branch_id: Uuid) -> Result<(), JobError> {
    let ticket_id = payload
        .get("ticket_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| JobError::value("ticket_id tidak valid"))?;
    let ticket: Option<TicketRow> =
        sqlx::query_as("SELECT * FROM tickets WHERE id = $1 AND branch_id = $2")
            .bind(ticket_id)
            .bind(branch_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some(ticket) = ticket else { return Ok(()) };
    let Some(phone) = ticket.phone.clone().filter(|p| !p.trim().is_empty()) else {
        return Ok(());
    };
    if ticket.satisfaction_rating.is_some() {
        return Ok(());
    }
    if state.config.dial_api_enabled && resolve_dial_template_name(state, branch_id, "survey").await?.is_empty() {
        return Ok(());
    }
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM wa_messages WHERE branch_id = $1 AND ticket_id = $2 AND kind = 'survey' LIMIT 1",
    )
    .bind(branch_id)
    .bind(ticket.id)
    .fetch_optional(&state.pool)
    .await?;
    if existing.is_some() {
        return Ok(());
    }
    let settings = get_settings_map(state, Some(branch_id)).await?;
    let tpl = template_str(&settings, "wa_templates", "survey");
    let text = render(
        &tpl,
        &[
            ("kode", ticket.ticket_code.clone()),
            ("link", public_ticket_url(state, &ticket.token)),
        ],
    );
    enqueue_message(
        state,
        branch_id,
        &phone,
        &text,
        "survey",
        Some(ticket.id),
        Some(&format!("survey:{}", ticket.id)),
        None,
    )
    .await?;
    Ok(())
}

pub async fn process_day_close_full(state: &AppState, payload: &Value, branch_id: Uuid) -> Result<(), JobError> {
    let branch = load_branch(state, branch_id).await?.ok_or_else(|| JobError::other("Cabang tidak ditemukan"))?;
    let date_str = payload.get("date").and_then(|v| v.as_str()).unwrap_or("");
    let target_date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
        .map_err(|_| JobError::value(format!("Format tanggal tidak valid: {date_str}")))?;
    let tickets: Vec<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND ticket_date = $2 AND status IN ('waiting','skipped')",
    )
    .bind(branch.id)
    .bind(target_date)
    .fetch_all(&state.pool)
    .await?;
    let current_now = now();
    let cancelled_count = tickets.len();
    for mut ticket in tickets {
        ticket.status = "cancelled".to_string();
        ticket.cancelled_at = Some(current_now);
        sqlx::query("UPDATE tickets SET status = 'cancelled', cancelled_at = $2 WHERE id = $1")
            .bind(ticket.id)
            .bind(current_now)
            .execute(&state.pool)
            .await?;
        let service = load_service(state, ticket.service_id).await.ok().flatten();
        let counter = match ticket.counter_id {
            Some(cid) => load_counter(state, cid).await.ok().flatten(),
            None => None,
        };
        let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
        let counter_name = counter.as_ref().map(|c| c.name.as_str());
        let ctx = TicketActivityContext { service_code, counter_name };
        record_ticket_activity(
            state,
            &ticket,
            &ctx,
            None,
            Some("Sistem"),
            "ticket.cancelled",
            &format!("Tiket {} dibatalkan otomatis saat tutup cabang", ticket.ticket_code),
            json!({ "reason": "day_close", "ticket_date": d(target_date) }),
        )
        .await?;
        enqueue_realtime_event(
            state,
            &format!("ticket.{}", ticket.token),
            "ticket.status",
            json!({ "status": "cancelled" }),
        )
        .await;
    }
    if cancelled_count > 0 {
        enqueue_realtime_event(
            state,
            &format!("display.{}", branch.code),
            "display.updated",
            json!({ "cancelled_count": cancelled_count, "date": d(target_date) }),
        )
        .await;
        enqueue_branch_counter_updates(
            state,
            branch.id,
            json!({ "cancelled_count": cancelled_count, "date": d(target_date) }),
        )
        .await;
    }
    Ok(())
}

pub async fn process_job(state: &AppState, job: &JobRow) -> Result<(), JobError> {
    match job.job_type.as_str() {
        "realtime.publish" => {
            let channel = job.payload.get("channel").and_then(|v| v.as_str()).unwrap_or("");
            let event = job.payload.get("event").and_then(|v| v.as_str()).unwrap_or("");
            let data = job.payload.get("data").cloned().unwrap_or_else(|| json!({}));
            state.ws.broadcast(channel, event, data).await;
            Ok(())
        }
        "wa.send" => process_wa_send(state, &job.payload, job.branch_id).await,
        "wa.status" => handle_status(state, &job.payload, job.branch_id).await,
        "ticket.remind" => process_ticket_reminder(state, &job.payload, job.branch_id).await,
        "ticket.survey" => process_survey(state, &job.payload, job.branch_id).await,
        "day.close" => process_day_close_full(state, &job.payload, job.branch_id).await,
        other => Err(JobError::value(format!("Jenis job tidak dikenal: {other}"))),
    }
}

pub async fn recover_stuck_jobs(state: &AppState) {
    let cutoff_processing = now() - ChronoDuration::minutes(10);
    let cutoff_queued = now() - ChronoDuration::minutes(2);
    let _ = sqlx::query(
        "UPDATE jobs SET status = 'pending', started_at = NULL, available_at = $3 WHERE status = 'processing' AND started_at < $1",
    )
    .bind(cutoff_processing)
    .bind(cutoff_queued)
    .bind(now())
    .execute(&state.pool)
    .await;
    let _ = sqlx::query(
        "UPDATE jobs SET status = 'pending', started_at = NULL, available_at = $2 WHERE status = 'queued' AND started_at < $1",
    )
    .bind(cutoff_queued)
    .bind(now())
    .execute(&state.pool)
    .await;
}

async fn process_claimed_job(state: &AppState, job: JobRow) {
    let job_id = job.id;
    let job_type = job.job_type.clone();
    let result = process_job(state, &job).await;
    match result {
        Ok(()) => {
            let _ = complete_job(state, job_id).await;
        }
        Err(err) => {
            tracing::error!(job_id = %job_id, job_type = %job_type, error = %err.message, "Job gagal");
            let failed_job: Option<JobRow> = sqlx::query_as("SELECT * FROM jobs WHERE id = $1")
                .bind(job_id)
                .fetch_optional(&state.pool)
                .await
                .ok()
                .flatten();
            if let Some(mut failed_job) = failed_job {
                if err.non_retryable {
                    failed_job.max_attempts = failed_job.attempts;
                    let _ = sqlx::query("UPDATE jobs SET max_attempts = $2 WHERE id = $1")
                        .bind(failed_job.id)
                        .bind(failed_job.max_attempts)
                        .execute(&state.pool)
                        .await;
                }
                if err.non_retryable || failed_job.attempts >= failed_job.max_attempts {
                    if let Some(message_id) = failed_job
                        .payload
                        .get("message_id")
                        .and_then(|v| v.as_str())
                        .and_then(|s| Uuid::parse_str(s).ok())
                    {
                        let error_text: String = err.message.chars().take(1000).collect();
                        let _ = sqlx::query(
                            "UPDATE wa_messages SET delivery_status = 'failed', error = $2 WHERE id = $1 AND delivery_status IN ('pending','queued')",
                        )
                        .bind(message_id)
                        .bind(error_text)
                        .execute(&state.pool)
                        .await;
                    }
                }
                let formatted = format!("{}: {}", err.type_name, err.message);
                let _ = fail_job(state, &failed_job, &formatted).await;
            }
        }
    }
}

pub async fn process_postgres_fallback(state: &AppState) -> bool {
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return false,
    };
    let job: Option<JobRow> = sqlx::query_as(
        "SELECT * FROM jobs WHERE status = 'pending' AND available_at <= $1 ORDER BY available_at, created_at FOR UPDATE SKIP LOCKED LIMIT 1",
    )
    .bind(now())
    .fetch_optional(&mut *tx)
    .await
    .ok()
    .flatten();
    let Some(mut job) = job else {
        let _ = tx.commit().await;
        return false;
    };
    let started = now();
    let updated = sqlx::query(
        "UPDATE jobs SET status = 'processing', attempts = attempts + 1, started_at = $2 WHERE id = $1",
    )
    .bind(job.id)
    .bind(started)
    .execute(&mut *tx)
    .await;
    if updated.is_err() {
        let _ = tx.commit().await;
        return false;
    }
    let _ = tx.commit().await;
    job.attempts += 1;
    job.started_at = Some(started);
    process_claimed_job(state, job).await;
    true
}

async fn reminder_candidates_global(
    state: &AppState,
    branch_ids: &[Uuid],
    ticket_date: NaiveDate,
) -> Vec<(Uuid, Uuid, i64)> {
    let rows: Vec<(Uuid, Uuid, Option<String>, i64)> = sqlx::query_as(
        "SELECT branch_id, id, phone, RANK() OVER (PARTITION BY branch_id, ticket_date, service_id ORDER BY queue_number)::bigint AS queue_position FROM tickets WHERE branch_id = ANY($1) AND ticket_date = $2 AND status = 'waiting' ORDER BY branch_id, queue_position",
    )
    .bind(branch_ids)
    .bind(ticket_date)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .filter(|(_, _, phone, _)| phone.is_some())
        .map(|(bid, tid, _, pos)| (bid, tid, pos))
        .collect()
}

pub async fn scheduler_tick(state: &AppState) {
    let started_at = Instant::now();
    let _ = get_gold_prices(state, None, None).await;
    let branches: Vec<crate::models::BranchRow> = sqlx::query_as(
        "SELECT * FROM branches WHERE active = TRUE ORDER BY code",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    if branches.is_empty() {
        return;
    }
    let branch_ids: Vec<Uuid> = branches.iter().map(|b| b.id).collect();
    let settings_by_branch = match load_settings_by_branch(state, &branch_ids).await {
        Ok(v) => v,
        Err(_) => return,
    };
    let today = business_today(&state.config);
    let biz_now = business_now(&state.config);
    let current_utc = now();

    // 1. Expired CALLED tickets across active branches
    let expired_since = current_utc - ChronoDuration::minutes(15);
    let expired: Vec<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = ANY($1) AND status = 'called' AND call_count >= 3 AND called_at IS NOT NULL AND called_at <= $2",
    )
    .bind(&branch_ids)
    .bind(expired_since)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    for mut ticket in expired {
        if let Ok(true) = expire_ticket_if_needed(state, &mut ticket, None).await {
            let _ = enqueue_ticket_realtime_updates(state, &ticket).await;
        }
    }

    // 2. Prior-day WAITING/SKIPPED ticket dates per branch
    let prior_days: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT DISTINCT branch_id, ticket_date FROM tickets WHERE branch_id = ANY($1) AND status IN ('waiting','skipped') AND ticket_date < $2",
    )
    .bind(&branch_ids)
    .bind(today)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    for (prior_branch_id, ticket_date) in prior_days {
        let _ = enqueue_job(
            state,
            "day.close",
            json!({ "date": d(ticket_date) }),
            prior_branch_id,
            Some(&format!("close:{}", d(ticket_date))),
            0,
            5,
        )
        .await;
    }

    // 3. End-of-day close past closing_time + reminder thresholds
    let now_minutes = (biz_now.hour() as i64) * 60 + (biz_now.minute() as i64);
    let mut reminder_thresholds: std::collections::HashMap<Uuid, i64> = std::collections::HashMap::new();
    for branch in &branches {
        let settings = match settings_by_branch.get(&branch.id) {
            Some(s) => s,
            None => continue,
        };
        if let Some(closing_str) = settings.get("closing_time").and_then(|v| v.as_str()) {
            if let Some(closing_minutes) = parse_time_minutes(closing_str) {
                if now_minutes >= closing_minutes {
                    let _ = enqueue_job(
                        state,
                        "day.close",
                        json!({ "date": d(today) }),
                        branch.id,
                        Some(&format!("close:{}", d(today))),
                        0,
                        5,
                    )
                    .await;
                }
            }
        }
        let reminder_enabled = settings
            .get("reminder_enabled")
            .map(|v| match v {
                Value::Bool(b) => *b,
                Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
                Value::String(s) => !s.is_empty() && s != "false" && s != "0",
                Value::Null => false,
                _ => true,
            })
            .unwrap_or(true);
        if reminder_enabled {
            let threshold = settings
                .get("reminder_threshold")
                .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
                .unwrap_or(2);
            reminder_thresholds.insert(branch.id, threshold);
        }
    }

    // 4. Reminder candidates
    if !reminder_thresholds.is_empty() {
        let ids: Vec<Uuid> = reminder_thresholds.keys().copied().collect();
        let candidates = reminder_candidates_global(state, &ids, today).await;
        for (cand_branch_id, ticket_id, rank_pos) in candidates {
            let threshold = reminder_thresholds.get(&cand_branch_id).copied().unwrap_or(2);
            if rank_pos <= threshold {
                let _ = enqueue_job(
                    state,
                    "ticket.remind",
                    json!({ "ticket_id": ticket_id.to_string() }),
                    cand_branch_id,
                    Some(&format!("reminder-job:{}:{}", d(today), ticket_id)),
                    0,
                    5,
                )
                .await;
            }
        }
    }

    // 5. Completed tickets needing survey
    let survey_since = current_utc - ChronoDuration::minutes(10);
    let survey_until = current_utc - ChronoDuration::days(1);
    let survey_tickets: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, branch_id FROM tickets WHERE branch_id = ANY($1) AND status = 'completed' AND phone IS NOT NULL AND satisfaction_rating IS NULL AND completed_at <= $2 AND completed_at >= $3",
    )
    .bind(&branch_ids)
    .bind(survey_since)
    .bind(survey_until)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    for (ticket_id, survey_branch_id) in survey_tickets {
        let _ = enqueue_job(
            state,
            "ticket.survey",
            json!({ "ticket_id": ticket_id.to_string() }),
            survey_branch_id,
            Some(&format!("survey-job:{ticket_id}")),
            2,
            5,
        )
        .await;
    }
    if started_at.elapsed().as_millis() >= 500 {
        tracing::warn!(elapsed_ms = started_at.elapsed().as_millis() as u64, branches = branches.len(), "scheduler_tick lambat");
    }
}

pub async fn run_worker(state: AppState) {
    let _ = ensure_defaults(&state).await;
    let mut last_recover = Instant::now() - Duration::from_secs(31);
    let mut last_monitor_poll = Instant::now() - Duration::from_secs(10);
    let mut last_counter_sync = Instant::now() - Duration::from_secs(61);
    let mut last_scheduler = Instant::now() - Duration::from_secs(31);
    let mut last_lm_rei = Instant::now() - Duration::from_secs(121);
    let mut last_staff_sync = Instant::now() - Duration::from_secs(1801);
    loop {
        if last_recover.elapsed() >= Duration::from_secs(30) {
            recover_stuck_jobs(&state).await;
            last_recover = Instant::now();
        }
        if state.config.monitor_cs_enabled
            && state.config.monitor_cs_poll_enabled
            && last_monitor_poll.elapsed() >= Duration::from_millis(2500)
        {
            let _ = poll_monitor_cs_events(&state, false).await;
            last_monitor_poll = Instant::now();
        }
        if state.config.monitor_cs_enabled && last_counter_sync.elapsed() >= Duration::from_secs(60) {
            let _ = sync_monitor_cs_counters(&state).await;
            last_counter_sync = Instant::now();
        }
        if last_scheduler.elapsed() >= Duration::from_secs(30) {
            scheduler_tick(&state).await;
            last_scheduler = Instant::now();
        }
        if last_lm_rei.elapsed() >= Duration::from_secs(120) {
            let _ = get_lm_rei_prices(&state, true).await;
            last_lm_rei = Instant::now();
        }
        if last_staff_sync.elapsed() >= Duration::from_secs(1800) {
            let _ = ensure_staff_directory_synced(&state, 30).await;
            let _ = sync_all_active_branches_staff(&state).await;
            last_staff_sync = Instant::now();
        }
        let mut processed = false;
        while process_postgres_fallback(&state).await {
            processed = true;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if !processed {
            let sleep = tokio::time::sleep(Duration::from_secs(1));
            tokio::select! {
                _ = sleep => {}
                _ = state.work_notify.notified() => {}
            }
        } else {
            tokio::task::yield_now().await;
        }
    }
}

// ---------------------------------------------------------------------------
// Media transcoding worker
// ---------------------------------------------------------------------------

fn optimized_media_filename(filename: &str) -> String {
    let asset_id = uuid5(Uuid::NAMESPACE_URL, &format!("antrian-media:{filename}"));
    format!("{}.mp4", asset_id.simple())
}

fn ffmpeg_binary() -> String {
    std::env::var("FFMPEG_BINARY").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "ffmpeg".to_string())
}

async fn run_ffmpeg(source: &PathBuf, destination: &PathBuf) -> Result<(), String> {
    let scale_filter =
        "scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2";
    let mut cmd = tokio::process::Command::new(ffmpeg_binary());
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostats",
        "-y",
        "-threads",
        "1",
        "-i",
    ])
    .arg(source)
    .args([
        "-map",
        "0:v:0",
        "-map",
        "0:a?",
        "-sn",
        "-dn",
        "-vf",
        scale_filter,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "25",
        "-maxrate",
        "2500k",
        "-bufsize",
        "5000k",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "96k",
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-movflags",
        "+faststart",
        "-f",
        "mp4",
    ])
    .arg(destination)
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::piped());
    let child = cmd.spawn().map_err(|e| format!("Gagal menjalankan FFmpeg: {e}"))?;
    let output = tokio::time::timeout(Duration::from_secs(1800), child.wait_with_output())
        .await
        .map_err(|_| "Konversi video melewati batas 30 menit".to_string())?
        .map_err(|e| format!("FFmpeg gagal: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail: String = stderr.trim().chars().rev().take(1000).collect::<String>().chars().rev().collect();
        return Err(format!(
            "FFmpeg gagal (kode {}): {detail}",
            output.status.code().unwrap_or(-1)
        ));
    }
    match tokio::fs::metadata(destination).await {
        Ok(meta) if meta.len() > 0 => Ok(()),
        _ => Err("FFmpeg tidak menghasilkan file video".to_string()),
    }
}

async fn download_s3_file(state: &AppState, filename: &str, destination: &PathBuf) -> Result<(), String> {
    let url = presign_s3_get_url(&state.config, filename, None).map_err(|e| e.0)?;
    let mut resp = state
        .http
        .get(&url)
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|e| format!("Gagal mengunduh S3: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let mut file = tokio::fs::File::create(destination)
        .await
        .map_err(|e| format!("Gagal membuat file: {e}"))?;
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Gagal mengunduh S3: {e}"))? {
        file.write_all(&chunk).await.map_err(|e| format!("Gagal menulis file: {e}"))?;
    }
    file.flush().await.ok();
    Ok(())
}

async fn remove_stored_file(state: &AppState, filename: &str) {
    if state.config.s3_enabled() {
        let _ = delete_s3_object(&state.http, &state.config, filename).await;
    } else if let Ok(dir) = media_directory(state) {
        let _ = tokio::fs::remove_file(dir.join(filename)).await;
    }
}

async fn transcode_asset(
    state: &AppState,
    filename: &str,
    optimized_filename: &str,
) -> Result<usize, String> {
    let media_dir = media_directory(state).map_err(|e| e.detail)?;
    let temp_dir = media_dir.join(format!(".antrian-media-{}", Uuid::new_v4().simple()));
    tokio::fs::create_dir_all(&temp_dir)
        .await
        .map_err(|e| format!("Gagal membuat direktori sementara: {e}"))?;
    let result: Result<usize, String> = async {
        let (source, output, is_local_output) = if state.config.s3_enabled() {
            let suffix = std::path::Path::new(filename)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{e}"))
                .unwrap_or_default();
            let source = temp_dir.join(format!("source{suffix}"));
            download_s3_file(state, filename, &source).await?;
            let output = temp_dir.join("optimized.mp4");
            (source, output, false)
        } else {
            let local_source = media_dir.join(filename);
            if !tokio::fs::metadata(&local_source).await.map(|m| m.is_file()).unwrap_or(false) {
                return Err(format!("File sumber tidak ditemukan: {filename}"));
            }
            let output = media_dir.join(format!(".{optimized_filename}.part"));
            (local_source, output, true)
        };
        let run = run_ffmpeg(&source, &output).await;
        if let Err(err) = run {
            if is_local_output {
                let _ = tokio::fs::remove_file(&output).await;
            }
            return Err(err);
        }
        let size = tokio::fs::metadata(&output).await.map(|m| m.len() as usize).unwrap_or(0);
        if state.config.s3_enabled() {
            if let Err(e) = upload_file_to_s3(&state.http, &state.config, &output, optimized_filename, "video/mp4").await {
                return Err(e.0);
            }
        } else {
            let destination = media_dir.join(optimized_filename);
            tokio::fs::rename(&output, &destination)
                .await
                .map_err(|e| format!("Gagal memindahkan hasil konversi: {e}"))?;
        }
        Ok(size)
    }
    .await;
    if !state.config.s3_enabled() {
        let _ = tokio::fs::remove_file(media_dir.join(format!(".{optimized_filename}.part"))).await;
    }
    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    result
}

async fn notify_displays(state: &AppState, branch_id: Option<Uuid>) {
    let codes: Vec<String> = match branch_id {
        None => sqlx::query_scalar("SELECT code FROM branches WHERE active = TRUE")
            .fetch_all(&state.pool)
            .await
            .unwrap_or_default(),
        Some(bid) => sqlx::query_scalar("SELECT code FROM branches WHERE id = $1")
            .bind(bid)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten()
            .into_iter()
            .collect(),
    };
    for code in codes {
        enqueue_realtime_event(state, &format!("display.{code}"), "display.updated", json!({ "reason": "media_optimized" })).await;
    }
}

pub async fn process_next_media_asset(state: &AppState) -> bool {
    let asset: Option<crate::models::MediaAssetRow> = sqlx::query_as(
        "SELECT * FROM media_assets WHERE transcode_status = 'pending' ORDER BY created_at, filename LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let Some(asset) = asset else {
        return false;
    };
    let filename = asset.filename.clone();
    let branch_id = asset.branch_id;
    let optimized_filename = optimized_media_filename(&filename);
    if sqlx::query("UPDATE media_assets SET transcode_status = 'processing', transcode_error = NULL WHERE filename = $1")
        .bind(&filename)
        .execute(&state.pool)
        .await
        .is_err()
    {
        return false;
    }
    match transcode_asset(state, &filename, &optimized_filename).await {
        Ok(output_size) => {
            let updated = sqlx::query(
                "UPDATE media_assets SET playback_filename = $2, content_type = 'video/mp4', size_bytes = $3, transcode_status = 'ready', transcode_error = NULL WHERE filename = $1 AND transcode_status = 'processing'",
            )
            .bind(&filename)
            .bind(&optimized_filename)
            .bind(output_size.min(i32::MAX as usize) as i32)
            .execute(&state.pool)
            .await;
            if let Err(err) = updated {
                tracing::error!(error = %err, filename = %filename, "Status aset berubah saat proses konversi");
                let _ = remove_stored_file(state, &optimized_filename).await;
                return true;
            }
            notify_displays(state, branch_id).await;
            remove_stored_file(state, &filename).await;
            tracing::info!(filename = %filename, optimized = %optimized_filename, size = output_size, "Video siap diputar");
        }
        Err(err) => {
            tracing::error!(filename = %filename, error = %err, "Optimasi video gagal");
            let _ = remove_stored_file(state, &optimized_filename).await;
            let short: String = err.chars().take(500).collect();
            let _ = sqlx::query(
                "UPDATE media_assets SET transcode_status = 'failed', transcode_error = $2 WHERE filename = $1 AND transcode_status = 'processing'",
            )
            .bind(&filename)
            .bind(short)
            .execute(&state.pool)
            .await;
        }
    }
    true
}

pub async fn run_media_worker(state: AppState) {
    let _ = sqlx::query(
        "UPDATE media_assets SET transcode_status = 'pending', transcode_error = NULL WHERE transcode_status = 'processing'",
    )
    .execute(&state.pool)
    .await;
    loop {
        let processed = process_next_media_asset(&state).await;
        tokio::time::sleep(if processed {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(2)
        })
        .await;
    }
}

pub fn _media_ext_helper(ext: &str) -> Option<&'static str> {
    media_type_for_ext(ext)
}
