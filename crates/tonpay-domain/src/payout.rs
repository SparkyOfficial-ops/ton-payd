use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Asset, DomainError, NanoAmount, TonAddress};

/// Lifecycle state of an individual payout request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayoutStatus {
    PendingApproval,
    Queued,
    Packing,
    Sending,
    Sent,
    Confirmed,
    Failed,
    Rejected,
    ManualReview,
}

impl PayoutStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PendingApproval => "PENDING_APPROVAL",
            Self::Queued => "QUEUED",
            Self::Packing => "PACKING",
            Self::Sending => "SENDING",
            Self::Sent => "SENT",
            Self::Confirmed => "CONFIRMED",
            Self::Failed => "FAILED",
            Self::Rejected => "REJECTED",
            Self::ManualReview => "MANUAL_REVIEW",
        }
    }
}

impl fmt::Display for PayoutStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PayoutStatus {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "PENDING_APPROVAL" => Ok(Self::PendingApproval),
            "QUEUED" => Ok(Self::Queued),
            "PACKING" => Ok(Self::Packing),
            "SENDING" => Ok(Self::Sending),
            "SENT" => Ok(Self::Sent),
            "CONFIRMED" => Ok(Self::Confirmed),
            "FAILED" => Ok(Self::Failed),
            "REJECTED" => Ok(Self::Rejected),
            "MANUAL_REVIEW" => Ok(Self::ManualReview),
            other => Err(DomainError::Validation(format!(
                "unknown payout status '{other}'"
            ))),
        }
    }
}

/// Input parameters for queuing an idempotent payout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePayoutInput {
    pub idempotency_key: String,
    pub recipient: TonAddress,
    pub asset: Asset,
    pub amount: NanoAmount,
    pub comment: Option<String>,
    pub bounce: Option<bool>,
    pub attach_ton: Option<NanoAmount>,
    pub forward_ton_amount: Option<NanoAmount>,
    pub webhook_url: Option<String>,
}

impl CreatePayoutInput {
    /// Deterministic SHA-256 fingerprint of payout parameters used to detect 409 Conflict
    /// when a caller reuses an `idempotency_key` with mismatched parameters.
    pub fn fingerprint(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.recipient.to_raw().as_bytes());
        h.update(b"|");
        h.update(self.asset.canonical_id().as_bytes());
        h.update(b"|");
        h.update(self.amount.as_u128().to_string().as_bytes());
        h.update(b"|");
        h.update(self.comment.as_deref().unwrap_or("").as_bytes());
        h.update(b"|");
        h.update(
            self.bounce
                .map(|b| if b { "1" } else { "0" })
                .unwrap_or("auto")
                .as_bytes(),
        );
        hex::encode(h.finalize())
    }
}

/// Persisted payout item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoutItem {
    pub id: String,
    pub idempotency_key: String,
    pub request_fingerprint: String,
    pub batch_id: Option<String>,
    pub recipient: TonAddress,
    pub asset: Asset,
    pub amount: NanoAmount,
    pub comment: Option<String>,
    pub bounce: bool,
    pub attach_ton: Option<NanoAmount>,
    pub forward_ton_amount: Option<NanoAmount>,
    pub status: PayoutStatus,
    pub error_reason: Option<String>,
    pub webhook_url: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
