use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::CurrentUser,
    error::AppError,
    models::TicketRow,
    state::AppState,
    util::now,
};

pub async fn record_activity(
    state: &AppState,
    actor: Option<&CurrentUser>,
    actor_name: Option<&str>,
    branch_id: Option<Uuid>,
    action: &str,
    entity_type: &str,
    entity_id: Option<String>,
    summary: &str,
    metadata: Value,
) -> Result<(), AppError> {
    let metadata = if metadata.is_null() { json!({}) } else { metadata };
    sqlx::query(
        "INSERT INTO activity_logs (id, branch_id, actor_id, actor_name, actor_email, actor_role, action, entity_type, entity_id, summary, metadata, created_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(Uuid::new_v4())
    .bind(branch_id)
    .bind(actor.map(|a| a.id))
    .bind(actor_name.map(str::to_string).unwrap_or_else(|| actor.map(|a| a.name.clone()).unwrap_or_else(|| "Sistem".to_string())))
    .bind(actor.map(|a| a.email.clone()))
    .bind(actor.map(|a| a.role.clone()))
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(summary)
    .bind(metadata)
    .bind(now())
    .execute(&state.pool)
    .await?;
    Ok(())
}

pub struct TicketActivityContext<'a> {
    pub service_code: &'a str,
    pub counter_name: Option<&'a str>,
}

pub async fn record_ticket_activity(
    state: &AppState,
    ticket: &TicketRow,
    ctx: &TicketActivityContext<'_>,
    actor: Option<&CurrentUser>,
    actor_name: Option<&str>,
    action: &str,
    summary: &str,
    extra_metadata: Value,
) -> Result<(), AppError> {
    let mut details = serde_json::Map::new();
    details.insert("ticket_code".into(), json!(ticket.ticket_code));
    details.insert("service_code".into(), json!(ctx.service_code));
    details.insert("status".into(), json!(ticket.status));
    details.insert("call_count".into(), json!(ticket.call_count));
    details.insert("counter_name".into(), json!(ctx.counter_name));
    if let Value::Object(extra) = extra_metadata {
        for (k, v) in extra {
            details.insert(k, v);
        }
    }
    record_activity(
        state,
        actor,
        actor_name,
        Some(ticket.branch_id),
        action,
        "ticket",
        Some(ticket.id.to_string()),
        summary,
        Value::Object(details),
    )
    .await
}
