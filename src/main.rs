mod auth;
mod config;
mod db;
mod error;
mod models;
mod routes;
mod services;
mod state;
mod ui;
mod util;
mod ws;

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use serde_json::json;
use sqlx::postgres::PgPoolOptions;
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, CorsLayer},
    trace::TraceLayer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use uuid::Uuid;

use crate::{config::Config, state::AppState};

const BODY_LIMIT_BYTES: usize = 1_048_576;

struct RatePolicy {
    category: &'static str,
    limit: u32,
    window_seconds: u64,
}

fn policy_for(method: &str, path: &str) -> Option<RatePolicy> {
    let make = |category: &'static str, limit: u32, window_seconds: u64| {
        Some(RatePolicy { category, limit, window_seconds })
    };
    if method == "POST" && path == "/api/display/video-playback" {
        return make("tv-video-playback", 1800, 60);
    }
    if method == "GET" && path == "/api/kiosk/qr" {
        return make("kiosk", 240, 60);
    }
    if method == "POST" && path == "/api/kiosk/tickets" {
        return make("kiosk-ticket", 120, 60);
    }
    if method == "GET" && path == "/api/kiosk/customer-lookup" {
        return make("kiosk-lookup", 60, 60);
    }
    if method == "POST" && path == "/api/tickets/backup" {
        return make("backup", 120, 60);
    }
    if method == "POST"
        && matches!(
            path,
            "/api/webhooks/apico-id"
                | "/api/webhooks/whatsapp"
                | "/api/webhooks/dial-id"
                | "/api/webhooks/monitor-cs"
        )
    {
        return make("webhook", 240, 60);
    }
    if method == "POST" && path == "/api/realtime/ticket" {
        return make("socket-ticket", 120, 60);
    }
    if path == "/api/auth/me" {
        return make("auth-me", 120, 60);
    }
    if method == "POST" && path == "/api/auth/change-password" {
        return make("auth-password", 10, 300);
    }
    if path == "/api/prices" || path == "/api/prices/history" {
        return make("prices", 1200, 60);
    }
    if path.starts_with("/api/display") {
        return make("display", 240, 60);
    }
    if path.starts_with("/api/superadmin") {
        return make("superadmin", 180, 60);
    }
    if path.starts_with("/api/admin") {
        return make("admin", 180, 60);
    }
    if path.starts_with("/api/counters") {
        return make("counters", 180, 60);
    }
    if path.starts_with("/api/tickets") {
        return make("tickets", 180, 60);
    }
    if path.starts_with("/api/public") {
        return make("public", 120, 60);
    }
    None
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

fn request_device_identity(req: &Request, category: &str, ip: &str) -> String {
    if category == "kiosk" || category == "kiosk-ticket" {
        let pairs: Vec<(String, String)> =
            serde_urlencoded::from_str(req.uri().query().unwrap_or("")).unwrap_or_default();
        let query_get = |key: &str| -> Option<&str> {
            pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
        };
        let branch_raw = query_get("branch").unwrap_or("default").trim().to_uppercase();
        let branch = if branch_raw.is_empty() { "DEFAULT".to_string() } else { branch_raw };
        let branch = truncate_chars(&branch, 24);
        let header_device = req
            .headers()
            .get("x-kiosk-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim();
        let device_raw = if !header_device.is_empty() {
            header_device
        } else {
            query_get("kiosk_id").unwrap_or("").trim()
        };
        let device = truncate_chars(device_raw, 40);
        if !device.is_empty() {
            return format!("{ip}:{branch}:{device}");
        }
        return format!("{ip}:{branch}");
    }
    ip.to_string()
}

async fn rate_limit_guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let Some(policy) = policy_for(&method, &path) else {
        return next.run(req).await;
    };
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());
    let ip = match peer {
        Some(addr) => crate::auth::client_ip(addr, req.headers()),
        None => "unknown".to_string(),
    };
    let identity = request_device_identity(&req, policy.category, &ip);
    match state.rate.enforce(policy.category, &identity, policy.limit, policy.window_seconds) {
        Ok(headers) => {
            let mut resp = next.run(req).await;
            for (k, v) in headers {
                if let (Ok(name), Ok(val)) = (
                    HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(&v),
                ) {
                    if !resp.headers().contains_key(&name) {
                        resp.headers_mut().insert(name, val);
                    }
                }
            }
            resp
        }
        Err(err) => err.into_response(),
    }
}

fn body_too_large() -> Response {
    (StatusCode::PAYLOAD_TOO_LARGE, Json(json!({ "detail": "Ukuran request terlalu besar" }))).into_response()
}

async fn body_limit_guard(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let guarded = matches!(method, Method::POST | Method::PUT | Method::PATCH)
        && path != "/api/admin/media"
        && path != "/api/superadmin/media";
    if !guarded {
        return next.run(req).await;
    }
    if let Some(len) = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        if len > BODY_LIMIT_BYTES as u64 {
            return body_too_large();
        }
    }
    let (parts, body) = req.into_parts();
    match axum::body::to_bytes(body, BODY_LIMIT_BYTES + 1).await {
        Ok(bytes) if bytes.len() > BODY_LIMIT_BYTES => body_too_large(),
        Ok(bytes) => next.run(Request::from_parts(parts, Body::from(bytes))).await,
        Err(err) => {
            let msg = err.to_string().to_lowercase();
            if msg.contains("length limit") || msg.contains("too large") {
                body_too_large()
            } else {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "detail": "Koneksi terputus sebelum body terbaca" })),
                )
                    .into_response()
            }
        }
    }
}

async fn security_headers(req: Request, next: Next) -> Response {
    let request_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let started = Instant::now();
    let mut resp = next.run(req).await;
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let status = resp.status().as_u16();
    {
        let headers = resp.headers_mut();
        if let Ok(v) = HeaderValue::from_str(&request_id) {
            headers.insert(HeaderName::from_static("x-request-id"), v);
        }
        if let Ok(v) = HeaderValue::from_str(&format!("{elapsed_ms:.1}")) {
            headers.insert(HeaderName::from_static("x-process-time-ms"), v);
        }
        headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
        headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("strict-origin-when-cross-origin"));
        headers.insert(
            HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
        );
        if path.starts_with("/api/auth/")
            || path.starts_with("/api/admin/")
            || path.starts_with("/api/superadmin/")
            || path.starts_with("/api/external/")
        {
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        }
    }
    if elapsed_ms >= 500.0 {
        tracing::warn!(
            method = %method,
            path = %path,
            status = status,
            duration_ms = elapsed_ms,
            request_id = %request_id,
            "Slow HTTP request"
        );
    }
    resp
}

fn build_cors(config: &Config) -> CorsLayer {
    let origin = if config.cors_origins.iter().any(|o| o.trim() == "*") {
        AllowOrigin::mirror_request()
    } else {
        let list: Vec<HeaderValue> = config
            .cors_origins
            .iter()
            .filter_map(|o| HeaderValue::from_str(o.trim()).ok())
            .collect();
        AllowOrigin::list(list)
    };
    CorsLayer::new()
        .allow_origin(origin)
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            HeaderName::from_static("x-api-key"),
        ])
}

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "antrian_rei=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = Config::from_env().unwrap_or_else(|e| {
        tracing::error!("{e}");
        std::process::exit(1);
    });

    let pool = PgPoolOptions::new()
        .max_connections(20)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "Gagal terhubung ke PostgreSQL");
            std::process::exit(1);
        });

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "Migrasi database gagal");
            std::process::exit(1);
        });

    let state = AppState::new(pool, config.clone());

    if let Err(e) = db::run_seed(&state).await {
        tracing::error!(detail = %e.detail, "Seed awal gagal");
        std::process::exit(1);
    }

    tokio::spawn(services::worker::run_worker(state.clone()));
    tokio::spawn(services::worker::run_media_worker(state.clone()));

    let cors = build_cors(&config);
    let app = routes::router()
        .with_state(state.clone())
        .layer(middleware::from_fn_with_state(state.clone(), rate_limit_guard))
        .layer(middleware::from_fn(body_limit_guard))
        .layer(cors)
        .layer(middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(&config.bind_addr)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(addr = %config.bind_addr, error = %e, "Gagal bind port");
            std::process::exit(1);
        });

    tracing::info!(addr = %config.bind_addr, "Sistem Antrian REI (Rust Monolith) berjalan");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .expect("Server error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("Menerima sinyal shutdown, menutup server...");
}
