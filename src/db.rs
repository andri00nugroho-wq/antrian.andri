use uuid::Uuid;

use crate::{
    auth::hash_password,
    error::AppError,
    models::{BranchRow, UserRow},
    services::{
        branch::{ensure_default_branch, ensure_standard_counters, ensure_standard_services},
        gold_price::{infer_branch_gold_regions, infer_region_and_province},
        settings::ensure_defaults,
    },
    state::AppState,
};

pub fn valid_email(value: &str) -> bool {
    let v = value.trim();
    let Some((local, domain)) = v.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !v.contains(' ')
        && v.matches('@').count() == 1
}

async fn upsert_user(
    state: &AppState,
    email: &str,
    password: &str,
    name: &str,
    role: &str,
    branch_id: Option<Uuid>,
    reset_password: bool,
) -> Result<(UserRow, &'static str), AppError> {
    let normalized = email.trim().to_lowercase();
    if !valid_email(&normalized) {
        return Err(AppError::unprocessable("Format email tidak valid"));
    }
    if password.len() < 8 {
        return Err(AppError::unprocessable("Password minimal 8 karakter"));
    }
    let existing = sqlx::query_as::<_, UserRow>("SELECT * FROM users WHERE email = $1")
        .bind(&normalized)
        .fetch_optional(&state.pool)
        .await?;
    if let Some(mut user) = existing {
        let hash = if reset_password {
            Some(hash_password(password)?)
        } else {
            None
        };
        sqlx::query(
            "UPDATE users SET role = $2, branch_id = $3, counter_id = CASE WHEN $2 <> 'staff' THEN NULL ELSE counter_id END,
                    active = TRUE, login_blocked = FALSE, login_failed_attempts = 0, login_locked_until = NULL,
                    password_hash = COALESCE($4, password_hash), updated_at = NOW() WHERE id = $1",
        )
        .bind(user.id)
        .bind(role)
        .bind(branch_id)
        .bind(hash)
        .execute(&state.pool)
        .await?;
        user.role = role.to_string();
        user.branch_id = branch_id;
        if role != "staff" {
            user.counter_id = None;
        }
        user.active = true;
        user.login_blocked = false;
        Ok((user, "updated"))
    } else {
        let hash = hash_password(password)?;
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, branch_id, name, email, password_hash, role, counter_id, active)
             VALUES ($1, $2, $3, $4, $5, $6, NULL, TRUE)",
        )
        .bind(id)
        .bind(branch_id)
        .bind(name.trim().chars().take(120).collect::<String>())
        .bind(&normalized)
        .bind(&hash)
        .bind(role)
        .execute(&state.pool)
        .await?;
        let row = sqlx::query_as::<_, UserRow>("SELECT * FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
        Ok((row, "created"))
    }
}

pub async fn run_seed(state: &AppState) -> Result<(), AppError> {
    let default_branch = ensure_default_branch(state).await?;
    ensure_defaults(state).await?;

    let branches = sqlx::query_as::<_, BranchRow>("SELECT * FROM branches")
        .fetch_all(&state.pool)
        .await?;
    for mut branch in branches {
        let mut changed = false;
        if branch.gold_karat_region == "jawa" && branch.gold_buyback_region == "jawa" {
            let (karat, buyback) = infer_branch_gold_regions(Some(&branch.code), Some(&branch.name));
            if (karat.as_str(), buyback.as_str()) != ("jawa", "jawa") {
                branch.gold_karat_region = karat;
                branch.gold_buyback_region = buyback;
                changed = true;
            }
        }
        if branch.province.trim().is_empty() {
            let (region, province) = infer_region_and_province(Some(&branch.code), Some(&branch.name));
            branch.region = region;
            branch.province = province;
            changed = true;
        }
        if changed {
            sqlx::query(
                "UPDATE branches SET gold_karat_region = $2, gold_buyback_region = $3, region = $4, province = $5 WHERE id = $1",
            )
            .bind(branch.id)
            .bind(&branch.gold_karat_region)
            .bind(&branch.gold_buyback_region)
            .bind(&branch.region)
            .bind(&branch.province)
            .execute(&state.pool)
            .await?;
        }
        ensure_standard_services(state, branch.id).await?;
        ensure_standard_counters(state, branch.id).await?;
    }

    let cfg = &state.config;
    if !cfg.admin_email.is_empty() {
        let (user, status) = upsert_user(
            state,
            &cfg.admin_email,
            &cfg.admin_password,
            "Superadmin",
            "superadmin",
            None,
            false,
        )
        .await?;
        tracing::info!("Superadmin {status}: {}", user.email);
    }
    let _ = default_branch;

    let admin_exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE role IN ('admin', 'superadmin') AND active = TRUE LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await?;
    if admin_exists.is_none() {
        tracing::warn!(
            "Belum ada akun ADMIN/SUPERADMIN aktif. Jalankan dengan ADMIN_EMAIL dan ADMIN_PASSWORD."
        );
    }
    tracing::info!("Seed database selesai.");
    Ok(())
}

pub async fn _unused() {}
