use std::time::Duration;

use serde_json::{Value, json};

use crate::{config::Config, util::sha256_hex};

#[derive(Debug, Clone)]
pub struct WaGatewayError {
    pub message: String,
    pub retryable: bool,
}

impl WaGatewayError {
    pub fn new(message: impl Into<String>, retryable: bool) -> Self {
        Self { message: message.into(), retryable }
    }
}

impl std::fmt::Display for WaGatewayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

pub fn phone_digits(phone: &str) -> String {
    let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
    if let Some(rest) = digits.strip_prefix('0') {
        format!("62{rest}")
    } else {
        digits
    }
}

pub fn normalize_phone(phone: &str) -> Result<String, WaGatewayError> {
    let digits = phone_digits(phone);
    if digits.len() < 10 || digits.len() > 15 || !digits.starts_with("62") {
        return Err(WaGatewayError::new("Nomor WhatsApp tidak valid", false));
    }
    Ok(digits)
}

pub fn string_or_number(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

pub async fn send_dial_template(
    http: &reqwest::Client,
    config: &Config,
    phone: &str,
    template_name: &str,
    body_params: Value,
    ref_id: &str,
) -> Result<String, WaGatewayError> {
    let api_url = config.dial_api_url.trim();
    let api_key = config.dial_api_key.trim();
    let api_password = config.dial_api_password.trim();
    let client_sid = config.dial_client_sid.trim();
    if api_url.is_empty() || api_key.is_empty() || api_password.is_empty() || client_sid.is_empty() {
        return Err(WaGatewayError::new("Konfigurasi Dial.id API belum lengkap", false));
    }
    let to_phone = normalize_phone(phone).map_err(|e| e)?;
    let clean_ref_id: String = ref_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(30)
        .collect();
    let auth_token = sha256_hex(format!("{clean_ref_id}{api_key}{api_password}").as_bytes());
    let payload = json!({
        "clientSid": client_sid,
        "refId": clean_ref_id,
        "key": api_key,
        "to": to_phone,
        "template": {
            "name": template_name,
            "body": body_params,
        }
    });
    let response = http
        .post(api_url)
        .timeout(Duration::from_secs(15))
        .header("Authorization", auth_token)
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                WaGatewayError::new("Timeout menghubungi Dial.id API", true)
            } else {
                WaGatewayError::new(format!("Gagal menghubungi Dial.id API: {e}"), true)
            }
        })?;
    let status = response.status().as_u16();
    if status == 429 || status >= 500 {
        return Err(WaGatewayError::new(
            format!("Dial.id API mengembalikan HTTP {status}"),
            true,
        ));
    }
    let text = response.text().await.unwrap_or_default();
    if status >= 400 {
        let detail: String = text.trim().chars().take(240).collect();
        return Err(WaGatewayError::new(
            format!("Dial.id API menolak permintaan (HTTP {status}): {detail}"),
            false,
        ));
    }
    let Ok(data) = serde_json::from_str::<Value>(&text) else {
        return Ok(clean_ref_id);
    };
    if let Some(obj) = data.as_object() {
        let rc = obj
            .get("rc")
            .map(string_or_number)
            .unwrap_or_default()
            .trim()
            .to_string();
        if !rc.is_empty() && rc != "1" {
            let rm = obj
                .get("rm")
                .map(string_or_number)
                .unwrap_or_default();
            let rm = if rm.trim().is_empty() {
                "Permintaan ditolak Dial.id".to_string()
            } else {
                rm.trim().to_string()
            };
            let retryable = rc == "2" || rc == "5";
            return Err(WaGatewayError::new(
                format!("Dial.id API error (rc={rc}): {rm}"),
                retryable,
            ));
        }
        let inner = obj.get("data").filter(|d| d.is_object()).unwrap_or(&data);
        for key in ["message_id", "provider_message_id", "id", "refId"] {
            let val = inner
                .get(key)
                .filter(|v| !v.is_null())
                .or_else(|| obj.get(key))
                .map(string_or_number)
                .unwrap_or_default();
            if !val.trim().is_empty() {
                return Ok(val.trim().to_string());
            }
        }
    }
    Ok(clean_ref_id)
}
