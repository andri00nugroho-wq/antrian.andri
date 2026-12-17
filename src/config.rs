#![allow(dead_code)]

use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub app_name: String,
    pub environment: String,
    pub database_url: String,
    pub redis_url: String,
    pub secret_key: String,
    pub cors_origins: Vec<String>,
    pub access_token_minutes: i64,
    pub admin_email: String,
    pub admin_password: String,
    pub bind_addr: String,
    pub http_port: u16,
    pub https_port: u16,
    pub site_address: String,
    pub tracking_hosts: String,

    pub dial_api_enabled: bool,
    pub dial_api_url: String,
    pub dial_api_key: String,
    pub dial_api_password: String,
    pub dial_client_sid: String,
    pub dial_id_webhook_secret: String,
    pub tiket_workers_enabled: bool,
    pub tiket_workers_api_url: String,
    pub tiket_workers_api_key: String,
    pub shortener_enabled: bool,
    pub shortener_api_url: String,
    pub shortener_api_key: String,
    pub monitor_cs_enabled: bool,
    pub monitor_cs_poll_enabled: bool,
    pub monitor_cs_api_base_url: String,
    pub monitor_cs_api_key: String,
    pub rei_branch_api_url: String,
    pub rei_branch_api_key: String,
    pub crm_api_enabled: bool,
    pub crm_api_base_url: String,
    pub crm_api_key: String,
    pub crm_customer_sync_interval_seconds: i64,
    pub public_base_url: String,
    pub tracking_base_url: String,
    pub business_timezone: String,
    pub media_dir: String,
    pub media_max_bytes: usize,
    pub s3_endpoint: String,
    pub s3_bucket: String,
    pub s3_access_key_id: String,
    pub s3_secret_access_key: String,
    pub s3_region: String,
    pub s3_prefix: String,
    pub s3_presign_ttl_seconds: i64,
    pub employee_api_url: String,
    pub employee_api_key: String,
    pub employee_hmac_secret: String,
    pub lm_rei_sheet_url: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let _ = dotenvy::dotenv();
        let get = |k: &str| env::var(k).ok();
        let get_first = |keys: &[&str]| keys.iter().find_map(|k| env::var(k).ok());
        let bool_env = |k: &str, default: bool| -> Result<bool, String> {
            match get(k) {
                Some(v) => match v.trim().to_ascii_lowercase().as_str() {
                    "1" | "true" | "yes" | "on" => Ok(true),
                    "0" | "false" | "no" | "off" | "" => Ok(false),
                    _ => Err(format!("Nilai boolean tidak valid untuk {k}: {v}")),
                },
                None => Ok(default),
            }
        };
        let int_env = |k: &str, default: i64| -> Result<i64, String> {
            match get(k) {
                Some(v) if !v.trim().is_empty() => v
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| format!("Nilai angka tidak valid untuk {k}")),
                _ => Ok(default),
            }
        };

        let mut database_url = get("DATABASE_URL")
            .ok_or_else(|| "DATABASE_URL wajib diisi di .env atau environment".to_string())?;
        if database_url.starts_with("postgresql://") {
            database_url = database_url.replacen("postgresql://", "postgresql+asyncpg://", 1);
        }
        // sqlx uses postgres:// or postgresql:// without driver suffix.
        if database_url.starts_with("postgresql+asyncpg://") {
            database_url = database_url.replacen("postgresql+asyncpg://", "postgresql://", 1);
        }
        if database_url.starts_with("postgresql+psycopg://") {
            database_url = database_url.replacen("postgresql+psycopg://", "postgresql://", 1);
        }

        let secret_key = get("SECRET_KEY")
            .unwrap_or_else(|| "dev-secret-key-minimal-32-karakter-ganti-di-prod".to_string());
        if secret_key.len() < 32 {
            return Err("SECRET_KEY minimal 32 karakter".to_string());
        }

        let environment = get("ENVIRONMENT").unwrap_or_else(|| "development".to_string());
        let admin_email = get("ADMIN_EMAIL").unwrap_or_default().trim().to_string();
        let admin_password = get("ADMIN_PASSWORD").unwrap_or_default();
        if admin_email.is_empty() != admin_password.is_empty() {
            return Err("ADMIN_EMAIL dan ADMIN_PASSWORD harus diisi bersama".to_string());
        }
        if admin_password.len() < 10 && !admin_password.is_empty() {
            return Err("ADMIN_PASSWORD minimal 10 karakter".to_string());
        }

        let mut dial_id_webhook_secret = get_first(&["DIAL_WEBHOOK_SECRET", "DIAL_ID_WEBHOOK_SECRET"]).unwrap_or_default();
        if dial_id_webhook_secret.is_empty() {
            dial_id_webhook_secret = get("dial_id_webhook_secret").unwrap_or_default();
        }
        if !dial_id_webhook_secret.is_empty() && dial_id_webhook_secret.len() < 32 {
            return Err("DIAL_WEBHOOK_SECRET minimal 32 karakter".to_string());
        }

        let dial_api_enabled = bool_env("DIAL_API_ENABLED", false)?;
        let dial_api_url = get("DIAL_API_URL")
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "https://api.dial.id/waba/v2/message".to_string());
        let dial_api_key = get("DIAL_API_KEY").unwrap_or_default();
        let dial_api_password = get("DIAL_API_PASSWORD").unwrap_or_default();
        let dial_client_sid = get("DIAL_CLIENT_SID").unwrap_or_default();
        if dial_api_enabled {
            let mut missing = Vec::new();
            if dial_api_url.is_empty() { missing.push("DIAL_API_URL"); }
            if dial_api_key.is_empty() { missing.push("DIAL_API_KEY"); }
            if dial_api_password.is_empty() { missing.push("DIAL_API_PASSWORD"); }
            if dial_client_sid.is_empty() { missing.push("DIAL_CLIENT_SID"); }
            if !missing.is_empty() {
                return Err(format!("Konfigurasi Dial.id API belum lengkap: {}", missing.join(", ")));
            }
            if environment == "production" && !dial_api_url.starts_with("https://") {
                return Err("DIAL_API_URL production harus menggunakan HTTPS".to_string());
            }
        }

        let shortener_enabled = bool_env("SHORTENER_ENABLED", false)?;
        let shortener_api_url = get("SHORTENER_API_URL")
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "https://worker.rajaemas.cloud/api/shorten".to_string());
        let shortener_api_key = get("SHORTENER_API_KEY").unwrap_or_default();
        if shortener_enabled {
            if shortener_api_url.is_empty() || shortener_api_key.is_empty() {
                return Err("SHORTENER_API_URL dan SHORTENER_API_KEY wajib diisi saat SHORTENER_ENABLED=true".to_string());
            }
            if environment == "production" && !shortener_api_url.starts_with("https://") {
                return Err("SHORTENER_API_URL production harus menggunakan HTTPS".to_string());
            }
        }

        let monitor_cs_enabled = bool_env("MONITOR_CS_ENABLED", false)?;
        let monitor_cs_poll_enabled = bool_env("MONITOR_CS_POLL_ENABLED", false)?;
        let monitor_cs_api_base_url = get("MONITOR_CS_API_BASE_URL")
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "https://monitor-cs.rajaemas.cloud/api/antrian/v1".to_string());
        let monitor_cs_api_key = get_first(&["MONITOR_CS_API_KEY", "RAJAEMAS_ANTRIAN_KEY"])
            .or_else(|| get("monitor_cs_api_key"))
            .unwrap_or_default();
        if monitor_cs_enabled {
            if monitor_cs_api_base_url.is_empty() || monitor_cs_api_key.is_empty() {
                return Err("MONITOR_CS_API_BASE_URL dan MONITOR_CS_API_KEY wajib diisi saat MONITOR_CS_ENABLED=true".to_string());
            }
            if environment == "production" && !monitor_cs_api_base_url.starts_with("https://") {
                return Err("MONITOR_CS_API_BASE_URL production harus menggunakan HTTPS".to_string());
            }
        }

        let public_base_url = get("PUBLIC_BASE_URL")
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "http://localhost:3000".to_string());
        if environment == "production"
            && !public_base_url.starts_with("https://")
            && !public_base_url.starts_with("http://localhost")
            && !public_base_url.starts_with("http://127.0.0.1")
        {
            return Err("PUBLIC_BASE_URL production harus menggunakan HTTPS".to_string());
        }
        let tracking_base_url = get("TRACKING_BASE_URL")
            .or_else(|| get("NEXT_PUBLIC_TRACKING_BASE_URL"))
            .unwrap_or_default();

        let media_max_bytes = int_env("MEDIA_MAX_BYTES", 104_857_600)? as usize;
        if !(1_048_576..=524_288_000).contains(&media_max_bytes) {
            return Err("MEDIA_MAX_BYTES harus antara 1 MB dan 500 MB".to_string());
        }

        let crm_api_base_url = get_first(&["CRM_API_BASE_URL", "IONBIT_API_BASE_URL"]).unwrap_or_default();
        let crm_api_key = get_first(&["CRM_API_KEY", "IONBIT_API_KEY"]).unwrap_or_default();

        Ok(Self {
            app_name: get("APP_NAME").unwrap_or_else(|| "Sistem Antrian".to_string()),
            environment,
            database_url,
            secret_key,
            redis_url: get("REDIS_URL").unwrap_or_else(|| "redis://localhost:6379/0".to_string()),
            cors_origins: get("CORS_ORIGINS")
                .unwrap_or_else(|| "http://localhost:3000".to_string())
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            access_token_minutes: int_env("ACCESS_TOKEN_MINUTES", 480)?,
            admin_email,
            admin_password,
            bind_addr: get("BIND_ADDR").unwrap_or_else(|| "0.0.0.0:8080".to_string()),
            http_port: int_env("HTTP_PORT", 80)? as u16,
            https_port: int_env("HTTPS_PORT", 443)? as u16,
            site_address: get("SITE_ADDRESS").unwrap_or_default(),
            tracking_hosts: get("TRACKING_HOSTS").unwrap_or_default(),
            dial_api_enabled,
            dial_api_url,
            dial_api_key,
            dial_api_password,
            dial_client_sid,
            dial_id_webhook_secret,
            tiket_workers_enabled: bool_env("TIKET_WORKERS_ENABLED", false)?,
            tiket_workers_api_url: get("TIKET_WORKERS_API_URL")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "http://host.docker.internal:8000".to_string()),
            tiket_workers_api_key: get("TIKET_WORKERS_API_KEY").unwrap_or_default(),
            shortener_enabled,
            shortener_api_url,
            shortener_api_key,
            monitor_cs_enabled,
            monitor_cs_poll_enabled,
            monitor_cs_api_base_url: monitor_cs_api_base_url.trim_end_matches('/').to_string(),
            monitor_cs_api_key,
            rei_branch_api_url: get("REI_BRANCH_API_URL")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "https://rei-api.rajaemas.dev/api/branches.php".to_string()),
            rei_branch_api_key: get("REI_BRANCH_API_KEY").unwrap_or_default(),
            crm_api_enabled: bool_env("CRM_API_ENABLED", true)?,
            crm_api_base_url,
            crm_api_key,
            crm_customer_sync_interval_seconds: int_env("CRM_CUSTOMER_SYNC_INTERVAL_SECONDS", 180)?,
            public_base_url,
            tracking_base_url,
            business_timezone: get("BUSINESS_TIMEZONE")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "Asia/Jakarta".to_string()),
            media_dir: get("MEDIA_DIR").unwrap_or_default(),
            media_max_bytes,
            s3_endpoint: get("S3_ENDPOINT").unwrap_or_default(),
            s3_bucket: get("S3_BUCKET").unwrap_or_default(),
            s3_access_key_id: get("S3_ACCESS_KEY_ID").unwrap_or_default(),
            s3_secret_access_key: get("S3_SECRET_ACCESS_KEY").unwrap_or_default(),
            s3_region: get("S3_REGION")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "us-east-1".to_string()),
            s3_prefix: get("S3_PREFIX")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "antrian/media".to_string()),
            s3_presign_ttl_seconds: int_env("S3_PRESIGN_TTL_SECONDS", 3600)?,
            employee_api_url: get("EMPLOYEE_API_URL")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "https://api-rei-a.vercel.app/api/v1/employees".to_string()),
            employee_api_key: get("EMPLOYEE_API_KEY").unwrap_or_default(),
            employee_hmac_secret: get("EMPLOYEE_HMAC_SECRET").unwrap_or_default(),
            lm_rei_sheet_url: get("LM_REI_SHEET_URL")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| {
                    "https://docs.google.com/spreadsheets/d/1WjX2xhlD7WjdtNHKHoDzGivDxYa4x6chJ5XF_GnTywc/export?format=csv&gid=0".to_string()
                }),
        })
    }

    pub fn effective_tracking_base_url(&self) -> String {
        let base = if self.tracking_base_url.trim().is_empty() {
            self.public_base_url.trim()
        } else {
            self.tracking_base_url.trim()
        };
        base.trim_end_matches('/').to_string()
    }

    pub fn s3_enabled(&self) -> bool {
        !self.s3_endpoint.trim().is_empty()
            && !self.s3_bucket.trim().is_empty()
            && !self.s3_access_key_id.trim().is_empty()
            && !self.s3_secret_access_key.trim().is_empty()
    }

    pub fn is_production(&self) -> bool {
        self.environment == "production"
    }

    pub fn media_directory(&self) -> std::path::PathBuf {
        if !self.media_dir.trim().is_empty() {
            std::path::PathBuf::from(self.media_dir.trim())
        } else {
            std::path::PathBuf::from("var/media")
        }
    }
}
