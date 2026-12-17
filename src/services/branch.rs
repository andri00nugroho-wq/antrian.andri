use uuid::Uuid;

use crate::{
    error::AppError,
    models::BranchRow,
    state::AppState,
};

pub const DEFAULT_BRANCH_CODE: &str = "PUSAT";

pub fn default_branch_id() -> Uuid {
    Uuid::parse_str("00000000-0000-0000-0000-000000000001").expect("uuid")
}

pub const STANDARD_SERVICES: [(&str, &str, i32, i32); 4] = [
    ("C", "BELI", 12, 1),
    ("A", "JUAL", 10, 2),
    ("B", "CEK BARANG", 8, 3),
    ("D", "TANYA HARGA", 6, 4),
];

pub fn standard_service_names() -> std::collections::HashMap<&'static str, &'static str> {
    STANDARD_SERVICES.iter().map(|(c, n, _, _)| (*c, *n)).collect()
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ResolvedWaConfig {
    pub enabled: bool,
    pub api_base_url: String,
    pub auth_token: String,
    pub wa_number: String,
    pub phone_number_id: String,
    pub webhook_secret: String,
}

pub async fn fetch_branch_by_id(state: &AppState, id: Uuid) -> Result<Option<BranchRow>, AppError> {
    let row = sqlx::query_as::<_, BranchRow>("SELECT * FROM branches WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    Ok(row)
}

pub async fn get_branch_by_id(state: &AppState, branch_id: Uuid) -> Result<BranchRow, AppError> {
    fetch_branch_by_id(state, branch_id)
        .await?
        .ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))
}

pub async fn get_branch(
    state: &AppState,
    code: Option<&str>,
    active_only: bool,
) -> Result<BranchRow, AppError> {
    let cleaned = code.map(|c| c.trim().to_uppercase()).filter(|c| !c.is_empty());
    let branch = if let Some(code) = &cleaned {
        let sql = if active_only {
            "SELECT * FROM branches WHERE code = $1 AND active = TRUE"
        } else {
            "SELECT * FROM branches WHERE code = $1"
        };
        sqlx::query_as::<_, BranchRow>(sql)
            .bind(code)
            .fetch_optional(&state.pool)
            .await?
    } else {
        let sql = if active_only {
            "SELECT * FROM branches WHERE code = $1 AND active = TRUE"
        } else {
            "SELECT * FROM branches WHERE code = $1"
        };
        let mut found = sqlx::query_as::<_, BranchRow>(sql)
            .bind(DEFAULT_BRANCH_CODE)
            .fetch_optional(&state.pool)
            .await?;
        if found.is_none() {
            found = sqlx::query_as::<_, BranchRow>(
                "SELECT * FROM branches WHERE active = TRUE ORDER BY created_at, code LIMIT 1",
            )
            .fetch_optional(&state.pool)
            .await?;
        }
        found
    };
    branch.ok_or_else(|| AppError::not_found("Cabang tidak ditemukan"))
}

pub async fn ensure_default_branch(state: &AppState) -> Result<BranchRow, AppError> {
    let default_id = default_branch_id();
    if let Some(branch) = fetch_branch_by_id(state, default_id).await? {
        return Ok(branch);
    }
    let existing: Option<BranchRow> = sqlx::query_as("SELECT * FROM branches WHERE code = $1")
        .bind(DEFAULT_BRANCH_CODE)
        .fetch_optional(&state.pool)
        .await?;
    if let Some(branch) = existing {
        return Ok(branch);
    }
    sqlx::query("INSERT INTO branches (id, code, name, active, region, province) VALUES ($1,$2,$3,TRUE,'jawa','')")
        .bind(default_id)
        .bind(DEFAULT_BRANCH_CODE)
        .bind("Cabang Pusat")
        .execute(&state.pool)
        .await?;
    get_branch_by_id(state, default_id).await
}

pub async fn ensure_standard_services(state: &AppState, branch_id: Uuid) -> Result<(), AppError> {
    for (code, name, duration, order) in STANDARD_SERVICES {
        let existing: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM services WHERE branch_id = $1 AND code = $2")
                .bind(branch_id)
                .bind(code)
                .fetch_optional(&state.pool)
                .await?;
        if let Some(id) = existing {
            sqlx::query("UPDATE services SET name = $1, sort_order = $2 WHERE id = $3")
                .bind(name)
                .bind(order)
                .bind(id)
                .execute(&state.pool)
                .await?;
        } else {
            sqlx::query(
                "INSERT INTO services (id, branch_id, code, name, avg_duration_minutes, active, sort_order) VALUES ($1,$2,$3,$4,$5,TRUE,$6)",
            )
            .bind(Uuid::new_v4())
            .bind(branch_id)
            .bind(code)
            .bind(name)
            .bind(duration)
            .bind(order)
            .execute(&state.pool)
            .await?;
        }
    }
    sqlx::query("UPDATE services SET active = FALSE WHERE branch_id = $1 AND code NOT IN ('C','A','B','D')")
        .bind(branch_id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

pub async fn ensure_standard_counters(state: &AppState, branch_id: Uuid) -> Result<(), AppError> {
    for (code, index) in [("A", 1), ("B", 2), ("C", 3)] {
        let service_id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM services WHERE branch_id = $1 AND code = $2")
                .bind(branch_id)
                .bind(code)
                .fetch_optional(&state.pool)
                .await?;
        let Some(service_id) = service_id else { continue };
        let name = format!("Counter {index}");
        let existing: Option<(Uuid, bool)> =
            sqlx::query_as("SELECT id, active FROM counters WHERE branch_id = $1 AND name = $2")
                .bind(branch_id)
                .bind(&name)
                .fetch_optional(&state.pool)
                .await?;
        match existing {
            None => {
                sqlx::query(
                    "INSERT INTO counters (id, branch_id, name, service_id, active, paused) VALUES ($1,$2,$3,$4,TRUE,FALSE)",
                )
                .bind(Uuid::new_v4())
                .bind(branch_id)
                .bind(&name)
                .bind(service_id)
                .execute(&state.pool)
                .await?;
            }
            Some((id, active)) => {
                if !active {
                    sqlx::query("UPDATE counters SET active = TRUE WHERE id = $1")
                        .bind(id)
                        .execute(&state.pool)
                        .await?;
                }
            }
        }
    }
    Ok(())
}

pub fn resolve_branch_wa_config(
    config: &crate::config::Config,
    branch: &BranchRow,
) -> Option<ResolvedWaConfig> {
    if !branch.active {
        return None;
    }
    if config.dial_api_enabled
        && !config.dial_client_sid.is_empty()
        && !config.dial_api_key.is_empty()
        && !config.dial_api_password.is_empty()
    {
        return Some(ResolvedWaConfig {
            enabled: true,
            api_base_url: config.dial_api_url.clone(),
            auth_token: config.dial_api_key.clone(),
            wa_number: String::new(),
            phone_number_id: config.dial_client_sid.clone(),
            webhook_secret: config.dial_id_webhook_secret.clone(),
        });
    }
    if config.tiket_workers_enabled && !config.tiket_workers_api_url.trim().is_empty() {
        return Some(ResolvedWaConfig {
            enabled: true,
            api_base_url: config.tiket_workers_api_url.trim().to_string(),
            auth_token: String::new(),
            wa_number: String::new(),
            phone_number_id: "tiket-workers".to_string(),
            webhook_secret: String::new(),
        });
    }
    None
}
