use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use chrono_tz::Tz;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::config::Config;

pub fn now() -> DateTime<Utc> {
    Utc::now()
}

pub fn ts(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

pub fn ts_opt(value: Option<DateTime<Utc>>) -> serde_json::Value {
    match value {
        Some(v) => serde_json::Value::String(ts(v)),
        None => serde_json::Value::Null,
    }
}

pub fn d(value: NaiveDate) -> String {
    value.format("%Y-%m-%d").to_string()
}

pub fn tz_for(config: &Config) -> Tz {
    config.business_timezone.parse::<Tz>().unwrap_or(chrono_tz::Asia::Jakarta)
}

pub fn business_now(config: &Config) -> DateTime<Tz> {
    Utc::now().with_timezone(&tz_for(config))
}

pub fn business_today(config: &Config) -> NaiveDate {
    business_now(config).date_naive()
}

pub fn sha256_hex(input: &[u8]) -> String {
    hex::encode(Sha256::digest(input))
}

pub fn hmac_sha256_hex(secret: &[u8], data: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("hmac key");
    mac.update(data);
    hex::encode(mac.finalize().into_bytes())
}

pub fn token_urlsafe(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn rupiah(price: i64) -> String {
    let raw = price.to_string();
    let mut out = String::new();
    let chars: Vec<char> = raw.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        if i > 0 && (chars.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(*ch);
    }
    format!("Rp {out}")
}

pub fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok()
}

pub fn uuid5(namespace: uuid::Uuid, name: &str) -> uuid::Uuid {
    use sha1::{Digest as _, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(namespace.as_bytes());
    hasher.update(name.as_bytes());
    let mut bytes: [u8; 16] = hasher.finalize()[..16].try_into().expect("sha1 len");
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes)
}

pub fn parse_uuid(value: &str) -> Result<uuid::Uuid, crate::error::AppError> {
    uuid::Uuid::parse_str(value.trim()).map_err(|_| crate::error::AppError::bad_request("Format UUID tidak valid"))
}

/// Python-style `str.format_map` with missing keys replaced by "".
pub fn render_template(template: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(template.len());
    let bytes: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == '{' {
            if i + 1 < bytes.len() && bytes[i + 1] == '{' {
                out.push('{');
                i += 2;
                continue;
            }
            if let Some(rel_end) = bytes[i + 1..].iter().position(|&ch| ch == '}') {
                let end = i + 1 + rel_end;
                let key: String = bytes[i + 1..end].iter().collect();
                if key.is_empty() {
                    // positional {} unsupported in our templates; leave untouched
                    out.push_str("{}");
                } else {
                    let found = values.iter().find(|(k, _)| *k == key.as_str()).map(|(_, v)| v.clone());
                    match found {
                        Some(v) => out.push_str(&v),
                        None => out.push_str(""),
                    }
                }
                i = end + 1;
                continue;
            }
            out.push('{');
            i += 1;
        } else if c == '}' {
            if i + 1 < bytes.len() && bytes[i + 1] == '}' {
                out.push('}');
                i += 2;
                continue;
            }
            out.push('}');
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}
