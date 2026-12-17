use std::time::{Duration as StdDuration, Instant};

use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{error::AppError, state::AppState};

pub const SETTINGS_CACHE_TTL_SECONDS: u64 = 30;

pub fn default_settings() -> Map<String, Value> {
    let value = json!({
        "business_name": "Sistem Antrian Emas",
        "business_address": "",
        "opening_time": "08:00",
        "closing_time": "17:00",
        "reminder_threshold": 2,
        "reminder_enabled": true,
        "tv_video_enabled": false,
        "tv_video_url": "",
        "tv_video_title": "Informasi Raja Emas Indonesia",
        "gold_prices_enabled": true,
        "wa_templates": {
            "services": "Halo {nama}! Silakan pilih layanan dengan membalas kode atau nomor:\n\n{daftar_layanan}",
            "expired": "Sesi pilihan layanan telah kedaluwarsa. Silakan scan QR terbaru di kiosk.",
            "ticket": "Nomor antrian: {nomor_antrian}\nNama customer: {nama}\nNomor HP: {hp}\nJenis transaksi: {layanan}\nLink live tracing nomor antrian: {link}",
            "called": "Nomor antrian *{nomor_antrian}*, giliran Anda!\nSilakan menuju {loket} sekarang.",
            "reminder": "Halo {nama}, tinggal {posisi} antrian lagi untuk nomor *{kode}*. Mohon bersiap.",
            "completed": "Nomor antrian *{nomor_antrian}* telah selesai dilayani.\nMohon berikan penilaian Anda melalui tautan berikut: {link_penilaian}",
            "survey": "Bagaimana pelayanan kami? Balas dengan angka 1 (sangat kurang) sampai 5 (sangat puas)."
        },
        "wa_meta_templates": {
            "ticket": "",
            "called": "",
            "reminder": "",
            "completed": ""
        }
    });
    value.as_object().cloned().unwrap_or_default()
}

pub fn template_keys() -> Vec<&'static str> {
    vec!["services", "expired", "ticket", "called", "reminder", "completed", "survey"]
}

pub async fn ensure_defaults(state: &AppState) -> Result<(), AppError> {
    let existing: Vec<String> = sqlx::query_scalar("SELECT key FROM settings")
        .fetch_all(&state.pool)
        .await?;
    for (key, value) in default_settings() {
        if !existing.contains(&key) {
            sqlx::query("INSERT INTO settings (key, value) VALUES ($1, $2) ON CONFLICT (key) DO NOTHING")
                .bind(&key)
                .bind(&value)
                .execute(&state.pool)
                .await?;
        }
    }
    Ok(())
}

pub async fn get_setting(
    state: &AppState,
    key: &str,
    default: Value,
    branch_id: Option<Uuid>,
) -> Result<Value, AppError> {
    if let Some(bid) = branch_id {
        let branch_value: Option<Value> = sqlx::query_scalar(
            "SELECT value FROM branch_settings WHERE branch_id = $1 AND key = $2",
        )
        .bind(bid)
        .bind(key)
        .fetch_optional(&state.pool)
        .await?;
        if let Some(v) = branch_value {
            if !v.is_null() {
                return Ok(v);
            }
        }
    }
    let value: Option<Value> = sqlx::query_scalar("SELECT value FROM settings WHERE key = $1")
        .bind(key)
        .fetch_optional(&state.pool)
        .await?;
    Ok(value.unwrap_or(default))
}

pub async fn get_settings_map(
    state: &AppState,
    branch_id: Option<Uuid>,
) -> Result<Map<String, Value>, AppError> {
    let now = Instant::now();
    if let Some(bid) = branch_id {
        if let Some((at, map)) = state.settings_cache.branches.lock().unwrap().get(&bid) {
            if now.duration_since(*at) < StdDuration::from_secs(SETTINGS_CACHE_TTL_SECONDS) {
                return Ok(map.clone());
            }
        }
    } else if let Some((at, map)) = state.settings_cache.global.lock().unwrap().as_ref() {
        if now.duration_since(*at) < StdDuration::from_secs(SETTINGS_CACHE_TTL_SECONDS) {
            return Ok(map.clone());
        }
    }

    let cached_global = state.settings_cache.global.lock().unwrap().as_ref().and_then(|(at, map)| {
        if now.duration_since(*at) < StdDuration::from_secs(SETTINGS_CACHE_TTL_SECONDS) {
            Some(map.clone())
        } else {
            None
        }
    });
    let mut base = match cached_global {
        Some(map) => map,
        None => {
            let mut map = default_settings();
            let rows: Vec<(String, Value)> = sqlx::query_as("SELECT key, value FROM settings")
                .fetch_all(&state.pool)
                .await?;
            for (k, v) in rows {
                map.insert(k, v);
            }
            *state.settings_cache.global.lock().unwrap() = Some((now, map.clone()));
            map
        }
    };
    if let Some(bid) = branch_id {
        let rows: Vec<(String, Value)> = sqlx::query_as(
            "SELECT key, value FROM branch_settings WHERE branch_id = $1",
        )
        .bind(bid)
        .fetch_all(&state.pool)
        .await?;
        for (k, v) in rows {
            base.insert(k, v);
        }
        state
            .settings_cache
            .branches
            .lock()
            .unwrap()
            .insert(bid, (now, base.clone()));
    }
    Ok(base)
}

pub async fn load_settings_by_branch(
    state: &AppState,
    branch_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Map<String, Value>>, AppError> {
    let mut base = default_settings();
    let rows: Vec<(String, Value)> = sqlx::query_as("SELECT key, value FROM settings")
        .fetch_all(&state.pool)
        .await?;
    for (k, v) in rows {
        base.insert(k, v);
    }
    *state.settings_cache.global.lock().unwrap() = Some((Instant::now(), base.clone()));
    let mut result = std::collections::HashMap::new();
    for bid in branch_ids {
        result.insert(*bid, base.clone());
    }
    if branch_ids.is_empty() {
        return Ok(result);
    }
    let branch_rows: Vec<(Uuid, String, Value)> = sqlx::query_as(
        "SELECT branch_id, key, value FROM branch_settings WHERE branch_id = ANY($1)",
    )
    .bind(branch_ids)
    .fetch_all(&state.pool)
    .await?;
    for (bid, k, v) in branch_rows {
        if let Some(map) = result.get_mut(&bid) {
            map.insert(k, v);
        }
    }
    let now = Instant::now();
    let mut cache = state.settings_cache.branches.lock().unwrap();
    for (bid, map) in &result {
        cache.insert(*bid, (now, map.clone()));
    }
    Ok(result)
}

pub async fn set_settings(
    state: &AppState,
    values: &Map<String, Value>,
    branch_id: Option<Uuid>,
) -> Result<(), AppError> {
    let allowed = default_settings();
    let mut unknown: Vec<&String> = values.keys().filter(|k| !allowed.contains_key(*k)).collect();
    if !unknown.is_empty() {
        unknown.sort();
        let names: Vec<String> = unknown.iter().map(|s| s.to_string()).collect();
        return Err(AppError::unprocessable(format!("Pengaturan tidak dikenal: {}", names.join(", "))));
    }
    for (key, value) in values {
        if let Some(bid) = branch_id {
            sqlx::query(
                "INSERT INTO branch_settings (branch_id, key, value) VALUES ($1,$2,$3)
                 ON CONFLICT (branch_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            )
            .bind(bid)
            .bind(key)
            .bind(value)
            .execute(&state.pool)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES ($1,$2)
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            )
            .bind(key)
            .bind(value)
            .execute(&state.pool)
            .await?;
        }
    }
    state.settings_cache.invalidate(branch_id);
    Ok(())
}

pub async fn delete_branch_settings(
    state: &AppState,
    branch_id: Uuid,
    keys: &[&str],
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM branch_settings WHERE branch_id = $1 AND key = ANY($2)")
        .bind(branch_id)
        .bind(keys)
        .execute(&state.pool)
        .await?;
    state.settings_cache.invalidate(Some(branch_id));
    Ok(())
}

pub fn render(template: &str, values: &[(&str, String)]) -> String {
    crate::util::render_template(template, values)
}

pub fn template_str<'a>(settings: &'a Map<String, Value>, group: &str, key: &str) -> String {
    settings
        .get(group)
        .and_then(|v| v.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}
