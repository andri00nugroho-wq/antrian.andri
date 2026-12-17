const YOUTUBE_HOSTS: [&str; 8] = [
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtube-nocookie.com",
    "www.youtube-nocookie.com",
    "youtu.be",
    "www.youtu.be",
];

fn is_valid_video_id(id: &str) -> bool {
    id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn is_youtube_host(value: &str) -> bool {
    match url::Url::parse(value.trim()) {
        Ok(parsed) => parsed
            .host_str()
            .map(|h| YOUTUBE_HOSTS.contains(&h.to_lowercase().trim_end_matches('.')))
            .unwrap_or(false),
        Err(_) => false,
    }
}

pub fn normalize_youtube_url(value: &str) -> Option<String> {
    let parsed = url::Url::parse(value.trim()).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let hostname = parsed.host_str()?.to_lowercase();
    let hostname = hostname.trim_end_matches('.');
    if !YOUTUBE_HOSTS.contains(&hostname) {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    match parsed.port() {
        None | Some(443) => {}
        Some(_) => return None,
    }
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|parts| parts.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let mut video_id = String::new();
    if hostname == "youtu.be" || hostname == "www.youtu.be" {
        video_id = segments.first().copied().unwrap_or("").to_string();
    } else if parsed.path().trim_end_matches('/') == "/watch" {
        for (k, v) in parsed.query_pairs() {
            if k == "v" {
                video_id = v.to_string();
                break;
            }
        }
    } else if segments.len() >= 2 && matches!(segments[0], "embed" | "shorts" | "live") {
        video_id = segments[1].to_string();
    }
    if !is_valid_video_id(&video_id) {
        return None;
    }
    Some(format!("https://www.youtube.com/watch?v={video_id}"))
}
