use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tonpay_domain::{
    BatchState, Invoice, InvoicePaymentPayload, ManualReviewResolution, PayoutBatch, PayoutItem,
    WebhookOutboxItem,
};
use tonpay_payout::BatchInspection;
use utoipa::ToSchema;

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateInvoiceDto {
    /// Amount in smallest base units (nanotons or Jetton base units) as decimal string.
    #[schema(example = "1500000000")]
    pub amount: String,
    /// `"TON"`, a whitelisted Jetton symbol (`"USDT"`), or Jetton master address.
    #[schema(example = "TON")]
    pub asset: String,
    /// Invoice lifetime in seconds (optional; falls back to server default).
    #[serde(default)]
    pub ttl_sec: u64,
    /// Caller-supplied idempotency key (`UNIQUE`).
    #[schema(example = "order-2026-0001")]
    pub external_id: String,
    /// Arbitrary JSON metadata echoed in webhooks.
    #[serde(default = "default_json_object")]
    pub metadata: Value,
    /// Optional per-invoice webhook URL override.
    pub webhook_url: Option<String>,
}

fn default_json_object() -> Value {
    Value::Object(Default::default())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InvoiceDto {
    pub id: String,
    pub external_id: String,
    pub merchant_address: String,
    pub asset: String,
    pub expected_amount: String,
    pub received_amount: String,
    pub memo: String,
    pub status: String,
    pub expires_at: DateTime<Utc>,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<Invoice> for InvoiceDto {
    fn from(inv: Invoice) -> Self {
        Self {
            id: inv.id,
            external_id: inv.external_id,
            merchant_address: inv.merchant_address.to_non_bounceable(),
            asset: inv.asset.canonical_id(),
            expected_amount: inv.expected_amount.as_u128().to_string(),
            received_amount: inv.received_amount.as_u128().to_string(),
            memo: inv.memo,
            status: inv.status.as_str().to_string(),
            expires_at: inv.expires_at,
            metadata: inv.metadata,
            created_at: inv.created_at,
            updated_at: inv.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InvoicePaymentResponseDto {
    pub invoice: InvoiceDto,
    pub pay_address: String,
    pub comment: String,
    pub ton_deeplink: String,
    pub tonconnect_payload: Value,
    pub qr_svg: String,
    pub hosted_url: String,
}

impl From<InvoicePaymentPayload> for InvoicePaymentResponseDto {
    fn from(p: InvoicePaymentPayload) -> Self {
        Self {
            invoice: p.invoice.into(),
            pay_address: p.pay_address,
            comment: p.comment,
            ton_deeplink: p.ton_deeplink,
            tonconnect_payload: p.tonconnect_payload,
            qr_svg: p.qr_svg,
            hosted_url: p.hosted_url,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreatePayoutDto {
    /// Mandatory caller-supplied idempotency key. Reusing with different parameters returns 409 Conflict.
    #[schema(example = "withdraw-user42-001")]
    pub idempotency_key: String,
    /// Recipient TON address (raw or user-friendly EQ.../UQ...).
    pub recipient: String,
    /// `"TON"` or Jetton master address.
    #[schema(example = "TON")]
    pub asset: String,
    /// Amount in smallest base units (decimal string).
    #[schema(example = "5000000000")]
    pub amount: String,
    pub comment: Option<String>,
    pub bounce: Option<bool>,
    pub attach_ton: Option<String>,
    pub forward_ton_amount: Option<String>,
    pub webhook_url: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PayoutDto {
    pub id: String,
    pub idempotency_key: String,
    pub batch_id: Option<String>,
    pub recipient: String,
    pub asset: String,
    pub amount: String,
    pub comment: Option<String>,
    pub bounce: bool,
    pub status: String,
    pub error_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<PayoutItem> for PayoutDto {
    fn from(p: PayoutItem) -> Self {
        Self {
            id: p.id,
            idempotency_key: p.idempotency_key,
            batch_id: p.batch_id,
            recipient: p.recipient.to_non_bounceable(),
            asset: p.asset.canonical_id(),
            amount: p.amount.as_u128().to_string(),
            comment: p.comment,
            bounce: p.bounce,
            status: p.status.as_str().to_string(),
            error_reason: p.error_reason,
            created_at: p.created_at,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RejectPayoutDto {
    pub reason: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BatchDto {
    pub id: String,
    pub wallet_address: String,
    pub query_id: u32,
    pub shift: u16,
    pub bit_number: u16,
    pub created_at_unix: i64,
    pub timeout_sec: u32,
    pub boc_hash: Option<String>,
    pub state: String,
    pub error_reason: Option<String>,
    pub item_count: u32,
    pub released_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<PayoutBatch> for BatchDto {
    fn from(b: PayoutBatch) -> Self {
        Self {
            id: b.id,
            wallet_address: b.wallet_address.to_bounceable(),
            query_id: b.query_id.to_raw(),
            shift: b.query_id.shift(),
            bit_number: b.query_id.bit_number(),
            created_at_unix: b.created_at_unix,
            timeout_sec: b.timeout_sec,
            boc_hash: b.boc_hash,
            state: b.state.as_str().to_string(),
            error_reason: b.error_reason,
            item_count: b.item_count,
            released_at: b.released_at,
            created_at: b.created_at,
            updated_at: b.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BatchInspectionDto {
    pub batch: BatchDto,
    pub items: Vec<PayoutDto>,
    pub on_chain_processed: Option<bool>,
}

impl From<BatchInspection> for BatchInspectionDto {
    fn from(i: BatchInspection) -> Self {
        Self {
            batch: i.batch.into(),
            items: i.items.into_iter().map(Into::into).collect(),
            on_chain_processed: i.on_chain_processed,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ResolveBatchDto {
    /// One of `"mark_confirmed"`, `"safe_repack"`, `"mark_failed"`.
    #[schema(example = "safe_repack")]
    pub resolution: String,
    #[schema(example = "Verified on tonviewer after expiry")]
    pub note: String,
}

impl ResolveBatchDto {
    pub fn parse_resolution(&self) -> Option<ManualReviewResolution> {
        match self.resolution.as_str() {
            "mark_confirmed" => Some(ManualReviewResolution::MarkConfirmed),
            "safe_repack" => Some(ManualReviewResolution::SafeRepack),
            "mark_failed" => Some(ManualReviewResolution::MarkFailed),
            _ => None,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DrainResponseDto {
    pub flushed_batches: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WebhookDlqDto {
    pub id: String,
    pub event_type: String,
    pub target_url: String,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub status: String,
    pub updated_at: DateTime<Utc>,
}

impl From<WebhookOutboxItem> for WebhookDlqDto {
    fn from(w: WebhookOutboxItem) -> Self {
        Self {
            id: w.id,
            event_type: w.event_type.as_str().to_string(),
            target_url: w.target_url,
            attempts: w.attempts,
            last_error: w.last_error,
            status: w.status.as_str().to_string(),
            updated_at: w.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReplayWebhooksDto {
    /// Optional specific webhook IDs; omit to replay all DLQ events.
    pub ids: Option<Vec<String>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReplayWebhooksResponseDto {
    pub replayed: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DaemonStatusDto {
    pub store_backend: String,
    pub transport_provider: String,
    pub payin_enabled: bool,
    pub payout_enabled: bool,
    pub merchant_address: Option<String>,
    pub payout_wallet_address: Option<String>,
    pub wallet_balance_nano: Option<String>,
    pub slot_utilization_ratio: Option<f64>,
    pub manual_review_batches: u64,
    pub webhook_dlq_count: u64,
    pub batch_counts: Vec<(String, u64)>,
}

pub fn format_batch_counts(counts: Vec<(BatchState, u64)>) -> Vec<(String, u64)> {
    counts
        .into_iter()
        .map(|(st, cnt)| (st.as_str().to_string(), cnt))
        .collect()
}
