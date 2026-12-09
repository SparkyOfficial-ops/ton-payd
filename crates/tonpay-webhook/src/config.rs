use serde::{Deserialize, Serialize};

/// Configuration for the Transactional Outbox webhook delivery worker.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookConfig {
    /// Shared HMAC-SHA256 secret used to compute `X-TonPay-Signature: t=<ts>,v1=<hmac_sha256>`.
    pub hmac_secret: String,
    /// Maximum delivery attempts before moving an event into the Dead Letter Queue (default 10 over ~24h).
    pub max_attempts: u32,
    /// Worker poll interval in milliseconds.
    pub poll_interval_ms: u64,
    /// Maximum due outbox events fetched per tick.
    pub batch_size: u32,
    /// Per-request HTTP delivery timeout in milliseconds.
    pub request_timeout_ms: u64,
    /// Custom backoff schedule in seconds (defaults to 10 steps over ~24 hours).
    #[serde(default = "default_backoff_schedule_sec")]
    pub backoff_schedule_sec: Vec<u64>,
}

pub fn default_backoff_schedule_sec() -> Vec<u64> {
    // 10 retry delays spanning ~24 hours:
    // 10s, 30s, 1m, 5m, 15m, 30m, 1h, 3h, 6h, 12h
    vec![
        10,
        30,
        60,
        300,
        900,
        1_800,
        3_600,
        10_800,
        21_600,
        43_200,
    ]
}

impl WebhookConfig {
    pub fn new(hmac_secret: impl Into<String>) -> Self {
        Self {
            hmac_secret: hmac_secret.into(),
            max_attempts: 10,
            poll_interval_ms: 1_000,
            batch_size: 25,
            request_timeout_ms: 8_000,
            backoff_schedule_sec: default_backoff_schedule_sec(),
        }
    }
}
