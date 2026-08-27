use std::sync::Arc;

use tonpay_domain::BatchState;
use tonpay_store::Store;
use tonpay_ton::TonTransport;
use tracing::{info, warn};

use crate::config::PayoutConfig;
use crate::tracker::BatchTracker;
use crate::PayoutError;

/// Summary of startup crash-recovery actions executed before packing any new batches.
#[derive(Debug, Default, Clone)]
pub struct RecoveryReport {
    pub pre_send_repacked: usize,
    pub confirmed_on_chain: usize,
    pub expired_repacked: usize,
    pub still_in_flight: usize,
    pub escalated_manual_review: usize,
}

/// Startup crash-recovery guard ensuring that a crash or kill at ANY point in the lifecycle
/// (`PACKING`, `SIGNED`, `SENDING`, `SENT`, `EXPIRED_CHECKING`) can NEVER cause a double-spend.
pub struct CrashRecovery {
    config: PayoutConfig,
    store: Arc<dyn Store>,
    transport: Arc<dyn TonTransport>,
    tracker: Arc<BatchTracker>,
}

impl CrashRecovery {
    pub fn new(
        config: PayoutConfig,
        store: Arc<dyn Store>,
        transport: Arc<dyn TonTransport>,
        tracker: Arc<BatchTracker>,
    ) -> Self {
        Self {
            config,
            store,
            transport,
            tracker,
        }
    }

    pub async fn recover_active_batches(&self) -> Result<RecoveryReport, PayoutError> {
        let active = self
            .store
            .list_active_batches(&self.config.wallet_address)
            .await?;
        let mut report = RecoveryReport::default();

        if active.is_empty() {
            return Ok(report);
        }

        info!(
            count = active.len(),
            wallet = %self.config.wallet_address.to_bounceable(),
            "running Highload v3 startup crash recovery"
        );

        let now_unix = self
            .transport
            .get_chain_time()
            .await
            .unwrap_or_else(|_| chrono::Utc::now().timestamp());

        for batch in active {
            match batch.state {
                // Batch crashed BEFORE reaching SENDING (sendBoc was NEVER attempted).
                // Safe to release back to queue immediately without risk of double-spend.
                BatchState::Packing | BatchState::Signed => {
                    warn!(
                        batch_id = %batch.id,
                        state = %batch.state,
                        "recovering pre-send batch safely back to queue"
                    );
                    let available_after = self.config.slot_available_after(now_unix);
                    self.store
                        .mark_batch_safe_to_repack(
                            &batch.id,
                            available_after,
                            "process restarted before sendBoc attempt; safely requeued",
                        )
                        .await?;
                    report.pre_send_repacked += 1;
                }
                // Batch crashed AT OR AFTER sendBoc attempt!
                // NEVER auto-repack! Defer strictly to on-chain `is_processed(query_id)` verification.
                BatchState::Sending | BatchState::Sent | BatchState::ExpiredChecking => {
                    warn!(
                        batch_id = %batch.id,
                        query_id = batch.query_id.to_raw(),
                        state = %batch.state,
                        "recovering post-send batch via on-chain is_processed guard"
                    );
                    let next_state = self.tracker.track_batch(&batch).await?;
                    match next_state {
                        BatchState::Confirmed => report.confirmed_on_chain += 1,
                        BatchState::ExpiredSafeToRepack => report.expired_repacked += 1,
                        BatchState::ManualReview => report.escalated_manual_review += 1,
                        _ => report.still_in_flight += 1,
                    }
                }
                _ => {}
            }
        }

        Ok(report)
    }
}
