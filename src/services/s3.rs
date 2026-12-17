use std::{path::Path, time::Duration};

use chrono::Utc;
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::config::Config;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug)]
pub struct S3StorageError(pub String);

impl std::fmt::Display for S3StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

fn sign(key: &[u8], message: &str) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac key");
    mac.update(message.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

fn signing_key(secret_key: &str, date_stamp: &str, region: &str) -> Vec<u8> {
    let k_date = sign(format!("AWS4{secret_key}").as_bytes(), date_stamp);
    let k_region = sign(&k_date, region);
    let k_service = sign(&k_region, "s3");
    sign(&k_service, "aws4_request")
}

fn normalized_endpoint(raw: &str) -> String {
    let clean = raw.trim().trim_end_matches('/');
    if clean.is_empty() {
        return String::new();
    }
    if clean.starts_with("http://") || clean.starts_with("https://") {
        clean.to_string()
    } else {
        format!("https://{clean}")
    }
}

fn percent_encode(input: &str, safe: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '~' || safe.contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn build_object_key(config: &Config, filename: &str) -> String {
    let prefix = config.s3_prefix.trim_matches('/');
    let clean_name = filename.trim_start_matches('/');
    if prefix.is_empty() {
        clean_name.to_string()
    } else {
        format!("{prefix}/{clean_name}")
    }
}

fn canonical_uri(bucket: &str, object_key: &str) -> String {
    let encoded_key = percent_encode(object_key.trim_start_matches('/'), "/");
    format!("/{}/{}", bucket.trim_matches('/'), encoded_key)
}

fn host_of(endpoint: &str) -> String {
    url::Url::parse(endpoint)
        .ok()
        .and_then(|u| u.host_str().map(|h| match u.port() {
            Some(p) => format!("{h}:{p}"),
            None => h.to_string(),
        }))
        .unwrap_or_default()
}

fn build_signed_headers(
    method: &str,
    canonical_uri: &str,
    host: &str,
    region: &str,
    access_key: &str,
    secret_key: &str,
    payload_hash: &str,
    content_type: Option<&str>,
) -> Vec<(String, String)> {
    let now = Utc::now();
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();
    let mut headers: Vec<(String, String)> = vec![
        ("host".to_string(), host.to_string()),
        ("x-amz-content-sha256".to_string(), payload_hash.to_string()),
        ("x-amz-date".to_string(), amz_date.clone()),
    ];
    if let Some(ct) = content_type {
        headers.push(("content-type".to_string(), ct.to_string()));
    }
    headers.sort_by(|a, b| a.0.cmp(&b.0));
    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_headers = headers.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        crate::util::sha256_hex(canonical_request.as_bytes())
    );
    let key = signing_key(secret_key, &date_stamp, region);
    let signature = crate::util::hmac_sha256_hex(&key, string_to_sign.as_bytes());
    headers.retain(|(k, _)| k != "host");
    headers.push((
        "Authorization".to_string(),
        format!(
            "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={signed_headers}, Signature={signature}"
        ),
    ));
    headers
}

pub async fn upload_file_to_s3(
    http: &reqwest::Client,
    config: &Config,
    path: &Path,
    filename: &str,
    content_type: &str,
) -> Result<String, S3StorageError> {
    if !config.s3_enabled() {
        return Err(S3StorageError("Konfigurasi S3 belum lengkap".to_string()));
    }
    let endpoint = normalized_endpoint(&config.s3_endpoint);
    let host = host_of(&endpoint);
    let bucket = config.s3_bucket.trim_matches('/');
    let region = if config.s3_region.trim().is_empty() { "us-east-1" } else { config.s3_region.trim() };
    let access_key = config.s3_access_key_id.trim();
    let secret_key = config.s3_secret_access_key.trim();
    let object_key = build_object_key(config, filename);
    let uri = canonical_uri(bucket, &object_key);
    let data = tokio::fs::read(path)
        .await
        .map_err(|e| S3StorageError(format!("Gagal membaca file untuk S3: {e}")))?;
    let payload_hash = crate::util::sha256_hex(&data);
    let mut headers = build_signed_headers(
        "PUT",
        &uri,
        &host,
        region,
        access_key,
        secret_key,
        &payload_hash,
        Some(content_type),
    );
    headers.push(("Content-Length".to_string(), data.len().to_string()));
    let url = format!("{endpoint}{uri}");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| http.clone());
    let mut req = client.put(&url);
    for (k, v) in &headers {
        req = req.header(k, v);
    }
    let resp = req
        .body(data)
        .send()
        .await
        .map_err(|e| S3StorageError(format!("Gagal menghubungi S3 storage: {e}")))?;
    let status = resp.status().as_u16();
    if !matches!(status, 200 | 201 | 204) {
        let text = resp.text().await.unwrap_or_default();
        let detail: String = text.chars().take(300).collect();
        return Err(S3StorageError(format!("S3 upload gagal (HTTP {status}): {detail}")));
    }
    Ok(object_key)
}

pub async fn delete_s3_object(http: &reqwest::Client, config: &Config, filename: &str) -> Result<(), S3StorageError> {
    if !config.s3_enabled() {
        return Ok(());
    }
    let endpoint = normalized_endpoint(&config.s3_endpoint);
    let host = host_of(&endpoint);
    let bucket = config.s3_bucket.trim_matches('/');
    let region = if config.s3_region.trim().is_empty() { "us-east-1" } else { config.s3_region.trim() };
    let access_key = config.s3_access_key_id.trim();
    let secret_key = config.s3_secret_access_key.trim();
    let object_key = build_object_key(config, filename);
    let uri = canonical_uri(bucket, &object_key);
    let payload_hash = crate::util::sha256_hex(b"");
    let headers = build_signed_headers("DELETE", &uri, &host, region, access_key, secret_key, &payload_hash, None);
    let mut req = http.delete(format!("{endpoint}{uri}")).timeout(Duration::from_secs(15));
    for (k, v) in &headers {
        req = req.header(k, v);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| S3StorageError(format!("Gagal menghubungi S3 storage: {e}")))?;
    let status = resp.status().as_u16();
    if !matches!(status, 200 | 202 | 204 | 404) {
        return Err(S3StorageError(format!("S3 delete gagal (HTTP {status})")));
    }
    Ok(())
}

pub fn presign_s3_get_url(config: &Config, filename: &str, expires_seconds: Option<i64>) -> Result<String, S3StorageError> {
    if !config.s3_enabled() {
        return Err(S3StorageError("Konfigurasi S3 belum lengkap".to_string()));
    }
    let endpoint = normalized_endpoint(&config.s3_endpoint);
    let host = host_of(&endpoint);
    let bucket = config.s3_bucket.trim_matches('/');
    let region = if config.s3_region.trim().is_empty() { "us-east-1" } else { config.s3_region.trim() };
    let access_key = config.s3_access_key_id.trim();
    let secret_key = config.s3_secret_access_key.trim();
    let raw_ttl = expires_seconds.unwrap_or(config.s3_presign_ttl_seconds);
    let ttl = raw_ttl.clamp(60, 604_800);
    let object_key = build_object_key(config, filename);
    let uri = canonical_uri(bucket, &object_key);
    let now = Utc::now();
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();
    let scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let mut query_params = vec![
        ("X-Amz-Algorithm".to_string(), "AWS4-HMAC-SHA256".to_string()),
        ("X-Amz-Credential".to_string(), format!("{access_key}/{scope}")),
        ("X-Amz-Date".to_string(), amz_date.clone()),
        ("X-Amz-Expires".to_string(), ttl.to_string()),
        ("X-Amz-SignedHeaders".to_string(), "host".to_string()),
    ];
    query_params.sort_by(|a, b| a.0.cmp(&b.0));
    let canonical_query = query_params
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k, ""), percent_encode(v, "")))
        .collect::<Vec<_>>()
        .join("&");
    let canonical_request = format!(
        "GET\n{uri}\n{canonical_query}\nhost:{host}\n\nhost\nUNSIGNED-PAYLOAD"
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        crate::util::sha256_hex(canonical_request.as_bytes())
    );
    let key = signing_key(secret_key, &date_stamp, region);
    let signature = crate::util::hmac_sha256_hex(&key, string_to_sign.as_bytes());
    Ok(format!("{endpoint}{uri}?{canonical_query}&X-Amz-Signature={signature}"))
}
