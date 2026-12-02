use std::str::FromStr;

use chrono::Utc;
use sqlx::{Postgres, Row, Transaction};
use tonpay_domain::{Asset, NanoAmount, PayoutItem, PayoutStatus, TonAddress, WebhookOutboxItem};

use crate::postgres::webhooks::pg_insert_webhook_in_tx;
use crate::postgres::PostgresStore;
use crate::traits::EnqueuePayoutResult;
use crate::StoreError;

pub(crate) const PAYOUT_SELECT_COLS: &str = r#"
    id, idempotency_key, request_fingerprint, batch_id, recipient, asset,
    amount::TEXT AS amount,
    comment, bounce,
    attach_ton::TEXT AS attach_ton,
    forward_ton_amount::TEXT AS forward_ton_amount,
    status, error_reason, webhook_url, created_at, updated_at
"#;

pub(crate) fn pg_row_to_payout(row: &sqlx::postgres::PgRow) -> Result<PayoutItem, StoreError> {
    let recipient_str: String = row.try_get("recipient")?;
    let asset_str: String = row.try_get("asset")?;
    let amount_str: String = row.try_get("amount")?;
    let attach_str: Option<String> = row.try_get("attach_ton")?;
    let fwd_str: Option<String> = row.try_get("forward_ton_amount")?;
    let status_str: String = row.try_get("status")?;

    Ok(PayoutItem {
        id: row.try_get("id")?,
        idempotency_key: row.try_get("idempotency_key")?,
        request_fingerprint: row.try_get("request_fingerprint")?,
        batch_id: row.try_get("batch_id")?,
        recipient: TonAddress::parse(&recipient_str)?,
        asset: Asset::from_str(&asset_str)?,
        amount: NanoAmount::from_str(&amount_str)?,
        comment: row.try_get("comment")?,
        bounce: row.try_get("bounce")?,
        attach_ton: attach_str
            .map(|s| NanoAmount::from_str(&s))
            .transpose()?,
        forward_ton_amount: fwd_str
            .map(|s| NanoAmount::from_str(&s))
            .transpose()?,
        status: PayoutStatus::from_str(&status_str)?,
        error_reason: row.try_get("error_reason")?,
        webhook_url: row.try_get("webhook_url")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

impl PostgresStore {
    pub(crate) async fn pg_enqueue_payout(
        &self,
        item: &PayoutItem,
    ) -> Result<EnqueuePayoutResult, StoreError> {
        let mut tx = self.pool.begin().await?;
        if let Some(existing) = pg_get_payout_by_idem_tx(&mut tx, &item.idempotency_key).await? {
            tx.commit().await?;
            if existing.request_fingerprint != item.request_fingerprint {
                return Err(StoreError::IdempotencyConflict);
            }
            return Ok(EnqueuePayoutResult::Existing(existing));
        }

        sqlx::query(
            r#"INSERT INTO payout_items
               (id, idempotency_key, request_fingerprint, batch_id, recipient, asset, amount,
                comment, bounce, attach_ton, forward_ton_amount, status, error_reason, webhook_url,
                created_at, updated_at)
               VALUES ($1, $2, $3, $4, $5, $6, $7::NUMERIC, $8, $9, $10::NUMERIC, $11::NUMERIC, $12, $13, $14, $15, $16)"#,
        )
        .bind(&item.id)
        .bind(&item.idempotency_key)
        .bind(&item.request_fingerprint)
        .bind(&item.batch_id)
        .bind(item.recipient.to_raw())
        .bind(item.asset.canonical_id())
        .bind(item.amount.as_u128().to_string())
        .bind(&item.comment)
        .bind(item.bounce)
        .bind(item.attach_ton.map(|a| a.as_u128().to_string()))
        .bind(item.forward_ton_amount.map(|a| a.as_u128().to_string()))
        .bind(item.status.as_str())
        .bind(&item.error_reason)
        .bind(&item.webhook_url)
        .bind(item.created_at)
        .bind(item.updated_at)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(EnqueuePayoutResult::Created(item.clone()))
    }

    pub(crate) async fn pg_get_payout(&self, id: &str) -> Result<Option<PayoutItem>, StoreError> {
        let sql = format!("SELECT {PAYOUT_SELECT_COLS} FROM payout_items WHERE id = $1");
        let row = sqlx::query(&sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(pg_row_to_payout).transpose()
    }

    pub(crate) async fn pg_list_payouts(
        &self,
        status: Option<PayoutStatus>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PayoutItem>, StoreError> {
        let rows = match status {
            Some(st) => {
                let sql = format!(
                    "SELECT {PAYOUT_SELECT_COLS} FROM payout_items WHERE status = $1 ORDER BY created_at DESC LIMIT $2 OFFSET $3"
                );
                sqlx::query(&sql)
                    .bind(st.as_str())
                    .bind(i64::from(limit))
                    .bind(i64::from(offset))
                    .fetch_all(&self.pool)
                    .await?
            }
            None => {
                let sql = format!(
                    "SELECT {PAYOUT_SELECT_COLS} FROM payout_items ORDER BY created_at DESC LIMIT $1 OFFSET $2"
                );
                sqlx::query(&sql)
                    .bind(i64::from(limit))
                    .bind(i64::from(offset))
                    .fetch_all(&self.pool)
                    .await?
            }
        };
        rows.iter().map(pg_row_to_payout).collect()
    }

    pub(crate) async fn pg_list_payouts_by_batch(
        &self,
        batch_id: &str,
    ) -> Result<Vec<PayoutItem>, StoreError> {
        let sql = format!(
            "SELECT {PAYOUT_SELECT_COLS} FROM payout_items WHERE batch_id = $1 ORDER BY created_at ASC"
        );
        let rows = sqlx::query(&sql)
            .bind(batch_id)
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(pg_row_to_payout).collect()
    }

    pub(crate) async fn pg_update_payout_status(
        &self,
        id: &str,
        expected: PayoutStatus,
        new_status: PayoutStatus,
        error_reason: Option<&str>,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<PayoutItem, StoreError> {
        let mut tx = self.pool.begin().await?;
        let now = Utc::now();
        let res = sqlx::query(
            r#"UPDATE payout_items
               SET status = $1, error_reason = $2, updated_at = $3
               WHERE id = $4 AND status = $5"#,
        )
        .bind(new_status.as_str())
        .bind(error_reason)
        .bind(now)
        .bind(id)
        .bind(expected.as_str())
        .execute(&mut *tx)
        .await?;

        if res.rows_affected() == 0 {
            return Err(StoreError::InvalidState(format!(
                "payout {id} not found or not in expected status {expected}"
            )));
        }

        if let Some(wh) = webhook {
            pg_insert_webhook_in_tx(&mut tx, wh).await?;
        }

        let sql = format!("SELECT {PAYOUT_SELECT_COLS} FROM payout_items WHERE id = $1");
        let row = sqlx::query(&sql).bind(id).fetch_one(&mut *tx).await?;
        let updated = pg_row_to_payout(&row)?;
        tx.commit().await?;
        Ok(updated)
    }
}

async fn pg_get_payout_by_idem_tx(
    tx: &mut Transaction<'_, Postgres>,
    idempotency_key: &str,
) -> Result<Option<PayoutItem>, StoreError> {
    let sql = format!("SELECT {PAYOUT_SELECT_COLS} FROM payout_items WHERE idempotency_key = $1");
    let row = sqlx::query(&sql)
        .bind(idempotency_key)
        .fetch_optional(&mut **tx)
        .await?;
    row.as_ref().map(pg_row_to_payout).transpose()
}
