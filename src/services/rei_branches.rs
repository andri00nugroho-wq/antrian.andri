use std::{collections::BTreeMap, time::{Duration, Instant}};

use serde_json::Value;

use crate::{config::Config, state::AppState};

const CACHE_TTL_SECONDS: u64 = 300;

#[derive(Debug, Clone, PartialEq)]
pub struct ReiBranch {
    pub source_id: String,
    pub code: String,
    pub name: String,
    pub address: Option<String>,
    pub city: Option<String>,
    pub province: Option<String>,
    pub hours: Option<String>,
    pub map_link: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ReiBranchError {
    pub message: String,
    pub status_code: u16,
}

impl ReiBranchError {
    pub fn new(message: impl Into<String>, status_code: u16) -> Self {
        Self { message: message.into(), status_code }
    }
}

impl std::fmt::Display for ReiBranchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

fn text(record: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        match record.get(*key) {
            Some(Value::String(s)) => {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
            Some(Value::Number(n)) => return Some(n.to_string()),
            _ => {}
        }
    }
    None
}

fn coord(record: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<f64> {
    for key in keys {
        match record.get(*key) {
            Some(Value::Number(n)) => {
                if let Some(f) = n.as_f64() {
                    if f.is_finite() {
                        return Some(f);
                    }
                }
            }
            Some(Value::String(s)) => {
                if let Ok(f) = s.trim().parse::<f64>() {
                    if f.is_finite() {
                        return Some(f);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_records(payload: &Value) -> Result<Vec<Value>, ReiBranchError> {
    match payload {
        Value::Array(items) => Ok(items.clone()),
        Value::Object(map) => {
            if map.get("success") == Some(&Value::Bool(false)) {
                return Err(ReiBranchError::new("Direktori cabang REI menolak permintaan.", 502));
            }
            let single_keys = [
                "code", "branch_code", "kode", "kode_cabang", "branch_number", "name",
                "branch_name", "nama", "nama_cabang", "title",
            ];
            if single_keys.iter().any(|k| map.contains_key(*k)) {
                return Ok(vec![payload.clone()]);
            }
            for key in ["data", "branches", "items"] {
                if let Some(inner) = map.get(key) {
                    if inner.is_array() || inner.is_object() {
                        return extract_records(inner);
                    }
                }
            }
            Err(ReiBranchError::new("Format data cabang REI tidak dikenali.", 502))
        }
        _ => Err(ReiBranchError::new("Format data cabang REI tidak dikenali.", 502)),
    }
}

fn branch_code(value: &str) -> Result<String, ReiBranchError> {
    let upper = value.to_uppercase();
    let mut code = String::new();
    let mut last_dash = false;
    for c in upper.chars() {
        if c.is_ascii_alphanumeric() {
            code.push(c);
            last_dash = false;
        } else if !last_dash {
            code.push('-');
            last_dash = true;
        }
    }
    let code = code.trim_matches('-').to_string();
    if code.is_empty() {
        return Err(ReiBranchError::new("Format data cabang REI tidak dikenali.", 502));
    }
    let code = if code.len() == 1 { format!("BR-{code}") } else { code };
    if code.len() > 24 {
        return Err(ReiBranchError::new("Kode cabang dari REI melebihi 24 karakter.", 502));
    }
    Ok(code)
}

pub fn normalize_rei_branches(payload: &Value) -> Result<Vec<ReiBranch>, ReiBranchError> {
    let records = extract_records(payload)?;
    let mut branches = Vec::new();
    let mut codes = std::collections::HashSet::new();
    for record in &records {
        let Some(map) = record.as_object() else {
            return Err(ReiBranchError::new("Format data cabang REI tidak dikenali.", 502));
        };
        if map.get("is_junk") == Some(&Value::Bool(true)) {
            continue;
        }
        let name = text(map, &["name", "branch_name", "nama", "nama_cabang", "title"]);
        let raw_code = text(map, &["code", "branch_code", "kode", "kode_cabang", "branch_number"]);
        let Some(name) = name else {
            return Err(ReiBranchError::new("Nama cabang dari REI tidak valid.", 502));
        };
        if name.len() > 120 {
            return Err(ReiBranchError::new("Nama cabang dari REI tidak valid.", 502));
        }
        let code = branch_code(raw_code.as_deref().unwrap_or(&name))?;
        if !codes.insert(code.clone()) {
            return Err(ReiBranchError::new("Direktori cabang REI memuat kode cabang ganda.", 502));
        }
        let source_id = text(map, &["id", "branch_id", "cabang_id", "uuid"]).unwrap_or_else(|| code.clone());
        if source_id.len() > 160 {
            return Err(ReiBranchError::new("ID cabang dari REI tidak valid.", 502));
        }
        branches.push(ReiBranch {
            source_id,
            code,
            name,
            address: text(map, &["address", "alamat"]),
            city: text(map, &["city", "kota"]),
            province: text(map, &["province", "provinsi"]),
            hours: text(map, &["hours", "jam_operasional"]),
            map_link: text(map, &["map_link", "maps_url"]),
            latitude: coord(map, &["latitude", "lat"]),
            longitude: coord(map, &["longitude", "lng", "lon"]),
        });
    }
    branches.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.code.cmp(&b.code)));
    Ok(branches)
}

fn validate_url(value: &str) -> Result<String, ReiBranchError> {
    let url = value.trim();
    let parsed = url::Url::parse(url)
        .map_err(|_| ReiBranchError::new("URL direktori cabang REI tidak valid.", 503))?;
    let scheme = parsed.scheme();
    if !matches!(scheme, "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ReiBranchError::new("URL direktori cabang REI tidak valid.", 503));
    }
    if scheme == "http" {
        let host = parsed.host_str().unwrap_or("");
        if !matches!(host, "localhost" | "127.0.0.1" | "::1") {
            return Err(ReiBranchError::new(
                "URL direktori cabang REI non-lokal harus menggunakan HTTPS.",
                503,
            ));
        }
    }
    Ok(url.to_string())
}

pub async fn fetch_rei_branches(http: &reqwest::Client, config: &Config) -> Result<Vec<ReiBranch>, ReiBranchError> {
    let api_key = config.rei_branch_api_key.trim();
    if api_key.is_empty() {
        return Err(ReiBranchError::new("Direktori cabang REI belum dikonfigurasi di server.", 503));
    }
    let url = validate_url(&config.rei_branch_api_url)?;
    let mut by_code: BTreeMap<String, ReiBranch> = BTreeMap::new();
    let mut params: Vec<(String, String)> = Vec::new();
    let mut previous_offset: i64 = -1;
    for _ in 0..100 {
        let mut req = http
            .get(&url)
            .timeout(Duration::from_secs(10))
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {api_key}"));
        if !params.is_empty() {
            req = req.query(&params);
        }
        let response = req.send().await.map_err(|e| {
            if e.is_timeout() {
                ReiBranchError::new("Direktori cabang REI tidak merespons tepat waktu.", 504)
            } else {
                ReiBranchError::new("Tidak dapat menghubungi direktori cabang REI.", 502)
            }
        })?;
        let status = response.status().as_u16();
        if status == 401 || status == 403 {
            return Err(ReiBranchError::new(
                "Kunci API direktori cabang REI tidak valid atau tidak memiliki akses.",
                502,
            ));
        }
        if status == 429 {
            return Err(ReiBranchError::new(
                "Direktori cabang REI sedang membatasi permintaan. Coba lagi sebentar.",
                503,
            ));
        }
        if status >= 400 {
            return Err(ReiBranchError::new(
                format!("Direktori cabang REI mengembalikan status HTTP {status}."),
                502,
            ));
        }
        let payload: Value = response
            .json()
            .await
            .map_err(|_| ReiBranchError::new("Direktori cabang REI mengembalikan data yang tidak valid.", 502))?;
        for branch in normalize_rei_branches(&payload)? {
            if by_code.contains_key(&branch.code) {
                return Err(ReiBranchError::new("Direktori cabang REI memuat kode cabang ganda.", 502));
            }
            by_code.insert(branch.code.clone(), branch);
        }
        let pagination = payload.get("pagination").and_then(|p| p.as_object());
        let Some(pagination) = pagination else { break };
        if pagination.get("has_more") != Some(&Value::Bool(true)) {
            break;
        }
        let offset = pagination.get("offset").and_then(|v| v.as_i64());
        let count = pagination.get("count").and_then(|v| v.as_i64());
        let limit = pagination.get("limit").and_then(|v| v.as_i64());
        let (Some(offset), Some(count), Some(limit)) = (offset, count, limit) else {
            return Err(ReiBranchError::new("Metadata pagination direktori cabang REI tidak valid.", 502));
        };
        let next_offset = offset + count;
        if offset < 0 || offset <= previous_offset || count <= 0 || limit <= 0 || next_offset <= offset {
            return Err(ReiBranchError::new("Pagination direktori cabang REI tidak bergerak maju.", 502));
        }
        previous_offset = offset;
        params = vec![("offset".to_string(), next_offset.to_string()), ("limit".to_string(), limit.to_string())];
    }
    let mut branches: Vec<ReiBranch> = by_code.into_values().collect();
    branches.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.code.cmp(&b.code)));
    Ok(branches)
}

pub async fn fetch_rei_branches_cached(state: &AppState) -> Vec<ReiBranch> {
    {
        let guard = state.rei_cache.lock().unwrap();
        if let Some((at, branches)) = guard.as_ref() {
            if at.elapsed() < Duration::from_secs(CACHE_TTL_SECONDS) {
                return branches.clone();
            }
        }
    }
    match fetch_rei_branches(&state.http, &state.config).await {
        Ok(branches) => {
            let mut guard = state.rei_cache.lock().unwrap();
            *guard = Some((Instant::now(), branches.clone()));
            branches
        }
        Err(_) => {
            let guard = state.rei_cache.lock().unwrap();
            guard.as_ref().map(|(_, b)| b.clone()).unwrap_or_default()
        }
    }
}
