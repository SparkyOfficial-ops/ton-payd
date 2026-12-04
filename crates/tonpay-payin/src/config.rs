use serde::{Deserialize, Serialize};
use tonpay_domain::{AssetWhitelist, JettonConfig, TonAddress};

/// Configuration for the non-custodial Pay-In module (requires NO private keys).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayInConfig {
    /// Public merchant address monitored for incoming TON and TEP-74 Jetton transfers.
    pub merchant_address: TonAddress,
    /// Public HTTP base URL used to construct hosted checkout URLs (`/pay/{id}`).
    pub public_base_url: String,
    /// Prefix for generated text payment memos (default `"tp_"` -> `"tp_<ulid>"`).
    pub memo_prefix: String,
    /// Default invoice TTL in seconds when caller doesn't specify one.
    pub default_ttl_sec: u64,
    /// Allowed amount tolerance in basis points (e.g., `10` = 0.10%) to classify `PAID` vs `PARTIAL`/`OVERPAID`.
    pub amount_tolerance_bps: u32,
    /// Indexer polling interval in milliseconds.
    pub poll_interval_ms: u64,
    /// Max transactions fetched per polling batch.
    pub fetch_limit: usize,
    /// Default webhook URL when an invoice doesn't specify an override.
    pub default_webhook_url: Option<String>,
    /// Strict whitelist of permitted TEP-74 Jetton master contracts.
    #[serde(default)]
    pub jettons: Vec<JettonConfig>,
}

impl PayInConfig {
    pub fn new(merchant_address: TonAddress) -> Self {
        Self {
            merchant_address,
            public_base_url: "http://127.0.0.1:8080".to_string(),
            memo_prefix: "tp_".to_string(),
            default_ttl_sec: 1800,
            amount_tolerance_bps: 0,
            poll_interval_ms: 2_000,
            fetch_limit: 50,
            default_webhook_url: None,
            jettons: Vec::new(),
        }
    }

    pub fn asset_whitelist(&self) -> AssetWhitelist {
        AssetWhitelist::new(self.jettons.clone())
    }
}
