use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::Row;
use tonpay_domain::{Asset, NanoAmount, TonAddress};

use crate::sqlite::SqliteStore;
use crate::StoreError;

impl SqliteStore {
    pub(crate) async fn sqlite_sum_payout_amount_since(
        &self,
        asset: &Asset,
        since: DateTime<Utc>,
    ) -> Result<NanoAmount, StoreError> {
        let rows = sqlx::query(
            r#"SELECT amount FROM payout_items
               WHERE asset = ?1
                 AND created_at >= ?2
                 AND status NOT IN ('FAILED', 'REJECTED')"#,
        )
        .bind(asset.canonical_id())
        .bind(since.to_rfc3339())
        .fetch_all(&self.pool)
        .await?;

        let mut total = NanoAmount::ZERO;
        for row in rows {
            let amt_str: String = row.try_get("amount")?;
            let amt = NanoAmount::from_str(&amt_str)?;
            total = total.checked_add(amt)?;
        }
        Ok(total)
    }

    pub(crate) fn sqlite_try_acquire_leader_lock(
        &self,
        wallet: &TonAddress,
    ) -> Result<bool, StoreError> {
        let mut locks = self.local_locks.lock().unwrap();
        Ok(locks.insert(*wallet))
    }

    pub(crate) fn sqlite_release_leader_lock(&self, wallet: &TonAddress) -> Result<(), StoreError> {
        let mut locks = self.local_locks.lock().unwrap();
        locks.remove(wallet);
        Ok(())
    }
}
