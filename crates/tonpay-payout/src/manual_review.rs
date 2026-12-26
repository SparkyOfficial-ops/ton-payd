use std::sync::Arc;

use chrono::Utc;
use serde_json::json;
use tonpay_domain::{
    BatchState, ManualReviewResolution, PayoutBatch, PayoutItem, WebhookEventType,
    WebhookOutboxItem, WebhookStatus,
};
use tonpay_store::Store;
use tracing::info;
use ulid::Ulid;

use crate::config::PayoutConfig;
use crate::tracker::build_confirmed_webhooks;
use crate::PayoutError;

/// Detailed inspection view returned to operators (`ton-payd batches inspect` / Admin UI).
#[derive(Debug, Clone, serde::Serialize)]
pub struct BatchInspection {
    pub batch: PayoutBatch,
    pub items: Vec<PayoutItem>,
    pub on_chain_processed: Option<bool>,
}

/// Deliberate operator resolution workflow for `MANUAL_REVIEW` batches.
pub struct ManualReviewService {
    config: PayoutConfig,
    store: Arc<dyn Store>,
}

impl ManualReviewService {
    pub fn new(config: PayoutConfig, store: Arc<dyn Store>) -> Self {
        Self { config, store }
    }

    pub async fn resolve(
        &self,
        batch_id: &str,
        resolution: ManualReviewResolution,
        operator_note: &str,
    ) -> Result<PayoutBatch, PayoutError> {
        let batch = self
            .store
            .get_batch(batch_id)
            .await?
            .ok_or_else(|| PayoutError::BatchNotFound(batch_id.to_string()))?;

        if batch.state != BatchState::ManualReview {
            return Err(PayoutError::InvalidState(format!(
                "batch {batch_id} is in state {}, expected MANUAL_REVIEW",
                batch.state
            )));
        }

        let now_unix = Utc::now().timestamp();
        let available_after = self.config.slot_available_after(now_unix);
        let items = self.store.list_payouts_by_batch(batch_id).await?;

        match resolution {
            ManualReviewResolution::MarkConfirmed => {
                let webhooks = build_confirmed_webhooks(
                    &batch,
                    &items,
                    self.config.default_webhook_url.as_deref(),
                );
                self.store
                    .mark_batch_confirmed(batch_id, available_after, &webhooks)
                    .await?;
                info!(
                    batch_id,
                    operator_note, "MANUAL_REVIEW resolved as CONFIRMED"
                );
            }
            ManualReviewResolution::SafeRepack => {
                let reason = format!("operator manual resolve (safe_repack): {operator_note}");
                self.store
                    .mark_batch_safe_to_repack(batch_id, available_after, &reason)
                    .await?;
                info!(
                    batch_id,
                    operator_note, "MANUAL_REVIEW resolved as SAFE_REPACK"
                );
            }
            ManualReviewResolution::MarkFailed => {
                let reason = format!("operator manual resolve (mark_failed): {operator_note}");
                let now = Utc::now();
                let webhooks: Vec<WebhookOutboxItem> = items
                    .iter()
                    .filter_map(|item| {
                        let url = item
                            .webhook_url
                            .as_deref()
                            .or(self.config.default_webhook_url.as_deref())?;
                        Some(WebhookOutboxItem {
                            id: format!("wh_{}", Ulid::new()),
                            event_type: WebhookEventType::PayoutFailed,
                            payload_json: json!({
                                "event": "payout.failed",
                                "payout_id": item.id,
                                "idempotency_key": item.idempotency_key,
                                "batch_id": batch.id,
                                "reason": reason,
                                "status": "FAILED",
                            }),
                            target_url: url.to_string(),
                            attempts: 0,
                            next_retry_at: now,
                            last_error: None,
                            status: WebhookStatus::Pending,
                            created_at: now,
                            updated_at: now,
                        })
                    })
                    .collect();
                self.store
                    .mark_batch_items_failed(batch_id, available_after, &reason, &webhooks)
                    .await?;
                info!(batch_id, operator_note, "MANUAL_REVIEW resolved as FAILED");
            }
        }

        self.store
            .get_batch(batch_id)
            .await?
            .ok_or_else(|| PayoutError::BatchNotFound(batch_id.to_string()))
    }
}
