use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{DomainError, QueryId23, TonAddress};

/// Ironclad state machine for Highload Wallet v3 payout batches.
///
/// Key safety invariant:
/// Once a batch reaches `Sending` (a `sendBoc` attempt was initiated), it MUST NEVER be
/// automatically repacked under a new `query_id` until on-chain `is_processed(query_id)` returns
/// `false` AND blockchain time has passed `created_at_unix + timeout_sec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BatchState {
    Packing,
    Signed,
    Sending,
    Sent,
    Confirmed,
    ExpiredChecking,
    ExpiredSafeToRepack,
    ManualReview,
}

impl BatchState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Packing => "PACKING",
            Self::Signed => "SIGNED",
            Self::Sending => "SENDING",
            Self::Sent => "SENT",
            Self::Confirmed => "CONFIRMED",
            Self::ExpiredChecking => "EXPIRED_CHECKING",
            Self::ExpiredSafeToRepack => "EXPIRED_SAFE_TO_REPACK",
            Self::ManualReview => "MANUAL_REVIEW",
        }
    }

    /// Returns true if the batch has ever reached or passed the network broadcast stage.
    pub fn has_attempted_send(&self) -> bool {
        matches!(
            self,
            Self::Sending
                | Self::Sent
                | Self::Confirmed
                | Self::ExpiredChecking
                | Self::ExpiredSafeToRepack
                | Self::ManualReview
        )
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Confirmed | Self::ExpiredSafeToRepack)
    }

    /// Enforces allowed Highload Guard transitions.
    pub fn can_transition_to(&self, next: Self) -> bool {
        use BatchState::*;
        matches!(
            (self, next),
            (Packing, Signed)
                | (Packing, ExpiredSafeToRepack)
                | (Signed, Sending)
                | (Signed, ExpiredSafeToRepack)
                | (Sending, Sent)
                | (Sending, Confirmed)
                | (Sending, ExpiredChecking)
                | (Sending, ManualReview)
                | (Sent, Confirmed)
                | (Sent, ExpiredChecking)
                | (Sent, ManualReview)
                | (ExpiredChecking, Confirmed)
                | (ExpiredChecking, ExpiredSafeToRepack)
                | (ExpiredChecking, ManualReview)
                | (ManualReview, Confirmed)
                | (ManualReview, ExpiredSafeToRepack)
        )
    }

    pub fn validate_transition(&self, next: Self) -> Result<(), DomainError> {
        if self.can_transition_to(next) {
            Ok(())
        } else {
            Err(DomainError::InvalidStateTransition {
                from: self.as_str().to_string(),
                to: next.as_str().to_string(),
            })
        }
    }
}

impl fmt::Display for BatchState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BatchState {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "PACKING" => Ok(Self::Packing),
            "SIGNED" => Ok(Self::Signed),
            "SENDING" => Ok(Self::Sending),
            "SENT" => Ok(Self::Sent),
            "CONFIRMED" => Ok(Self::Confirmed),
            "EXPIRED_CHECKING" => Ok(Self::ExpiredChecking),
            "EXPIRED_SAFE_TO_REPACK" => Ok(Self::ExpiredSafeToRepack),
            "MANUAL_REVIEW" => Ok(Self::ManualReview),
            other => Err(DomainError::Validation(format!(
                "unknown batch state '{other}'"
            ))),
        }
    }
}

/// Persisted Highload v3 payout batch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoutBatch {
    pub id: String,
    pub wallet_address: TonAddress,
    pub query_id: QueryId23,
    pub created_at_unix: i64,
    pub timeout_sec: u32,
    pub boc_hash: Option<String>,
    pub boc_base64: Option<String>,
    pub state: BatchState,
    pub error_reason: Option<String>,
    pub item_count: u32,
    pub released_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl PayoutBatch {
    /// Earliest chain timestamp when the Highload v3 contract rejects this message as expired.
    pub fn expiry_unix(&self) -> i64 {
        self.created_at_unix + i64::from(self.timeout_sec)
    }
}

/// Operator resolution action for a `MANUAL_REVIEW` batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManualReviewResolution {
    /// Operator confirmed on-chain that the batch was executed.
    MarkConfirmed,
    /// Operator confirmed on-chain that the batch expired without execution and items should be requeued.
    SafeRepack,
    /// Operator wants to mark all items in the batch as permanently failed (no requeue).
    MarkFailed,
}
