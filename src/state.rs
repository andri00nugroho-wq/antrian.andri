use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{config::Config, ws::WsHub};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
    pub ws: WsHub,
    pub http: reqwest::Client,
    pub settings_cache: SettingsCache,
    pub rate: Arc<RateLimiter>,
    pub video: Arc<VideoPlayback>,
    pub gold_cache: Arc<Mutex<Option<(DateTime<Utc>, Value)>>>,
    pub lm_rei_cache: Arc<Mutex<Option<LmReiCacheEntry>>>,
    pub rei_cache: Arc<Mutex<Option<(Instant, Vec<crate::services::rei_branches::ReiBranch>)>>>,
    pub crm_phone_cache: Arc<Mutex<HashMap<String, (Instant, Option<CrmPhoneHit>)>>>,
    pub crm_list_cache: Arc<Mutex<HashMap<String, (Instant, Value)>>>,
    pub staff_cache: Arc<Mutex<Option<StaffCacheEntry>>>,
    pub monitor: Arc<MonitorState>,
    pub external_usage: Arc<Mutex<ExternalUsage>>,
    pub tts_cache: Arc<Mutex<HashMap<String, Arc<Vec<u8>>>>>,
    pub idem_cache: Arc<Mutex<HashMap<String, (Instant, Value)>>>,
    pub idem_locks: Arc<Mutex<HashMap<String, Instant>>>,
    pub work_notify: Arc<tokio::sync::Notify>,
}

#[derive(Debug, Clone)]
pub struct CrmPhoneHit {
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct LmReiCacheEntry {
    pub fetched_at: DateTime<Utc>,
    pub data: Value,
}

#[derive(Debug, Clone)]
pub struct StaffCacheEntry {
    pub synced_at: DateTime<Utc>,
    pub entries: Vec<crate::services::staff_directory::StaffSheetEntry>,
}

#[allow(dead_code)]
#[derive(Default)]
pub struct MonitorState {
    pub last_event_by_ext_counter: Mutex<HashMap<String, i64>>,
    pub counter_state: Mutex<HashMap<Uuid, Value>>,
    pub call_ids: Mutex<HashMap<Uuid, (String, Option<String>)>>,
    pub poll_last_id: Mutex<Option<i64>>,
    pub poll_cursor_initialized: Mutex<bool>,
}

#[derive(Default)]
pub struct ExternalUsage {
    pub day: String,
    pub requests: u64,
    pub bytes: u64,
}

impl ExternalUsage {
    pub fn roll(&mut self, today: &str) {
        if self.day != today {
            self.day = today.to_string();
            self.requests = 0;
            self.bytes = 0;
        }
    }
}

#[derive(Default)]
pub struct SettingsCache {
    pub global: Mutex<Option<(Instant, serde_json::Map<String, Value>)>>,
    pub branches: Mutex<HashMap<Uuid, (Instant, serde_json::Map<String, Value>)>>,
}

impl Clone for SettingsCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl SettingsCache {
    pub fn invalidate(&self, branch_id: Option<Uuid>) {
        match branch_id {
            None => {
                *self.global.lock().unwrap() = None;
                self.branches.lock().unwrap().clear();
            }
            Some(id) => {
                self.branches.lock().unwrap().remove(&id);
            }
        }
    }
}

#[derive(Default)]
pub struct RateLimiter {
    hits: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn check(&self, category: &str, identifier: &str, limit: u32, window_seconds: u64) -> (bool, u32, u32) {
        let key = format!("antrian:rate:{category}:{identifier}");
        let now = Instant::now();
        let mut guard = self.hits.lock().unwrap();
        let hits = guard.entry(key).or_default();
        while let Some(front) = hits.front() {
            if *front + Duration::from_secs(window_seconds) <= now {
                hits.pop_front();
            } else {
                break;
            }
        }
        if hits.len() >= limit as usize {
            let wait = hits
                .front()
                .map(|f| (*f + Duration::from_secs(window_seconds)).saturating_duration_since(now))
                .unwrap_or(Duration::from_secs(1));
            let retry_after = wait.as_secs().max(1) as u32;
            return (false, 0, retry_after);
        }
        hits.push_back(now);
        let remaining = limit.saturating_sub(hits.len() as u32);
        (true, remaining, window_seconds.max(1) as u32)
    }

    pub fn enforce(
        &self,
        category: &str,
        identifier: &str,
        limit: u32,
        window_seconds: u64,
    ) -> Result<Vec<(String, String)>, crate::error::AppError> {
        let (allowed, remaining, reset) = self.check(category, identifier, limit, window_seconds);
        let headers = vec![
            ("X-RateLimit-Limit".to_string(), limit.to_string()),
            ("X-RateLimit-Remaining".to_string(), remaining.to_string()),
            ("X-RateLimit-Reset".to_string(), reset.to_string()),
        ];
        if !allowed {
            let mut err = crate::error::AppError::too_many("Terlalu banyak permintaan. Silakan coba lagi nanti.");
            for (k, v) in &headers {
                err = err.with_header(k, v.clone());
            }
            err = err.with_header("Retry-After", reset.to_string());
            return Err(err);
        }
        Ok(headers)
    }
}

#[derive(Default)]
struct VideoInner {
    leases: HashMap<String, Instant>,
    queue: Vec<String>,
    heartbeats: HashMap<String, Instant>,
}

#[derive(Default)]
pub struct VideoPlayback {
    inner: Mutex<VideoInner>,
}

pub struct VideoLease {
    pub granted: bool,
    pub position: i64,
}

impl VideoPlayback {
    const TTL: Duration = Duration::from_secs(30);
    const MAX_SLOTS: usize = 10;

    pub fn update(&self, user_id: Uuid, client_id: Uuid, release: bool) -> VideoLease {
        let member = format!("{user_id}:{client_id}");
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap();
        inner.leases.retain(|_, exp| *exp > now);
        inner.heartbeats.retain(|_, exp| *exp > now);
        let promote = |inner: &mut VideoInner| {
            while inner.leases.len() < Self::MAX_SLOTS {
                if inner.queue.is_empty() {
                    break;
                }
                let candidate = inner.queue.remove(0);
                if inner.heartbeats.contains_key(&candidate) {
                    inner.leases.insert(candidate, now + Self::TTL);
                }
            }
        };
        if release {
            inner.leases.remove(&member);
            inner.queue.retain(|m| m != &member);
            inner.heartbeats.remove(&member);
            promote(&mut inner);
            return VideoLease { granted: false, position: 0 };
        }
        inner.heartbeats.insert(member.clone(), now + Self::TTL);
        if inner.leases.contains_key(&member) {
            inner.leases.insert(member.clone(), now + Self::TTL);
            inner.queue.retain(|m| m != &member);
            return VideoLease { granted: true, position: 0 };
        }
        if !inner.queue.contains(&member) {
            inner.queue.push(member.clone());
        }
        promote(&mut inner);
        if inner.leases.contains_key(&member) {
            return VideoLease { granted: true, position: 0 };
        }
        let position = inner.queue.iter().position(|m| m == &member).map(|i| i as i64 + 1).unwrap_or(1);
        VideoLease { granted: false, position }
    }
}

impl AppState {
    pub fn new(pool: PgPool, config: Config) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(5))
            .user_agent("AntrianREI/1.0 (+https://rajaemasindonesia.co.id)")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            pool,
            config: Arc::new(config),
            ws: WsHub::new(),
            http,
            settings_cache: SettingsCache::default(),
            rate: Arc::new(RateLimiter::default()),
            video: Arc::new(VideoPlayback::default()),
            gold_cache: Arc::new(Mutex::new(None)),
            lm_rei_cache: Arc::new(Mutex::new(None)),
            rei_cache: Arc::new(Mutex::new(None)),
            crm_phone_cache: Arc::new(Mutex::new(HashMap::new())),
            crm_list_cache: Arc::new(Mutex::new(HashMap::new())),
            staff_cache: Arc::new(Mutex::new(None)),
            monitor: Arc::new(MonitorState::default()),
            external_usage: Arc::new(Mutex::new(ExternalUsage::default())),
            tts_cache: Arc::new(Mutex::new(HashMap::new())),
            idem_cache: Arc::new(Mutex::new(HashMap::new())),
            idem_locks: Arc::new(Mutex::new(HashMap::new())),
            work_notify: Arc::new(tokio::sync::Notify::new()),
        }
    }
}
