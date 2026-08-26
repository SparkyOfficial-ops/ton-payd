use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use serde_json::json;
use tonpay_domain::{
    BatchState, PayoutBatch, PayoutItem, WebhookEventType, WebhookOutboxItem, WebhookStatus,
};
use tonpay_store::Store;
use tonpay_ton::TonTransport;
use tracing::{error, info, warn};
use ulid::Ulid;

use crate::config::PayoutConfig;
use crate::PayoutError;

/// Tracks active post-send batches (`SENDING`, `SENT`, `EXPIRED_CHECKING`) and enforces the
/// ironclad Highload v3 Guard double-spend invariant:
///
/// 1. If on-chain `is_processed(query_id) == true` -> transition to `CONFIRMED` + emit webhooks + release slot with cooldown.
/// 2. If `chain_time <= created_at_unix + timeout_sec + grace` -> keep waiting (never repack!).
/// 3. If `chain_time > created_at_unix + timeout_sec + grace`:
///    - Enter `EXPIRED_CHECKING`.
///    - Query on-chain `is_processed(query_id)`:
///      - `Ok(true)` -> `CONFIRMED`!
///      - `Ok(false)` -> provably expired on-chain without execution -> `EXPIRED_SAFE_TO_REPACK` (detaches items back to `QUEUED` and releases slot with cooldown)!
///      - `Err(_)` repeatedly (`>= max_expiry_check_errors`) -> escalate to `MANUAL_REVIEW` + fire `batch.manual_review` alert webhook & Prometheus metric!
pub struct BatchTracker {
    config: PayoutConfig,
    store: Arc<dyn Store>,
    transport: Arc<dyn TonTransport>,
    expiry_error_counts: Mutex<HashMap<String, u32>>,
}

impl BatchTracker {
    pub fn new(
        config: PayoutConfig,
        store: Arc<dyn Store>,
        transport: Arc<dyn TonTransport>,
    ) -> Self {
        Self {
            config,
            store,
            transport,
            expiry_error_counts: Mutex::new(HashMap::new()),
        }
    }

    pub async fn track_batch(&self, batch: &PayoutBatch) -> Result<BatchState, PayoutError> {
        let chain_time = match self.transport.get_chain_time().await {
            Ok(t) => t,
            Err(e) => {
                warn!(batch_id = %batch.id, error = %e, "failed to read chain time during tracking");
                return self.handle_check_error(batch, Utc::now().timestamp(), &e.to_string()).await;
            }
        };

        // First check on-chain `is_processed(query_id)`
        match self
            .transport
            .is_highload_query_processed(&batch.wallet_address, batch.query_id)
            .await
        {
            Ok(true) => {
                info!(
                    batch_id = %batch.id,
                    query_id = batch.query_id.to_raw(),
                    "Highload v3 batch confirmed on-chain via is_processed=true"
                );
                let items = self.store.list_payouts_by_batch(&batch.id).await?;
                let webhooks = build_confirmed_webhooks(
                    batch,
                    &items,
                    self.config.default_webhook_url.as_deref(),
                );
                let available_after = self.config.slot_available_after(chain_time);
                self.store
                    .mark_batch_confirmed(&batch.id, available_after, &webhooks)
                    .await?;
                self.expiry_error_counts.lock().unwrap().remove(&batch.id);
                return Ok(BatchState::Confirmed);
            }
            Ok(false) => {
                let expiry_deadline = batch.expiry_unix() + self.config.expiry_check_grace_sec;
                if chain_time <= expiry_deadline {
                    // Still within Highload v3 execution window; NEVER repack!
                    return Ok(batch.state);
                }

                // Chain time has strictly surpassed created_at + timeout + grace AND is_processed == false.
                if batch.state != BatchState::ExpiredChecking {
                    self.store
                        .mark_batch_expired_checking(
                            &batch.id,
                            "batch timeout elapsed; verifying on-chain non-execution",
                        )
                        .await?;
                }

                // Double-verify on-chain one more time to guard against race with final block before timeout
                match self
                    .transport
                    .is_highload_query_processed(&batch.wallet_address, batch.query_id)
                    .await
                {
                    Ok(true) => {
                        let items = self.store.list_payouts_by_batch(&batch.id).await?;
                        let webhooks = build_confirmed_webhooks(
                            batch,
                            &items,
                            self.config.default_webhook_url.as_deref(),
                        );
                        let available_after = self.config.slot_available_after(chain_time);
                        self.store
                            .mark_batch_confirmed(&batch.id, available_after, &webhooks)
                            .await?;
                        self.expiry_error_counts.lock().unwrap().remove(&batch.id);
                        return Ok(BatchState::Confirmed);
                    }
                    Ok(false) => {
                        info!(
                            batch_id = %batch.id,
                            query_id = batch.query_id.to_raw(),
                            chain_time,
                            expiry_deadline,
                            "verified on-chain is_processed=false after expiry; marking EXPIRED_SAFE_TO_REPACK"
                        );
                        let available_after = self.config.slot_available_after(chain_time);
                        self.store
                            .mark_batch_safe_to_repack(
                                &batch.id,
                                available_after,
                                "expired on-chain without execution (verified via is_processed=false)",
                            )
                            .await?;
                        self.expiry_error_counts.lock().unwrap().remove(&batch.id);
                        return Ok(BatchState::ExpiredSafeToRepack);
                    }
                    Err(e) => {
                        return self
                            .handle_check_error(batch, chain_time, &e.to_string())
                            .await;
                    }
                }
            }
            Err(e) => {
                return self
                    .handle_check_error(batch, chain_time, &e.to_string())
                    .await;
            }
        }
    }

    async fn handle_check_error(
        &self,
        batch: &PayoutBatch,
        chain_time: i64,
        err_msg: &str,
    ) -> Result<BatchState, PayoutError> {
        let expiry_deadline = batch.expiry_unix() + self.config.expiry_check_grace_sec;
        if chain_time <= expiry_deadline {
            warn!(
                batch_id = %batch.id,
                error = %err_msg,
                "RPC error checking active batch before expiry; will retry"
            );
            return Ok(batch.state);
        }

        if batch.state != BatchState::ExpiredChecking {
            self.store
                .mark_batch_expired_checking(
                    &batch.id,
                    &format!("post-expiry check encountered RPC error: {err_msg}"),
                )
                .await?;
        }

        let count = {
            let mut map = self.expiry_error_counts.lock().unwrap();
            let entry = map.entry(batch.id.clone()).or_insert(0);
            *entry += 1;
            *entry
        };

        if count >= self.config.max_expiry_check_errors {
            let reason = format!(
                "ambiguous status after expiry ({count} consecutive RPC errors): {err_msg}"
            );
            error!(
                batch_id = %batch.id,
                query_id = batch.query_id.to_raw(),
                %reason,
                "escalating payout batch to MANUAL_REVIEW to guarantee zero double-spend"
            );
            let wh = build_manual_review_webhook(
                batch,
                &reason,
                self.config.default_webhook_url.as_deref(),
            );
            self.store
                .mark_batch_manual_review(&batch.id, &reason, wh.as_ref())
                .await?;
            self.expiry_error_counts.lock().unwrap().remove(&batch.id);
            return Ok(BatchState::ManualReview);
        }

        Ok(BatchState::ExpiredChecking)
    }
}

pub(crate) fn build_confirmed_webhooks(
    batch: &PayoutBatch,
    items: &[PayoutItem],
    default_url: Option<&str>,
) -> Vec<WebhookOutboxItem> {
    let now = Utc::now();
    items
        .iter()
        .filter_map(|item| {
            let target_url = item.webhook_url.as_deref().or(default_url)?;
            Some(WebhookOutboxItem {
                id: format!("wh_{}", Ulid::new()),
                event_type: WebhookEventType::PayoutConfirmed,
                payload_json: json!({
                    "event": "payout.confirmed",
                    "payout_id": item.id,
                    "idempotency_key": item.idempotency_key,
                    "batch_id": batch.id,
                    "query_id": batch.query_id.to_raw(),
                    "boc_hash": batch.boc_hash,
                    "recipient": item.recipient.to_non_bounceable(),
                    "asset": item.asset.canonical_id(),
                    "amount": item.amount,
                    "status": "CONFIRMED",
                }),
                target_url: target_url.to_string(),
                attempts: 0,
                next_retry_at: now,
                last_error: None,
                status: WebhookStatus::Pending,
                created_at: now,
                updated_at: now,
            })
        })
        .collect()
}

pub(crate) fn build_manual_review_webhook(
    batch: &PayoutBatch,
    reason: &str,
    default_url: Option<&str>,
) -> Option<WebhookOutboxItem> {
    let target_url = default_url?;
    let now = Utc::now();
    Some(WebhookOutboxItem {
        id: format!("wh_{}", Ulid::new()),
        event_type: WebhookEventType::BatchManualReview,
        payload_json: json!({
            "event": "batch.manual_review",
            "batch_id": batch.id,
            "wallet_address": batch.wallet_address.to_bounceable(),
            "query_id": batch.query_id.to_raw(),
            "shift": batch.query_id.shift(),
            "bit_number": batch.query_id.bit_number(),
            "boc_hash": batch.boc_hash,
            "item_count": batch.item_count,
            "reason": reason,
        }),
        target_url: target_url.to_string(),
        attempts: 0,
        next_retry_at: now,
        last_error: None,
        status: WebhookStatus::Pending,
        created_at: now,
        updated_at: now,
    })
}
