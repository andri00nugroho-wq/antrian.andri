use std::{collections::HashMap, time::{Duration, Instant}};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    state::{AppState, CrmPhoneHit},
    util::{now, ts, uuid5},
};

const PHONE_CACHE_TTL_SECONDS: u64 = 1800;
const MISS_CACHE_TTL_SECONDS: u64 = 60;
const LIST_CACHE_TTL_SECONDS: u64 = 60;

pub fn normalize_crm_phone(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.is_empty() {
        return None;
    }
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    Some(digits.chars().take(24).collect())
}

fn parse_date(value: &Value) -> Option<String> {
    let s = value.as_str()?.trim();
    if s.is_empty() || s.len() < 10 {
        return None;
    }
    chrono::NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d").ok().map(|d| d.format("%Y-%m-%d").to_string())
}

fn parse_datetime_value(value: &Value) -> Option<DateTime<Utc>> {
    let s = value.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(&s.replace('Z', "+00:00"))
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S")
                .ok()
                .map(|n| n.and_utc())
        })
}

pub fn build_api_url(base_url: &str) -> String {
    let clean = base_url.trim().trim_end_matches('/');
    if clean.is_empty() {
        return String::new();
    }
    if clean.ends_with("/api/v1") {
        return format!("{clean}/customers");
    }
    if clean.ends_with("/customers") {
        return clean.to_string();
    }
    format!("{clean}/api/v1/customers")
}

fn map_remote_customer(item: &Value, synced_at: DateTime<Utc>) -> Option<Value> {
    let crm_id = match item.get("id") {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))?,
        Some(Value::String(s)) => s.trim().parse::<i64>().ok()?,
        _ => return None,
    };
    if crm_id <= 0 {
        return None;
    }
    let str_field = |key: &str| -> Option<String> {
        match item.get(key) {
            Some(Value::String(s)) => {
                let t = s.trim();
                if t.is_empty() { None } else { Some(t.to_string()) }
            }
            Some(Value::Number(n)) => Some(n.to_string()),
            _ => None,
        }
    };
    let name = str_field("name")
        .map(|s| s.chars().take(180).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Customer #{crm_id}"));
    let phone_raw = str_field("phone").map(|s| s.chars().take(32).collect::<String>()).filter(|s| !s.is_empty());
    let email_raw = str_field("email").map(|s| s.chars().take(255).collect::<String>()).filter(|s| !s.is_empty());
    let gender = str_field("gender").map(|s| s.chars().take(32).collect::<String>()).filter(|s| !s.is_empty());
    let religion = str_field("religion").map(|s| s.chars().take(64).collect::<String>()).filter(|s| !s.is_empty());
    let id = uuid5(Uuid::NAMESPACE_DNS, &format!("crm-customer:{crm_id}"));
    let reviewed = item.get("is_google_maps_reviewed").and_then(|v| v.as_bool()).unwrap_or(false);
    let crm_created = item.get("created_at").and_then(parse_datetime_value);
    Some(json!({
        "id": id,
        "crm_id": crm_id,
        "name": name,
        "phone": phone_raw,
        "phone_normalized": normalize_crm_phone(phone_raw.as_deref()),
        "email": email_raw,
        "gender": gender,
        "religion": religion,
        "birth_date": item.get("birth_date").and_then(parse_date),
        "is_google_maps_reviewed": reviewed,
        "crm_created_at": crm_created.map(ts),
        "synced_at": ts(synced_at),
    }))
}

pub async fn lookup_and_cache_crm_customer_by_phone(
    state: &AppState,
    clean_phone: &str,
) -> Option<String> {
    let cfg = &state.config;
    let api_key = cfg.crm_api_key.trim();
    let endpoint = build_api_url(&cfg.crm_api_base_url);
    if !cfg.crm_api_enabled || endpoint.is_empty() || api_key.is_empty() || clean_phone.len() < 6 {
        return None;
    }
    let suffix: String = {
        let chars: Vec<char> = clean_phone.chars().collect();
        let start = chars.len().saturating_sub(8);
        chars[start..].iter().collect()
    };
    {
        let guard = state.crm_phone_cache.lock().unwrap();
        if let Some((at, hit)) = guard.get(&suffix) {
            let ttl = if hit.is_some() { PHONE_CACHE_TTL_SECONDS } else { MISS_CACHE_TTL_SECONDS };
            if at.elapsed() < Duration::from_secs(ttl) {
                return hit.as_ref().map(|h| h.name.clone());
            }
        }
    }
    let name: Option<String> = match async {
        let resp = state
            .http
            .get(&endpoint)
            .timeout(Duration::from_secs(3))
            .header("X-API-Key", api_key)
            .header("Accept", "application/json")
            .query(&[("search", suffix.as_str()), ("per_page", "5")])
            .send()
            .await
            .ok()?;
        if resp.status().as_u16() != 200 {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        let items = body.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let mut found: Option<String> = None;
        for item in &items {
            let norm = normalize_crm_phone(item.get("phone").and_then(|v| v.as_str()));
            if let Some(norm) = norm {
                if norm.ends_with(&suffix) {
                    let n = item.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if !n.is_empty() {
                        found = Some(n.to_string());
                    }
                    break;
                }
            }
        }
        if found.is_none() {
            if let Some(first) = items.first() {
                let n = first.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                if !n.is_empty() {
                    found = Some(n.to_string());
                }
            }
        }
        Some(found)
    }
    .await
    {
        Some(v) => v,
        None => None,
    };
    {
        let mut guard = state.crm_phone_cache.lock().unwrap();
        guard.insert(
            suffix,
            (Instant::now(), name.as_ref().map(|n| CrmPhoneHit { name: n.clone() })),
        );
        if guard.len() > 2000 {
            guard.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(PHONE_CACHE_TTL_SECONDS));
        }
    }
    name
}

pub async fn fetch_crm_customers_from_api(
    state: &AppState,
    search: Option<&str>,
    reviewed: Option<bool>,
    limit: i64,
    offset: i64,
) -> (i64, Vec<Value>, Option<DateTime<Utc>>, Option<String>) {
    let cfg = &state.config;
    let api_key = cfg.crm_api_key.trim();
    let endpoint = build_api_url(&cfg.crm_api_base_url);
    if !cfg.crm_api_enabled || endpoint.is_empty() || api_key.is_empty() {
        return (0, Vec::new(), None, None);
    }
    let page = (offset / limit.max(1)) + 1;
    let clean_search = search.unwrap_or("").trim().to_string();
    let cache_key = format!("{page}:{limit}:{reviewed:?}:{}", clean_search.to_lowercase());
    {
        let guard = state.crm_list_cache.lock().unwrap();
        if let Some((at, payload)) = guard.get(&cache_key) {
            if at.elapsed() < Duration::from_secs(LIST_CACHE_TTL_SECONDS) {
                let total = payload.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
                let synced = payload
                    .get("synced_at")
                    .and_then(parse_datetime_value);
                let items: Vec<Value> = payload
                    .get("items")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                return (total, items, synced, None);
            }
        }
    }
    let mut params: Vec<(String, String)> = vec![
        ("page".to_string(), page.to_string()),
        ("per_page".to_string(), limit.to_string()),
    ];
    if !clean_search.is_empty() {
        params.push(("search".to_string(), clean_search.clone()));
    }
    let fetched: Result<(i64, Vec<Value>, DateTime<Utc>), String> = async {
        let resp = state
            .http
            .get(&endpoint)
            .timeout(Duration::from_secs(10))
            .header("X-API-Key", api_key)
            .header("Accept", "application/json")
            .query(&params)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        if status >= 400 {
            return Err(format!("API CRM mengembalikan status {status}"));
        }
        let body: Value = resp.json().await.map_err(|e| e.to_string())?;
        let raw_items = body.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let meta_total = body
            .get("meta")
            .and_then(|m| m.get("total"))
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)));
        let mut total = meta_total.unwrap_or(raw_items.len() as i64);
        let synced = now();
        let mut mapped: Vec<Value> = raw_items
            .iter()
            .filter_map(|item| map_remote_customer(item, synced))
            .collect();
        if let Some(reviewed) = reviewed {
            mapped.retain(|row| row.get("is_google_maps_reviewed").and_then(|v| v.as_bool()) == Some(reviewed));
            if total <= raw_items.len() as i64 {
                total = mapped.len() as i64;
            }
        }
        Ok((total, mapped, synced))
    }
    .await;
    match fetched {
        Ok((total, mapped, synced)) => {
            let payload = json!({
                "total": total,
                "synced_at": ts(synced),
                "items": mapped,
            });
            {
                let mut guard = state.crm_list_cache.lock().unwrap();
                guard.insert(cache_key, (Instant::now(), payload));
                if guard.len() > 256 {
                    guard.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(LIST_CACHE_TTL_SECONDS));
                }
            }
            (total, mapped, Some(synced), None)
        }
        Err(err) => {
            let msg: String = err.chars().take(300).collect();
            (0, Vec::new(), None, Some(msg))
        }
    }
}

#[allow(dead_code)]
pub fn _phone_cache_keys(state: &AppState) -> HashMap<String, usize> {
    state
        .crm_phone_cache
        .lock()
        .unwrap()
        .iter()
        .map(|(k, (_, v))| (k.clone(), v.as_ref().map(|h| h.name.len()).unwrap_or(0)))
        .collect()
}
