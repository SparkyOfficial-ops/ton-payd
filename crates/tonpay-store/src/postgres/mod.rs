mod batches;
mod indexer;
mod invoices;
pub mod leader;
mod payouts;
mod policy;
mod slots;
mod webhooks;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tonpay_domain::{
    Asset, BatchState, IncomingTx, IndexerCursor, Invoice, JettonWalletCacheEntry, NanoAmount,
    PayoutBatch, PayoutItem, PayoutStatus, QueryId23, TonAddress, WebhookOutboxItem,
};

use crate::postgres::leader::PgLeaderLocks;
use crate::traits::{EnqueuePayoutResult, InvoicePaymentUpdate, Store};
use crate::StoreError;

pub const POSTGRES_MIGRATION_0001: &str =
    include_str!("../../../../migrations/postgres/0001_init.sql");

/// Production PostgreSQL store with exact `NUMERIC(39,0)` amounts and `pg_advisory_lock` leader election.
pub struct PostgresStore {
    pub(crate) pool: PgPool,
    pub(crate) leader_locks: PgLeaderLocks,
}

impl PostgresStore {
    pub async fn connect(database_url: &str, max_connections: u32) -> Result<Self, StoreError> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections.max(2))
            .connect(database_url)
            .await?;
        let store = Self {
            pool,
            leader_locks: PgLeaderLocks::default(),
        };
        store.run_migrations().await?;
        Ok(store)
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn run_migrations(&self) -> Result<(), StoreError> {
        sqlx::raw_sql(POSTGRES_MIGRATION_0001)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[async_trait]
impl Store for PostgresStore {
    fn backend_name(&self) -> &'static str {
        "postgres"
    }

    async fn create_invoice_idempotent(
        &self,
        invoice: &Invoice,
    ) -> Result<(Invoice, bool), StoreError> {
        self.pg_create_invoice_idempotent(invoice).await
    }

    async fn get_invoice(&self, id: &str) -> Result<Option<Invoice>, StoreError> {
        self.pg_get_invoice(id).await
    }

    async fn get_invoice_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<Invoice>, StoreError> {
        self.pg_get_invoice_by_external_id(external_id).await
    }

    async fn get_invoice_by_memo(&self, memo: &str) -> Result<Option<Invoice>, StoreError> {
        self.pg_get_invoice_by_memo(memo).await
    }

    async fn list_invoices(&self, limit: u32, offset: u32) -> Result<Vec<Invoice>, StoreError> {
        self.pg_list_invoices(limit, offset).await
    }

    async fn record_incoming_payment_tx(
        &self,
        tx: &IncomingTx,
        invoice_update: Option<&InvoicePaymentUpdate>,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<bool, StoreError> {
        self.pg_record_incoming_payment_tx(tx, invoice_update, webhook)
            .await
    }

    async fn expire_overdue_invoices(
        &self,
        now: DateTime<Utc>,
        default_webhook_url: Option<&str>,
    ) -> Result<Vec<Invoice>, StoreError> {
        self.pg_expire_overdue_invoices(now, default_webhook_url)
            .await
    }

    async fn get_indexer_cursor(
        &self,
        account: &TonAddress,
    ) -> Result<Option<IndexerCursor>, StoreError> {
        self.pg_get_indexer_cursor(account).await
    }

    async fn upsert_indexer_cursor(&self, cursor: &IndexerCursor) -> Result<(), StoreError> {
        self.pg_upsert_indexer_cursor(cursor).await
    }

    async fn get_cached_jetton_wallet(
        &self,
        master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<Option<TonAddress>, StoreError> {
        self.pg_get_cached_jetton_wallet(master, owner).await
    }

    async fn put_cached_jetton_wallet(
        &self,
        entry: &JettonWalletCacheEntry,
    ) -> Result<(), StoreError> {
        self.pg_put_cached_jetton_wallet(entry).await
    }

    async fn enqueue_payout(&self, item: &PayoutItem) -> Result<EnqueuePayoutResult, StoreError> {
        self.pg_enqueue_payout(item).await
    }

    async fn get_payout(&self, id: &str) -> Result<Option<PayoutItem>, StoreError> {
        self.pg_get_payout(id).await
    }

    async fn list_payouts(
        &self,
        status: Option<PayoutStatus>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PayoutItem>, StoreError> {
        self.pg_list_payouts(status, limit, offset).await
    }

    async fn list_payouts_by_batch(&self, batch_id: &str) -> Result<Vec<PayoutItem>, StoreError> {
        self.pg_list_payouts_by_batch(batch_id).await
    }

    async fn update_payout_status(
        &self,
        id: &str,
        expected: PayoutStatus,
        new_status: PayoutStatus,
        error_reason: Option<&str>,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<PayoutItem, StoreError> {
        self.pg_update_payout_status(id, expected, new_status, error_reason, webhook)
            .await
    }

    async fn sum_payout_amount_since(
        &self,
        asset: &Asset,
        since: DateTime<Utc>,
    ) -> Result<NanoAmount, StoreError> {
        self.pg_sum_payout_amount_since(asset, since).await
    }

    async fn allocate_slot_and_pack_batch(
        &self,
        wallet: &TonAddress,
        batch_id: &str,
        timeout_sec: u32,
        now_unix: i64,
        max_items: usize,
    ) -> Result<Option<(PayoutBatch, Vec<PayoutItem>)>, StoreError> {
        self.pg_allocate_slot_and_pack_batch(wallet, batch_id, timeout_sec, now_unix, max_items)
            .await
    }

    async fn mark_batch_signed(
        &self,
        batch_id: &str,
        created_at_unix: i64,
        boc_hash: &str,
        boc_base64: &str,
    ) -> Result<(), StoreError> {
        self.pg_mark_batch_signed(batch_id, created_at_unix, boc_hash, boc_base64)
            .await
    }

    async fn mark_batch_sending(&self, batch_id: &str) -> Result<(), StoreError> {
        self.pg_mark_batch_sending(batch_id).await
    }

    async fn mark_batch_sent(&self, batch_id: &str, boc_hash: &str) -> Result<(), StoreError> {
        self.pg_mark_batch_sent(batch_id, boc_hash).await
    }

    async fn mark_batch_confirmed(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        webhooks: &[WebhookOutboxItem],
    ) -> Result<(), StoreError> {
        self.pg_mark_batch_confirmed(batch_id, available_after_unix, webhooks)
            .await
    }

    async fn mark_batch_expired_checking(
        &self,
        batch_id: &str,
        reason: &str,
    ) -> Result<(), StoreError> {
        self.pg_mark_batch_expired_checking(batch_id, reason).await
    }

    async fn mark_batch_safe_to_repack(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        reason: &str,
    ) -> Result<(), StoreError> {
        self.pg_mark_batch_safe_to_repack(batch_id, available_after_unix, reason)
            .await
    }

    async fn mark_batch_manual_review(
        &self,
        batch_id: &str,
        reason: &str,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<(), StoreError> {
        self.pg_mark_batch_manual_review(batch_id, reason, webhook)
            .await
    }

    async fn mark_batch_items_failed(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        reason: &str,
        webhooks: &[WebhookOutboxItem],
    ) -> Result<(), StoreError> {
        self.pg_mark_batch_items_failed(batch_id, available_after_unix, reason, webhooks)
            .await
    }

    async fn get_batch(&self, batch_id: &str) -> Result<Option<PayoutBatch>, StoreError> {
        self.pg_get_batch(batch_id).await
    }

    async fn list_batches(
        &self,
        state: Option<BatchState>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PayoutBatch>, StoreError> {
        self.pg_list_batches(state, limit, offset).await
    }

    async fn list_active_batches(
        &self,
        wallet: &TonAddress,
    ) -> Result<Vec<PayoutBatch>, StoreError> {
        self.pg_list_active_batches(wallet).await
    }

    async fn count_batches_by_state(&self) -> Result<Vec<(BatchState, u64)>, StoreError> {
        self.pg_count_batches_by_state().await
    }

    async fn allocate_single_slot(
        &self,
        wallet: &TonAddress,
        batch_id: &str,
        now_unix: i64,
    ) -> Result<QueryId23, StoreError> {
        self.pg_allocate_single_slot(wallet, batch_id, now_unix)
            .await
    }

    async fn release_slot(
        &self,
        wallet: &TonAddress,
        query_id: QueryId23,
        available_after_unix: i64,
    ) -> Result<(), StoreError> {
        self.pg_release_slot(wallet, query_id, available_after_unix)
            .await
    }

    async fn count_unavailable_slots(
        &self,
        wallet: &TonAddress,
        now_unix: i64,
    ) -> Result<u64, StoreError> {
        self.pg_count_unavailable_slots(wallet, now_unix).await
    }

    async fn insert_webhook_outbox(&self, item: &WebhookOutboxItem) -> Result<(), StoreError> {
        self.pg_insert_webhook_outbox(item).await
    }

    async fn fetch_due_webhooks(
        &self,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<WebhookOutboxItem>, StoreError> {
        self.pg_fetch_due_webhooks(now, limit).await
    }

    async fn mark_webhook_delivered(&self, id: &str) -> Result<(), StoreError> {
        self.pg_mark_webhook_delivered(id).await
    }

    async fn schedule_webhook_retry(
        &self,
        id: &str,
        attempts: u32,
        next_retry_at: DateTime<Utc>,
        last_error: &str,
    ) -> Result<(), StoreError> {
        self.pg_schedule_webhook_retry(id, attempts, next_retry_at, last_error)
            .await
    }

    async fn mark_webhook_dlq(
        &self,
        id: &str,
        attempts: u32,
        last_error: &str,
    ) -> Result<(), StoreError> {
        self.pg_mark_webhook_dlq(id, attempts, last_error).await
    }

    async fn list_dlq_webhooks(&self, limit: u32) -> Result<Vec<WebhookOutboxItem>, StoreError> {
        self.pg_list_dlq_webhooks(limit).await
    }

    async fn count_dlq_webhooks(&self) -> Result<u64, StoreError> {
        self.pg_count_dlq_webhooks().await
    }

    async fn replay_dlq_webhooks(
        &self,
        ids: Option<&[String]>,
        now: DateTime<Utc>,
    ) -> Result<u64, StoreError> {
        self.pg_replay_dlq_webhooks(ids, now).await
    }

    async fn try_acquire_leader_lock(&self, wallet: &TonAddress) -> Result<bool, StoreError> {
        self.leader_locks.try_acquire(&self.pool, wallet).await
    }

    async fn release_leader_lock(&self, wallet: &TonAddress) -> Result<(), StoreError> {
        self.leader_locks.release(wallet).await
    }
}
