use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use tokio::sync::Mutex;
use tonpay_crypto::PayoutSigner;
use tonpay_domain::{
    BatchState, CreatePayoutInput, ManualReviewResolution, PayoutBatch, PayoutItem, PayoutStatus,
};
use tonpay_store::{EnqueuePayoutResult, Store, StoreError};
use tonpay_ton::TonTransport;
use tracing::{error, info, warn};
use ulid::Ulid;

use crate::allocator::QueryIdAllocator;
use crate::approval::ApprovalService;
use crate::batcher::{AdaptiveBatcher, FlushReason};
use crate::config::PayoutConfig;
use crate::jetton_resolver::JettonWalletResolver;
use crate::manual_review::{BatchInspection, ManualReviewService};
use crate::packer::BatchPacker;
use crate::policy::{PolicyDecision, PolicyGuard};
use crate::preflight::PreflightChecker;
use crate::recovery::{CrashRecovery, RecoveryReport};
use crate::tracker::BatchTracker;
use crate::PayoutError;

/// Orchestrates the Highload Wallet v3 Pay-Out Guard:
/// idempotent queuing -> adaptive batching -> preflight checks -> 23-bit slot allocation ->
/// signing -> `SENDING` persistence BEFORE `sendBoc` -> on-chain confirmation & crash recovery.
pub struct HighloadGuardEngine {
    config: PayoutConfig,
    store: Arc<dyn Store>,
    transport: Arc<dyn TonTransport>,
    allocator: Arc<QueryIdAllocator>,
    preflight: Arc<PreflightChecker>,
    packer: Arc<BatchPacker>,
    tracker: Arc<BatchTracker>,
    recovery: Arc<CrashRecovery>,
    manual_review: Arc<ManualReviewService>,
    policy: Arc<PolicyGuard>,
    approvals: Arc<ApprovalService>,
    batcher: Mutex<AdaptiveBatcher>,
}

impl HighloadGuardEngine {
    pub fn new(
        config: PayoutConfig,
        store: Arc<dyn Store>,
        transport: Arc<dyn TonTransport>,
        signer: Arc<dyn PayoutSigner>,
    ) -> Self {
        let allocator = Arc::new(QueryIdAllocator::new(
            Arc::clone(&store),
            config.wallet_address,
            config.wallet_timeout_sec,
            config.slot_safety_margin_sec,
        ));
        let jetton_resolver = Arc::new(JettonWalletResolver::new(
            Arc::clone(&store),
            Arc::clone(&transport),
        ));
        let preflight = Arc::new(PreflightChecker::new(
            config.clone(),
            Arc::clone(&transport),
            jetton_resolver,
        ));
        let packer = Arc::new(BatchPacker::new(config.clone(), signer));
        let tracker = Arc::new(BatchTracker::new(
            config.clone(),
            Arc::clone(&store),
            Arc::clone(&transport),
        ));
        let recovery = Arc::new(CrashRecovery::new(
            config.clone(),
            Arc::clone(&store),
            Arc::clone(&transport),
            Arc::clone(&tracker),
        ));
        let manual_review = Arc::new(ManualReviewService::new(config.clone(), Arc::clone(&store)));
        let policy = Arc::new(PolicyGuard::new(config.policy.clone()));
        let approvals = Arc::new(ApprovalService::new(
            Arc::clone(&store),
            config.default_webhook_url.clone(),
        ));
        let batcher = Mutex::new(AdaptiveBatcher::new(
            config.max_batch_size,
            config.max_wait_ms,
        ));

        Self {
            config,
            store,
            transport,
            allocator,
            preflight,
            packer,
            tracker,
            recovery,
            manual_review,
            policy,
            approvals,
            batcher,
        }
    }

    pub fn config(&self) -> &PayoutConfig {
        &self.config
    }

    pub fn allocator(&self) -> &QueryIdAllocator {
        &self.allocator
    }

    /// Acquires leader lock (e.g. Postgres advisory lock) to guarantee no split-brain across replicas.
    pub async fn acquire_leader_lock(&self) -> Result<(), PayoutError> {
        let acquired = self
            .store
            .try_acquire_leader_lock(&self.config.wallet_address)
            .await?;
        if !acquired {
            return Err(PayoutError::LeaderLockFailed(
                self.config.wallet_address.to_bounceable(),
            ));
        }
        Ok(())
    }

    pub async fn release_leader_lock(&self) -> Result<(), PayoutError> {
        self.store
            .release_leader_lock(&self.config.wallet_address)
            .await?;
        Ok(())
    }

    /// Runs startup crash recovery for any active batches persisted prior to restart.
    pub async fn recover_on_startup(&self) -> Result<RecoveryReport, PayoutError> {
        let report = self.recovery.recover_active_batches().await?;
        self.refresh_metrics().await?;
        Ok(report)
    }

    /// Idempotently queues a payout request.
    /// Returns `(item, created)` or `Err(PayoutError::IdempotencyConflict)` if the same key was
    /// submitted with different recipient/asset/amount/comment parameters.
    pub async fn enqueue_payout(
        &self,
        input: CreatePayoutInput,
    ) -> Result<(PayoutItem, bool), PayoutError> {
        if input.idempotency_key.trim().is_empty() {
            return Err(PayoutError::InvalidState(
                "idempotency_key must not be empty".into(),
            ));
        }
        if input.amount.is_zero() {
            return Err(PayoutError::InvalidState(
                "payout amount must be greater than zero".into(),
            ));
        }

        let initial_status = match self.policy.evaluate(self.store.as_ref(), &input).await? {
            PolicyDecision::Allow => PayoutStatus::Queued,
            PolicyDecision::RequireManualApproval { reason } => {
                warn!(
                    idempotency_key = %input.idempotency_key,
                    %reason,
                    "payout held in PENDING_APPROVAL by PolicyGuard"
                );
                PayoutStatus::PendingApproval
            }
            PolicyDecision::Reject { reason } => {
                return Err(PayoutError::PolicyRejected(reason));
            }
        };

        let now = Utc::now();
        let item = PayoutItem {
            id: format!("po_{}", Ulid::new()),
            idempotency_key: input.idempotency_key.clone(),
            request_fingerprint: input.fingerprint(),
            batch_id: None,
            recipient: input.recipient,
            asset: input.asset,
            amount: input.amount,
            comment: input.comment,
            bounce: input.bounce.unwrap_or(false),
            attach_ton: input.attach_ton,
            forward_ton_amount: input.forward_ton_amount,
            status: initial_status,
            error_reason: None,
            webhook_url: input.webhook_url,
            created_at: now,
            updated_at: now,
        };

        match self.store.enqueue_payout(&item).await {
            Ok(EnqueuePayoutResult::Created(created)) => Ok((created, true)),
            Ok(EnqueuePayoutResult::Existing(existing)) => Ok((existing, false)),
            Err(StoreError::IdempotencyConflict) => Err(PayoutError::IdempotencyConflict),
            Err(other) => Err(PayoutError::Store(other)),
        }
    }

    /// Evaluates adaptive batcher thresholds and, if triggered, packs, signs, and sends a batch.
    pub async fn maybe_flush_and_send(
        &self,
        force: bool,
    ) -> Result<Option<PayoutBatch>, PayoutError> {
        let queued = self
            .store
            .list_payouts(
                Some(PayoutStatus::Queued),
                self.config.max_batch_size as u32,
                0,
            )
            .await?;

        let reason = {
            let mut batcher = self.batcher.lock().await;
            if force {
                if queued.is_empty() {
                    None
                } else {
                    Some(FlushReason::ForcedDrain)
                }
            } else {
                batcher.should_flush(queued.len(), Instant::now())
            }
        };

        let Some(flush_reason) = reason else {
            return Ok(None);
        };

        let result = self.pack_and_send_one_batch(flush_reason).await?;
        self.batcher.lock().await.on_flushed();
        self.refresh_metrics().await?;
        Ok(result)
    }

    /// Executes a single atomic cycle:
    /// 1. Allocate 23-bit `query_id` slot & lock queued items in `PACKING`
    /// 2. Run preflight TON & Jetton balance checks (if insufficient, safely revert pre-send)
    /// 3. Build & sign Highload v3 BoC -> persist `SIGNED`
    /// 4. Persist `SENDING` BEFORE calling `sendBoc` (critical crash-safety write-ahead point!)
    /// 5. Broadcast via `TonTransport::send_boc`:
    ///    - `Ok` -> `SENT`
    ///    - `Err` (429/timeout/network) -> stays `SENDING` for on-chain `is_processed` tracker (NEVER repacked!)
    pub async fn pack_and_send_one_batch(
        &self,
        reason: FlushReason,
    ) -> Result<Option<PayoutBatch>, PayoutError> {
        let chain_time = self.transport.get_chain_time().await?;
        let batch_id = format!("bat_{}", Ulid::new());

        let Some((batch, items)) = self
            .store
            .allocate_slot_and_pack_batch(
                &self.config.wallet_address,
                &batch_id,
                self.config.wallet_timeout_sec,
                chain_time,
                self.config.max_batch_size,
            )
            .await?
        else {
            return Ok(None);
        };

        info!(
            batch_id = %batch.id,
            query_id = batch.query_id.to_raw(),
            items = items.len(),
            ?reason,
            "packed Highload v3 payout batch"
        );

        // Preflight balance & gas check BEFORE signing/sending.
        // Because we have NOT reached SENDING yet, releasing items on preflight failure is 100% safe.
        let preflight = match self.preflight.check_batch(&items).await {
            Ok(pf) => pf,
            Err(err) => {
                warn!(
                    batch_id = %batch.id,
                    error = %err,
                    "preflight balance check failed; safely returning items to queue before send"
                );
                // Slot was never broadcast on-chain -> release immediately (no cooldown needed for unsent slot)
                self.store
                    .mark_batch_safe_to_repack(
                        &batch.id,
                        chain_time,
                        &format!("preflight failed before send: {err}"),
                    )
                    .await?;
                return Err(err);
            }
        };

        let signed = match self
            .packer
            .pack_and_sign(&batch, &items, &preflight, chain_time)
            .await
        {
            Ok(s) => s,
            Err(err) => {
                error!(batch_id = %batch.id, error = %err, "failed to sign Highload v3 batch");
                self.store
                    .mark_batch_safe_to_repack(
                        &batch.id,
                        chain_time,
                        &format!("signing failed before send: {err}"),
                    )
                    .await?;
                return Err(err);
            }
        };

        self.store
            .mark_batch_signed(&batch.id, chain_time, &signed.boc_hash, &signed.boc_base64)
            .await?;

        // CRITICAL WRITE-AHEAD BARRIER:
        // Persist SENDING before any network bytes leave the process.
        // If the process is SIGKILL'd during or after send_boc, recovery sees SENDING and
        // will strictly check on-chain `is_processed(query_id)` instead of double-spending.
        self.store.mark_batch_sending(&batch.id).await?;

        match self.transport.send_boc(&signed.boc_base64).await {
            Ok(res) => {
                self.store.mark_batch_sent(&batch.id, &res.boc_hash).await?;
                info!(
                    batch_id = %batch.id,
                    boc_hash = %res.boc_hash,
                    provider = %res.provider,
                    "Highload v3 batch broadcast succeeded (SENT)"
                );
            }
            Err(err) => {
                // DO NOT REPACK! Leave batch in SENDING so tracker checks `is_processed(query_id)`
                // until confirmation or proven post-expiry non-execution.
                warn!(
                    batch_id = %batch.id,
                    query_id = batch.query_id.to_raw(),
                    error = %err,
                    ambiguous = err.is_ambiguous_send_error(),
                    "sendBoc returned error after SENDING barrier; deferring strictly to on-chain tracker"
                );
            }
        }

        let latest = self.store.get_batch(&batch.id).await?;
        Ok(latest)
    }

    /// Checks all in-flight batches (`SENDING`, `SENT`, `EXPIRED_CHECKING`) against on-chain state.
    pub async fn poll_active_batches(&self) -> Result<usize, PayoutError> {
        let active = self
            .store
            .list_active_batches(&self.config.wallet_address)
            .await?;
        let mut checked = 0;
        for batch in active {
            if batch.state.has_attempted_send() {
                self.tracker.track_batch(&batch).await?;
                checked += 1;
            }
        }
        self.refresh_metrics().await?;
        Ok(checked)
    }

    /// Graceful drain: flushes all remaining queued payouts and polls active batches until
    /// all non-manual-review batches finalize or `timeout` elapses.
    pub async fn drain(&self, timeout: Duration) -> Result<usize, PayoutError> {
        self.batcher.lock().await.request_drain();
        let deadline = Instant::now() + timeout;
        let mut flushed_batches = 0usize;

        while Instant::now() < deadline {
            if self.maybe_flush_and_send(true).await?.is_some() {
                flushed_batches += 1;
            }
            self.poll_active_batches().await?;

            let queued = self
                .store
                .list_payouts(Some(PayoutStatus::Queued), 1, 0)
                .await?;
            let active = self
                .store
                .list_active_batches(&self.config.wallet_address)
                .await?;
            if queued.is_empty() && active.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }

        self.batcher.lock().await.clear_drain();
        self.refresh_metrics().await?;
        Ok(flushed_batches)
    }

    pub async fn inspect_batch(&self, batch_id: &str) -> Result<BatchInspection, PayoutError> {
        let batch = self
            .store
            .get_batch(batch_id)
            .await?
            .ok_or_else(|| PayoutError::BatchNotFound(batch_id.to_string()))?;
        let items = self.store.list_payouts_by_batch(batch_id).await?;
        let on_chain_processed = self
            .transport
            .is_highload_query_processed(&batch.wallet_address, batch.query_id)
            .await
            .ok();
        Ok(BatchInspection {
            batch,
            items,
            on_chain_processed,
        })
    }

    pub async fn approve_payout(&self, payout_id: &str) -> Result<PayoutItem, PayoutError> {
        self.approvals.approve(payout_id).await
    }

    pub async fn reject_payout(
        &self,
        payout_id: &str,
        reason: &str,
    ) -> Result<PayoutItem, PayoutError> {
        self.approvals.reject(payout_id, reason).await
    }

    pub async fn resolve_manual_review(
        &self,
        batch_id: &str,
        resolution: ManualReviewResolution,
        note: &str,
    ) -> Result<PayoutBatch, PayoutError> {
        let updated = self
            .manual_review
            .resolve(batch_id, resolution, note)
            .await?;
        self.refresh_metrics().await?;
        Ok(updated)
    }

    /// Refreshes Prometheus gauges (`tonpay_payout_batch_state_total`, `tonpay_manual_review_batches`,
    /// `tonpay_highload_slot_utilization_ratio`).
    pub async fn refresh_metrics(&self) -> Result<(), PayoutError> {
        let counts = self.store.count_batches_by_state().await?;
        let mut manual_review_count = 0u64;
        for state in [
            BatchState::Packing,
            BatchState::Signed,
            BatchState::Sending,
            BatchState::Sent,
            BatchState::Confirmed,
            BatchState::ExpiredChecking,
            BatchState::ExpiredSafeToRepack,
            BatchState::ManualReview,
        ] {
            let cnt = counts
                .iter()
                .find(|(s, _)| *s == state)
                .map(|(_, c)| *c)
                .unwrap_or(0);
            metrics::gauge!("tonpay_payout_batch_state_total", "state" => state.as_str())
                .set(cnt as f64);
            if state == BatchState::ManualReview {
                manual_review_count = cnt;
            }
        }
        metrics::gauge!("tonpay_manual_review_batches").set(manual_review_count as f64);

        let now_unix = Utc::now().timestamp();
        let _ = self.allocator.utilization_ratio(now_unix).await;
        Ok(())
    }

    /// Main async background loop driven by `ton-payd serve`.
    pub async fn run_loop(
        self: Arc<Self>,
        mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), PayoutError> {
        self.acquire_leader_lock().await?;
        let recovery = self.recover_on_startup().await?;
        info!(?recovery, "HighloadGuardEngine started");

        let tick_interval = Duration::from_millis(self.config.poll_interval_ms.max(100));
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        info!("HighloadGuardEngine received shutdown signal; draining active batches");
                        let _ = self.drain(Duration::from_secs(15)).await;
                        break;
                    }
                }
                _ = tokio::time::sleep(tick_interval) => {
                    if let Err(e) = self.poll_active_batches().await {
                        warn!(error = %e, "poll_active_batches error");
                    }
                    if let Err(e) = self.maybe_flush_and_send(false).await {
                        warn!(error = %e, "maybe_flush_and_send error");
                    }
                }
            }
        }

        let _ = self.release_leader_lock().await;
        Ok(())
    }
}
