use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::DomainError;

/// Events emitted through the Transactional Outbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WebhookEventType {
    #[serde(rename = "invoice.paid")]
    InvoicePaid,
    #[serde(rename = "invoice.partial")]
    InvoicePartial,
    #[serde(rename = "invoice.overpaid")]
    InvoiceOverpaid,
    #[serde(rename = "invoice.expired")]
    InvoiceExpired,
    #[serde(rename = "payout.confirmed")]
    PayoutConfirmed,
    #[serde(rename = "payout.failed")]
    PayoutFailed,
    #[serde(rename = "batch.manual_review")]
    BatchManualReview,
}

impl WebhookEventType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InvoicePaid => "invoice.paid",
            Self::InvoicePartial => "invoice.partial",
            Self::InvoiceOverpaid => "invoice.overpaid",
            Self::InvoiceExpired => "invoice.expired",
            Self::PayoutConfirmed => "payout.confirmed",
            Self::PayoutFailed => "payout.failed",
            Self::BatchManualReview => "batch.manual_review",
        }
    }
}

impl fmt::Display for WebhookEventType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WebhookEventType {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "invoice.paid" => Ok(Self::InvoicePaid),
            "invoice.partial" => Ok(Self::InvoicePartial),
            "invoice.overpaid" => Ok(Self::InvoiceOverpaid),
            "invoice.expired" => Ok(Self::InvoiceExpired),
            "payout.confirmed" => Ok(Self::PayoutConfirmed),
            "payout.failed" => Ok(Self::PayoutFailed),
            "batch.manual_review" => Ok(Self::BatchManualReview),
            other => Err(DomainError::Validation(format!(
                "unknown webhook event type '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WebhookStatus {
    Pending,
    Delivered,
    Dlq,
}

impl WebhookStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Delivered => "DELIVERED",
            Self::Dlq => "DLQ",
        }
    }
}

impl fmt::Display for WebhookStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WebhookStatus {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "PENDING" => Ok(Self::Pending),
            "DELIVERED" => Ok(Self::Delivered),
            "DLQ" => Ok(Self::Dlq),
            other => Err(DomainError::Validation(format!(
                "unknown webhook status '{other}'"
            ))),
        }
    }
}

/// Persisted outbox record guaranteed to be committed atomically with domain state changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookOutboxItem {
    pub id: String,
    pub event_type: WebhookEventType,
    pub payload_json: Value,
    pub target_url: String,
    pub attempts: u32,
    pub next_retry_at: DateTime<Utc>,
    pub last_error: Option<String>,
    pub status: WebhookStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
