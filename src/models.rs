#![allow(dead_code)]

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::FromRow;
use uuid::Uuid;

use crate::util::{d, ts, ts_opt};

#[derive(Debug, Clone, FromRow)]
pub struct BranchRow {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub active: bool,
    pub gold_karat_region: String,
    pub gold_buyback_region: String,
    pub region: String,
    pub province: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ServiceRow {
    pub id: Uuid,
    pub branch_id: Uuid,
    pub code: String,
    pub name: String,
    pub avg_duration_minutes: i32,
    pub active: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct CounterRow {
    pub id: Uuid,
    pub branch_id: Uuid,
    pub name: String,
    pub service_id: Option<Uuid>,
    pub active: bool,
    pub paused: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub branch_id: Option<Uuid>,
    pub name: String,
    pub email: String,
    pub password_hash: String,
    pub role: String,
    pub counter_id: Option<Uuid>,
    pub active: bool,
    pub password_change_count: i32,
    pub login_failed_attempts: i32,
    pub login_locked_until: Option<DateTime<Utc>>,
    pub login_blocked: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct TicketRow {
    pub id: Uuid,
    pub branch_id: Uuid,
    pub ticket_date: NaiveDate,
    pub service_id: Uuid,
    pub queue_number: i32,
    pub ticket_code: String,
    pub customer_name: Option<String>,
    pub phone: Option<String>,
    pub token: String,
    pub status: String,
    pub counter_id: Option<Uuid>,
    pub served_by: Option<Uuid>,
    pub call_count: i32,
    pub queued_at: DateTime<Utc>,
    pub called_at: Option<DateTime<Utc>>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub message_wa: Option<String>,
    pub xrf_reference: Option<String>,
    pub xrf_result: Option<String>,
    pub transaction_outcome: Option<String>,
    pub satisfaction_rating: Option<i32>,
    pub satisfaction_comment: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ActivityRow {
    pub id: Uuid,
    pub branch_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
    pub actor_name: String,
    pub actor_email: Option<String>,
    pub actor_role: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub summary: String,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct JobRow {
    pub id: Uuid,
    pub branch_id: Uuid,
    pub job_type: String,
    pub payload: Value,
    pub status: String,
    pub attempts: i32,
    pub max_attempts: i32,
    pub available_at: DateTime<Utc>,
    pub unique_key: Option<String>,
    pub last_error: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub struct MediaAssetRow {
    pub filename: String,
    pub branch_id: Option<Uuid>,
    pub uploaded_by: Option<Uuid>,
    pub content_type: String,
    pub size_bytes: i32,
    pub created_at: DateTime<Utc>,
    pub transcode_status: String,
    pub playback_filename: Option<String>,
    pub transcode_error: Option<String>,
}

pub fn branch_identity_json(b: &BranchRow) -> Value {
    json!({
        "id": b.id,
        "code": b.code,
        "name": b.name,
        "active": b.active,
    })
}

pub fn branch_read_json(b: &BranchRow) -> Value {
    json!({
        "id": b.id,
        "code": b.code,
        "name": b.name,
        "active": b.active,
        "gold_karat_region": b.gold_karat_region,
        "gold_buyback_region": b.gold_buyback_region,
        "created_at": ts(b.created_at),
    })
}

pub fn service_json(s: &ServiceRow) -> Value {
    json!({
        "id": s.id,
        "branch_id": s.branch_id,
        "code": s.code,
        "name": s.name,
        "avg_duration_minutes": s.avg_duration_minutes,
        "active": s.active,
        "sort_order": s.sort_order,
    })
}

pub fn counter_json(c: &CounterRow, service: Option<&ServiceRow>) -> Value {
    json!({
        "id": c.id,
        "branch_id": c.branch_id,
        "name": c.name,
        "service_id": c.service_id,
        "active": c.active,
        "service": service.map(service_json),
    })
}

pub fn user_json(u: &UserRow, branch: Option<&BranchRow>) -> Value {
    json!({
        "id": u.id,
        "branch_id": u.branch_id,
        "name": u.name,
        "email": u.email,
        "role": u.role,
        "counter_id": u.counter_id,
        "active": u.active,
        "password_change_count": u.password_change_count,
        "login_locked_until": ts_opt(u.login_locked_until),
        "login_blocked": u.login_blocked,
        "branch": branch.map(branch_identity_json),
    })
}

pub fn ticket_json(
    t: &TicketRow,
    service: &ServiceRow,
    counter: Option<&CounterRow>,
    counter_service: Option<&ServiceRow>,
) -> Value {
    json!({
        "id": t.id,
        "branch_id": t.branch_id,
        "ticket_date": d(t.ticket_date),
        "service_id": t.service_id,
        "queue_number": t.queue_number,
        "ticket_code": t.ticket_code,
        "customer_name": t.customer_name,
        "phone": t.phone,
        "token": t.token,
        "status": t.status,
        "counter_id": t.counter_id,
        "served_by": t.served_by,
        "call_count": t.call_count,
        "queued_at": ts(t.queued_at),
        "called_at": ts_opt(t.called_at),
        "started_at": ts_opt(t.started_at),
        "completed_at": ts_opt(t.completed_at),
        "cancelled_at": ts_opt(t.cancelled_at),
        "xrf_reference": t.xrf_reference,
        "xrf_result": t.xrf_result,
        "transaction_outcome": t.transaction_outcome,
        "satisfaction_rating": t.satisfaction_rating,
        "satisfaction_comment": t.satisfaction_comment,
        "service": service_json(service),
        "counter": counter.map(|c| counter_json(c, counter_service)),
    })
}

pub fn ticket_admin_json(
    t: &TicketRow,
    service: &ServiceRow,
    counter: Option<&CounterRow>,
    counter_service: Option<&ServiceRow>,
) -> Value {
    let mut v = ticket_json(t, service, counter, counter_service);
    v["created_at"] = Value::String(ts(t.created_at));
    v
}

pub fn activity_json(a: &ActivityRow, branch: Option<&BranchRow>) -> Value {
    json!({
        "id": a.id,
        "branch_id": a.branch_id,
        "branch": branch.map(branch_identity_json),
        "actor_id": a.actor_id,
        "actor_name": a.actor_name,
        "actor_email": a.actor_email,
        "actor_role": a.actor_role,
        "action": a.action,
        "entity_type": a.entity_type,
        "entity_id": a.entity_id,
        "summary": a.summary,
        "metadata": a.metadata,
        "created_at": ts(a.created_at),
    })
}

pub fn job_json(j: &JobRow) -> Value {
    json!({
        "id": j.id,
        "branch_id": j.branch_id,
        "job_type": j.job_type,
        "payload": j.payload,
        "status": j.status,
        "attempts": j.attempts,
        "max_attempts": j.max_attempts,
        "available_at": ts(j.available_at),
        "unique_key": j.unique_key,
        "last_error": j.last_error,
        "created_at": j.created_at.map(ts),
        "started_at": ts_opt(j.started_at),
        "completed_at": ts_opt(j.completed_at),
    })
}
