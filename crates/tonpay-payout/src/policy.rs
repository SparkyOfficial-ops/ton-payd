use std::collections::{HashMap, HashSet};

use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use tonpay_domain::{CreatePayoutInput, NanoAmount, TonAddress};
use tonpay_store::Store;

use crate::PayoutError;

/// Financial safety limits & address policies enforced before any payout enters the signing queue.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PolicyConfig {
    /// Maximum single payout per asset canonical ID (e.g., `"TON"` or `"JETTON:0:..."`).
    #[serde(default)]
    pub max_single_payout: HashMap<String, NanoAmount>,
    /// Rolling 1-hour total spend cap per asset canonical ID.
    #[serde(default)]
    pub max_hourly_payout: HashMap<String, NanoAmount>,
    /// Rolling 24-hour total spend cap per asset canonical ID.
    #[serde(default)]
    pub max_daily_payout: HashMap<String, NanoAmount>,
    /// Amounts strictly greater than this threshold require manual operator approval (`PENDING_APPROVAL`).
    #[serde(default)]
    pub manual_approval_threshold: HashMap<String, NanoAmount>,
    /// Optional strict destination whitelist (when non-empty, all other addresses are rejected).
    #[serde(default)]
    pub address_whitelist: HashSet<TonAddress>,
    /// Destination blacklist (always rejected).
    #[serde(default)]
    pub address_blacklist: HashSet<TonAddress>,
}

impl PolicyConfig {
    pub fn permissive() -> Self {
        Self::default()
    }
}

/// Outcome of evaluating a payout request against `PolicyConfig`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDecision {
    Allow,
    RequireManualApproval { reason: String },
    Reject { reason: String },
}

/// Policy Guard evaluating per-tx caps, hourly/daily velocity limits, manual approval thresholds,
/// and address whitelist/blacklist rules.
pub struct PolicyGuard {
    config: PolicyConfig,
}

impl PolicyGuard {
    pub fn new(config: PolicyConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &PolicyConfig {
        &self.config
    }

    pub async fn evaluate(
        &self,
        store: &dyn Store,
        input: &CreatePayoutInput,
    ) -> Result<PolicyDecision, PayoutError> {
        if self.config.address_blacklist.contains(&input.recipient) {
            return Ok(PolicyDecision::Reject {
                reason: format!(
                    "recipient {} is blacklisted by payout policy",
                    input.recipient.to_non_bounceable()
                ),
            });
        }

        if !self.config.address_whitelist.is_empty()
            && !self.config.address_whitelist.contains(&input.recipient)
        {
            return Ok(PolicyDecision::Reject {
                reason: format!(
                    "recipient {} is not in the configured payout address whitelist",
                    input.recipient.to_non_bounceable()
                ),
            });
        }

        let asset_key = input.asset.canonical_id();

        if let Some(&max_single) = self.config.max_single_payout.get(&asset_key) {
            if input.amount > max_single {
                return Ok(PolicyDecision::Reject {
                    reason: format!(
                        "payout amount {} exceeds max_single_payout {} for {}",
                        input.amount, max_single, asset_key
                    ),
                });
            }
        }

        let now = Utc::now();

        if let Some(&max_hourly) = self.config.max_hourly_payout.get(&asset_key) {
            let spent_1h = store
                .sum_payout_amount_since(&input.asset, now - Duration::hours(1))
                .await?;
            let projected = spent_1h.checked_add(input.amount)?;
            if projected > max_hourly {
                return Ok(PolicyDecision::Reject {
                    reason: format!(
                        "hourly limit exceeded for {}: spent={} + requested={} > limit={}",
                        asset_key, spent_1h, input.amount, max_hourly
                    ),
                });
            }
        }

        if let Some(&max_daily) = self.config.max_daily_payout.get(&asset_key) {
            let spent_24h = store
                .sum_payout_amount_since(&input.asset, now - Duration::hours(24))
                .await?;
            let projected = spent_24h.checked_add(input.amount)?;
            if projected > max_daily {
                return Ok(PolicyDecision::Reject {
                    reason: format!(
                        "daily limit exceeded for {}: spent={} + requested={} > limit={}",
                        asset_key, spent_24h, input.amount, max_daily
                    ),
                });
            }
        }

        if let Some(&threshold) = self.config.manual_approval_threshold.get(&asset_key) {
            if input.amount > threshold {
                return Ok(PolicyDecision::RequireManualApproval {
                    reason: format!(
                        "amount {} exceeds manual_approval_threshold {} for {}",
                        input.amount, threshold, asset_key
                    ),
                });
            }
        }

        Ok(PolicyDecision::Allow)
    }
}
