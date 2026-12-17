use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::Arc,
    time::Duration,
};

use axum::{
    extract::{
        ConnectInfo, Path, Query, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use chrono::SecondsFormat;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{RwLock, broadcast};
use uuid::Uuid;

use crate::{
    auth::{SessionClaims, client_ip, sign_json, verify_json},
    state::AppState,
    util::now,
};

#[derive(Clone, Default)]
pub struct WsHub {
    channels: Arc<RwLock<HashMap<String, broadcast::Sender<String>>>>,
}

impl WsHub {
    pub fn new() -> Self {
        Self::default()
    }

    async fn get_or_create(&self, channel: &str) -> broadcast::Sender<String> {
        {
            let guard = self.channels.read().await;
            if let Some(tx) = guard.get(channel) {
                return tx.clone();
            }
        }
        let mut guard = self.channels.write().await;
        guard
            .entry(channel.to_string())
            .or_insert_with(|| broadcast::channel(128).0)
            .clone()
    }

    pub async fn broadcast(&self, channel: &str, event: &str, payload: serde_json::Value) {
        let tx = self.get_or_create(channel).await;
        let sent_at = now().to_rfc3339_opts(SecondsFormat::AutoSi, false);
        let msg = json!({
            "channel": channel,
            "event": event,
            "data": payload,
            "sent_at": sent_at,
        })
        .to_string();
        let _ = tx.send(msg);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsTicketClaims {
    pub sub: String,
    pub purpose: String,
    pub channel: String,
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

pub fn create_ws_ticket(user: &crate::auth::CurrentUser, channel: &str, secret: &str) -> Result<(String, i64), crate::error::AppError> {
    let now_ts = now().timestamp();
    let expires_in = 30i64;
    let mut claims = WsTicketClaims {
        sub: user.id.to_string(),
        purpose: "websocket".to_string(),
        channel: channel.to_string(),
        jti: Uuid::new_v4().simple().to_string(),
        iat: now_ts,
        exp: now_ts + expires_in,
        source: None,
        role: None,
        branch_id: None,
        counter_id: None,
        name: None,
        email: None,
    };
    if user.source == "monitor_cs" {
        claims.source = Some("monitor_cs".to_string());
        claims.role = Some(user.role.clone());
        claims.branch_id = user.branch_id;
        claims.counter_id = user.counter_id;
        claims.name = Some(user.name.clone());
        claims.email = Some(user.email.clone());
    }
    let token = sign_json(&claims, secret)?;
    Ok((token, expires_in))
}

#[derive(Debug, Clone)]
enum WsCounterAuth {
    Local { user_id: Uuid },
    Monitor { claims: WsTicketClaims },
}

fn can_access_counter(role: &str, counter_id: Option<Uuid>, channel: &str) -> bool {
    if !channel.starts_with("counter.") {
        return false;
    }
    role == "admin" || (role == "staff" && counter_id.map(|c| channel == format!("counter.{c}")).unwrap_or(false))
}

async fn counter_belongs_to_user(state: &AppState, branch_id: Option<Uuid>, channel: &str) -> bool {
    let Some(branch_id) = branch_id else {
        return false;
    };
    let branch_active: Option<bool> = sqlx::query_scalar("SELECT active FROM branches WHERE id = $1")
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    if branch_active != Some(true) {
        return false;
    }
    let Some(rest) = channel.strip_prefix("counter.") else {
        return false;
    };
    let Ok(counter_id) = Uuid::parse_str(rest) else {
        return false;
    };
    let row: Option<(bool, Uuid)> = sqlx::query_as("SELECT active, branch_id FROM counters WHERE id = $1")
        .bind(counter_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    matches!(row, Some((true, bid)) if bid == branch_id)
}

async fn counter_user_for_channel(state: &AppState, channel: &str, token: Option<&str>) -> Option<WsCounterAuth> {
    if !channel.starts_with("counter.") {
        return None;
    }
    let token = token?;
    let claims: WsTicketClaims = verify_json(token, &state.config.secret_key)?;
    if claims.exp < now().timestamp() {
        return None;
    }
    if claims.purpose != "websocket" || claims.channel != channel {
        return None;
    }
    if claims.source.as_deref() == Some("monitor_cs") {
        let role = claims.role.clone().unwrap_or_default();
        if role != "admin" && role != "staff" {
            return None;
        }
        if can_access_counter(&role, claims.counter_id, channel)
            && counter_belongs_to_user(state, claims.branch_id, channel).await
        {
            return Some(WsCounterAuth::Monitor { claims });
        }
        return None;
    }
    let user_id = Uuid::parse_str(&claims.sub).ok()?;
    let row: Option<(String, Option<Uuid>, Option<Uuid>, bool, bool)> = sqlx::query_as(
        "SELECT role, branch_id, counter_id, active, login_blocked FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let (role, branch_id, counter_id, active, blocked) = row?;
    if !active || blocked {
        return None;
    }
    if can_access_counter(&role, counter_id, channel) && counter_belongs_to_user(state, branch_id, channel).await {
        return Some(WsCounterAuth::Local { user_id });
    }
    None
}

async fn counter_user_is_authorized(state: &AppState, auth: &WsCounterAuth, channel: &str) -> bool {
    match auth {
        WsCounterAuth::Monitor { claims } => {
            let role = claims.role.clone().unwrap_or_default();
            can_access_counter(&role, claims.counter_id, channel)
                && counter_belongs_to_user(state, claims.branch_id, channel).await
        }
        WsCounterAuth::Local { user_id } => {
            let row: Option<(String, Option<Uuid>, Option<Uuid>, bool, bool)> = sqlx::query_as(
                "SELECT role, branch_id, counter_id, active, login_blocked FROM users WHERE id = $1",
            )
            .bind(user_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
            match row {
                Some((role, branch_id, counter_id, active, blocked)) => {
                    active
                        && !blocked
                        && can_access_counter(&role, counter_id, channel)
                        && counter_belongs_to_user(state, branch_id, channel).await
                }
                None => false,
            }
        }
    }
}

async fn authorize_channel(state: &AppState, channel: &str, token: Option<&str>) -> bool {
    if channel.starts_with("display.") && channel.split('.').count() == 2 {
        return true;
    }
    if channel.starts_with("queue.") && channel.split('.').count() == 3 {
        return true;
    }
    if channel.starts_with("kiosk.") && channel.split('.').count() == 3 {
        return true;
    }
    if channel.starts_with("ticket.") && channel.split('.').count() == 2 {
        return true;
    }
    counter_user_for_channel(state, channel, token).await.is_some()
}

async fn close_with(socket: &mut WebSocket, code: u16) {
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: "".into(),
        })))
        .await;
}

pub async fn ws_channel_handler(
    ws: WebSocketUpgrade,
    Path(channel): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Response {
    let ip = client_ip(addr.ip(), &axum::http::HeaderMap::new());
    let token = params.get("token").cloned().filter(|t| !t.is_empty());
    let rate_ok = state.rate.check("websocket", &ip, 60, 60).0;
    let check_state = state.clone();
    let check_channel = channel.clone();
    ws.on_upgrade(move |mut socket| async move {
        if !rate_ok {
            close_with(&mut socket, 1013).await;
            return;
        }
        let counter_auth = if check_channel.starts_with("counter.") {
            counter_user_for_channel(&check_state, &check_channel, token.as_deref()).await
        } else {
            None
        };
        if check_channel.len() > 180 || (check_channel.starts_with("counter.") && counter_auth.is_none()) {
            close_with(&mut socket, 1008).await;
            return;
        }
        if !check_channel.starts_with("counter.")
            && !authorize_channel(&check_state, &check_channel, token.as_deref()).await
        {
            close_with(&mut socket, 1008).await;
            return;
        }
        let tx = check_state.ws.get_or_create(&check_channel).await;
        let mut rx = tx.subscribe();
        let _ = socket
            .send(Message::Text(
                json!({ "event": "connected", "data": { "channel": check_channel } })
                    .to_string()
                    .into(),
            ))
            .await;
        loop {
            tokio::select! {
                msg = rx.recv() => {
                    match msg {
                        Ok(text) => {
                            if socket.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
                incoming = socket.recv() => {
                    match incoming {
                        Some(Ok(Message::Text(text))) => {
                            if text.as_str() == "ping" {
                                let _ = socket.send(Message::Text(json!({ "event": "pong" }).to_string().into())).await;
                            }
                        }
                        Some(Ok(Message::Ping(p))) => {
                            if socket.send(Message::Pong(p)).await.is_err() {
                                break;
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => break,
                        Some(Err(_)) => break,
                        _ => {}
                    }
                }
                _ = tokio::time::sleep(Duration::from_secs(15)) => {
                    if let Some(auth) = &counter_auth {
                        if !counter_user_is_authorized(&check_state, auth, &check_channel).await {
                            close_with(&mut socket, 1008).await;
                            break;
                        }
                    }
                    let _ = socket.send(Message::Text(json!({ "event": "pong" }).to_string().into())).await;
                }
            }
        }
    })
}

pub fn _session_claims_unused(_: SessionClaims) {}
