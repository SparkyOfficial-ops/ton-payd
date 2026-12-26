use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Asset, DomainError, NanoAmount, TonAddress};

/// Lifecycle status of a Pay-In invoice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvoiceStatus {
    Pending,
    Partial,
    Paid,
    Overpaid,
    Expired,
}

impl InvoiceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Partial => "PARTIAL",
            Self::Paid => "PAID",
            Self::Overpaid => "OVERPAID",
            Self::Expired => "EXPIRED",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Paid | Self::Overpaid | Self::Expired)
    }
}

impl fmt::Display for InvoiceStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for InvoiceStatus {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "PENDING" => Ok(Self::Pending),
            "PARTIAL" => Ok(Self::Partial),
            "PAID" => Ok(Self::Paid),
            "OVERPAID" => Ok(Self::Overpaid),
            "EXPIRED" => Ok(Self::Expired),
            other => Err(DomainError::Validation(format!(
                "unknown invoice status '{other}'"
            ))),
        }
    }
}

/// Core non-custodial Pay-In invoice record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invoice {
    pub id: String,
    pub external_id: String,
    pub merchant_address: TonAddress,
    pub asset: Asset,
    pub expected_amount: NanoAmount,
    pub received_amount: NanoAmount,
    pub memo: String,
    pub status: InvoiceStatus,
    pub expires_at: DateTime<Utc>,
    pub metadata: Value,
    pub webhook_url: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Invoice {
    /// Computes the remaining amount needed to satisfy the invoice.
    pub fn remaining_amount(&self) -> NanoAmount {
        self.expected_amount.saturating_sub(self.received_amount)
    }

    /// Evaluates new status after crediting `new_received`, given tolerance in base units.
    pub fn evaluate_status(
        &self,
        new_received: NanoAmount,
        tolerance: NanoAmount,
    ) -> InvoiceStatus {
        let min_paid = self.expected_amount.saturating_sub(tolerance);
        let max_paid = self
            .expected_amount
            .checked_add(tolerance)
            .unwrap_or(NanoAmount(u128::MAX));

        if new_received.is_zero() {
            InvoiceStatus::Pending
        } else if new_received < min_paid {
            InvoiceStatus::Partial
        } else if new_received <= max_paid {
            InvoiceStatus::Paid
        } else {
            InvoiceStatus::Overpaid
        }
    }
}

/// Parameters for creating an idempotent Pay-In invoice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateInvoiceInput {
    pub external_id: String,
    pub asset: Asset,
    pub amount: NanoAmount,
    pub ttl_sec: u64,
    pub metadata: Value,
    pub webhook_url: Option<String>,
}

/// Ready-to-use payment payload returned to merchant/checkout UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoicePaymentPayload {
    pub invoice: Invoice,
    pub pay_address: String,
    pub comment: String,
    pub ton_deeplink: String,
    pub tonconnect_payload: Value,
    pub qr_svg: String,
    pub hosted_url: String,
}
