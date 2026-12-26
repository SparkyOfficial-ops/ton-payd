use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::{Row, Sqlite, Transaction};
use tonpay_domain::{
    BatchState, PayoutBatch, PayoutItem, PayoutStatus, QueryId23, TonAddress, WebhookOutboxItem,
};

use crate::sqlite::payouts::row_to_payout;
use crate::sqlite::slots::{allocate_slot_in_tx, release_slot_in_tx};
use crate::sqlite::webhooks::insert_webhook_in_tx;
use crate::sqlite::SqliteStore;
use crate::StoreError;

pub(crate) fn row_to_batch(row: &sqlx::sqlite::SqliteRow) -> Result<PayoutBatch, StoreError> {
    let wallet_str: String = row.try_get("wallet_address")?;
    let shift: i64 = row.try_get("shift")?;
    let bit_number: i64 = row.try_get("bit_number")?;
    let state_str: String = row.try_get("state")?;
    let timeout_sec: i64 = row.try_get("timeout_sec")?;
    let item_count: i64 = row.try_get("item_count")?;
    let released_str: Option<String> = row.try_get("released_at")?;
    let created_str: String = row.try_get("created_at")?;
    let updated_str: String = row.try_get("updated_at")?;

    Ok(PayoutBatch {
        id: row.try_get("id")?,
        wallet_address: TonAddress::parse(&wallet_str)?,
        query_id: QueryId23::new(shift as u16, bit_number as u16)?,
        created_at_unix: row.try_get("created_at_unix")?,
        timeout_sec: timeout_sec as u32,
        boc_hash: row.try_get("boc_hash")?,
        boc_base64: row.try_get("boc_base64")?,
        state: BatchState::from_str(&state_str)?,
        error_reason: row.try_get("error_reason")?,
        item_count: item_count as u32,
        released_at: released_str
            .map(|s| {
                DateTime::parse_from_rfc3339(&s)
                    .map(|d| d.with_timezone(&Utc))
                    .map_err(|e| StoreError::InvalidState(e.to_string()))
            })
            .transpose()?,
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
        updated_at: DateTime::parse_from_rfc3339(&updated_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
    })
}

impl SqliteStore {
    pub(crate) async fn sqlite_allocate_slot_and_pack_batch(
        &self,
        wallet: &TonAddress,
        batch_id: &str,
        timeout_sec: u32,
        now_unix: i64,
        max_items: usize,
    ) -> Result<Option<(PayoutBatch, Vec<PayoutItem>)>, StoreError> {
        let mut tx = self.pool.begin().await?;

        let rows = sqlx::query(
            r#"SELECT * FROM payout_items
               WHERE status = 'QUEUED' AND batch_id IS NULL
               ORDER BY created_at ASC
               LIMIT ?1"#,
        )
        .bind(max_items as i64)
        .fetch_all(&mut *tx)
        .await?;

        if rows.is_empty() {
            tx.commit().await?;
            return Ok(None);
        }

        let mut items: Vec<PayoutItem> = rows
            .iter()
            .map(row_to_payout)
            .collect::<Result<Vec<_>, _>>()?;

        let qid = allocate_slot_in_tx(&mut tx, wallet, batch_id, now_unix).await?;
        let now = Utc::now();
        let now_iso = now.to_rfc3339();

        sqlx::query(
            r#"INSERT INTO payout_batches
               (id, wallet_address, query_id, shift, bit_number, created_at_unix, timeout_sec,
                boc_hash, boc_base64, state, error_reason, item_count, released_at, created_at, updated_at)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, NULL, 'PACKING', NULL, ?8, NULL, ?9, ?9)"#,
        )
        .bind(batch_id)
        .bind(wallet.to_raw())
        .bind(i64::from(qid.to_raw()))
        .bind(i64::from(qid.shift()))
        .bind(i64::from(qid.bit_number()))
        .bind(now_unix)
        .bind(i64::from(timeout_sec))
        .bind(items.len() as i64)
        .bind(&now_iso)
        .execute(&mut *tx)
        .await?;

        for item in &mut items {
            sqlx::query(
                r#"UPDATE payout_items
                   SET batch_id = ?1, status = 'PACKING', updated_at = ?2
                   WHERE id = ?3 AND status = 'QUEUED'"#,
            )
            .bind(batch_id)
            .bind(&now_iso)
            .bind(&item.id)
            .execute(&mut *tx)
            .await?;
            item.batch_id = Some(batch_id.to_string());
            item.status = PayoutStatus::Packing;
            item.updated_at = now;
        }

        let batch = PayoutBatch {
            id: batch_id.to_string(),
            wallet_address: *wallet,
            query_id: qid,
            created_at_unix: now_unix,
            timeout_sec,
            boc_hash: None,
            boc_base64: None,
            state: BatchState::Packing,
            error_reason: None,
            item_count: items.len() as u32,
            released_at: None,
            created_at: now,
            updated_at: now,
        };

        tx.commit().await?;
        Ok(Some((batch, items)))
    }

    pub(crate) async fn sqlite_mark_batch_signed(
        &self,
        batch_id: &str,
        created_at_unix: i64,
        boc_hash: &str,
        boc_base64: &str,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch = load_batch_for_transition(&mut tx, batch_id, BatchState::Signed).await?;
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"UPDATE payout_batches
               SET state = 'SIGNED', created_at_unix = ?1, boc_hash = ?2, boc_base64 = ?3, updated_at = ?4
               WHERE id = ?5"#,
        )
        .bind(created_at_unix)
        .bind(boc_hash)
        .bind(boc_base64)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_batch_sending(&self, batch_id: &str) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch = load_batch_for_transition(&mut tx, batch_id, BatchState::Sending).await?;
        let now = Utc::now().to_rfc3339();
        sqlx::query("UPDATE payout_batches SET state = 'SENDING', updated_at = ?1 WHERE id = ?2")
            .bind(&now)
            .bind(&batch.id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE payout_items SET status = 'SENDING', updated_at = ?1 WHERE batch_id = ?2",
        )
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_batch_sent(
        &self,
        batch_id: &str,
        boc_hash: &str,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch = load_batch_for_transition(&mut tx, batch_id, BatchState::Sent).await?;
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE payout_batches SET state = 'SENT', boc_hash = ?1, updated_at = ?2 WHERE id = ?3",
        )
        .bind(boc_hash)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE payout_items SET status = 'SENT', updated_at = ?1 WHERE batch_id = ?2")
            .bind(&now)
            .bind(&batch.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_batch_confirmed(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        webhooks: &[WebhookOutboxItem],
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch = load_batch_for_transition(&mut tx, batch_id, BatchState::Confirmed).await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"UPDATE payout_batches
               SET state = 'CONFIRMED', released_at = ?1, error_reason = NULL, updated_at = ?1
               WHERE id = ?2"#,
        )
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE payout_items SET status = 'CONFIRMED', error_reason = NULL, updated_at = ?1 WHERE batch_id = ?2",
        )
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        release_slot_in_tx(
            &mut tx,
            &batch.wallet_address,
            batch.query_id,
            available_after_unix,
        )
        .await?;

        for wh in webhooks {
            insert_webhook_in_tx(&mut tx, wh).await?;
        }

        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_batch_expired_checking(
        &self,
        batch_id: &str,
        reason: &str,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch =
            load_batch_for_transition(&mut tx, batch_id, BatchState::ExpiredChecking).await?;
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE payout_batches SET state = 'EXPIRED_CHECKING', error_reason = ?1, updated_at = ?2 WHERE id = ?3",
        )
        .bind(reason)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_batch_safe_to_repack(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        reason: &str,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch =
            load_batch_for_transition(&mut tx, batch_id, BatchState::ExpiredSafeToRepack).await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"UPDATE payout_batches
               SET state = 'EXPIRED_SAFE_TO_REPACK', error_reason = ?1, released_at = ?2, updated_at = ?2
               WHERE id = ?3"#,
        )
        .bind(reason)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        // Detach items back to QUEUED so a subsequent cycle can safely allocate a new query_id.
        sqlx::query(
            r#"UPDATE payout_items
               SET batch_id = NULL, status = 'QUEUED', error_reason = NULL, updated_at = ?1
               WHERE batch_id = ?2"#,
        )
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        release_slot_in_tx(
            &mut tx,
            &batch.wallet_address,
            batch.query_id,
            available_after_unix,
        )
        .await?;

        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_batch_manual_review(
        &self,
        batch_id: &str,
        reason: &str,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch = load_batch_for_transition(&mut tx, batch_id, BatchState::ManualReview).await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            "UPDATE payout_batches SET state = 'MANUAL_REVIEW', error_reason = ?1, updated_at = ?2 WHERE id = ?3",
        )
        .bind(reason)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE payout_items SET status = 'MANUAL_REVIEW', error_reason = ?1, updated_at = ?2 WHERE batch_id = ?3",
        )
        .bind(reason)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        if let Some(wh) = webhook {
            insert_webhook_in_tx(&mut tx, wh).await?;
        }

        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_batch_items_failed(
        &self,
        batch_id: &str,
        available_after_unix: i64,
        reason: &str,
        webhooks: &[WebhookOutboxItem],
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let batch =
            load_batch_for_transition(&mut tx, batch_id, BatchState::ExpiredSafeToRepack).await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"UPDATE payout_batches
               SET state = 'EXPIRED_SAFE_TO_REPACK', error_reason = ?1, released_at = ?2, updated_at = ?2
               WHERE id = ?3"#,
        )
        .bind(reason)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE payout_items SET status = 'FAILED', error_reason = ?1, updated_at = ?2 WHERE batch_id = ?3",
        )
        .bind(reason)
        .bind(&now)
        .bind(&batch.id)
        .execute(&mut *tx)
        .await?;

        release_slot_in_tx(
            &mut tx,
            &batch.wallet_address,
            batch.query_id,
            available_after_unix,
        )
        .await?;

        for wh in webhooks {
            insert_webhook_in_tx(&mut tx, wh).await?;
        }

        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_get_batch(
        &self,
        batch_id: &str,
    ) -> Result<Option<PayoutBatch>, StoreError> {
        let row = sqlx::query("SELECT * FROM payout_batches WHERE id = ?1")
            .bind(batch_id)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(row_to_batch).transpose()
    }

    pub(crate) async fn sqlite_list_batches(
        &self,
        state: Option<BatchState>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PayoutBatch>, StoreError> {
        let rows = match state {
            Some(st) => {
                sqlx::query(
                    "SELECT * FROM payout_batches WHERE state = ?1 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
                )
                .bind(st.as_str())
                .bind(i64::from(limit))
                .bind(i64::from(offset))
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query(
                    "SELECT * FROM payout_batches ORDER BY created_at DESC LIMIT ?1 OFFSET ?2",
                )
                .bind(i64::from(limit))
                .bind(i64::from(offset))
                .fetch_all(&self.pool)
                .await?
            }
        };
        rows.iter().map(row_to_batch).collect()
    }

    pub(crate) async fn sqlite_list_active_batches(
        &self,
        wallet: &TonAddress,
    ) -> Result<Vec<PayoutBatch>, StoreError> {
        let rows = sqlx::query(
            r#"SELECT * FROM payout_batches
               WHERE wallet_address = ?1
                 AND state IN ('PACKING', 'SIGNED', 'SENDING', 'SENT', 'EXPIRED_CHECKING')
               ORDER BY created_at ASC"#,
        )
        .bind(wallet.to_raw())
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_batch).collect()
    }

    pub(crate) async fn sqlite_count_batches_by_state(
        &self,
    ) -> Result<Vec<(BatchState, u64)>, StoreError> {
        let rows = sqlx::query("SELECT state, COUNT(*) as cnt FROM payout_batches GROUP BY state")
            .fetch_all(&self.pool)
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let s: String = row.try_get("state")?;
            let cnt: i64 = row.try_get("cnt")?;
            out.push((BatchState::from_str(&s)?, cnt.max(0) as u64));
        }
        Ok(out)
    }
}

async fn load_batch_for_transition(
    tx: &mut Transaction<'_, Sqlite>,
    batch_id: &str,
    target: BatchState,
) -> Result<PayoutBatch, StoreError> {
    let row = sqlx::query("SELECT * FROM payout_batches WHERE id = ?1")
        .bind(batch_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("batch {batch_id}")))?;
    let batch = row_to_batch(&row)?;
    batch.state.validate_transition(target)?;
    Ok(batch)
}
