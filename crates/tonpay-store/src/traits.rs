use async_trait::async_trait;
use chrono::{DateTime, Utc};
use tonpay_domain::{
    Asset, BatchState, IncomingTx, IndexerCursor, Invoice, InvoiceStatus, JettonWalletCacheEntry,
    NanoAmount, PayoutBatch, PayoutItem, PayoutStatus, QueryId23, TonAddress, WebhookOutboxItem,
};

use crate::StoreError;

/// Atomic update applied to an invoice inside `record_incoming_payment_tx`.
#[derive(Debug, Clone)]
pub struct InvoicePaymentUpdate {
    pub invoice_id: String,
    pub new_received_amount: NanoAmount,
    pub new_status: InvoiceStatus,
    pub updated_at: DateTime<Utc>,
}

/// Outcome of an idempotent payout creation request.
#[derive(Debug, Clone)]
pub enum EnqueuePayoutResult {
    Created(PayoutItem),
    Existing(PayoutItem),
}

/// Unified asynchronous persistence layer implemented by `SqliteStore` (WAL) and `PostgresStore`.
///
/// Every critical invariant — `(tx_hash, msg_hash)` deduplication, idempotent payout queuing,
/// 23-bit slot allocation/cooldown, batch transitions, and Transactional Outbox webhook writes —
/// executes atomically inside a database transaction.
#[async_trait]
pub trait Store: Send + Sync {
    fn backend_name(&self) -> &'static str;

    // -------------------------------------------------------------------------
    // Pay-In: Invoices, incoming txs, indexer cursors, jetton wallet cache
    // -------------------------------------------------------------------------

    async fn create_invoice_idempotent(
        &self,
        invoice: &Invoice,
    ) -> Result<(Invoice, bool), StoreError>;
    async fn get_invoice(&self, id: &str) -> Result<Option<Invoice>, StoreError>;
    async fn get_invoice_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<Invoice>, StoreError>;
    async fn get_invoice_by_memo(&self, memo: &str) -> Result<Option<Invoice>, StoreError>;
    async fn list_invoices(&self, limit: u32, offset: u32) -> Result<Vec<Invoice>, StoreError>;

    /// Atomically records an incoming transaction (deduplicated by `(tx_hash, msg_hash)`),
    /// updates the matched invoice status/amount, and writes a webhook outbox event.
    /// Returns `Ok(false)` if `(tx_hash, msg_hash)` was already processed.
    async fn record_incoming_payment_tx(
        &self,
        tx: &IncomingTx,
        invoice_update: Option<&InvoicePaymentUpdate>,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<bool, StoreError>;

    async fn expire_overdue_invoices(
        &self,
        now: DateTime<Utc>,
        default_webhook_url: Option<&str>,
    ) -> Result<Vec<Invoice>, StoreError>;

    async fn get_indexer_cursor(
        &self,
        account: &TonAddress,
    ) -> Result<Option<IndexerCursor>, StoreError>;
    async fn upsert_indexer_cursor(&self, cursor: &IndexerCursor) -> Result<(), StoreError>;

    async fn get_cached_jetton_wallet(
        &self,
        master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<Option<TonAddress>, StoreError>;
    async fn put_cached_jetton_wallet(
        &self,
        entry: &JettonWalletCacheEntry,
    ) -> Result<(), StoreError>;

    // -------------------------------------------------------------------------
    // Pay-Out: Queue, approvals, policy spend aggregation
    // -------------------------------------------------------------------------

    async fn enqueue_payout(&self, item: &PayoutItem) -> Result<EnqueuePayoutResult, StoreError>;
    async fn get_payout(&self, id: &str) -> Result<Option<PayoutItem>, StoreError>;
    async fn list_payouts(
        &self,
        status: Option<PayoutStatus>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PayoutItem>, StoreError>;
    async fn list_payouts_by_batch(&self, batch_id: &str) -> Result<Vec<PayoutItem>, StoreError>;
    async fn update_payout_status(
        &self,
        id: &str,
        expected: PayoutStatus,
        new_status: PayoutStatus,
        error_reason: Option<&str>,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<PayoutItem, StoreError>;
    async fn sum_payout_amount_since(
        &self,
        asset: &Asset,
        since: DateTime<Utc>,
    ) -> Result<NanoAmount, StoreError>;

    // -------------------------------------------------------------------------
    // Pay-Out: Batches & 23-bit QueryId slots
    // -------------------------------------------------------------------------

    /// Atomically selects up to `max_items` queued payouts, reserves a free or cooled-down
    /// 23-bit `query_id` slot, creates a `PACKING` batch, and assigns items to that batch.
    async fn allocate_slot_and_pack_batch(
        &self,
        wallet: &TonAddress,
        batch_id: &str,
        timeout_sec: u32,
        now_unix: i64,
        max_items: usize,
    ) -> Result<Option<(PayoutBatch, Vec<PayoutItem>)>, StoreError>;

    async fn mark_batch_signed(
        &self,
        batch_id: &str,
        created_at_unix: i64,
        boc_hash: &str,
        boc_base64: &str,
    ) -> Result<(), StoreError>;

    async fn mark_batch_sending(&self, batch_id: &str) -> Result<(), StoreError>;
    async fn mark_batch_sent(&self, batch_id: &str, boc_hash: &str) -> Result<(), StoreError>;

    async fn mark_batch_confirmed(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        webhooks: &[WebhookOutboxItem],
    ) -> Result<(), StoreError>;

    async fn mark_batch_expired_checking(
        &self,
        batch_id: &str,
        reason: &str,
    ) -> Result<(), StoreError>;

    async fn mark_batch_safe_to_repack(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        reason: &str,
    ) -> Result<(), StoreError>;

    async fn mark_batch_manual_review(
        &self,
        batch_id: &str,
        reason: &str,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<(), StoreError>;

    async fn mark_batch_items_failed(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        reason: &str,
        webhooks: &[WebhookOutboxItem],
    ) -> Result<(), StoreError>;

    async fn get_batch(&self, batch_id: &str) -> Result<Option<PayoutBatch>, StoreError>;
    async fn list_batches(
        &self,
        state: Option<BatchState>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PayoutBatch>, StoreError>;
    async fn list_active_batches(
        &self,
        wallet: &TonAddress,
    ) -> Result<Vec<PayoutBatch>, StoreError>;
    async fn count_batches_by_state(&self) -> Result<Vec<(BatchState, u64)>, StoreError>;

    async fn allocate_single_slot(
        &self,
        wallet: &TonAddress,
        batch_id: &str,
        now_unix: i64,
    ) -> Result<QueryId23, StoreError>;
    async fn release_slot(
        &self,
        wallet: &TonAddress,
        query_id: QueryId23,
        available_after_unix: i64,
    ) -> Result<(), StoreError>;
    async fn count_unavailable_slots(
        &self,
        wallet: &TonAddress,
        now_unix: i64,
    ) -> Result<u64, StoreError>;

    // -------------------------------------------------------------------------
    // Transactional Webhook Outbox
    // -------------------------------------------------------------------------

    async fn insert_webhook_outbox(&self, item: &WebhookOutboxItem) -> Result<(), StoreError>;
    async fn fetch_due_webhooks(
        &self,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<WebhookOutboxItem>, StoreError>;
    async fn mark_webhook_delivered(&self, id: &str) -> Result<(), StoreError>;
    async fn schedule_webhook_retry(
        &self,
        id: &str,
        attempts: u32,
        next_retry_at: DateTime<Utc>,
        last_error: &str,
    ) -> Result<(), StoreError>;
    async fn mark_webhook_dlq(
        &self,
        id: &str,
        attempts: u32,
        last_error: &str,
    ) -> Result<(), StoreError>;
    async fn list_dlq_webhooks(&self, limit: u32) -> Result<Vec<WebhookOutboxItem>, StoreError>;
    async fn count_dlq_webhooks(&self) -> Result<u64, StoreError>;
    async fn replay_dlq_webhooks(
        &self,
        ids: Option<&[String]>,
        now: DateTime<Utc>,
    ) -> Result<u64, StoreError>;

    // -------------------------------------------------------------------------
    // Split-brain Leader Election (pg_advisory_lock on Postgres, local lock on SQLite)
    // -------------------------------------------------------------------------

    async fn try_acquire_leader_lock(&self, wallet: &TonAddress) -> Result<bool, StoreError>;
    async fn release_leader_lock(&self, wallet: &TonAddress) -> Result<(), StoreError>;
}
