use std::{net::SocketAddr, time::Duration};

use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::{
        AuthUser, CurrentUser, client_ip, create_access_token, hash_password, load_user_row,
        verify_password,
    },
    error::AppError,
    models::{BranchRow, UserRow, user_json},
    routes::common::{ApiJson, json_ok},
    services::{
        activity::record_activity,
        branch::{ensure_standard_services, fetch_branch_by_id},
        gold_price::infer_branch_gold_regions,
        monitor_cs::{find_monitor_cs_counter_for_staff, verify_monitor_cs_staff},
        staff_directory::{branch_label_matches, get_staff_directory_entries},
    },
    state::AppState,
    util::{now, uuid5},
};

const COOLDOWN_5: chrono::Duration = chrono::Duration::minutes(5);
const COOLDOWN_10: chrono::Duration = chrono::Duration::minutes(10);

fn rate_headers(state: &AppState, category: &str, ident: &str, limit: u32, window: u64) -> (bool, u32, u32) {
    state.rate.check(category, ident, limit, window)
}

fn header_pairs(limit: u32, remaining: u32, reset: u32) -> Vec<(String, String)> {
    vec![
        ("X-RateLimit-Limit".to_string(), limit.to_string()),
        ("X-RateLimit-Remaining".to_string(), remaining.to_string()),
        ("X-RateLimit-Reset".to_string(), reset.to_string()),
    ]
}

fn apply_headers(resp: Response, headers: &[(String, String)]) -> Response {
    let mut r = resp;
    for (k, v) in headers {
        if let (Ok(n), Ok(val)) = (
            axum::http::HeaderName::from_bytes(k.as_bytes()),
            axum::http::HeaderValue::from_str(v),
        ) {
            r.headers_mut().insert(n, val);
        }
    }
    r
}

fn err_with_headers(mut e: AppError, headers: &[(String, String)]) -> AppError {
    for (k, v) in headers {
        e = e.with_header(k, v.clone());
    }
    e
}

async fn enforce_login_ip(state: &AppState, ip: &str) -> Result<Vec<(String, String)>, AppError> {
    let (allowed, remaining, reset) = rate_headers(state, "login-ip", ip, 300, 300);
    let hs = header_pairs(300, remaining, reset);
    if !allowed {
        let wait_minutes = ((reset + 59) / 60).max(1);
        let err = AppError::too_many(format!(
            "Terlalu banyak percobaan login. Tunggu {wait_minutes} menit sebelum mencoba lagi."
        ))
        .with_header("Retry-After", reset.to_string());
        return Err(err_with_headers(err, &hs));
    }
    Ok(hs)
}

async fn user_json_for(state: &AppState, row: &UserRow) -> Result<Value, AppError> {
    let branch = match row.branch_id {
        Some(bid) => fetch_branch_by_id(state, bid).await?,
        None => None,
    };
    Ok(user_json(row, branch.as_ref()))
}

pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let email = payload
        .get("email")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::unprocessable("Format email tidak valid"))?;
    let password = payload
        .get("password")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty() && s.len() <= 200)
        .ok_or_else(|| AppError::unprocessable("Password wajib diisi"))?;
    let ip = client_ip(addr.ip(), &headers);
    let ip_headers = enforce_login_ip(&state, &ip).await?;
    let login_ident = format!("{ip}:{email}");
    let (allowed, remaining, reset) = rate_headers(&state, "login", &login_ident, 10, 300);
    let login_headers = header_pairs(10, remaining, reset);
    let mut merged = ip_headers.clone();
    merged.extend(login_headers.iter().cloned());
    if !allowed {
        let wait_minutes = ((reset + 59) / 60).max(1);
        let err = AppError::too_many(format!(
            "Terlalu banyak percobaan login. Tunggu {wait_minutes} menit sebelum mencoba lagi."
        ))
        .with_header("Retry-After", reset.to_string());
        return Err(err_with_headers(err, &merged));
    }

    let mut tx = state.pool.begin().await?;
    let user: Option<UserRow> = sqlx::query_as("SELECT * FROM users WHERE email = $1 FOR UPDATE")
        .bind(&email)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(mut user) = user else {
        let _ = tx.commit().await;
        let rem = remaining.min(5);
        let detail = if rem > 0 {
            format!("Email atau password salah. Sisa {rem} kali percobaan sebelum jeda 5 menit.")
        } else {
            "Email atau password salah.".to_string()
        };
        let err = AppError::new(StatusCode::UNAUTHORIZED, detail).with_header("WWW-Authenticate", "Bearer");
        return Err(err_with_headers(err, &merged));
    };
    if user.login_blocked {
        let _ = tx.commit().await;
        let err = AppError::forbidden(
            "Akun diblokir setelah terlalu banyak percobaan login. Hubungi Super Admin untuk membuka blokir.",
        );
        return Err(err_with_headers(err, &merged));
    }
    if !user.active {
        let _ = tx.commit().await;
        let err = AppError::forbidden(
            "Akun Anda tidak aktif atau diblokir. Hubungi Admin IT untuk membuka blokir.",
        );
        return Err(err_with_headers(err, &merged));
    }
    let now_dt = Utc::now();
    if let Some(locked) = user.login_locked_until {
        if locked > now_dt {
            let _ = tx.commit().await;
            let secs = (locked - now_dt).num_seconds().max(1);
            let wait_minutes = ((secs + 59) / 60).max(1);
            let err = AppError::too_many(format!(
                "Terlalu banyak percobaan login. Tunggu {wait_minutes} menit lagi sebelum mencoba kembali."
            ))
            .with_header("Retry-After", secs.to_string());
            return Err(err_with_headers(err, &merged));
        }
        user.login_locked_until = None;
    }

    if !verify_password(password, &user.password_hash) {
        user.login_failed_attempts += 1;
        let failures = user.login_failed_attempts;
        let mut cooldown_minutes: i64 = 0;
        if failures == 5 {
            cooldown_minutes = 5;
            user.login_locked_until = Some(now_dt + COOLDOWN_5);
        } else if failures == 8 {
            cooldown_minutes = 10;
            user.login_locked_until = Some(now_dt + COOLDOWN_10);
        }
        if failures >= 9 {
            user.login_blocked = true;
            user.login_locked_until = None;
        }
        sqlx::query(
            "UPDATE users SET login_failed_attempts = $2, login_locked_until = $3, login_blocked = $4, updated_at = NOW() WHERE id = $1",
        )
        .bind(user.id)
        .bind(user.login_failed_attempts)
        .bind(user.login_locked_until)
        .bind(user.login_blocked)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if user.login_blocked {
            let _ = record_activity(
                &state,
                None,
                Some("Sistem"),
                user.branch_id,
                "auth.account_blocked",
                "user",
                Some(user.id.to_string()),
                &format!("Akun {email} diblokir setelah terlalu banyak percobaan login"),
                json!({ "failed_attempts": failures }),
            )
            .await;
            let err = AppError::forbidden(
                "Akun diblokir setelah terlalu banyak percobaan login. Hubungi Super Admin untuk membuka blokir.",
            );
            return Err(err_with_headers(err, &merged));
        }
        if cooldown_minutes > 0 {
            let secs = cooldown_minutes * 60;
            let err = AppError::too_many(format!(
                "Terlalu banyak percobaan login. Tunggu {cooldown_minutes} menit sebelum mencoba lagi."
            ))
            .with_header("Retry-After", secs.to_string());
            return Err(err_with_headers(err, &merged));
        }
        let detail = if failures < 5 {
            format!(
                "Email atau password salah. Sisa {} kali percobaan sebelum jeda 5 menit.",
                5 - failures
            )
        } else {
            format!(
                "Email atau password salah. Sisa {} kali percobaan sebelum jeda 10 menit.",
                8 - failures
            )
        };
        let err = AppError::new(StatusCode::UNAUTHORIZED, detail).with_header("WWW-Authenticate", "Bearer");
        return Err(err_with_headers(err, &merged));
    }

    user.login_failed_attempts = 0;
    user.login_locked_until = None;
    sqlx::query(
        "UPDATE users SET login_failed_attempts = 0, login_locked_until = NULL, updated_at = NOW() WHERE id = $1",
    )
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let branch = match user.branch_id {
        Some(bid) => fetch_branch_by_id(&state, bid).await?,
        None => None,
    };
    let current = crate::auth::build_local_user(user.clone(), branch);
    record_activity(
        &state,
        Some(&current),
        None,
        user.branch_id,
        "auth.login",
        "auth",
        Some(user.id.to_string()),
        &format!("{} berhasil masuk", user.name),
        json!({}),
    )
    .await?;
    let token = create_access_token(
        user.id,
        &user.role,
        user.branch_id,
        user.counter_id,
        Some(&user.name),
        Some(&user.email),
        "local",
        &state.config,
    )?;
    let body = json!({
        "access_token": token,
        "token_type": "bearer",
        "user": user_json(&user, current.branch.as_ref()),
    });
    Ok(apply_headers(json_ok(body), &merged))
}

fn map_monitor_role(ext_role: &str) -> &'static str {
    match ext_role.trim().to_lowercase().as_str() {
        "superadmin" => "superadmin",
        "admin" | "headstore" | "checker" | "finance" => "admin",
        _ => "staff",
    }
}

fn branch_aliases(code: &str) -> &'static [&'static str] {
    match code {
        "PST" => &["PUSAT"],
        "PETOJO" => &["14"],
        "CIKINI" => &["15"],
        "BANJARMASIN" => &["127"],
        "MELAWAI-BLOK-M" => &["BR-6"],
        "CENGKARENG" => &["17"],
        _ => &[],
    }
}

pub async fn staff_login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let username = payload
        .get("username")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 255)
        .ok_or_else(|| AppError::unprocessable("Username wajib diisi"))?;
    let pin = payload
        .get("pin")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .ok_or_else(|| AppError::unprocessable("PIN wajib diisi"))?;
    let requested_branch = payload
        .get("branch")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() >= 2 && s.len() <= 40);
    let ip = client_ip(addr.ip(), &headers);
    let ip_headers = enforce_login_ip(&state, &ip).await?;
    let verified = match verify_monitor_cs_staff(&state, &username, pin, requested_branch.as_deref()).await {
        Ok(v) => v,
        Err(err) => {
            let status = StatusCode::from_u16(err.status_code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            let mut e = AppError::new(status, err.detail);
            for (k, v) in ip_headers.clone().into_iter().chain(err.headers.into_iter()) {
                e = e.with_header(&k, v);
            }
            return Err(e);
        }
    };
    let staff = verified.get("staff").cloned().unwrap_or_else(|| json!({}));
    let ext_branch = verified.get("branch").filter(|v| v.is_object()).cloned();
    let staff_id = staff
        .get("id")
        .map(|v| match v {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default();
    let mut staff_name = staff
        .get("name")
        .and_then(|v| v.as_str())
        .or_else(|| staff.get("username").and_then(|v| v.as_str()))
        .unwrap_or("Petugas CS")
        .trim()
        .chars()
        .take(120)
        .collect::<String>();
    let raw_username = staff
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or(&username)
        .trim()
        .to_lowercase();
    let role = map_monitor_role(staff.get("role").and_then(|v| v.as_str()).unwrap_or("cs"));
    let user_uuid = if !staff_id.is_empty() {
        Uuid::parse_str(&staff_id).unwrap_or_else(|_| uuid5(Uuid::NAMESPACE_DNS, &format!("monitor-cs:{}", if staff_id.is_empty() { raw_username.as_str() } else { staff_id.as_str() })))
    } else {
        uuid5(Uuid::NAMESPACE_DNS, &format!("monitor-cs:{raw_username}"))
    };

    let mut branch: Option<BranchRow> = None;
    if role != "superadmin" {
        let mut candidates: Vec<String> = Vec::new();
        let ext_code = ext_branch
            .as_ref()
            .and_then(|b| b.get("code"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty());
        if let Some(code) = &ext_code {
            candidates.push(code.clone());
            for alias in branch_aliases(code) {
                candidates.push(alias.to_uppercase());
            }
        }
        if let Some(req) = &requested_branch {
            candidates.push(req.trim().to_uppercase());
        }
        for code in candidates {
            let found: Option<BranchRow> = sqlx::query_as("SELECT * FROM branches WHERE code = $1")
                .bind(&code)
                .fetch_optional(&state.pool)
                .await?;
            if let Some(b) = found {
                branch = Some(b);
                break;
            }
        }
        if branch.is_none() {
            if let Some(code_raw) = ext_code {
                let code: String = code_raw.chars().take(24).collect();
                let name: String = ext_branch
                    .as_ref()
                    .and_then(|b| b.get("name"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| code.clone())
                    .chars()
                    .take(120)
                    .collect();
                let (karat, buyback) = infer_branch_gold_regions(Some(&code), Some(&name));
                let id = Uuid::new_v4();
                let inserted: BranchRow = sqlx::query_as(
                    "INSERT INTO branches (id, code, name, gold_karat_region, gold_buyback_region, active, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,TRUE,$6,$7) RETURNING *",
                )
                .bind(id)
                .bind(&code)
                .bind(&name)
                .bind(&karat)
                .bind(&buyback)
                .bind(now())
                .bind(now())
                .fetch_one(&state.pool)
                .await?;
                ensure_standard_services(&state, inserted.id).await?;
                branch = Some(inserted);
            }
        }
        let Some(b) = branch.clone() else {
            return Err(err_with_headers(
                AppError::forbidden("Cabang petugas tidak ditemukan di sistem antrian."),
                &ip_headers,
            ));
        };
        if !b.active {
            return Err(err_with_headers(
                AppError::forbidden("Cabang petugas sedang nonaktif."),
                &ip_headers,
            ));
        }
        if role == "admin" && staff_name.to_uppercase().starts_with("HEAD STORE")
            || role == "admin" && staff_name.to_uppercase().starts_with("ADMIN ")
        {
            if let Ok((_, _, rows)) = get_staff_directory_entries(&state, false, 30).await {
                let head_matches: Vec<String> = rows
                    .iter()
                    .filter(|r| {
                        branch_label_matches(&b.name, &r.branch_label)
                            && r.position.to_lowercase().contains("head store")
                    })
                    .map(|r| r.name.clone())
                    .collect();
                if head_matches.len() == 1 {
                    staff_name = head_matches[0].chars().take(120).collect();
                }
            }
        }
    }
    let safe_username: String = {
        let mapped: String = raw_username
            .chars()
            .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '+' | '-') { c } else { '.' })
            .collect();
        let trimmed = mapped.trim_matches('.').to_string();
        if trimmed.is_empty() { format!("mcs-{user_uuid}") } else { trimmed }
    };
    let synthetic_email = if raw_username.contains('@') {
        raw_username.clone()
    } else {
        format!("{safe_username}@monitor-cs.local")
    };
    let mut resolved_counter_id = None;
    if role == "staff" {
        resolved_counter_id = find_monitor_cs_counter_for_staff(&state, &staff_id, branch.as_ref().map(|b| b.id)).await?;
    }
    let now_dt = now();
    let user_row = UserRow {
        id: user_uuid,
        branch_id: branch.as_ref().map(|b| b.id),
        name: staff_name.clone(),
        email: synthetic_email.clone(),
        password_hash: String::new(),
        role: role.to_string(),
        counter_id: resolved_counter_id,
        active: true,
        password_change_count: 0,
        login_failed_attempts: 0,
        login_locked_until: None,
        login_blocked: false,
        created_at: now_dt,
        updated_at: now_dt,
    };
    let current = CurrentUser {
        id: user_row.id,
        branch_id: user_row.branch_id,
        counter_id: user_row.counter_id,
        name: user_row.name.clone(),
        email: user_row.email.clone(),
        role: user_row.role.clone(),
        active: true,
        password_change_count: 0,
        login_blocked: false,
        source: "monitor_cs".to_string(),
        branch: branch.clone(),
    };
    record_activity(
        &state,
        Some(&current),
        None,
        user_row.branch_id,
        "auth.staff_login",
        "auth",
        Some(user_row.id.to_string()),
        &format!("{} masuk via Monitor-CS", user_row.name),
        json!({
            "role": staff.get("role").and_then(|v| v.as_str()).unwrap_or("cs"),
            "demo": staff.get("demo").and_then(|v| v.as_bool()).unwrap_or(false),
        }),
    )
    .await?;
    let token = create_access_token(
        user_row.id,
        &user_row.role,
        user_row.branch_id,
        user_row.counter_id,
        Some(&user_row.name),
        Some(&user_row.email),
        "monitor_cs",
        &state.config,
    )?;
    let body = json!({
        "access_token": token,
        "token_type": "bearer",
        "user": user_json(&user_row, branch.as_ref()),
    });
    Ok(apply_headers(json_ok(body), &ip_headers))
}

pub async fn me(State(state): State<AppState>, AuthUser(user): AuthUser) -> Result<Response, AppError> {
    let row = load_user_row(&state, user.id).await?;
    if let Some(row) = row.filter(|_| user.source != "monitor_cs") {
        return Ok(json_ok(user_json_for(&state, &row).await?));
    }
    let row = UserRow {
        id: user.id,
        branch_id: user.branch_id,
        name: user.name.clone(),
        email: user.email.clone(),
        password_hash: String::new(),
        role: user.role.clone(),
        counter_id: user.counter_id,
        active: user.active,
        password_change_count: user.password_change_count,
        login_failed_attempts: 0,
        login_locked_until: None,
        login_blocked: user.login_blocked,
        created_at: now(),
        updated_at: now(),
    };
    Ok(json_ok(user_json(&row, user.branch.as_ref())))
}

pub async fn change_password(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(payload): ApiJson,
) -> Result<Response, AppError> {
    let current_password = payload
        .get("current_password")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty() && s.len() <= 200)
        .ok_or_else(|| AppError::unprocessable("Password saat ini wajib diisi"))?;
    let new_password = payload
        .get("new_password")
        .and_then(|v| v.as_str())
        .filter(|s| s.len() >= 8 && s.len() <= 200)
        .ok_or_else(|| AppError::unprocessable("Password baru minimal 8 karakter"))?;
    let row = load_user_row(&state, user.id)
        .await?
        .ok_or_else(|| AppError::forbidden("Ubah PIN petugas dilakukan di sistem Monitor-CS."))?;
    if user.source == "monitor_cs" || row.password_hash.is_empty() {
        return Err(AppError::forbidden("Ubah PIN petugas dilakukan di sistem Monitor-CS."));
    }
    if row.password_change_count >= 3 {
        return Err(AppError::forbidden(
            "Batas maksimal 3 kali ubah password sudah tercapai. Hubungi Admin IT untuk mengubah password.",
        ));
    }
    if !verify_password(current_password, &row.password_hash) {
        return Err(AppError::bad_request("Password saat ini salah."));
    }
    if current_password == new_password {
        return Err(AppError::bad_request("Password baru harus berbeda dari password saat ini."));
    }
    let new_hash = hash_password(new_password)?;
    let new_count = row.password_change_count + 1;
    sqlx::query("UPDATE users SET password_hash = $2, password_change_count = $3, updated_at = NOW() WHERE id = $1")
        .bind(row.id)
        .bind(&new_hash)
        .bind(new_count)
        .execute(&state.pool)
        .await?;
    record_activity(
        &state,
        Some(&user),
        None,
        user.branch_id,
        "auth.password_changed",
        "auth",
        Some(row.id.to_string()),
        &format!("{} mengubah password ({new_count}/3)", row.name),
        json!({}),
    )
    .await?;
    let updated = load_user_row(&state, row.id).await?.unwrap_or(row);
    Ok(json_ok(user_json_for(&state, &updated).await?))
}

pub fn _unused() -> Duration {
    Duration::from_secs(1)
}
