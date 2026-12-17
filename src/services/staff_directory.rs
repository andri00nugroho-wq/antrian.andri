use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::hash_password,
    state::{AppState, StaffCacheEntry},
    util::now,
};

pub const DEFAULT_STAFF_SHEET_URL: &str =
    "https://docs.google.com/spreadsheets/d/17UmpSTcOhMStjnbcMdtDbyJwEVw8bilmT58sAVxVeSw/export?format=csv";
pub const DEFAULT_SYNCED_STAFF_PASSWORD: &str = "ReiStaff2026!";

#[derive(Debug, Clone, PartialEq)]
pub struct StaffSheetEntry {
    pub nip: String,
    pub name: String,
    pub branch_label: String,
    pub company: String,
    pub sub_division: String,
    pub position: String,
    pub employment_status: String,
    pub phone: String,
    pub email: String,
}

impl StaffSheetEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "nip": self.nip,
            "name": self.name,
            "branch_label": self.branch_label,
            "company": self.company,
            "sub_division": self.sub_division,
            "position": self.position,
            "employment_status": self.employment_status,
            "phone": self.phone,
            "email": self.email,
        })
    }
}

#[derive(Debug, Clone)]
pub struct StaffDirectoryError {
    pub message: String,
    pub status_code: u16,
}

impl StaffDirectoryError {
    pub fn new(message: impl Into<String>, status_code: u16) -> Self {
        Self { message: message.into(), status_code }
    }
}

impl std::fmt::Display for StaffDirectoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

fn normalize_text(value: &str) -> String {
    let mut out = String::new();
    let mut last_space = true;
    for c in value.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

#[allow(dead_code)]
pub fn build_ionbit_cs_url(base_url: &str) -> String {
    let clean = base_url.trim().trim_end_matches('/');
    if clean.is_empty() {
        return String::new();
    }
    if clean.ends_with("/api/v1") {
        return format!("{clean}/customer-services");
    }
    if clean.ends_with("/customer-services") {
        return clean.to_string();
    }
    format!("{clean}/api/v1/customer-services")
}

fn str_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[allow(dead_code)]
pub async fn fetch_ionbit_customer_services(state: &AppState) -> Result<Vec<StaffSheetEntry>, StaffDirectoryError> {
    let api_key = state.config.crm_api_key.trim();
    let endpoint = build_ionbit_cs_url(&state.config.crm_api_base_url);
    if endpoint.is_empty() || api_key.is_empty() {
        return Err(StaffDirectoryError::new(
            "Konfigurasi IONBIT CRM API (IONBIT_API_BASE_URL / IONBIT_API_KEY) belum lengkap",
            503,
        ));
    }
    let mut entries = Vec::new();
    let mut page = 1u32;
    let mut rate_limit_retries = 0u32;
    loop {
        let resp = state
            .http
            .get(&endpoint)
            .timeout(Duration::from_secs(15))
            .header("X-API-Key", api_key)
            .header("Accept", "application/json")
            .query(&[("per_page", "200".to_string()), ("page", page.to_string())])
            .send()
            .await
            .map_err(|e| StaffDirectoryError::new(format!("Gagal mengambil data CS dari API IONBIT: {e}"), 502))?;
        let status = resp.status().as_u16();
        if status == 429 {
            rate_limit_retries += 1;
            if rate_limit_retries <= 3 {
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(5)
                    .clamp(2, 30);
                tokio::time::sleep(Duration::from_secs(retry_after)).await;
                continue;
            }
            return Err(StaffDirectoryError::new(
                "API IONBIT rate limit (429) saat mengambil data CS",
                429,
            ));
        }
        rate_limit_retries = 0;
        if status >= 400 {
            return Err(StaffDirectoryError::new(
                format!("API IONBIT mengembalikan status {status}"),
                502,
            ));
        }
        let payload: Value = resp
            .json()
            .await
            .map_err(|e| StaffDirectoryError::new(format!("Gagal mengambil data CS dari API IONBIT: {e}"), 502))?;
        let items = payload.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let last_page = payload
            .get("meta")
            .and_then(|m| m.get("last_page"))
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .unwrap_or(1)
            .max(1);
        for item in &items {
            let cs_id = item.get("id");
            let name = str_of(item.get("name")).trim().to_string();
            if cs_id.is_none() || cs_id == Some(&Value::Null) || name.is_empty() {
                continue;
            }
            let outlet_name = item
                .get("outlet")
                .and_then(|o| o.as_object())
                .map(|o| str_of(o.get("name")).trim().to_string())
                .unwrap_or_default();
            let mut raw_email = trim_lower(str_of(item.get("email")).trim());
            if !raw_email.contains('@') || raw_email.contains(' ') {
                raw_email.clear();
            }
            entries.push(StaffSheetEntry {
                nip: truncate_chars(&format!("CS-{}", str_of(cs_id)), 64),
                name: truncate_chars(&name, 120),
                branch_label: truncate_chars(&outlet_name, 120),
                company: "Raja Emas Indonesia".to_string(),
                sub_division: String::new(),
                position: "Customer Service".to_string(),
                employment_status: "Aktif".to_string(),
                phone: String::new(),
                email: truncate_chars(&raw_email, 255),
            });
        }
        if page as i64 >= last_page || items.is_empty() {
            break;
        }
        page += 1;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    Ok(entries)
}

#[allow(dead_code)]
fn trim_lower(s: &str) -> String {
    s.trim().to_lowercase()
}

pub async fn fetch_rei_employees(state: &AppState) -> Result<Vec<StaffSheetEntry>, StaffDirectoryError> {
    let endpoint = state.config.employee_api_url.trim();
    let api_key = state.config.employee_api_key.trim();
    if api_key.is_empty() {
        return Err(StaffDirectoryError::new("EMPLOYEE_API_KEY belum dikonfigurasi", 503));
    }
    let limit = 5000i64;
    let mut offset = 0i64;
    let mut entries = Vec::new();
    loop {
        let resp = state
            .http
            .get(endpoint)
            .timeout(Duration::from_secs(15))
            .header("X-API-Key", api_key)
            .header("Accept", "application/json")
            .query(&[("limit", limit.to_string()), ("offset", offset.to_string())])
            .send()
            .await
            .map_err(|e| StaffDirectoryError::new(format!("Gagal mengambil data karyawan dari API: {e}"), 502))?;
        let status = resp.status().as_u16();
        if status >= 400 {
            return Err(StaffDirectoryError::new(
                format!("API Data Karyawan mengembalikan status {status}"),
                502,
            ));
        }
        let payload: Value = resp
            .json()
            .await
            .map_err(|e| StaffDirectoryError::new(format!("Gagal mengambil data karyawan dari API: {e}"), 502))?;
        let items = payload.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let total: i64 = payload
            .get("total")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .unwrap_or(0);
        for item in &items {
            let Some(obj) = item.as_object() else { continue };
            let nip = str_of(obj.get("nip")).trim().to_string();
            let name = str_of(obj.get("nama")).trim().to_string();
            if nip.is_empty() || name.is_empty() {
                continue;
            }
            let mut position = str_of(obj.get("kategori_jabatan")).trim().to_string();
            if position.is_empty() {
                position = str_of(obj.get("posisi_jabatan")).trim().to_string();
            }
            entries.push(StaffSheetEntry {
                nip: truncate_chars(&nip, 64),
                name: truncate_chars(&name, 120),
                branch_label: truncate_chars(str_of(obj.get("cabang")).trim(), 120),
                company: truncate_chars(str_of(obj.get("perusahaan")).trim(), 160),
                sub_division: truncate_chars(str_of(obj.get("sub_divisi")).trim(), 160),
                position: truncate_chars(&position, 160),
                employment_status: "Aktif".to_string(),
                phone: String::new(),
                email: String::new(),
            });
        }
        offset += items.len() as i64;
        if items.is_empty() || (total != 0 && offset >= total) || (items.len() as i64) < limit {
            break;
        }
    }
    Ok(entries)
}

pub async fn fetch_staff_sheet(state: &AppState) -> Result<Vec<StaffSheetEntry>, StaffDirectoryError> {
    fetch_rei_employees(state).await
}

const BRANCH_LABEL_ALIASES: [(&str, &[&str]); 33] = [
    ("bandung bonjongsoang", &["bandung bojong soang", "bandung bojongsoang"]),
    ("bekasi cibubur", &["cibubur plaza"]),
    ("bekasi harapan indah", &["bekasi hi"]),
    ("bekasi mega bekasi hypermall", &["bekasi mbh"]),
    ("bogor", &["bogor ps kebon kembang"]),
    ("bogor surya kencana", &["bogor surken"]),
    ("jakarta barat cengkareng", &["cengkareng sedayu"]),
    ("jakarta selatan pejaten", &["pejaten park"]),
    ("jakarta selatan plaza melawai blok m", &["blok m plaza", "blok m mall"]),
    ("jakarta selatan plaza melawai blok m 2", &["melawai 2"]),
    ("jakarta timur pgc", &["pgc cililitan"]),
    ("jakarta utara itc mangga dua", &["itc mangga2", "itc mangga 2"]),
    ("rangkas", &["rangkasbitung"]),
    ("tangerang tangcity 2", &["tangcity mall2", "tangcity mall 2"]),
    ("surabaya 7 kedung doro", &["surabaya 7 kedungdoro"]),
    ("medan 5 johor", &["medan 5"]),
    ("surabaya 5 san antonio", &["surabaya 5"]),
    ("bali denpasar", &["bali"]),
    ("bali outlet 2", &["bali 2"]),
    ("bali outlet 3", &["bali 3"]),
    ("yogyakarta plaza malioboro", &["yogyakarta", "malioboro"]),
    ("yogyakarta sleman", &["yogyakarta 2"]),
    ("jakarta barat mall ciputra grogol", &["ciputra"]),
    ("jakarta pusat cikini", &["cikini 1"]),
    ("jakarta selatan mall ambassador kuningan", &["ambassador"]),
    ("jakarta selatan mall kalibata city", &["kalibata"]),
    ("kabupaten bekasi aeon mall deltamas cikarang", &["aeon delta mas"]),
    ("madura bangkalan", &["madura"]),
    ("medan 6 setiabudi", &["medan setiabudi"]),
    ("palu sulteng", &["palu"]),
    ("solo pakuwon mall solo", &["solo"]),
    ("surabaya 4 ptc", &["surabaya ptc", "surabaya ptc 2"]),
    ("tangerang selatan pasar modern bintaro jaya", &["bintaro"]),
];

fn canonical_branch_text(value: &str) -> String {
    let text = normalize_text(value);
    // insert space between a letter and following digits: ([a-z])(\d+)
    let mut spaced = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        spaced.push(c);
        if c.is_ascii_lowercase() && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            spaced.push(' ');
        }
        i += 1;
    }
    let mut result = spaced;
    for (src, dst) in [
        ("centre", "center"),
        ("bonjongsoang", "bojongsoang"),
        ("bojong soang", "bojongsoang"),
        ("lubuklinggau", "lubuk linggau"),
        ("palangkaraya", "palangka raya"),
        ("kedungdoro", "kedung doro"),
        ("makasar", "makassar"),
    ] {
        result = result.replace(src, dst);
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_trailing_number(norm_text: &str) -> Option<String> {
    let digits: String = norm_text
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if digits.is_empty() {
        return None;
    }
    let prefix_len = norm_text.len() - digits.len();
    if prefix_len == 0 || norm_text[..prefix_len].ends_with(' ') {
        Some(digits)
    } else {
        None
    }
}

fn split_branch_parts(branch_name: &str) -> Vec<String> {
    branch_name
        .split(|c| c == '-' || c == '–' || c == '—')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

fn tokens_filtered(norm: &str) -> Vec<String> {
    norm.split_whitespace()
        .filter(|t| *t != "rei")
        .map(str::to_string)
        .collect()
}

pub fn branch_label_matches(branch_name: &str, sheet_label: &str) -> bool {
    let norm_branch = canonical_branch_text(branch_name);
    let norm_label = canonical_branch_text(sheet_label);
    if norm_branch.is_empty() || norm_label.is_empty() {
        return false;
    }
    if norm_branch == norm_label {
        return true;
    }
    let raw_branch_norm = normalize_text(branch_name);
    let raw_label_norm = normalize_text(sheet_label);
    let aliases: Option<&[&str]> = BRANCH_LABEL_ALIASES
        .iter()
        .find(|(k, _)| *k == raw_branch_norm || *k == norm_branch)
        .map(|(_, v)| *v);
    if let Some(aliases) = aliases {
        if aliases.contains(&raw_label_norm.as_str()) || aliases.contains(&norm_label.as_str()) {
            return true;
        }
    }
    let branch_parts = split_branch_parts(branch_name);
    let prefix_num = if branch_parts.len() > 1 {
        extract_trailing_number(&canonical_branch_text(&branch_parts[0]))
    } else {
        None
    };
    let branch_num = extract_trailing_number(&norm_branch).or(prefix_num);
    let label_num = extract_trailing_number(&norm_label);
    if branch_num != label_num {
        return false;
    }
    let suffix = if branch_parts.len() > 1 {
        canonical_branch_text(branch_parts.last().map(|s| s.as_str()).unwrap_or(""))
    } else {
        String::new()
    };
    if !suffix.is_empty() && suffix == norm_label {
        return true;
    }
    let label_tokens = tokens_filtered(&norm_label);
    let branch_tokens = tokens_filtered(&norm_branch);
    let suffix_tokens = if !suffix.is_empty() { tokens_filtered(&suffix) } else { Vec::new() };
    if !label_tokens.is_empty() && !branch_tokens.is_empty() {
        if label_tokens.iter().any(|t| t == "ptc") && !branch_tokens.iter().any(|t| t == "ptc") {
            return false;
        }
        if label_tokens == branch_tokens {
            return true;
        }
        if !suffix_tokens.is_empty() && label_tokens == suffix_tokens {
            return true;
        }
        let label_set: HashSet<&String> = label_tokens.iter().collect();
        let branch_set: HashSet<&String> = branch_tokens.iter().collect();
        if label_tokens.len() >= 2 && label_set.is_subset(&branch_set) {
            return true;
        }
        if branch_tokens.len() >= 2 && branch_set.is_subset(&label_set) {
            return true;
        }
    }
    false
}

pub fn match_branch_staff(branch_name: &str, entries: &[StaffSheetEntry]) -> Vec<StaffSheetEntry> {
    entries
        .iter()
        .filter(|entry| !entry.branch_label.is_empty() && branch_label_matches(branch_name, &entry.branch_label))
        .cloned()
        .collect()
}

pub async fn get_staff_directory_entries(
    state: &AppState,
    force_refresh: bool,
    max_age_minutes: i64,
) -> Result<(String, Option<DateTime<Utc>>, Vec<StaffSheetEntry>), StaffDirectoryError> {
    let cached: Option<(DateTime<Utc>, Vec<StaffSheetEntry>)> = {
        let guard = state.staff_cache.lock().unwrap();
        guard.as_ref().and_then(|entry| {
            if entry.entries.is_empty() {
                None
            } else {
                Some((entry.synced_at, entry.entries.clone()))
            }
        })
    };
    if let Some((synced_at, entries)) = cached.clone() {
        let fresh = !force_refresh
            && synced_at >= now() - ChronoDuration::minutes(max_age_minutes);
        if fresh {
            return Ok(("memory".to_string(), Some(synced_at), entries));
        }
    }
    match fetch_staff_sheet(state).await {
        Ok(entries) => {
            let mut deduped: HashMap<String, StaffSheetEntry> = HashMap::new();
            for entry in entries {
                deduped.insert(entry.nip.clone(), entry);
            }
            let mut ordered: Vec<StaffSheetEntry> = deduped.into_values().collect();
            ordered.sort_by(|a, b| {
                a.branch_label
                    .to_lowercase()
                    .cmp(&b.branch_label.to_lowercase())
                    .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            let synced = now();
            {
                let mut guard = state.staff_cache.lock().unwrap();
                *guard = Some(StaffCacheEntry { synced_at: synced, entries: ordered.clone() });
            }
            Ok(("api_synced".to_string(), Some(synced), ordered))
        }
        Err(err) => {
            if let Some((synced_at, entries)) = cached {
                tracing::warn!(count = entries.len(), error = %err, "API karyawan tidak dapat diakses, memakai cache");
                Ok(("cache_fallback".to_string(), Some(synced_at), entries))
            } else {
                Err(err)
            }
        }
    }
}

pub async fn sync_staff_directory_to_db(state: &AppState) -> Result<Value, StaffDirectoryError> {
    let (_, synced_at, entries) = get_staff_directory_entries(state, true, 30).await?;
    Ok(json!({
        "total": entries.len(),
        "created": 0,
        "updated": 0,
        "deleted": 0,
        "synced_at": synced_at.unwrap_or_else(now),
    }))
}

pub async fn ensure_staff_directory_synced(state: &AppState, max_age_minutes: i64) -> Result<String, StaffDirectoryError> {
    let (source, _, _) = get_staff_directory_entries(state, false, max_age_minutes).await?;
    Ok(source)
}

pub async fn query_staff_directory(
    state: &AppState,
    branch: Option<&str>,
    search: Option<&str>,
    limit: i64,
    offset: i64,
) -> (i64, Vec<StaffSheetEntry>) {
    let entries: Vec<StaffSheetEntry> = {
        let guard = state.staff_cache.lock().unwrap();
        guard.as_ref().map(|e| e.entries.clone()).unwrap_or_default()
    };
    let branch_term = branch.unwrap_or("").trim().to_lowercase();
    let search_term = search.unwrap_or("").trim().to_lowercase();
    let filtered: Vec<StaffSheetEntry> = entries
        .into_iter()
        .filter(|entry| {
            let branch_ok = branch_term.is_empty() || entry.branch_label.to_lowercase().contains(&branch_term);
            let search_ok = search_term.is_empty()
                || [
                    &entry.name,
                    &entry.nip,
                    &entry.email,
                    &entry.phone,
                    &entry.branch_label,
                    &entry.position,
                    &entry.company,
                ]
                .iter()
                .any(|v| v.to_lowercase().contains(&search_term));
            branch_ok && search_ok
        })
        .collect();
    let total = filtered.len() as i64;
    let page: Vec<StaffSheetEntry> = filtered
        .into_iter()
        .skip(offset.max(0) as usize)
        .take(limit.max(0) as usize)
        .collect();
    (total, page)
}

pub async fn sync_branch_staff_from_sheet(
    state: &AppState,
    branch: &crate::models::BranchRow,
    refresh_sheet: bool,
) -> Result<Value, crate::error::AppError> {
    let entries = match get_staff_directory_entries(state, refresh_sheet, 30).await {
        Ok((_, _, entries)) => entries,
        Err(err) => {
            tracing::warn!(branch = %branch.code, error = %err, "Gagal mengambil data karyawan saat sync cabang");
            Vec::new()
        }
    };
    let matched: Vec<StaffSheetEntry> = match_branch_staff(&branch.name, &entries)
        .into_iter()
        .filter(|e| !e.email.is_empty() && e.email.contains('@'))
        .collect();
    if matched.is_empty() {
        return Ok(json!({
            "created_count": 0,
            "skipped_count": 0,
            "matched_branch_labels": [],
            "default_password": DEFAULT_SYNCED_STAFF_PASSWORD,
        }));
    }
    let emails: Vec<String> = matched.iter().map(|e| e.email.clone()).collect();
    let existing: Vec<String> = sqlx::query_scalar("SELECT email FROM users WHERE email = ANY($1)")
        .bind(&emails)
        .fetch_all(&state.pool)
        .await?;
    let mut existing_emails: HashSet<String> = existing.into_iter().map(|e| e.to_lowercase()).collect();
    let mut created_count = 0;
    let mut skipped_count = 0;
    let mut matched_labels: HashSet<String> = HashSet::new();
    let password_hash = hash_password(DEFAULT_SYNCED_STAFF_PASSWORD)?;
    for entry in &matched {
        matched_labels.insert(entry.branch_label.clone());
        if existing_emails.contains(&entry.email.to_lowercase()) {
            skipped_count += 1;
            continue;
        }
        existing_emails.insert(entry.email.to_lowercase());
        sqlx::query(
            "INSERT INTO users (id, branch_id, name, email, password_hash, role, counter_id, active, created_at, updated_at)
             VALUES ($1,$2,$3,$4,$5,'staff',NULL,FALSE,$6,$7)",
        )
        .bind(Uuid::new_v4())
        .bind(branch.id)
        .bind(&entry.name)
        .bind(&entry.email)
        .bind(&password_hash)
        .bind(now())
        .bind(now())
        .execute(&state.pool)
        .await?;
        created_count += 1;
    }
    let mut labels: Vec<String> = matched_labels.into_iter().collect();
    labels.sort();
    Ok(json!({
        "created_count": created_count,
        "skipped_count": skipped_count,
        "matched_branch_labels": labels,
        "default_password": DEFAULT_SYNCED_STAFF_PASSWORD,
    }))
}

pub async fn sync_all_active_branches_staff(state: &AppState) -> i64 {
    let branches: Vec<crate::models::BranchRow> = sqlx::query_as("SELECT * FROM branches WHERE active = TRUE")
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default();
    let mut total_created = 0i64;
    for branch in &branches {
        if let Ok(res) = sync_branch_staff_from_sheet(state, branch, false).await {
            total_created += res.get("created_count").and_then(|v| v.as_i64()).unwrap_or(0);
        }
    }
    total_created
}
