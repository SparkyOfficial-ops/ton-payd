use serde::{Deserialize, Serialize};
use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_ton::{
    DEFAULT_JETTON_ATTACH_TON, DEFAULT_JETTON_FORWARD_TON, HIGHLOAD_V3_DEFAULT_SUBWALLET_ID,
    HIGHLOAD_V3_DEFAULT_TIMEOUT_SEC,
};

use crate::policy::PolicyConfig;

/// Configuration for the Highload Wallet v3 Pay-Out Guard engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoutConfig {
    pub wallet_address: TonAddress,
    pub subwallet_id: u32,
    pub wallet_timeout_sec: u32,
    /// Extra safety margin added on top of `wallet_timeout_sec` before reusing a released 23-bit slot
    /// or confirming on-chain expiry (`released_at + wallet_timeout + safety_margin`).
    pub slot_safety_margin_sec: u32,
    /// Maximum items per payout batch (up to 254 single list; >254 uses recursive lists, e.g., 500–1000).
    pub max_batch_size: usize,
    /// Maximum wait duration before flushing a partial batch.
    pub max_wait_ms: u64,
    /// Background polling interval for checking sent/expired batches.
    pub poll_interval_ms: u64,
    /// Minimum TON safety gas reserve left untouched on the Highload wallet.
    pub gas_reserve_nano: NanoAmount,
    /// Estimated TON gas per outbound transfer action.
    pub gas_per_action_nano: NanoAmount,
    /// Default TON attached to TEP-74 `transfer` messages when caller doesn't override.
    pub default_jetton_attach_ton: NanoAmount,
    /// Default TON forwarded inside TEP-74 `transfer_notification`.
    pub default_jetton_forward_ton: NanoAmount,
    /// Default webhook URL for payout and `batch.manual_review` alerts.
    pub default_webhook_url: Option<String>,
    /// Grace seconds after `created_at_unix + timeout_sec` before declaring an unconfirmed batch
    /// expired & checking `is_processed(query_id)` on-chain.
    pub expiry_check_grace_sec: i64,
    /// If RPC `is_processed` fails this many consecutive times after expiry, escalate to `MANUAL_REVIEW`.
    pub max_expiry_check_errors: u32,
    /// Financial limits, whitelist/blacklist, and manual-approval thresholds.
    #[serde(default)]
    pub policy: PolicyConfig,
}

impl PayoutConfig {
    pub fn new(wallet_address: TonAddress) -> Self {
        Self {
            wallet_address,
            subwallet_id: HIGHLOAD_V3_DEFAULT_SUBWALLET_ID,
            wallet_timeout_sec: HIGHLOAD_V3_DEFAULT_TIMEOUT_SEC,
            slot_safety_margin_sec: 60,
            max_batch_size: 254,
            max_wait_ms: 2_000,
            poll_interval_ms: 1_500,
            gas_reserve_nano: NanoAmount::new(100_000_000), // 0.1 TON reserve
            gas_per_action_nano: NanoAmount::new(15_000_000), // 0.015 TON per action
            default_jetton_attach_ton: DEFAULT_JETTON_ATTACH_TON,
            default_jetton_forward_ton: DEFAULT_JETTON_FORWARD_TON,
            default_webhook_url: None,
            expiry_check_grace_sec: 15,
            max_expiry_check_errors: 3,
            policy: PolicyConfig::permissive(),
        }
    }

    /// Computes exact `available_after_unix` timestamp when releasing a 23-bit query_id slot.
    pub fn slot_available_after(&self, released_at_unix: i64) -> i64 {
        released_at_unix
            + i64::from(self.wallet_timeout_sec)
            + i64::from(self.slot_safety_margin_sec)
    }
}
