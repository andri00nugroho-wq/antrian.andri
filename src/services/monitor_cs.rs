use std::collections::{HashMap, HashSet};

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    error::AppError,
    models::{BranchRow, CounterRow, ServiceRow, TicketRow},
    services::{
        activity::{TicketActivityContext, record_ticket_activity},
        branch::ensure_standard_services,
        gold_price::{infer_branch_gold_regions, infer_region_and_province},
        jobs::enqueue_branch_counter_updates,
        queue::{
            STATUS_CALLED, STATUS_SERVING, STATUS_WAITING, call_next_ticket_for_counter, complete_ticket,
            enqueue_ticket_realtime_updates, load_branch, load_counter, load_service, persist_ticket, transition,
        },
        settings::get_setting,
    },
    state::AppState,
    util::now,
};

const MONITOR_COUNTERS_KEY: &str = "monitor_cs_counters";
const MONITOR_PAUSED_KEY: &str = "monitor_cs_paused_counters";
const MONITOR_READY_COUNTERS_KEY: &str = "monitor_cs_ready_counters";

const BRANCH_CODE_ALIASES: [(&str, &[&str]); 6] = [
    ("PST", &["PUSAT"]),
    ("PETOJO", &["14"]),
    ("CIKINI", &["15"]),
    ("BANJARMASIN", &["127"]),
    ("MELAWAI-BLOK-M", &["BR-6"]),
    ("CENGKARENG", &["17"]),
];

fn local_to_monitor_branch(local_code: &str) -> String {
    for (monitor_code, aliases) in BRANCH_CODE_ALIASES {
        if aliases.iter().any(|a| *a == local_code) {
            return monitor_code.to_string();
        }
    }
    local_code.to_string()
}

#[derive(Debug, Clone)]
pub struct MonitorCsStatus {
    pub enabled: bool,
    pub can_finish: bool,
    pub status: String,
    pub visit_status: Option<String>,
    pub visit_outcome: Option<String>,
    pub suggested_outcome: Option<Value>,
    pub message: String,
}

impl MonitorCsStatus {
    pub fn to_json(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "can_finish": self.can_finish,
            "status": self.status,
            "visit_status": self.visit_status,
            "visit_outcome": self.visit_outcome,
            "suggested_outcome": self.suggested_outcome,
            "message": self.message,
        })
    }
}

pub struct MonitorCsVerifyError {
    pub status_code: u16,
    pub detail: String,
    pub headers: Vec<(String, String)>,
}

impl MonitorCsVerifyError {
    pub fn new(status_code: u16, detail: impl Into<String>) -> Self {
        Self { status_code, detail: detail.into(), headers: Vec::new() }
    }
    pub fn with_header(mut self, k: &str, v: String) -> Self {
        self.headers.push((k.to_string(), v));
        self
    }
}

fn monitor_config(state: &AppState) -> Option<(String, String)> {
    let key = state.config.monitor_cs_api_key.trim().to_string();
    let base = state.config.monitor_cs_api_base_url.trim_end_matches('/').to_string();
    if !state.config.monitor_cs_enabled || key.is_empty() || base.is_empty() {
        return None;
    }
    Some((key, base))
}

fn service_type(service: Option<&ServiceRow>) -> Option<&'static str> {
    let service = service?;
    let code = service.code.trim().to_uppercase();
    match code.as_str() {
        "A" => return Some("jual"),
        "B" => return Some("cek"),
        "C" => return Some("beli"),
        _ => {}
    }
    let name = service.name.trim().to_lowercase();
    if name.contains("jual") || name.contains("buyback") {
        return Some("jual");
    }
    if name.contains("beli") {
        return Some("beli");
    }
    if name.contains("cek") {
        return Some("cek");
    }
    None
}

pub async fn set_setting_raw(state: &AppState, key: &str, value: &Value) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ($1, $2) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(key)
    .bind(value)
    .execute(&state.pool)
    .await?;
    state.settings_cache.invalidate(None);
    Ok(())
}

pub async fn push_call_to_monitor_cs(state: &AppState, ticket: &TicketRow, started: bool) -> Option<String> {
    let (api_key, base_url) = monitor_config(state)?;
    let counter_id = ticket.counter_id?;
    let map = get_setting(state, MONITOR_COUNTERS_KEY, json!({}), None).await.unwrap_or(Value::Null);
    let mut payload = Map::new();
    payload.insert("ticket".into(), json!(ticket.ticket_code));
    let ext_counter_id = map
        .get("by_local_id")
        .and_then(|v| v.get(counter_id.to_string()))
        .and_then(|v| v.get("ext_counter_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if !ext_counter_id.is_empty() {
        payload.insert("counter_id".into(), json!(ext_counter_id));
    } else {
        let branch = load_branch(state, ticket.branch_id).await.ok().flatten();
        let counter = load_counter(state, counter_id).await.ok().flatten();
        match (branch, counter) {
            (Some(branch), Some(counter)) => {
                let code = branch.code.trim().to_uppercase();
                payload.insert("branch".into(), json!(local_to_monitor_branch(&code)));
                payload.insert("counter".into(), json!(counter.name));
            }
            _ => return None,
        }
    }
    let service = load_service(state, ticket.service_id).await.ok().flatten();
    if let Some(s) = &service {
        if !s.name.is_empty() {
            payload.insert("service".into(), json!(s.name.chars().take(60).collect::<String>()));
        }
        if let Some(st) = service_type(Some(s)) {
            payload.insert("service_type".into(), json!(st));
        }
    }
    if started {
        payload.insert("started".into(), json!(true));
    }
    if let Some(called_at) = ticket.called_at {
        payload.insert(
            "called_at".into(),
            json!(called_at.to_rfc3339_opts(SecondsFormat::AutoSi, false)),
        );
    }
    let result = async {
        let resp = state
            .http
            .post(format!("{base_url}/calls"))
            .timeout(std::time::Duration::from_secs(4))
            .header("Authorization", format!("Bearer {api_key}"))
            .json(&Value::Object(payload))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            tracing::warn!(status = resp.status().as_u16(), "POST /calls di Monitor-CS gagal");
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        let call_id = body
            .get("call")
            .and_then(|c| c.get("id"))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        Some(call_id)
    }
    .await;
    match result {
        Some(call_id) if !call_id.is_empty() => {
            state
                .monitor
                .call_ids
                .lock()
                .unwrap()
                .insert(ticket.id, (call_id.clone(), None));
            Some(call_id)
        }
        _ => None,
    }
}

pub async fn start_call_in_monitor_cs(state: &AppState, ticket: &TicketRow) -> bool {
    let Some((api_key, base_url)) = monitor_config(state) else {
        return false;
    };
    let call_id = state
        .monitor
        .call_ids
        .lock()
        .unwrap()
        .get(&ticket.id)
        .map(|(id, _)| id.clone());
    let Some(call_id) = call_id else {
        return push_call_to_monitor_cs(state, ticket, true).await.is_some();
    };
    let resp = state
        .http
        .post(format!("{base_url}/calls/{call_id}/start"))
        .timeout(std::time::Duration::from_secs(4))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await;
    match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            if status == 200 || status == 204 {
                true
            } else if status == 409 {
                false
            } else {
                tracing::warn!(status, call_id = %call_id, "POST /calls start di Monitor-CS mengembalikan status tak terduga");
                false
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, call_id = %call_id, "Gagal mengirim POST /calls start ke Monitor-CS");
            false
        }
    }
}

pub async fn cancel_call_in_monitor_cs(state: &AppState, ticket_id: Uuid) -> bool {
    let call_id = state
        .monitor
        .call_ids
        .lock()
        .unwrap()
        .get(&ticket_id)
        .map(|(id, _)| id.clone());
    let Some(call_id) = call_id else {
        return false;
    };
    let Some((api_key, base_url)) = monitor_config(state) else {
        state.monitor.call_ids.lock().unwrap().remove(&ticket_id);
        return false;
    };
    let resp = state
        .http
        .delete(format!("{base_url}/calls/{call_id}"))
        .timeout(std::time::Duration::from_secs(4))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await;
    match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            if matches!(status, 200 | 204 | 404 | 409) {
                state.monitor.call_ids.lock().unwrap().remove(&ticket_id);
                matches!(status, 200 | 204)
            } else {
                tracing::warn!(status, call_id = %call_id, "DELETE /calls di Monitor-CS mengembalikan status tak terduga");
                false
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, call_id = %call_id, "Gagal membatalkan panggilan di Monitor-CS");
            false
        }
    }
}

fn normalize_counter_name(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

pub async fn is_counter_paused(state: &AppState, counter_id: Uuid) -> bool {
    let value = get_setting(state, MONITOR_PAUSED_KEY, json!({}), None).await.unwrap_or(Value::Null);
    value
        .get(counter_id.to_string())
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub async fn set_counter_paused(state: &AppState, counter_id: Uuid, paused: bool) -> Result<bool, AppError> {
    let value = get_setting(state, MONITOR_PAUSED_KEY, json!({}), None).await.unwrap_or(Value::Null);
    let mut data = value.as_object().cloned().unwrap_or_default();
    data.insert(counter_id.to_string(), json!(paused));
    set_setting_raw(state, MONITOR_PAUSED_KEY, &Value::Object(data)).await?;
    if paused {
        set_counter_ready_for_next(state, counter_id, false).await?;
    }
    Ok(paused)
}

pub async fn set_counter_ready_for_next(state: &AppState, counter_id: Uuid, ready: bool) -> Result<(), AppError> {
    let value = get_setting(state, MONITOR_READY_COUNTERS_KEY, json!({}), None).await.unwrap_or(Value::Null);
    let mut data = value.as_object().cloned().unwrap_or_default();
    let key = counter_id.to_string();
    if ready {
        data.insert(key, json!(true));
    } else {
        data.remove(&key);
    }
    set_setting_raw(state, MONITOR_READY_COUNTERS_KEY, &Value::Object(data)).await
}

async fn load_active_counter_ticket(
    state: &AppState,
    branch_id: Uuid,
    counter_id: Uuid,
    ticket_code: Option<&str>,
) -> Result<Option<TicketRow>, AppError> {
    if let Some(code) = ticket_code {
        let by_ticket: Option<TicketRow> = sqlx::query_as(
            "SELECT * FROM tickets WHERE branch_id = $1 AND ticket_code = $2 AND status IN ('called','serving') ORDER BY called_at DESC NULLS LAST LIMIT 1",
        )
        .bind(branch_id)
        .bind(code)
        .fetch_optional(&state.pool)
        .await?;
        if by_ticket.is_some() {
            return Ok(by_ticket);
        }
        let by_waiting: Option<TicketRow> = sqlx::query_as(
            "SELECT * FROM tickets WHERE branch_id = $1 AND ticket_code = $2 AND status = 'waiting' ORDER BY queued_at DESC LIMIT 1",
        )
        .bind(branch_id)
        .bind(code)
        .fetch_optional(&state.pool)
        .await?;
        if by_waiting.is_some() {
            return Ok(by_waiting);
        }
    }
    let row: Option<TicketRow> = sqlx::query_as(
        "SELECT * FROM tickets WHERE branch_id = $1 AND counter_id = $2 AND status IN ('called','serving') ORDER BY called_at DESC NULLS LAST LIMIT 1",
    )
    .bind(branch_id)
    .bind(counter_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row)
}

pub async fn dispatch_ready_monitor_cs_counters(state: &AppState, branch_id: Uuid) -> i64 {
    let value = match get_setting(state, MONITOR_READY_COUNTERS_KEY, json!({}), None).await {
        Ok(v) => v,
        Err(_) => return 0,
    };
    let Some(map) = value.as_object() else {
        return 0;
    };
    let ready_ids: Vec<String> = map
        .iter()
        .filter(|(_, v)| v.as_bool() == Some(true))
        .map(|(k, _)| k.clone())
        .collect();
    let mut called = 0;
    for raw_id in ready_ids {
        let Ok(cid) = Uuid::parse_str(&raw_id) else {
            continue;
        };
        let counter = match load_counter(state, cid).await {
            Ok(Some(c)) => c,
            _ => continue,
        };
        if counter.branch_id != branch_id || !counter.active {
            continue;
        }
        if is_counter_paused(state, counter.id).await {
            let _ = set_counter_ready_for_next(state, counter.id, false).await;
            continue;
        }
        if load_active_counter_ticket(state, branch_id, counter.id, None).await.ok().flatten().is_some() {
            let _ = set_counter_ready_for_next(state, counter.id, false).await;
            continue;
        }
        if let Ok(Some(_)) = call_next_ticket_for_counter(state, branch_id, &counter, None, true, None).await {
            let _ = set_counter_ready_for_next(state, counter.id, false).await;
            called += 1;
        }
    }
    called
}

pub async fn get_counter_monitor_staff_name(state: &AppState, counter_id: Uuid) -> Option<String> {
    let value = get_setting(state, MONITOR_COUNTERS_KEY, json!({}), None).await.ok()?;
    let name = value
        .get("by_local_id")?
        .get(counter_id.to_string())?
        .get("staff_name")?
        .as_str()?
        .trim()
        .to_string();
    if name.is_empty() { None } else { Some(name) }
}

fn trailing_digits(name: &str) -> Vec<String> {
    let mut groups = Vec::new();
    let mut current = String::new();
    for c in name.chars() {
        if c.is_ascii_digit() {
            current.push(c);
        } else if !current.is_empty() {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

pub async fn find_local_counter(
    state: &AppState,
    branch_code: &str,
    ext_counter_name: &str,
    ext_counter_id: Option<&str>,
) -> Result<(Option<BranchRow>, Option<CounterRow>), AppError> {
    if let Some(ext_id) = ext_counter_id.filter(|s| !s.is_empty()) {
        let map = get_setting(state, MONITOR_COUNTERS_KEY, json!({}), None).await.unwrap_or(Value::Null);
        if let Some(local_raw) = map
            .get("by_ext_id")
            .and_then(|v| v.get(ext_id))
            .and_then(|v| v.get("local_counter_id"))
            .and_then(|v| v.as_str())
        {
            if let Ok(cid) = Uuid::parse_str(local_raw) {
                if let Some(counter) = load_counter(state, cid).await? {
                    if counter.active {
                        if let Some(branch) = load_branch(state, counter.branch_id).await? {
                            return Ok((Some(branch), Some(counter)));
                        }
                    }
                }
            }
        }
    }
    let normalized_code = branch_code.trim().to_uppercase();
    let mut branch: Option<BranchRow> = sqlx::query_as("SELECT * FROM branches WHERE code = $1")
        .bind(&normalized_code)
        .fetch_optional(&state.pool)
        .await?;
    if branch.is_none() {
        for (monitor_code, aliases) in BRANCH_CODE_ALIASES {
            if monitor_code == normalized_code {
                for alias in aliases {
                    branch = sqlx::query_as("SELECT * FROM branches WHERE code = $1")
                        .bind(alias)
                        .fetch_optional(&state.pool)
                        .await?;
                    if branch.is_some() {
                        break;
                    }
                }
                break;
            }
        }
    }
    let Some(branch) = branch else {
        return Ok((None, None));
    };
    let counters: Vec<CounterRow> = sqlx::query_as("SELECT * FROM counters WHERE branch_id = $1")
        .bind(branch.id)
        .fetch_all(&state.pool)
        .await?;
    let target_norm = normalize_counter_name(ext_counter_name);
    for counter in &counters {
        if normalize_counter_name(&counter.name) == target_norm {
            return Ok((Some(branch), Some(counter.clone())));
        }
    }
    let digits = trailing_digits(ext_counter_name);
    if let Some(num) = digits.last() {
        for counter in &counters {
            let c_digits = trailing_digits(&counter.name);
            if c_digits.last() == Some(num) {
                return Ok((Some(branch), Some(counter.clone())));
            }
        }
    }
    Ok((Some(branch), None))
}

fn last_event_id(state: &AppState, ext_counter_id: &str) -> i64 {
    state
        .monitor
        .last_event_by_ext_counter
        .lock()
        .unwrap()
        .get(ext_counter_id)
        .copied()
        .unwrap_or(0)
}

fn set_last_event_id(state: &AppState, ext_counter_id: &str, event_id: i64) {
    state
        .monitor
        .last_event_by_ext_counter
        .lock()
        .unwrap()
        .insert(ext_counter_id.to_string(), event_id);
}

pub fn clear_counter_monitor_state(state: &AppState, counter_id: Uuid) {
    state.monitor.counter_state.lock().unwrap().remove(&counter_id);
}

fn get_counter_state(state: &AppState, counter_id: Uuid) -> Option<Value> {
    state.monitor.counter_state.lock().unwrap().get(&counter_id).cloned()
}

fn set_counter_state(state: &AppState, counter_id: Uuid, value: Value) {
    state.monitor.counter_state.lock().unwrap().insert(counter_id, value);
}

fn parse_occurred_at(raw: Option<&Value>) -> Option<DateTime<Utc>> {
    let s = raw?.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(&s.replace('Z', "+00:00"))
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|n| n.and_utc())
        })
}

fn str_of(obj: Option<&Value>, key: &str) -> String {
    match obj.and_then(|o| o.get(key)) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn int_of(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        Some(Value::Bool(true)) => 1,
        _ => 0,
    }
}

pub async fn process_monitor_cs_event(
    state: &AppState,
    payload: &Value,
    max_age_seconds: Option<i64>,
) -> Result<Value, AppError> {
    if payload.get("test") == Some(&Value::Bool(true)) {
        return Ok(json!({ "received": true, "ignored": "test_event" }));
    }
    let event_id = int_of(payload.get("id"));
    let event_name = str_of(Some(payload), "event");
    let counter_obj = payload.get("counter").filter(|v| v.is_object());
    let branch_obj = payload.get("branch").filter(|v| v.is_object());
    let service_obj = payload.get("service").filter(|v| v.is_object());

    let ext_counter_id = str_of(counter_obj, "id");
    let ext_counter_name = str_of(counter_obj, "name");
    let branch_code = str_of(branch_obj, "code");

    if ext_counter_id.is_empty() || event_id <= 0 {
        return Ok(json!({ "received": true, "ignored": "invalid_event" }));
    }
    let last_id = last_event_id(state, &ext_counter_id);
    if event_id <= last_id {
        return Ok(json!({ "received": true, "ignored": "duplicate_or_stale" }));
    }
    if let Some(max_age) = max_age_seconds {
        if let Some(occurred_at) = parse_occurred_at(payload.get("occurred_at")) {
            if (now() - occurred_at).num_seconds() > max_age {
                set_last_event_id(state, &ext_counter_id, event_id);
                return Ok(json!({ "received": true, "ignored": "expired_event" }));
            }
        }
    }
    let (branch, counter) = find_local_counter(
        state,
        &branch_code,
        &ext_counter_name,
        Some(ext_counter_id.as_str()),
    )
    .await?;
    let (Some(branch), Some(counter)) = (branch, counter) else {
        tracing::warn!(branch = %branch_code, counter = %ext_counter_name, ext = %ext_counter_id, "Monitor-CS counter not mapped");
        set_last_event_id(state, &ext_counter_id, event_id);
        return Ok(json!({ "received": true, "ignored": "counter_not_mapped" }));
    };
    let event_ticket_code = {
        let raw = str_of(service_obj, "ticket").to_uppercase();
        if raw.is_empty() { None } else { Some(raw) }
    };

    if event_name == "service.finished" {
        let result_raw = match service_obj.and_then(|s| s.get("result")) {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_lowercase(),
            Some(Value::Number(n)) => n.to_string(),
            _ => "completed".to_string(),
        };
        let outcome = if result_raw == "cancelled" { "no_transaction" } else { "transacted" };
        let active_ticket =
            load_active_counter_ticket(state, branch.id, counter.id, event_ticket_code.as_deref()).await?;
        let mut completed_code: Option<String> = None;
        if let Some(mut active_ticket) = active_ticket {
            let summary = format!(
                "Pelayanan tiket {} selesai otomatis dari Monitor-CS ({})",
                active_ticket.ticket_code, result_raw
            );
            let metadata = json!({
                "transaction_outcome": outcome,
                "source": "monitor_cs",
                "monitor_cs_event_id": event_id,
                "monitor_cs_result": result_raw,
                "service_no": service_obj.and_then(|s| s.get("no")).cloned().unwrap_or(Value::Null),
            });
            complete_ticket(state, &mut active_ticket, outcome, None, Some(&summary), Some(metadata)).await?;
            completed_code = Some(active_ticket.ticket_code.clone());
        }
        let mut auto_called_code: Option<String> = None;
        if payload.get("call_next") == Some(&Value::Bool(true)) && !is_counter_paused(state, counter.id).await {
            match call_next_ticket_for_counter(state, branch.id, &counter, None, true, None).await? {
                Some(next_ticket) => {
                    auto_called_code = Some(next_ticket.ticket_code.clone());
                    set_counter_ready_for_next(state, counter.id, false).await?;
                }
                None => {
                    set_counter_ready_for_next(state, counter.id, true).await?;
                }
            }
        } else {
            set_counter_ready_for_next(state, counter.id, false).await?;
        }
        enqueue_branch_counter_updates(
            state,
            branch.id,
            json!({
                "event": "monitor_cs.finished",
                "counter_id": counter.id.to_string(),
                "ticket_code": completed_code,
                "auto_called_ticket": auto_called_code,
                "result": result_raw,
            }),
        )
        .await;
        clear_counter_monitor_state(state, counter.id);
        set_last_event_id(state, &ext_counter_id, event_id);
        return Ok(json!({
            "received": true,
            "processed": "service.finished",
            "counter_id": counter.id.to_string(),
            "completed_ticket": completed_code,
            "auto_called_ticket": auto_called_code,
        }));
    }

    if event_name == "service.started" {
        let new_service_id = {
            let raw = str_of(service_obj, "id");
            if raw.is_empty() { None } else { Some(raw) }
        };
        let prev_state = get_counter_state(state, counter.id);
        let prev_service_id = prev_state
            .as_ref()
            .and_then(|s| s.get("service_id"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let mut active_ticket =
            load_active_counter_ticket(state, branch.id, counter.id, event_ticket_code.as_deref()).await?;
        if let Some(ticket) = active_ticket.as_mut() {
            if ticket.status == STATUS_SERVING
                && prev_service_id.is_some()
                && new_service_id.is_some()
                && prev_service_id != new_service_id
            {
                let summary = format!(
                    "Pelayanan tiket {} ditutup otomatis karena transaksi baru dibuka di Monitor-CS",
                    ticket.ticket_code
                );
                let metadata = json!({
                    "source": "monitor_cs",
                    "monitor_cs_event_id": event_id,
                    "superseded_by_service_id": new_service_id,
                });
                complete_ticket(state, ticket, "transacted", None, Some(&summary), Some(metadata)).await?;
            } else if ticket.status == STATUS_WAITING || ticket.status == STATUS_CALLED {
                if ticket.status == STATUS_WAITING {
                    transition(ticket, STATUS_CALLED, None, Some(counter.id), None)?;
                }
                transition(ticket, STATUS_SERVING, None, None, None)?;
                persist_ticket(state, ticket).await?;
                let service = load_service(state, ticket.service_id).await?;
                let service_code = service.as_ref().map(|s| s.code.as_str()).unwrap_or("");
                let ctx = TicketActivityContext { service_code, counter_name: Some(&counter.name) };
                record_ticket_activity(
                    state,
                    ticket,
                    &ctx,
                    None,
                    None,
                    "ticket.started",
                    &format!("Pelayanan tiket {} dimulai otomatis dari Monitor-CS", ticket.ticket_code),
                    json!({
                        "source": "monitor_cs",
                        "monitor_cs_event_id": event_id,
                        "service_id": new_service_id,
                        "service_no": service_obj.and_then(|s| s.get("no")).cloned().unwrap_or(Value::Null),
                    }),
                )
                .await?;
                enqueue_ticket_realtime_updates(state, ticket).await?;
            }
        }
        set_counter_ready_for_next(state, counter.id, false).await?;
        set_counter_state(
            state,
            counter.id,
            json!({
                "event_id": event_id,
                "event": event_name,
                "can_finish": false,
                "result": null,
                "service_id": new_service_id,
                "service_no": service_obj.and_then(|s| s.get("no")).cloned().unwrap_or(Value::Null),
                "suggested_outcome": null,
                "occurred_at": payload.get("occurred_at").cloned().unwrap_or(Value::Null),
            }),
        );
        enqueue_branch_counter_updates(
            state,
            branch.id,
            json!({ "event": "monitor_cs.started", "counter_id": counter.id.to_string() }),
        )
        .await;
        set_last_event_id(state, &ext_counter_id, event_id);
        return Ok(json!({
            "received": true,
            "processed": "service.started",
            "counter_id": counter.id.to_string(),
        }));
    }

    set_last_event_id(state, &ext_counter_id, event_id);
    Ok(json!({ "received": true, "ignored": format!("unknown_event:{event_name}") }))
}

pub async fn poll_monitor_cs_events(state: &AppState, force: bool) -> i64 {
    let Some((api_key, base_url)) = monitor_config(state) else {
        return 0;
    };
    if !force && !state.config.monitor_cs_poll_enabled {
        return 0;
    }
    let mut cursor = *state.monitor.poll_last_id.lock().unwrap();
    let mut processed_count = 0i64;
    if cursor.is_none() {
        let resp = state
            .http
            .get(format!("{base_url}/events"))
            .timeout(std::time::Duration::from_secs(8))
            .header("Authorization", format!("Bearer {api_key}"))
            .send()
            .await;
        let Ok(resp) = resp else { return 0 };
        if !resp.status().is_success() {
            return 0;
        }
        let Ok(body) = resp.json::<Value>().await else { return 0 };
        let initial_id = int_of(body.get("last_id"));
        *state.monitor.poll_last_id.lock().unwrap() = Some(initial_id);
        return 0;
    }
    for _ in 0..100 {
        let cur = cursor.unwrap_or(0);
        let resp = state
            .http
            .get(format!("{base_url}/events"))
            .query(&[("after", cur.to_string()), ("limit", "50".to_string())])
            .timeout(std::time::Duration::from_secs(8))
            .header("Authorization", format!("Bearer {api_key}"))
            .send()
            .await;
        let Ok(resp) = resp else { break };
        if !resp.status().is_success() {
            break;
        }
        let Ok(body) = resp.json::<Value>().await else { break };
        let events = body.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        for ev in &events {
            if ev.is_object() {
                let _ = process_monitor_cs_event(state, ev, Some(900)).await;
                processed_count += 1;
            }
        }
        if let Some(new_last) = body.get("last_id").filter(|v| !v.is_null()) {
            let new_last_id = int_of(Some(new_last));
            if new_last_id > cur {
                cursor = Some(new_last_id);
                *state.monitor.poll_last_id.lock().unwrap() = cursor;
            }
        }
        if body.get("has_more").and_then(|v| v.as_bool()) != Some(true) {
            break;
        }
    }
    processed_count
}

pub async fn sync_monitor_cs_counters(state: &AppState) -> i64 {
    sync_monitor_cs_counters_inner(state).await.unwrap_or(0)
}

async fn sync_monitor_cs_counters_inner(state: &AppState) -> Result<i64, sqlx::Error> {
    let Some((api_key, base_url)) = monitor_config(state) else {
        return Ok(0);
    };
    let resp = state
        .http
        .get(format!("{base_url}/counters"))
        .timeout(std::time::Duration::from_secs(8))
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await;
    let Ok(resp) = resp else { return Ok(0) };
    if !resp.status().is_success() {
        return Ok(0);
    }
    let Ok(body) = resp.json::<Value>().await else { return Ok(0) };
    let Some(items) = body.get("data").and_then(|d| d.as_array()).cloned() else {
        return Ok(0);
    };
    let mut by_ext_id = Map::new();
    let mut by_local_id = Map::new();
    let mut seen_local: HashSet<Uuid> = HashSet::new();
    let mut synced_branches: HashSet<Uuid> = HashSet::new();
    let mut synced = 0i64;

    for item in &items {
        let Some(_) = item.as_object() else { continue };
        let ext_id = str_of(Some(item), "id");
        let ext_name = str_of(Some(item), "name");
        let branch_obj = item.get("branch").filter(|v| v.is_object());
        let staff_obj = item.get("staff").filter(|v| v.is_object());
        let branch_code = str_of(branch_obj, "code");
        let ext_branch_name = str_of(branch_obj, "name");
        if ext_id.is_empty() || branch_code.is_empty() {
            continue;
        }
        let (mut branch, mut counter) =
            match find_local_counter(state, &branch_code, &ext_name, Some(ext_id.as_str())).await {
                Ok(v) => v,
                Err(_) => continue,
            };
        if branch.is_none() {
            let (karat_region, buyback_region) = infer_branch_gold_regions(Some(&branch_code), Some(&ext_branch_name));
            let (region, province) = infer_region_and_province(Some(&branch_code), Some(&ext_branch_name));
            let code = branch_code.to_uppercase().chars().take(24).collect::<String>();
            let name = if ext_branch_name.is_empty() {
                branch_code.to_uppercase()
            } else {
                ext_branch_name.clone()
            };
            let name: String = name.chars().take(120).collect();
            let now_dt = now();
            let id = Uuid::new_v4();
            match sqlx::query_as::<_, BranchRow>(
                "INSERT INTO branches (id, code, name, active, gold_karat_region, gold_buyback_region, region, province, created_at, updated_at)
                 VALUES ($1,$2,$3,TRUE,$4,$5,$6,$7,$8,$8) RETURNING *",
            )
            .bind(id)
            .bind(&code)
            .bind(&name)
            .bind(&karat_region)
            .bind(&buyback_region)
            .bind(&region)
            .bind(&province)
            .bind(now_dt)
            .fetch_one(&state.pool)
            .await
            {
                Ok(b) => {
                    let _ = ensure_standard_services(state, b.id).await;
                    branch = Some(b);
                }
                Err(_) => continue,
            }
        } else if let Some(b) = branch.as_mut() {
            if !ext_branch_name.is_empty() {
                let trimmed: String = ext_branch_name.chars().take(120).collect();
                if b.name != trimmed {
                    let _ = sqlx::query("UPDATE branches SET name = $2, updated_at = NOW() WHERE id = $1")
                        .bind(b.id)
                        .bind(&trimmed)
                        .execute(&state.pool)
                        .await;
                    b.name = trimmed;
                }
            }
        }
        let Some(branch) = branch else { continue };
        synced_branches.insert(branch.id);
        if counter.is_none() {
            let base_name = if ext_name.is_empty() {
                format!("Counter {}", ext_id.chars().take(6).collect::<String>())
            } else {
                ext_name.clone()
            };
            let candidate_name: String = base_name.chars().take(80).collect();
            let existing: Option<CounterRow> = sqlx::query_as(
                "SELECT * FROM counters WHERE branch_id = $1 AND name = $2 LIMIT 1",
            )
            .bind(branch.id)
            .bind(&candidate_name)
            .fetch_optional(&state.pool)
            .await?;
            if let Some(c) = existing {
                counter = Some(c);
            } else {
                let now_dt = now();
                let new_counter: CounterRow = sqlx::query_as(
                    "INSERT INTO counters (id, branch_id, name, active, paused, created_at, updated_at) VALUES ($1,$2,$3,TRUE,FALSE,$4,$4) RETURNING *",
                )
                .bind(Uuid::new_v4())
                .bind(branch.id)
                .bind(&candidate_name)
                .bind(now_dt)
                .fetch_one(&state.pool)
                .await?;
                counter = Some(new_counter);
            }
        } else if let Some(c) = counter.as_mut() {
            if !c.active {
                sqlx::query("UPDATE counters SET active = TRUE, updated_at = NOW() WHERE id = $1")
                    .bind(c.id)
                    .execute(&state.pool)
                    .await?;
                c.active = true;
            }
            if !ext_name.is_empty() {
                let ext_name_trunc: String = ext_name.chars().take(80).collect();
                if c.name != ext_name_trunc {
                    let collision: Option<Uuid> = sqlx::query_scalar(
                        "SELECT id FROM counters WHERE branch_id = $1 AND name = $2 AND id <> $3 LIMIT 1",
                    )
                    .bind(branch.id)
                    .bind(&ext_name_trunc)
                    .bind(c.id)
                    .fetch_optional(&state.pool)
                    .await?;
                    if collision.is_none() {
                        sqlx::query("UPDATE counters SET name = $2, updated_at = NOW() WHERE id = $1")
                            .bind(c.id)
                            .bind(&ext_name_trunc)
                            .execute(&state.pool)
                            .await?;
                        c.name = ext_name_trunc;
                    }
                }
            }
        }
        let Some(counter) = counter else { continue };
        seen_local.insert(counter.id);
        let staff_name: Option<String> = staff_obj
            .map(|s| str_of(Some(s), "name"))
            .filter(|s| !s.is_empty());
        let counter_status = {
            let st = str_of(Some(item), "status");
            if st.is_empty() { "available".to_string() } else { st }
        };
        let entry = json!({
            "ext_counter_id": ext_id,
            "local_counter_id": counter.id.to_string(),
            "branch_id": branch.id.to_string(),
            "ext_branch_id": opt_nonempty(str_of(branch_obj, "id")),
            "crm_outlet_id": branch_obj.and_then(|b| b.get("crm_outlet_id")).cloned().unwrap_or(Value::Null),
            "name": counter.name,
            "staff_id": opt_nonempty(str_of(staff_obj, "id")),
            "crm_cs_id": staff_obj.and_then(|s| s.get("crm_cs_id")).cloned().unwrap_or(Value::Null),
            "staff_name": staff_name,
            "status": counter_status,
        });
        by_ext_id.insert(ext_id.clone(), entry.clone());
        by_local_id.insert(counter.id.to_string(), entry);
        synced += 1;
    }

    let prev = get_setting(state, MONITOR_COUNTERS_KEY, json!({}), None).await.unwrap_or(Value::Null);
    let prev_by_local: HashSet<String> = prev
        .get("by_local_id")
        .and_then(|v| v.as_object())
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    if !synced_branches.is_empty() && !prev_by_local.is_empty() {
        let branch_ids: Vec<Uuid> = synced_branches.iter().copied().collect();
        let counters: Vec<CounterRow> =
            sqlx::query_as("SELECT * FROM counters WHERE branch_id = ANY($1)")
                .bind(&branch_ids)
                .fetch_all(&state.pool)
                .await?;
        for c in counters {
            if prev_by_local.contains(&c.id.to_string()) && !seen_local.contains(&c.id) && c.active {
                sqlx::query("UPDATE counters SET active = FALSE, updated_at = NOW() WHERE id = $1")
                    .bind(c.id)
                    .execute(&state.pool)
                    .await?;
            }
        }
    }
    if synced > 0 {
        let payload = json!({ "by_ext_id": Value::Object(by_ext_id), "by_local_id": Value::Object(by_local_id) });
        let _ = set_setting_raw(state, MONITOR_COUNTERS_KEY, &payload).await;
    }
    Ok(synced)
}

fn opt_nonempty(s: String) -> Value {
    if s.is_empty() { Value::Null } else { Value::String(s) }
}

pub async fn get_ticket_monitor_status(state: &AppState, ticket: &TicketRow) -> MonitorCsStatus {
    if !state.config.monitor_cs_enabled || state.config.monitor_cs_api_key.trim().is_empty() {
        return MonitorCsStatus {
            enabled: false,
            can_finish: true,
            status: "disabled".to_string(),
            visit_status: None,
            visit_outcome: None,
            suggested_outcome: None,
            message: String::new(),
        };
    }
    let Some(counter_id) = ticket.counter_id else {
        return MonitorCsStatus {
            enabled: true,
            can_finish: false,
            status: "no_counter".to_string(),
            visit_status: None,
            visit_outcome: None,
            suggested_outcome: None,
            message: "Counter belum terhubung.".to_string(),
        };
    };
    let st = get_counter_state(state, counter_id);
    if let Some(state_val) = st.as_ref() {
        if state_val.get("can_finish") == Some(&Value::Bool(true)) {
            let result = state_val
                .get("result")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("completed")
                .to_string();
            return MonitorCsStatus {
                enabled: true,
                can_finish: true,
                status: "completed".to_string(),
                visit_status: Some(result.clone()),
                visit_outcome: Some(result.clone()),
                suggested_outcome: state_val.get("suggested_outcome").cloned(),
                message: format!("Layanan di counter CS/XRF selesai ({result})."),
            };
        }
        if state_val.get("event").and_then(|v| v.as_str()) == Some("service.started") {
            return MonitorCsStatus {
                enabled: true,
                can_finish: false,
                status: "in_progress".to_string(),
                visit_status: Some("serving".to_string()),
                visit_outcome: None,
                suggested_outcome: None,
                message: "CS/XRF sedang melayani pelanggan di counter.".to_string(),
            };
        }
    }
    MonitorCsStatus {
        enabled: true,
        can_finish: false,
        status: "waiting_finish".to_string(),
        visit_status: Some("available".to_string()),
        visit_outcome: None,
        suggested_outcome: None,
        message: "Menunggu CS menekan 'Tutup & pelanggan berikutnya' di monitor-cs.".to_string(),
    }
}

pub async fn verify_monitor_cs_staff(
    state: &AppState,
    username: &str,
    pin: &str,
    branch_code: Option<&str>,
) -> Result<Value, MonitorCsVerifyError> {
    let Some((api_key, base_url)) = monitor_config(state) else {
        return Err(MonitorCsVerifyError::new(
            503,
            "Integrasi Monitoring CS belum aktif atau belum dikonfigurasi.",
        ));
    };
    let mut payload = Map::new();
    payload.insert("username".into(), json!(username.trim()));
    payload.insert("pin".into(), json!(pin));
    if let Some(code) = branch_code.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized = code.to_uppercase();
        payload.insert("branch".into(), json!(local_to_monitor_branch(&normalized)));
    }
    let resp = state
        .http
        .post(format!("{base_url}/staff/verify"))
        .timeout(std::time::Duration::from_secs(8))
        .header("Authorization", format!("Bearer {api_key}"))
        .json(&Value::Object(payload))
        .send()
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "Gagal menghubungi Monitor-CS POST /staff/verify");
            MonitorCsVerifyError::new(503, "Layanan verifikasi Monitoring CS sedang tidak tersedia.")
        })?;
    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    let body_obj = body.as_object().cloned().unwrap_or_default();
    if status == 200
        && body_obj.get("valid") == Some(&Value::Bool(true))
        && body_obj.get("staff").map(|s| s.is_object()).unwrap_or(false)
    {
        return Ok(body);
    }
    let err_obj = body_obj.get("error").filter(|v| v.is_object());
    let err_code = str_of(err_obj, "code").to_lowercase();
    let err_msg = str_of(err_obj, "message");
    let pick = |fallback: &str| if err_msg.is_empty() { fallback.to_string() } else { err_msg.clone() };
    if status == 401 || err_code == "invalid_credentials" {
        return Err(MonitorCsVerifyError::new(401, pick("Username atau PIN Monitoring CS salah.")));
    }
    if err_code == "wrong_branch" {
        return Err(MonitorCsVerifyError::new(403, pick("Akun Anda bukan petugas cabang tersebut.")));
    }
    if status == 403 || err_code == "account_inactive" {
        return Err(MonitorCsVerifyError::new(403, pick("Akun Monitoring CS Anda tidak aktif.")));
    }
    if status == 429 || err_code == "too_many_attempts" {
        let mut err = MonitorCsVerifyError::new(
            429,
            pick("Terlalu banyak percobaan PIN salah. Akun terkunci sementara 5 menit."),
        );
        if let Some(ra) = retry_after {
            err = err.with_header("Retry-After", ra);
        }
        return Err(err);
    }
    tracing::warn!(status, err_code = %if err_code.is_empty() { "unknown".to_string() } else { err_code.clone() }, "Monitor-CS /staff/verify mengembalikan status tak terduga");
    Err(MonitorCsVerifyError::new(
        503,
        pick("Verifikasi Monitoring CS gagal. Silakan coba beberapa saat lagi."),
    ))
}

pub async fn find_monitor_cs_counter_for_staff(
    state: &AppState,
    staff_id: &str,
    branch_id: Option<Uuid>,
) -> Result<Option<Uuid>, AppError> {
    let map = get_setting(state, MONITOR_COUNTERS_KEY, json!({}), None).await.unwrap_or(Value::Null);
    if let Some(by_local) = map.get("by_local_id").and_then(|v| v.as_object()) {
        for (local_id, entry) in by_local {
            if str_of(Some(entry), "staff_id") != staff_id {
                continue;
            }
            let Ok(cid) = Uuid::parse_str(local_id) else { continue };
            if let Some(counter) = load_counter(state, cid).await? {
                if counter.active && branch_id.map(|b| b == counter.branch_id).unwrap_or(true) {
                    return Ok(Some(counter.id));
                }
            }
        }
    }
    if let Some(bid) = branch_id {
        let first: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM counters WHERE branch_id = $1 AND active = TRUE ORDER BY name ASC LIMIT 1",
        )
        .bind(bid)
        .fetch_optional(&state.pool)
        .await?;
        if first.is_some() {
            return Ok(first);
        }
    }
    Ok(None)
}

pub fn _unused(_: HashMap<String, String>) {}
