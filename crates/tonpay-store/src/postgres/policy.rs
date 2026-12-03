use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::Row;
use tonpay_domain::{Asset, NanoAmount};

use crate::postgres::PostgresStore;
use crate::StoreError;

impl PostgresStore {
    pub(crate) async fn pg_sum_payout_amount_since(
        &self,
        asset: &Asset,
        since: DateTime<Utc>,
    ) -> Result<NanoAmount, StoreError> {
        let row = sqlx::query(
            r#"SELECT COALESCE(SUM(amount), 0)::TEXT AS total
               FROM payout_items
               WHERE asset = $1
                 AND created_at >= $2
                 AND status NOT IN ('FAILED', 'REJECTED')"#,
        )
        .bind(asset.canonical_id())
        .bind(since)
        .fetch_one(&self.pool)
        .await?;
        let total_str: String = row.try_get("total")?;
        Ok(NanoAmount::from_str(&total_str)?)
    }
}
