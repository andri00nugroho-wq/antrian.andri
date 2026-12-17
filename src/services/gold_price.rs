use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::{
    state::AppState,
    util::{business_today, d, now},
};

pub const GOLD_PRICE_API_URL: &str = "https://api-harga.rajaemasindonesia.co.id/harga";
const CACHE_TTL_SECS: i64 = 300;
const STALE_TTL_SECS: i64 = 7 * 86_400;

fn has_word(haystack: &str, words: &[&str]) -> bool {
    let bytes = haystack.as_bytes();
    for w in words {
        let w = w.to_uppercase();
        let mut start = 0;
        while let Some(pos) = haystack[start..].find(&w) {
            let idx = start + pos;
            let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
            let after = idx + w.len();
            let after_ok = after >= bytes.len() || !bytes[after].is_ascii_alphanumeric();
            if before_ok && after_ok {
                return true;
            }
            start = idx + 1;
        }
    }
    false
}

const REGION_GROUPS: [(&[&str], &str, &str); 32] = [
    (&["PUSAT", "PST", "HO", "HEAD OFFICE", "HRGA", "IT", "FINANCE"], "pusat", "DKI Jakarta"),
    (&["BATAM", "TANJUNG PINANG", "KEPRI"], "sumatera", "Kepulauan Riau"),
    (&["MEDAN", "BINJAI", "PEMATANG SIANTAR", "DELI SERDANG"], "sumatera", "Sumatera Utara"),
    (&["ACEH", "BANDA ACEH"], "sumatera", "Aceh"),
    (&["PADANG", "BUKITTINGGI"], "sumatera", "Sumatera Barat"),
    (&["PEKANBARU", "RIAU", "DUMAI"], "sumatera", "Riau"),
    (&["JAMBI"], "sumatera", "Jambi"),
    (&["PALEMBANG", "LUBUK", "SUMATERA SELATAN"], "sumatera", "Sumatera Selatan"),
    (&["BENGKULU"], "sumatera", "Bengkulu"),
    (&["LAMPUNG", "BANDAR LAMPUNG"], "sumatera", "Lampung"),
    (&["BANGKA", "BELITUNG", "PANGKAL PINANG"], "sumatera", "Bangka Belitung"),
    (&["BALI", "DENPASAR", "BADUNG", "GIANYAR", "KUTA"], "bali_nusra", "Bali"),
    (&["LOMBOK", "MATARAM"], "bali_nusra", "Nusa Tenggara Barat"),
    (&["KUPANG", "NTT"], "bali_nusra", "Nusa Tenggara Timur"),
    (&["BANJARMASIN", "BANJARBARU"], "kalimantan", "Kalimantan Selatan"),
    (&["BALIKPAPAN", "SAMARINDA", "BONTANG"], "kalimantan", "Kalimantan Timur"),
    (&["PONTIANAK", "SINGKAWANG"], "kalimantan", "Kalimantan Barat"),
    (&["PALANGKA", "PALANGKARAYA"], "kalimantan", "Kalimantan Tengah"),
    (&["TARAKAN"], "kalimantan", "Kalimantan Utara"),
    (&["MAKASSAR", "GOWA", "PAREPARE"], "sulawesi", "Sulawesi Selatan"),
    (&["MANADO", "BITUNG"], "sulawesi", "Sulawesi Utara"),
    (&["PALU", "SULTENG"], "sulawesi", "Sulawesi Tengah"),
    (&["KENDARI"], "sulawesi", "Sulawesi Tenggara"),
    (&["GORONTALO"], "sulawesi", "Gorontalo"),
    (&["AMBON", "MALUKU"], "maluku_papua", "Maluku"),
    (&["JAYAPURA", "PAPUA", "SORONG", "TIMIKA"], "maluku_papua", "Papua"),
    (&["TANGERANG", "SERANG", "CILEGON", "BSD", "ALAM SUTERA", "KARAWACI", "BINTARO", "GADING SERPONG"], "jawa", "Banten"),
    (&["SURABAYA", "MALANG", "SIDOARJO", "GRESIK", "KEDIRI", "JEMBER", "MADIUN", "MOJOKERTO"], "jawa", "Jawa Timur"),
    (&["YOGYAKARTA", "JOGJA", "MALIOBORO", "SLEMAN", "BANTUL"], "jawa", "DI Yogyakarta"),
    (&["SEMARANG", "SOLO", "SURAKARTA", "MAGELANG", "TEGAL", "PEKALONGAN", "PURWOKERTO", "KUDUS"], "jawa", "Jawa Tengah"),
    (&["BANDUNG", "BEKASI", "BOGOR", "DEPOK", "CIMAHI", "CIREBON", "TASIKMALAYA", "GARUT", "KARAWANG", "CIKARANG", "SUKABUMI", "RANCAEKEK", "DELTAMAS", "CIBUBUR"], "jawa", "Jawa Barat"),
    (&["JAKARTA", "JAKPUS", "JAKSEL", "JAKBAR", "JAKTIM", "JAKUT", "CIKINI", "PETOJO", "CENGKARENG", "KELAPA GADING", "MELAWAI", "BLOK M", "SENAYAN", "KEMANG", "MANGGA DUA", "PASAR BARU", "TEBET", "PLUIT", "PIK", "JATINEGARA"], "jawa", "DKI Jakarta"),
];

pub fn infer_region_and_province(code_or_label: Option<&str>, name: Option<&str>) -> (String, String) {
    let haystack = format!(
        " {} {} ",
        code_or_label.unwrap_or("").to_uppercase(),
        name.unwrap_or("").to_uppercase()
    );
    for (words, region, province) in REGION_GROUPS {
        if has_word(&haystack, words) {
            return (region.to_string(), province.to_string());
        }
    }
    ("jawa".to_string(), String::new())
}

pub fn infer_branch_gold_regions(code: Option<&str>, name: Option<&str>) -> (String, String) {
    let haystack = format!(
        " {} {} ",
        code.unwrap_or("").to_uppercase(),
        name.unwrap_or("").to_uppercase()
    );
    let h = haystack.as_str();
    if has_word(h, &["BATAM"]) {
        return ("batam".to_string(), "batam".to_string());
    }
    if has_word(h, &["LOMBOK", "MATARAM"]) {
        return ("bali-sumatera-lombok-bangka".to_string(), "kalimantan-sulawesi-lombok".to_string());
    }
    if !has_word(h, &["BANDUNG"])
        && !haystack.contains("BUAH BATU")
        && has_word(
            h,
            &[
                "BALI", "DENPASAR", "SUMATERA", "SUMATRA", "ACEH", "MEDAN", "BINJAI", "PADANG",
                "PEKANBARU", "RIAU", "JAMBI", "PALEMBANG", "LUBUK", "BENGKULU", "LAMPUNG", "BANGKA",
                "BELITUNG",
            ],
        )
    {
        return ("bali-sumatera-lombok-bangka".to_string(), "sumatera-bali".to_string());
    }
    if has_word(
        h,
        &[
            "KALIMANTAN", "BANJARMASIN", "BALIKPAPAN", "SAMARINDA", "PALANGKA", "PONTIANAK",
            "TARAKAN", "SULAWESI", "MAKASSAR", "PALU", "SULTENG", "GORONTALO", "KENDARI", "MANADO",
            "AMBON", "MALUKU", "PAPUA", "JAYAPURA", "SORONG", "KUPANG", "TERNATE",
        ],
    ) {
        return ("kalimantan-sulawesi-indonesia-timur".to_string(), "kalimantan-sulawesi-lombok".to_string());
    }
    ("jawa".to_string(), "jawa".to_string())
}

pub fn filter_gold_prices(
    data: &Value,
    karat_region: Option<&str>,
    buyback_region: Option<&str>,
) -> Value {
    let Some(tables) = data.get("tabel").and_then(|t| t.as_object()) else {
        return data.clone();
    };
    let mut out_tables = serde_json::Map::new();
    for (table_id, table) in tables {
        let region_id = match table_id.as_str() {
            "karat" => karat_region,
            "kami-beli" => buyback_region,
            _ => None,
        };
        let mut new_table = table.clone();
        if let Some(region_id) = region_id {
            if let Some(wilayah) = table.get("wilayah").and_then(|w| w.as_array()) {
                let filtered: Vec<Value> = wilayah
                    .iter()
                    .filter(|item| item.get("id").and_then(|v| v.as_str()) == Some(region_id))
                    .cloned()
                    .collect();
                new_table["wilayah"] = Value::Array(filtered);
            }
        }
        out_tables.insert(table_id.clone(), new_table);
    }
    let mut out = data.clone();
    out["tabel"] = Value::Object(out_tables);
    out
}

fn parse_datetime(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(trimmed)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S")
                .ok()
                .map(|ndt| ndt.and_utc())
        })
}

fn parse_source_updated_at(data: &Value) -> Option<DateTime<Utc>> {
    match data.get("diperbarui") {
        Some(Value::String(s)) => parse_datetime(s),
        _ => None,
    }
}

async fn save_snapshot(state: &AppState, data: &Value) {
    let price_date = business_today(&state.config);
    let source_updated = parse_source_updated_at(data);
    let result: Result<(), sqlx::Error> = async {
        let existing: Option<(Value,)> = sqlx::query_as(
            "SELECT payload FROM gold_price_snapshots WHERE price_date = $1",
        )
        .bind(price_date)
        .fetch_optional(&state.pool)
        .await?;
        if let Some((prev_payload,)) = existing {
            let mut merged = data.clone();
            if let Some(prev_lm) = prev_payload.get("lm_rei").filter(|v| v.is_object()) {
                merged["lm_rei"] = prev_lm.clone();
            }
            sqlx::query(
                "UPDATE gold_price_snapshots SET payload = $2, source_updated_at = $3, updated_at = NOW() WHERE price_date = $1",
            )
            .bind(price_date)
            .bind(&merged)
            .bind(source_updated)
            .execute(&state.pool)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO gold_price_snapshots (id, price_date, source_updated_at, payload, created_at, updated_at) VALUES ($1,$2,$3,$4,NOW(),NOW())",
            )
            .bind(uuid::Uuid::new_v4())
            .bind(price_date)
            .bind(source_updated)
            .bind(data)
            .execute(&state.pool)
            .await?;
        }
        Ok(())
    }
    .await;
    if let Err(err) = result {
        tracing::warn!(error = %err, "Gagal menyimpan snapshot harga emas ke DB");
    }
}

async fn load_latest_snapshot_from_db(state: &AppState) -> Option<Value> {
    let rows: Vec<(Value,)> = sqlx::query_as(
        "SELECT payload FROM gold_price_snapshots ORDER BY price_date DESC LIMIT 10",
    )
    .fetch_all(&state.pool)
    .await
    .ok()?;
    for (payload,) in rows {
        if payload.get("tabel").map(|t| t.is_object()).unwrap_or(false) {
            return Some(payload);
        }
    }
    None
}

fn select_regions(data: Option<Value>, karat: Option<&str>, buyback: Option<&str>) -> Option<Value> {
    let data = data?;
    if !data.get("tabel").map(|t| t.is_object()).unwrap_or(false) {
        return None;
    }
    if karat.is_none() && buyback.is_none() {
        return Some(data);
    }
    Some(filter_gold_prices(&data, karat, buyback))
}

pub async fn get_gold_prices(
    state: &AppState,
    karat_region: Option<&str>,
    buyback_region: Option<&str>,
) -> Option<Value> {
    let fresh_cached = {
        let guard = state.gold_cache.lock().unwrap();
        guard.as_ref().and_then(|(at, data)| {
            if (now() - *at).num_seconds() < CACHE_TTL_SECS {
                Some(data.clone())
            } else {
                None
            }
        })
    };
    if let Some(cached) = select_regions(fresh_cached, karat_region, buyback_region) {
        return Some(cached);
    }
    let stale = {
        let guard = state.gold_cache.lock().unwrap();
        guard.as_ref().and_then(|(at, data)| {
            if (now() - *at).num_seconds() < STALE_TTL_SECS {
                Some(data.clone())
            } else {
                None
            }
        })
    };
    let fetched = async {
        let resp = state
            .http
            .get(GOLD_PRICE_API_URL)
            .timeout(Duration::from_secs(8))
            .header("Accept", "application/json")
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        if !body.is_object() || !body.get("tabel").map(|t| t.is_object()).unwrap_or(false) {
            return None;
        }
        let has_any = body
            .get("tabel")
            .and_then(|t| t.as_object())
            .map(|tables| {
                tables.values().any(|table| {
                    table
                        .get("wilayah")
                        .and_then(|w| w.as_array())
                        .map(|w| !w.is_empty())
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if !has_any {
            return None;
        }
        Some(body)
    }
    .await;
    let data = match fetched {
        Some(data) => data,
        None => {
            let fallback = match stale {
                Some(s) => Some(s),
                None => load_latest_snapshot_from_db(state).await,
            };
            return select_regions(fallback, karat_region, buyback_region);
        }
    };
    {
        let mut guard = state.gold_cache.lock().unwrap();
        *guard = Some((now(), data.clone()));
    }
    save_snapshot(state, &data).await;
    select_regions(Some(data), karat_region, buyback_region)
}

fn find_region_price(rows: &[Value], keywords: &[&str]) -> Option<i64> {
    for kw in keywords {
        for row in rows {
            let produk = row.get("produk").and_then(|v| v.as_str()).unwrap_or("").to_uppercase();
            if produk.contains(kw) {
                if let Some(harga) = row
                    .get("harga")
                    .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
                {
                    return Some(harga);
                }
            }
        }
    }
    None
}

fn extract_chart_points(
    payload: &Value,
    buyback_region: Option<&str>,
    karat_region: Option<&str>,
) -> Option<(i64, i64)> {
    let tables = payload.get("tabel")?.as_object()?;
    let pick = |table_id: &str, region: Option<&str>| -> Vec<Value> {
        let regions = tables
            .get(table_id)
            .and_then(|t| t.get("wilayah"))
            .and_then(|w| w.as_array())
            .cloned()
            .unwrap_or_default();
        let selected = regions
            .iter()
            .find(|w| region.map(|r| w.get("id").and_then(|v| v.as_str()) == Some(r)).unwrap_or(true))
            .or_else(|| regions.first());
        selected
            .and_then(|w| w.get("harga"))
            .and_then(|h| h.as_array())
            .cloned()
            .unwrap_or_default()
    };
    let buyback_rows = pick("kami-beli", buyback_region);
    let karat_rows = pick("karat", karat_region);
    let jual = find_region_price(&buyback_rows, &["LM ANTAM BARU"])
        .or_else(|| find_region_price(&karat_rows, &["K24*"]))?;
    let beli = find_region_price(&buyback_rows, &["LM ANTAM LAMA"])
        .or_else(|| find_region_price(&karat_rows, &["K24 (99.5%)"]))?;
    Some((jual, beli))
}

pub async fn get_gold_price_history(
    state: &AppState,
    buyback_region: Option<&str>,
    karat_region: Option<&str>,
    days: i64,
) -> Vec<Value> {
    let today = business_today(&state.config);
    let today_exists: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT id FROM gold_price_snapshots WHERE price_date = $1",
    )
    .bind(today)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    if today_exists.is_none() {
        let _ = get_gold_prices(state, None, None).await;
    }
    let limit = days.clamp(1, 30);
    let rows: Vec<(chrono::NaiveDate, Value)> = sqlx::query_as(
        "SELECT price_date, payload FROM gold_price_snapshots ORDER BY price_date DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let mut history = Vec::new();
    for (price_date, payload) in rows.into_iter().rev() {
        if let Some((jual, beli)) = extract_chart_points(&payload, buyback_region, karat_region) {
            history.push(json!({ "date": d(price_date), "jual": jual, "beli": beli }));
        }
    }
    history
}

pub fn parse_time_minutes(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if !(0..=23).contains(&h) || !(0..=59).contains(&m) {
        return None;
    }
    Some(h * 60 + m)
}
