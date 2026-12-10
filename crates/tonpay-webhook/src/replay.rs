use chrono::Utc;
use tonpay_store::Store;

use crate::WebhookError;

/// Requeues failed DLQ webhooks (all or selected IDs) back to `PENDING` for immediate redelivery.
pub async fn replay_dlq(store: &dyn Store, ids: Option<&[String]>) -> Result<u64, WebhookError> {
    let replayed = store.replay_dlq_webhooks(ids, Utc::now()).await?;
    let remaining_dlq = store.count_dlq_webhooks().await?;
    metrics::gauge!("tonpay_webhook_dlq_total").set(remaining_dlq as f64);
    Ok(replayed)
}
