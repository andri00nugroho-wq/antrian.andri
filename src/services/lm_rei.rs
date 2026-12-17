use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    state::{AppState, LmReiCacheEntry},
    util::{business_today, d, now, rupiah, ts},
};

pub const TARGET_LM_REI_ORDER: [&str; 13] = [
    "LMK-20", "LMB-01", "LMB-05", "LMB-1", "LMB-2", "LMB-5", "LMB-10", "LMB-25", "LMB-50", "LMB-100",
    "LMB-250", "LMB-500", "LMB-1000",
];

const FALLBACK_ROWS: [(&str, &str, f64, i64); 13] = [
    ("LMK-20", "Kitkat Gold", 20.0, 46926300),
    ("LMB-01", "LM Raja Emas", 0.1, 290000),
    ("LMB-05", "LM Raja Emas", 0.5, 1235000),
    ("LMB-1", "LM Raja Emas", 1.0, 2358000),
    ("LMB-2", "LM Raja Emas", 2.0, 4715000),
    ("LMB-5", "LM Raja Emas", 5.0, 11760000),
    ("LMB-10", "LM Raja Emas", 10.0, 23463000),
    ("LMB-25", "LM Raja Emas", 25.0, 58380000),
    ("LMB-50", "LM Raja Emas", 50.0, 116482000),
    ("LMB-100", "LM Raja Emas", 100.0, 232408000),
    ("LMB-250", "LM Raja Emas", 250.0, 578240000),
    ("LMB-500", "LM Raja Emas", 500.0, 1153700000),
    ("LMB-1000", "LM Raja Emas", 1000.0, 2301840000),
];

pub fn format_rupiah(amount: i64) -> String {
    rupiah(amount)
}

fn parse_price_int(raw: &str) -> Option<i64> {
    let cleaned: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if cleaned.is_empty() {
        return None;
    }
    let value: i64 = cleaned.parse().ok()?;
    if value > 0 { Some(value) } else { None }
}

fn parse_weight(raw: &str, default_weight: f64) -> f64 {
    let cleaned: String = raw
        .trim()
        .replace(',', ".")
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if cleaned.is_empty() {
        return default_weight;
    }
    match cleaned.parse::<f64>() {
        Ok(v) if v > 0.0 => v,
        _ => default_weight,
    }
}

pub fn parse_lm_rei_csv(csv_text: &str) -> Vec<Value> {
    let stripped = csv_text.trim_start();
    if stripped.is_empty() {
        return Vec::new();
    }
    let lower = stripped.to_lowercase();
    if lower.starts_with("<!doctype") || lower.starts_with("<html") {
        return Vec::new();
    }
    let defaults_by_code = |code: &str| -> (&'static str, f64) {
        FALLBACK_ROWS
            .iter()
            .find(|(c, _, _, _)| *c == code)
            .map(|(_, n, w, _)| (*n, *w))
            .unwrap_or(("", 0.0))
    };
    let mut found: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
    for row in parse_csv_rows(stripped) {
        if row.is_empty() {
            continue;
        }
        let cells: Vec<String> = row.iter().map(|c| c.trim().to_string()).collect();
        let code_idx = cells
            .iter()
            .position(|v| TARGET_LM_REI_ORDER.contains(&v.to_uppercase().as_str()));
        let Some(code_idx) = code_idx else { continue };
        let code = cells[code_idx].to_uppercase();
        let (default_name, default_weight) = defaults_by_code(&code);
        let name = cells
            .get(code_idx + 1)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| default_name.to_string());
        let weight = cells
            .get(code_idx + 2)
            .map(|v| parse_weight(v, default_weight))
            .unwrap_or(default_weight);
        let mut price = cells.get(code_idx + 3).and_then(|v| parse_price_int(v));
        let buyback_price = cells.get(code_idx + 4).and_then(|v| parse_price_int(v));
        if price.is_none() {
            for extra in cells.iter().skip(code_idx + 2) {
                if let Some(candidate) = parse_price_int(extra) {
                    if candidate >= 50000 {
                        price = Some(candidate);
                        break;
                    }
                }
            }
        }
        let Some(price) = price else { continue };
        let mut item = json!({
            "code": code,
            "name": name,
            "weight_grams": weight,
            "price": price,
            "price_format": format_rupiah(price),
        });
        if let Some(buyback) = buyback_price.filter(|b| *b > 0) {
            item["buyback_price"] = json!(buyback);
            item["buyback_price_format"] = json!(format_rupiah(buyback));
        }
        found.insert(code, item);
    }
    TARGET_LM_REI_ORDER
        .iter()
        .filter_map(|code| found.get(*code).cloned())
        .collect()
}

fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => in_quotes = true,
            ',' => {
                row.push(std::mem::take(&mut field));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            other => field.push(other),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn fallback_payload() -> Value {
    let items: Vec<Value> = FALLBACK_ROWS
        .iter()
        .map(|(code, name, weight, price)| {
            json!({
                "code": code,
                "name": name,
                "weight_grams": weight,
                "price": price,
                "price_format": format_rupiah(*price),
            })
        })
        .collect();
    json!({
        "source": "fallback",
        "updated_at": ts(now()),
        "items": items,
    })
}

async fn upsert_lm_rei_snapshot(state: &AppState, payload: &Value) -> bool {
    let today = business_today(&state.config);
    let now_dt = now();
    let result: Result<bool, sqlx::Error> = async {
        let existing: Option<(Value,)> = sqlx::query_as(
            "SELECT payload FROM gold_price_snapshots WHERE price_date = $1",
        )
        .bind(today)
        .fetch_optional(&state.pool)
        .await?;
        if let Some((prev_payload,)) = existing {
            let prev_lm = prev_payload.get("lm_rei").cloned().unwrap_or_else(|| json!({}));
            let changed = prev_lm.get("items") != payload.get("items");
            let has_prev_items = prev_lm
                .get("items")
                .and_then(|i| i.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false);
            if !changed && has_prev_items {
                return Ok(false);
            }
            let mut merged = prev_payload.clone();
            if let Some(obj) = merged.as_object_mut() {
                obj.insert("lm_rei".to_string(), payload.clone());
            }
            sqlx::query(
                "UPDATE gold_price_snapshots SET payload = $2, source_updated_at = $3, updated_at = NOW() WHERE price_date = $1",
            )
            .bind(today)
            .bind(&merged)
            .bind(now_dt)
            .execute(&state.pool)
            .await?;
            Ok(changed)
        } else {
            let payload_wrapped = json!({ "lm_rei": payload });
            sqlx::query(
                "INSERT INTO gold_price_snapshots (id, price_date, source_updated_at, payload, created_at, updated_at) VALUES ($1,$2,$3,$4,NOW(),NOW())",
            )
            .bind(Uuid::new_v4())
            .bind(today)
            .bind(now_dt)
            .bind(payload_wrapped)
            .execute(&state.pool)
            .await?;
            Ok(true)
        }
    }
    .await;
    match result {
        Ok(changed) => changed,
        Err(err) => {
            tracing::warn!(error = %err, "Gagal menyimpan snapshot harga LM REI ke DB");
            false
        }
    }
}

async fn read_latest_lm_rei_from_db(state: &AppState) -> Option<Value> {
    let rows: Vec<(Value,)> = sqlx::query_as(
        "SELECT payload FROM gold_price_snapshots ORDER BY price_date DESC LIMIT 14",
    )
    .fetch_all(&state.pool)
    .await
    .ok()?;
    for (payload,) in rows {
        if let Some(lm) = payload.get("lm_rei").filter(|v| v.is_object()) {
            return Some(lm.clone());
        }
    }
    None
}

pub async fn get_lm_rei_prices(state: &AppState, force_refresh: bool) -> Value {
    let cached = {
        let guard = state.lm_rei_cache.lock().unwrap();
        guard.as_ref().and_then(|entry| {
            let ttl = if entry.data.get("source").and_then(|v| v.as_str()) == Some("sheet") {
                5
            } else {
                30
            };
            if (now() - entry.fetched_at).num_seconds() < ttl {
                Some(entry.data.clone())
            } else {
                None
            }
        })
    };
    if !force_refresh {
        if let Some(data) = cached {
            return data;
        }
    }

    let sheet_url = state.config.lm_rei_sheet_url.trim();
    let fetched = async {
        let resp = state
            .http
            .get(sheet_url)
            .timeout(std::time::Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        if resp.status().as_u16() != 200 {
            tracing::warn!(status = resp.status().as_u16(), "LM REI Google Sheet belum publik atau format tidak sesuai");
            return None;
        }
        let text = resp.text().await.ok()?;
        let items = parse_lm_rei_csv(&text);
        if items.is_empty() {
            return None;
        }
        Some(json!({
            "source": "sheet",
            "updated_at": ts(now()),
            "items": items,
        }))
    }
    .await;
    if let Some(payload) = fetched {
        {
            let mut guard = state.lm_rei_cache.lock().unwrap();
            *guard = Some(LmReiCacheEntry { fetched_at: now(), data: payload.clone() });
        }
        let changed = upsert_lm_rei_snapshot(state, &payload).await;
        if changed {
            let codes: Vec<String> = sqlx::query_scalar(
                "SELECT code FROM branches WHERE active = TRUE",
            )
            .fetch_all(&state.pool)
            .await
            .unwrap_or_default();
            for code in codes {
                state
                    .ws
                    .broadcast(
                        &format!("display.{code}"),
                        "display_updated",
                        json!({ "reason": "lm_rei_prices_updated" }),
                    )
                    .await;
            }
        }
        return payload;
    }

    if let Some(mut db_snapshot) = read_latest_lm_rei_from_db(state).await {
        db_snapshot["source"] = json!("db_cache");
        let _ = upsert_lm_rei_snapshot(state, &db_snapshot).await;
        {
            let mut guard = state.lm_rei_cache.lock().unwrap();
            *guard = Some(LmReiCacheEntry { fetched_at: now(), data: db_snapshot.clone() });
        }
        return db_snapshot;
    }

    let fallback = fallback_payload();
    {
        let mut guard = state.lm_rei_cache.lock().unwrap();
        *guard = Some(LmReiCacheEntry { fetched_at: now(), data: fallback.clone() });
    }
    fallback
}

fn extract_lm_rei_chart_points(payload: &Value) -> Option<(i64, i64)> {
    let lm_rei = payload.get("lm_rei")?;
    let items = lm_rei.get("items")?.as_array()?;
    let mut lmb1: Option<&Value> = None;
    let mut lmk20: Option<&Value> = None;
    for item in items {
        let code = item.get("code").and_then(|v| v.as_str()).unwrap_or("").to_uppercase();
        if code == "LMB-1" {
            lmb1 = Some(item);
        } else if code == "LMK-20" {
            lmk20 = Some(item);
        }
    }
    let lmb1 = lmb1?;
    let jual = lmb1.get("price").and_then(|v| v.as_i64()).unwrap_or(0);
    if jual <= 0 {
        return None;
    }
    let beli = match lmb1.get("buyback_price").and_then(|v| v.as_f64()) {
        Some(b) if b > 0.0 => b as i64,
        _ => {
            let k20 = lmk20
                .and_then(|v| v.get("price"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            if k20 > 0 { (k20 as f64 / 20.0).round() as i64 } else { jual }
        }
    };
    Some((jual, beli))
}

pub async fn get_lm_rei_chart_history(
    state: &AppState,
    days: i64,
    today_prices: Option<&Value>,
) -> Vec<Value> {
    let today = business_today(&state.config);
    let today_iso = d(today);
    let owned_today;
    let today_prices: &Value = match today_prices {
        Some(p) => p,
        None => {
            owned_today = get_lm_rei_prices(state, false).await;
            &owned_today
        }
    };
    let max_days = days.clamp(1, 30);
    let rows: Vec<(NaiveDate, Value)> = sqlx::query_as(
        "SELECT price_date, payload FROM gold_price_snapshots ORDER BY price_date DESC LIMIT $1",
    )
    .bind(max_days)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let mut history: Vec<Value> = Vec::new();
    for (price_date, payload) in rows.into_iter().rev() {
        if let Some((jual, beli)) = extract_lm_rei_chart_points(payload.get("lm_rei").map(|_| &payload).unwrap_or(&payload)) {
            history.push(json!({ "date": d(price_date), "jual": jual, "beli": beli }));
        }
    }
    let live_pair = extract_lm_rei_chart_points(&json!({ "lm_rei": today_prices }));
    if let Some((jual_live, beli_live)) = live_pair {
        let existing_today = history
            .iter_mut()
            .find(|item| item.get("date").and_then(|v| v.as_str()) == Some(today_iso.as_str()));
        if let Some(item) = existing_today {
            item["jual"] = json!(jual_live);
            item["beli"] = json!(beli_live);
        } else {
            history.push(json!({ "date": today_iso, "jual": jual_live, "beli": beli_live }));
            if (history.len() as i64) > max_days {
                let start = history.len() - max_days as usize;
                history = history.split_off(start);
            }
        }
    }
    let _ = Utc::now();
    history
}
