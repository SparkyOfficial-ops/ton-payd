use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tonpay_store::Store;
use tracing::{info, warn};

use crate::backoff::compute_next_retry_at;
use crate::config::WebhookConfig;
use crate::delivery::WebhookDeliverer;
use crate::WebhookError;

/// Summary of one outbox delivery pass.
#[derive(Debug, Default, Clone)]
pub struct DeliveryBatchReport {
    pub attempted: usize,
    pub delivered: usize,
    pub scheduled_retry: usize,
    pub moved_to_dlq: usize,
}

/// Transactional Outbox delivery worker polling due events, signing HMAC headers,
/// applying exponential backoff retries, and moving exhausted deliveries into DLQ.
pub struct WebhookWorker {
    config: WebhookConfig,
    store: Arc<dyn Store>,
    deliverer: WebhookDeliverer,
}

impl WebhookWorker {
    pub fn new(config: WebhookConfig, store: Arc<dyn Store>) -> Result<Self, WebhookError> {
        let deliverer =
            WebhookDeliverer::new(config.hmac_secret.clone(), config.request_timeout_ms)?;
        Ok(Self {
            config,
            store,
            deliverer,
        })
    }

    pub async fn process_due_once(&self) -> Result<DeliveryBatchReport, WebhookError> {
        let now = Utc::now();
        let due = self
            .store
            .fetch_due_webhooks(now, self.config.batch_size)
            .await?;
        let mut report = DeliveryBatchReport::default();

        for item in due {
            report.attempted += 1;
            match self.deliverer.deliver(&item).await {
                Ok(()) => {
                    self.store.mark_webhook_delivered(&item.id).await?;
                    report.delivered += 1;
                }
                Err(err) => {
                    let next_attempt = item.attempts + 1;
                    if next_attempt >= self.config.max_attempts {
                        warn!(
                            webhook_id = %item.id,
                            event = %item.event_type,
                            attempts = next_attempt,
                            error = %err,
                            "webhook exhausted retries; moving to DLQ"
                        );
                        self.store
                            .mark_webhook_dlq(&item.id, next_attempt, &err)
                            .await?;
                        report.moved_to_dlq += 1;
                    } else {
                        let next_retry_at = compute_next_retry_at(
                            Utc::now(),
                            &self.config.backoff_schedule_sec,
                            next_attempt,
                        );
                        warn!(
                            webhook_id = %item.id,
                            event = %item.event_type,
                            attempt = next_attempt,
                            %next_retry_at,
                            error = %err,
                            "webhook delivery failed; scheduled retry"
                        );
                        self.store
                            .schedule_webhook_retry(&item.id, next_attempt, next_retry_at, &err)
                            .await?;
                        report.scheduled_retry += 1;
                    }
                }
            }
        }

        let dlq_count = self.store.count_dlq_webhooks().await?;
        metrics::gauge!("tonpay_webhook_dlq_total").set(dlq_count as f64);

        Ok(report)
    }

    pub async fn run_loop(
        self: Arc<Self>,
        mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), WebhookError> {
        info!("WebhookWorker started (Transactional Outbox)");
        let interval = Duration::from_millis(self.config.poll_interval_ms.max(200));
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        info!("WebhookWorker shutting down");
                        break;
                    }
                }
                _ = tokio::time::sleep(interval) => {
                    if let Err(e) = self.process_due_once().await {
                        warn!(error = %e, "WebhookWorker tick error");
                    }
                }
            }
        }
        Ok(())
    }
}
