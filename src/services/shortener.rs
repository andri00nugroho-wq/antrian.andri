use std::time::Duration;

use crate::state::AppState;

pub async fn shorten_url(state: &AppState, target_url: &str) -> String {
    let cfg = &state.config;
    let api_url = cfg.shortener_api_url.trim();
    let api_key = cfg.shortener_api_key.trim();
    if !cfg.shortener_enabled || api_url.is_empty() || api_key.is_empty() {
        return target_url.to_string();
    }
    let resp = state
        .http
        .post(api_url)
        .timeout(Duration::from_millis(1500))
        .header("X-API-Key", api_key)
        .json(&serde_json::json!({ "url": target_url }))
        .send()
        .await;
    if let Ok(resp) = resp {
        let status = resp.status().as_u16();
        if status == 200 || status == 201 {
            if let Ok(data) = resp.json::<serde_json::Value>().await {
                if let Some(short) = data.get("short_url").and_then(|v| v.as_str()) {
                    let short = short.trim();
                    if short.starts_with("https://") || short.starts_with("http://") {
                        return short.to_string();
                    }
                }
            }
        } else {
            tracing::warn!(status, "Shortlink worker returned non-success; using original URL");
        }
    }
    target_url.to_string()
}
