use std::sync::Arc;

use chrono::Utc;
use serde_json::json;
use tonpay_domain::{PayoutItem, PayoutStatus, WebhookEventType, WebhookOutboxItem, WebhookStatus};
use tonpay_store::Store;
use tracing::info;
use ulid::Ulid;

use crate::PayoutError;

/// Operator approval workflow for payouts held in `PENDING_APPROVAL` by `PolicyGuard`.
pub struct ApprovalService {
    store: Arc<dyn Store>,
    default_webhook_url: Option<String>,
}

impl ApprovalService {
    pub fn new(store: Arc<dyn Store>, default_webhook_url: Option<String>) -> Self {
        Self {
            store,
            default_webhook_url,
        }
    }

    pub async fn approve(&self, payout_id: &str) -> Result<PayoutItem, PayoutError> {
        let updated = self
            .store
            .update_payout_status(
                payout_id,
                PayoutStatus::PendingApproval,
                PayoutStatus::Queued,
                None,
                None,
            )
            .await?;
        info!(payout_id, "payout approved and moved to QUEUED");
        Ok(updated)
    }

    pub async fn reject(&self, payout_id: &str, reason: &str) -> Result<PayoutItem, PayoutError> {
        let existing = self
            .store
            .get_payout(payout_id)
            .await?
            .ok_or_else(|| PayoutError::PayoutNotFound(payout_id.to_string()))?;

        let now = Utc::now();
        let webhook = existing
            .webhook_url
            .as_deref()
            .or(self.default_webhook_url.as_deref())
            .map(|url| WebhookOutboxItem {
                id: format!("wh_{}", Ulid::new()),
                event_type: WebhookEventType::PayoutFailed,
                payload_json: json!({
                    "event": "payout.failed",
                    "payout_id": existing.id,
                    "idempotency_key": existing.idempotency_key,
                    "asset": existing.asset.canonical_id(),
                    "amount": existing.amount,
                    "reason": format!("rejected by operator: {reason}"),
                    "status": "REJECTED",
                }),
                target_url: url.to_string(),
                attempts: 0,
                next_retry_at: now,
                last_error: None,
                status: WebhookStatus::Pending,
                created_at: now,
                updated_at: now,
            });

        let updated = self
            .store
            .update_payout_status(
                payout_id,
                PayoutStatus::PendingApproval,
                PayoutStatus::Rejected,
                Some(reason),
                webhook.as_ref(),
            )
            .await?;
        info!(payout_id, reason, "payout rejected by operator");
        Ok(updated)
    }
}
