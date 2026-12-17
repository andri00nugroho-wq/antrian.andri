use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::Sha256;
use uuid::Uuid;

use crate::{
    error::AppError,
    models::{BranchRow, UserRow},
    services::branch::get_branch_by_id,
    state::AppState,
};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionClaims {
    pub sub: Uuid,
    pub role: String,
    pub branch_id: Option<Uuid>,
    pub exp: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: Uuid,
    pub branch_id: Option<Uuid>,
    pub counter_id: Option<Uuid>,
    pub name: String,
    pub email: String,
    pub role: String,
    pub active: bool,
    pub password_change_count: i32,
    pub login_blocked: bool,
    pub source: String,
    pub branch: Option<BranchRow>,
}

impl CurrentUser {
    pub fn is_superadmin(&self) -> bool {
        self.role == "superadmin"
    }
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
    pub fn is_staff(&self) -> bool {
        self.role == "staff"
    }
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::internal(format!("Hash password gagal: {e}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    if hash.is_empty() {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn sign_json<T: Serialize>(claims: &T, secret: &str) -> Result<String, AppError> {
    let payload = serde_json::to_vec(claims)
        .map_err(|e| AppError::internal(format!("Serialize session gagal: {e}")))?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(payload);
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())
        .map_err(|e| AppError::internal(format!("HMAC init gagal: {e}")))?;
    mac.update(payload_b64.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{payload_b64}.{sig_b64}"))
}

pub fn verify_json<T: DeserializeOwned>(token: &str, secret: &str) -> Option<T> {
    let (payload_b64, sig_b64) = token.split_once('.')?;
    let sig_bytes = URL_SAFE_NO_PAD.decode(sig_b64).ok()?;
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(payload_b64.as_bytes());
    mac.verify_slice(&sig_bytes).ok()?;
    let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    serde_json::from_slice(&payload_bytes).ok()
}

pub fn create_access_token(
    user_id: Uuid,
    role: &str,
    branch_id: Option<Uuid>,
    counter_id: Option<Uuid>,
    name: Option<&str>,
    email: Option<&str>,
    source: &str,
    config: &crate::config::Config,
) -> Result<String, AppError> {
    let exp = (Utc::now() + Duration::minutes(config.access_token_minutes)).timestamp();
    let claims = if source == "monitor_cs" {
        SessionClaims {
            sub: user_id,
            role: role.to_string(),
            branch_id,
            exp,
            source: Some("monitor_cs".to_string()),
            name: name.map(str::to_string),
            email: email.map(str::to_string),
            counter_id,
        }
    } else {
        SessionClaims {
            sub: user_id,
            role: role.to_string(),
            branch_id,
            exp,
            source: None,
            name: None,
            email: None,
            counter_id: None,
        }
    };
    sign_json(&claims, &config.secret_key)
}

pub fn verify_session(token: &str, secret: &str) -> Option<SessionClaims> {
    let claims: SessionClaims = verify_json(token, secret)?;
    if claims.exp < Utc::now().timestamp() {
        return None;
    }
    Some(claims)
}

pub const SESSION_COOKIE_NAME: &str = "rei_session";

pub fn extract_cookie(parts: &Parts, name: &str) -> Option<String> {
    let cookie_header = parts.headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in cookie_header.split(';') {
        let trimmed = pair.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == name
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

pub fn bearer_token(parts: &Parts) -> Option<String> {
    parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            let s = s.trim();
            if s.len() > 7 && s[..7].eq_ignore_ascii_case("bearer ") {
                Some(s[7..].trim().to_string())
            } else {
                None
            }
        })
}

pub fn build_local_user(row: UserRow, branch: Option<BranchRow>) -> CurrentUser {
    CurrentUser {
        id: row.id,
        branch_id: row.branch_id,
        counter_id: row.counter_id,
        name: row.name,
        email: row.email,
        role: row.role,
        active: row.active,
        password_change_count: row.password_change_count,
        login_blocked: row.login_blocked,
        source: "local".to_string(),
        branch,
    }
}

pub async fn load_user_row(state: &AppState, user_id: Uuid) -> Result<Option<UserRow>, AppError> {
    let row = sqlx::query_as::<_, UserRow>("SELECT * FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?;
    Ok(row)
}

async fn current_user_from_claims(state: &AppState, claims: &SessionClaims) -> Result<CurrentUser, AppError> {
    let unauthorized = || AppError::unauthorized("Sesi tidak valid atau telah berakhir");
    if claims.source.as_deref() == Some("monitor_cs") {
        if claims.role == "superadmin" || !matches!(claims.role.as_str(), "admin" | "staff") {
            return Err(unauthorized());
        }
        let branch = match claims.branch_id {
            Some(id) => sqlx::query_as::<_, BranchRow>("SELECT * FROM branches WHERE id = $1")
                .bind(id)
                .fetch_optional(&state.pool)
                .await?,
            None => None,
        };
        return Ok(CurrentUser {
            id: claims.sub,
            branch_id: claims.branch_id,
            counter_id: claims.counter_id,
            name: claims.name.clone().unwrap_or_else(|| "Petugas CS".to_string()),
            email: claims
                .email
                .clone()
                .unwrap_or_else(|| format!("mcs-{}@monitor-cs.local", claims.sub)),
            role: claims.role.clone(),
            active: true,
            password_change_count: 0,
            login_blocked: false,
            source: "monitor_cs".to_string(),
            branch,
        });
    }
    let row = load_user_row(state, claims.sub).await.ok().flatten().ok_or_else(unauthorized)?;
    if !row.active || row.login_blocked {
        return Err(unauthorized());
    }
    let branch = match row.branch_id {
        Some(id) => sqlx::query_as::<_, BranchRow>("SELECT * FROM branches WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten(),
        None => None,
    };
    Ok(build_local_user(row, branch))
}

#[derive(Debug, Clone)]
pub struct AuthUser(pub CurrentUser);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let token = bearer_token(parts).or_else(|| extract_cookie(parts, SESSION_COOKIE_NAME));
        let token = token.ok_or_else(|| AppError::unauthorized("Sesi tidak valid atau telah berakhir"))?;
        let claims = verify_session(&token, &state.config.secret_key)
            .ok_or_else(|| AppError::unauthorized("Sesi tidak valid atau telah berakhir"))?;
        let user = current_user_from_claims(state, &claims).await?;
        Ok(AuthUser(user))
    }
}

#[derive(Debug, Clone)]
pub struct AdminUser(pub CurrentUser);

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let AuthUser(user) = AuthUser::from_request_parts(parts, state).await?;
        require_admin(&user)?;
        Ok(AdminUser(user))
    }
}

#[derive(Debug, Clone)]
pub struct SuperadminUser(pub CurrentUser);

impl FromRequestParts<AppState> for SuperadminUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let AuthUser(user) = AuthUser::from_request_parts(parts, state).await?;
        require_superadmin(&user)?;
        Ok(SuperadminUser(user))
    }
}

pub fn require_admin(user: &CurrentUser) -> Result<(), AppError> {
    if user.is_superadmin() || (user.is_admin() && user.branch_id.is_some()) {
        return Ok(());
    }
    Err(AppError::forbidden("Akses khusus admin cabang"))
}

pub fn require_superadmin(user: &CurrentUser) -> Result<(), AppError> {
    if user.is_superadmin() {
        Ok(())
    } else {
        Err(AppError::forbidden("Akses khusus SUPERADMIN"))
    }
}

pub async fn require_counter_user(state: &AppState, user: &CurrentUser) -> Result<(), AppError> {
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let branch = get_branch_by_id(state, branch_id).await;
    let branch = match branch {
        Ok(b) => Some(b),
        Err(_) => None,
    };
    let Some(branch) = branch else {
        return Err(AppError::forbidden("Cabang pengguna nonaktif"));
    };
    if !branch.active {
        return Err(AppError::forbidden("Cabang pengguna nonaktif"));
    }
    if user.is_admin() {
        return Ok(());
    }
    if user.is_staff() {
        if let Some(counter_id) = user.counter_id {
            let exists: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM counters WHERE id = $1 AND branch_id = $2 AND active = TRUE",
            )
            .bind(counter_id)
            .bind(branch_id)
            .fetch_optional(&state.pool)
            .await?;
            if exists.is_some() {
                return Ok(());
            }
        }
    }
    Err(AppError::forbidden("Pengguna belum ditugaskan ke counter aktif"))
}

pub async fn resolve_user_branch(
    state: &AppState,
    user: &CurrentUser,
    requested_branch: Option<&str>,
) -> Result<BranchRow, AppError> {
    if user.is_superadmin() {
        return crate::services::branch::get_branch(state, requested_branch, true).await;
    }
    let branch_id = user
        .branch_id
        .ok_or_else(|| AppError::forbidden("Pengguna belum ditugaskan ke cabang"))?;
    let branch = sqlx::query_as::<_, BranchRow>("SELECT * FROM branches WHERE id = $1")
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(branch) = branch else {
        return Err(AppError::forbidden("Cabang pengguna nonaktif"));
    };
    if !branch.active {
        return Err(AppError::forbidden("Cabang pengguna nonaktif"));
    }
    if let Some(req) = requested_branch {
        if !req.trim().is_empty() && req.trim().to_uppercase() != branch.code.to_uppercase() {
            return Err(AppError::forbidden(format!(
                "Akses ditolak: akun Anda hanya dapat mengakses cabang {}",
                branch.code
            )));
        }
    }
    Ok(branch)
}

pub struct BranchScope {
    pub user: CurrentUser,
    pub branch: BranchRow,
}

impl FromRequestParts<AppState> for BranchScope {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let user = {
            let ut = parts.extensions.get::<CurrentUser>().cloned();
            match ut {
                Some(u) => u,
                None => {
                    let AdminUser(u) = AdminUser::from_request_parts(parts, state).await?;
                    parts.extensions.insert(u.clone());
                    u
                }
            }
        };
        let query = parts.uri.query().unwrap_or("");
        let params: std::collections::HashMap<String, String> =
            serde_urlencoded::from_str(query).unwrap_or_default();
        let branch_code = params.get("branch").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let branch_id: Option<Uuid> = match params.get("branch_id") {
            Some(v) if !v.trim().is_empty() => Some(Uuid::parse_str(v.trim()).map_err(|_| AppError::unprocessable("Format branch_id tidak valid"))?),
            _ => None,
        };
        let branch = if user.is_superadmin() {
            let branch = if let Some(bid) = branch_id {
                get_branch_by_id(state, bid).await?
            } else {
                crate::services::branch::get_branch(state, branch_code.as_deref(), false).await?
            };
            if let Some(code) = &branch_code {
                if branch.code != code.to_uppercase() {
                    return Err(AppError::bad_request("Parameter branch dan branch_id menunjuk cabang berbeda"));
                }
            }
            branch
        } else {
            let user_branch_id = user
                .branch_id
                .ok_or_else(|| AppError::forbidden("Admin belum ditugaskan ke cabang"))?;
            let branch = get_branch_by_id(state, user_branch_id).await?;
            if let Some(bid) = branch_id {
                if bid != user_branch_id {
                    return Err(AppError::forbidden("Akses cabang lain ditolak"));
                }
            }
            if let Some(code) = &branch_code {
                if code.to_uppercase() != branch.code {
                    return Err(AppError::forbidden("Akses cabang lain ditolak"));
                }
            }
            branch
        };
        if !branch.active {
            return Err(AppError::forbidden("Cabang nonaktif"));
        }
        Ok(BranchScope { user, branch })
    }
}

/// Extract client IP honouring X-Forwarded-For from trusted private/loopback peers.
pub fn client_ip(peer: std::net::IpAddr, headers: &axum::http::HeaderMap) -> String {
    let is_trusted = match peer {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    };
    if is_trusted {
        if let Some(fwd) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(first) = fwd.split(',').next().map(str::trim) {
                if let Ok(ip) = first.parse::<std::net::IpAddr>() {
                    return ip.to_string();
                }
            }
        }
    }
    peer.to_string()
}
