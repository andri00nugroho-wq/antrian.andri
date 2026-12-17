use std::collections::HashMap;

use axum::{
    Json,
    extract::{FromRequest, Request},
    http::{HeaderName, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    error::AppError,
    models::{ActivityRow, BranchRow, CounterRow, ServiceRow, TicketRow, activity_json},
    services::queue::{load_branch, load_counter, load_service},
    state::AppState,
};

pub struct ApiJson(pub Value);

impl<S> FromRequest<S> for ApiJson
where
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<Value>::from_request(req, state).await {
            Ok(Json(v)) => Ok(ApiJson(v)),
            Err(_) => Err(AppError::unprocessable("Format data tidak valid")),
        }
    }
}

pub struct OptionalJson(pub Option<Value>);

impl<S> FromRequest<S> for OptionalJson
where
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(req: Request, _state: &S) -> Result<Self, Self::Rejection> {
        let bytes = axum::body::to_bytes(req.into_body(), 2 * 1024 * 1024)
            .await
            .map_err(|_| AppError::unprocessable("Format data tidak valid"))?;
        if bytes.is_empty() {
            return Ok(OptionalJson(None));
        }
        serde_json::from_slice::<Value>(&bytes)
            .map(|v| OptionalJson(Some(v)))
            .map_err(|_| AppError::unprocessable("Format data tidak valid"))
    }
}

pub fn qmap(uri: &Uri) -> HashMap<String, String> {
    serde_urlencoded::from_str(uri.query().unwrap_or("")).unwrap_or_default()
}

pub fn qget<'a>(q: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    q.get(key).map(|s| s.as_str()).filter(|s| !s.trim().is_empty())
}

pub fn qbool(q: &HashMap<String, String>, key: &str, default: bool) -> bool {
    match qget(q, key) {
        Some(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        None => default,
    }
}

pub fn qint(q: &HashMap<String, String>, key: &str, default: i64, min: i64, max: i64) -> Result<i64, AppError> {
    match qget(q, key) {
        Some(v) => {
            let n = v.trim().parse::<i64>().map_err(|_| AppError::unprocessable(format!("Nilai {key} tidak valid")))?;
            if n < min || n > max {
                return Err(AppError::unprocessable(format!("Nilai {key} di luar rentang")));
            }
            Ok(n)
        }
        None => Ok(default),
    }
}

pub fn quuid(q: &HashMap<String, String>, key: &str) -> Result<Option<Uuid>, AppError> {
    match qget(q, key) {
        Some(v) => Uuid::parse_str(v.trim()).map(Some).map_err(|_| AppError::unprocessable(format!("Format {key} tidak valid"))),
        None => Ok(None),
    }
}

pub fn json_ok(value: Value) -> Response {
    (StatusCode::OK, Json(value)).into_response()
}

pub fn json_created(value: Value) -> Response {
    (StatusCode::CREATED, Json(value)).into_response()
}

pub fn empty_no_content() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

pub fn with_header(mut resp: Response, name: &str, value: &str) -> Response {
    if let (Ok(n), Ok(v)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value)) {
        resp.headers_mut().insert(n, v);
    }
    resp
}

pub fn with_cache(value: Value, cache: &str) -> Response {
    with_header(json_ok(value), "Cache-Control", cache)
}

pub fn content_equal(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

pub async fn ticket_relations(
    state: &AppState,
    ticket: &TicketRow,
) -> Result<(ServiceRow, Option<CounterRow>, Option<ServiceRow>), AppError> {
    let service = load_service(state, ticket.service_id)
        .await?
        .ok_or_else(|| AppError::internal("Layanan tiket tidak ditemukan"))?;
    let (counter, counter_service) = match ticket.counter_id {
        Some(cid) => {
            let counter = load_counter(state, cid).await?;
            let cs = match &counter {
                Some(c) => match c.service_id {
                    Some(sid) => load_service(state, sid).await?,
                    None => None,
                },
                None => None,
            };
            (counter, cs)
        }
        None => (None, None),
    };
    Ok((service, counter, counter_service))
}

pub async fn ticket_public_json(state: &AppState, t: &TicketRow) -> Result<Value, AppError> {
    let (service, counter, counter_service) = ticket_relations(state, t).await?;
    Ok(crate::models::ticket_json(t, &service, counter.as_ref(), counter_service.as_ref()))
}

pub async fn ticket_admin_json(state: &AppState, t: &TicketRow) -> Result<Value, AppError> {
    let (service, counter, counter_service) = ticket_relations(state, t).await?;
    Ok(crate::models::ticket_admin_json(t, &service, counter.as_ref(), counter_service.as_ref()))
}

pub async fn ticket_global_json(state: &AppState, t: &TicketRow, branch: Option<&BranchRow>) -> Result<Value, AppError> {
    let mut v = ticket_admin_json(state, t).await?;
    v["branch"] = json!(branch.map(crate::models::branch_identity_json));
    Ok(v)
}

pub async fn activity_list_json(
    state: &AppState,
    rows: &[ActivityRow],
) -> Result<Vec<Value>, AppError> {
    let mut branch_cache: HashMap<Uuid, Option<BranchRow>> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for a in rows {
        let branch = match a.branch_id {
            Some(bid) => {
                if let Some(b) = branch_cache.get(&bid) {
                    b.clone()
                } else {
                    let b = load_branch(state, bid).await?;
                    branch_cache.insert(bid, b.clone());
                    b
                }
            }
            None => None,
        };
        out.push(activity_json(a, branch.as_ref()));
    }
    Ok(out)
}
