use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{Row, Sqlite, Transaction};
use tonpay_domain::{
    Asset, IncomingTx, Invoice, InvoiceStatus, NanoAmount, TonAddress, WebhookEventType,
    WebhookOutboxItem, WebhookStatus,
};
use ulid::Ulid;

use crate::sqlite::webhooks::insert_webhook_in_tx;
use crate::sqlite::SqliteStore;
use crate::traits::InvoicePaymentUpdate;
use crate::StoreError;

pub(crate) fn row_to_invoice(row: &sqlx::sqlite::SqliteRow) -> Result<Invoice, StoreError> {
    let merchant_str: String = row.try_get("merchant_address")?;
    let asset_str: String = row.try_get("asset")?;
    let expected_str: String = row.try_get("expected_amount")?;
    let received_str: String = row.try_get("received_amount")?;
    let status_str: String = row.try_get("status")?;
    let expires_str: String = row.try_get("expires_at")?;
    let metadata_str: String = row.try_get("metadata")?;
    let created_str: String = row.try_get("created_at")?;
    let updated_str: String = row.try_get("updated_at")?;

    Ok(Invoice {
        id: row.try_get("id")?,
        external_id: row.try_get("external_id")?,
        merchant_address: TonAddress::parse(&merchant_str)?,
        asset: Asset::from_str(&asset_str)?,
        expected_amount: NanoAmount::from_str(&expected_str)?,
        received_amount: NanoAmount::from_str(&received_str)?,
        memo: row.try_get("memo")?,
        status: InvoiceStatus::from_str(&status_str)?,
        expires_at: DateTime::parse_from_rfc3339(&expires_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
        metadata: serde_json::from_str(&metadata_str)?,
        webhook_url: row.try_get("webhook_url")?,
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
        updated_at: DateTime::parse_from_rfc3339(&updated_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
    })
}

impl SqliteStore {
    pub(crate) async fn sqlite_create_invoice_idempotent(
        &self,
        invoice: &Invoice,
    ) -> Result<(Invoice, bool), StoreError> {
        let mut tx = self.pool.begin().await?;
        if let Some(existing) = get_invoice_by_external_id_tx(&mut tx, &invoice.external_id).await?
        {
            tx.commit().await?;
            return Ok((existing, false));
        }

        sqlx::query(
            r#"INSERT INTO invoices
               (id, external_id, merchant_address, asset, expected_amount, received_amount, memo,
                status, expires_at, metadata, webhook_url, created_at, updated_at)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"#,
        )
        .bind(&invoice.id)
        .bind(&invoice.external_id)
        .bind(invoice.merchant_address.to_raw())
        .bind(invoice.asset.canonical_id())
        .bind(invoice.expected_amount.as_u128().to_string())
        .bind(invoice.received_amount.as_u128().to_string())
        .bind(&invoice.memo)
        .bind(invoice.status.as_str())
        .bind(invoice.expires_at.to_rfc3339())
        .bind(serde_json::to_string(&invoice.metadata)?)
        .bind(&invoice.webhook_url)
        .bind(invoice.created_at.to_rfc3339())
        .bind(invoice.updated_at.to_rfc3339())
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok((invoice.clone(), true))
    }

    pub(crate) async fn sqlite_get_invoice(&self, id: &str) -> Result<Option<Invoice>, StoreError> {
        let row = sqlx::query("SELECT * FROM invoices WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(row_to_invoice).transpose()
    }

    pub(crate) async fn sqlite_get_invoice_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<Invoice>, StoreError> {
        let row = sqlx::query("SELECT * FROM invoices WHERE external_id = ?1")
            .bind(external_id)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(row_to_invoice).transpose()
    }

    pub(crate) async fn sqlite_get_invoice_by_memo(
        &self,
        memo: &str,
    ) -> Result<Option<Invoice>, StoreError> {
        let row = sqlx::query("SELECT * FROM invoices WHERE memo = ?1")
            .bind(memo)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(row_to_invoice).transpose()
    }

    pub(crate) async fn sqlite_list_invoices(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<Invoice>, StoreError> {
        let rows =
            sqlx::query("SELECT * FROM invoices ORDER BY created_at DESC LIMIT ?1 OFFSET ?2")
                .bind(i64::from(limit))
                .bind(i64::from(offset))
                .fetch_all(&self.pool)
                .await?;
        rows.iter().map(row_to_invoice).collect()
    }

    pub(crate) async fn sqlite_record_incoming_payment_tx(
        &self,
        incoming: &IncomingTx,
        invoice_update: Option<&InvoicePaymentUpdate>,
        webhook: Option<&WebhookOutboxItem>,
    ) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin().await?;

        let res = sqlx::query(
            r#"INSERT OR IGNORE INTO incoming_txs
               (tx_hash, msg_hash, lt, source, asset, amount, memo, invoice_id, processed_at)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"#,
        )
        .bind(&incoming.tx_hash)
        .bind(&incoming.msg_hash)
        .bind(incoming.lt)
        .bind(incoming.source.to_raw())
        .bind(incoming.asset.canonical_id())
        .bind(incoming.amount.as_u128().to_string())
        .bind(&incoming.memo)
        .bind(&incoming.invoice_id)
        .bind(incoming.processed_at.to_rfc3339())
        .execute(&mut *tx)
        .await?;

        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }

        if let Some(upd) = invoice_update {
            sqlx::query(
                r#"UPDATE invoices
                   SET received_amount = ?1, status = ?2, updated_at = ?3
                   WHERE id = ?4"#,
            )
            .bind(upd.new_received_amount.as_u128().to_string())
            .bind(upd.new_status.as_str())
            .bind(upd.updated_at.to_rfc3339())
            .bind(&upd.invoice_id)
            .execute(&mut *tx)
            .await?;
        }

        if let Some(wh) = webhook {
            insert_webhook_in_tx(&mut tx, wh).await?;
        }

        tx.commit().await?;
        Ok(true)
    }

    pub(crate) async fn sqlite_expire_overdue_invoices(
        &self,
        now: DateTime<Utc>,
        default_webhook_url: Option<&str>,
    ) -> Result<Vec<Invoice>, StoreError> {
        let mut tx = self.pool.begin().await?;
        let now_iso = now.to_rfc3339();
        let rows = sqlx::query(
            r#"SELECT * FROM invoices
               WHERE status IN ('PENDING', 'PARTIAL') AND expires_at <= ?1"#,
        )
        .bind(&now_iso)
        .fetch_all(&mut *tx)
        .await?;

        let mut expired = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut inv = row_to_invoice(row)?;
            inv.status = InvoiceStatus::Expired;
            inv.updated_at = now;

            sqlx::query("UPDATE invoices SET status = 'EXPIRED', updated_at = ?1 WHERE id = ?2")
                .bind(&now_iso)
                .bind(&inv.id)
                .execute(&mut *tx)
                .await?;

            if let Some(url) = inv.webhook_url.as_deref().or(default_webhook_url) {
                let wh = WebhookOutboxItem {
                    id: format!("wh_{}", Ulid::new()),
                    event_type: WebhookEventType::InvoiceExpired,
                    payload_json: json!({
                        "event": "invoice.expired",
                        "invoice_id": inv.id,
                        "external_id": inv.external_id,
                        "asset": inv.asset.canonical_id(),
                        "expected_amount": inv.expected_amount,
                        "received_amount": inv.received_amount,
                        "status": "EXPIRED",
                    }),
                    target_url: url.to_string(),
                    attempts: 0,
                    next_retry_at: now,
                    last_error: None,
                    status: WebhookStatus::Pending,
                    created_at: now,
                    updated_at: now,
                };
                insert_webhook_in_tx(&mut tx, &wh).await?;
            }
            expired.push(inv);
        }

        tx.commit().await?;
        Ok(expired)
    }
}

async fn get_invoice_by_external_id_tx(
    tx: &mut Transaction<'_, Sqlite>,
    external_id: &str,
) -> Result<Option<Invoice>, StoreError> {
    let row = sqlx::query("SELECT * FROM invoices WHERE external_id = ?1")
        .bind(external_id)
        .fetch_optional(&mut **tx)
        .await?;
    row.as_ref().map(row_to_invoice).transpose()
}
