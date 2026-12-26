use std::sync::Arc;

use tonpay_domain::{QueryId23, TonAddress};
use tonpay_store::Store;

use crate::PayoutError;

/// Safe 23-bit Highload Wallet v3 `query_id` allocator backed by persistent `query_id_slots`.
///
/// Enforces:
/// - `shift` in `0..=8191` (13 bits)
/// - `bit_number` in `0..=1022` (10 bits; `1023` is reserved by the Highload v3 specification)
/// - Cooldown invariant: released slots cannot be reallocated until
///   `released_at + wallet_timeout + safety_margin`.
pub struct QueryIdAllocator {
    store: Arc<dyn Store>,
    wallet_address: TonAddress,
    wallet_timeout_sec: u32,
    safety_margin_sec: u32,
}

impl QueryIdAllocator {
    pub fn new(
        store: Arc<dyn Store>,
        wallet_address: TonAddress,
        wallet_timeout_sec: u32,
        safety_margin_sec: u32,
    ) -> Self {
        Self {
            store,
            wallet_address,
            wallet_timeout_sec,
            safety_margin_sec,
        }
    }

    pub async fn allocate(&self, batch_id: &str, now_unix: i64) -> Result<QueryId23, PayoutError> {
        let qid = self
            .store
            .allocate_single_slot(&self.wallet_address, batch_id, now_unix)
            .await?;
        debug_assert!(qid.bit_number() <= QueryId23::MAX_BIT_NUMBER);
        debug_assert!(qid.shift() <= QueryId23::MAX_SHIFT);
        Ok(qid)
    }

    pub async fn release(
        &self,
        query_id: QueryId23,
        released_at_unix: i64,
    ) -> Result<(), PayoutError> {
        let available_after = self.available_after(released_at_unix);
        self.store
            .release_slot(&self.wallet_address, query_id, available_after)
            .await?;
        Ok(())
    }

    pub fn available_after(&self, released_at_unix: i64) -> i64 {
        released_at_unix + i64::from(self.wallet_timeout_sec) + i64::from(self.safety_margin_sec)
    }

    /// Computes `[0.0..=1.0]` ratio of currently occupied or cooling-down slots out of 8,380,416.
    pub async fn utilization_ratio(&self, now_unix: i64) -> Result<f64, PayoutError> {
        let unavailable = self
            .store
            .count_unavailable_slots(&self.wallet_address, now_unix)
            .await?;
        let ratio = (unavailable as f64) / f64::from(QueryId23::TOTAL_USABLE_SLOTS);
        metrics::gauge!("tonpay_highload_slot_utilization_ratio").set(ratio);
        Ok(ratio)
    }
}
