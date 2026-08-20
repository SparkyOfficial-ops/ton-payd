use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::{Row, Sqlite, Transaction};
use tonpay_domain::{WebhookEventType, WebhookOutboxItem, WebhookStatus};

use crate::sqlite::SqliteStore;
use crate::StoreError;

pub(crate) fn row_to_webhook(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<WebhookOutboxItem, StoreError> {
    let event_str: String = row.try_get("event_type")?;
    let payload_str: String = row.try_get("payload_json")?;
    let attempts: i64 = row.try_get("attempts")?;
    let next_retry_str: String = row.try_get("next_retry_at")?;
    let status_str: String = row.try_get("status")?;
    let created_str: String = row.try_get("created_at")?;
    let updated_str: String = row.try_get("updated_at")?;

    Ok(WebhookOutboxItem {
        id: row.try_get("id")?,
        event_type: WebhookEventType::from_str(&event_str)?,
        payload_json: serde_json::from_str(&payload_str)?,
        target_url: row.try_get("target_url")?,
        attempts: attempts as u32,
        next_retry_at: DateTime::parse_from_rfc3339(&next_retry_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
        last_error: row.try_get("last_error")?,
        status: WebhookStatus::from_str(&status_str)?,
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
        updated_at: DateTime::parse_from_rfc3339(&updated_str)
            .map_err(|e| StoreError::InvalidState(e.to_string()))?
            .with_timezone(&Utc),
    })
}

pub(crate) async fn insert_webhook_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    item: &WebhookOutboxItem,
) -> Result<(), StoreError> {
    sqlx::query(
        r#"INSERT INTO webhook_outbox
           (id, event_type, payload_json, target_url, attempts, next_retry_at, last_error, status, created_at, updated_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"#,
    )
    .bind(&item.id)
    .bind(item.event_type.as_str())
    .bind(serde_json::to_string(&item.payload_json)?)
    .bind(&item.target_url)
    .bind(i64::from(item.attempts))
    .bind(item.next_retry_at.to_rfc3339())
    .bind(&item.last_error)
    .bind(item.status.as_str())
    .bind(item.created_at.to_rfc3339())
    .bind(item.updated_at.to_rfc3339())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

impl SqliteStore {
    pub(crate) async fn sqlite_insert_webhook_outbox(
        &self,
        item: &WebhookOutboxItem,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        insert_webhook_in_tx(&mut tx, item).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_fetch_due_webhooks(
        &self,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<WebhookOutboxItem>, StoreError> {
        let rows = sqlx::query(
            r#"SELECT * FROM webhook_outbox
               WHERE status = 'PENDING' AND next_retry_at <= ?1
               ORDER BY next_retry_at ASC
               LIMIT ?2"#,
        )
        .bind(now.to_rfc3339())
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_webhook).collect()
    }

    pub(crate) async fn sqlite_mark_webhook_delivered(&self, id: &str) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE webhook_outbox SET status = 'DELIVERED', last_error = NULL, updated_at = ?1 WHERE id = ?2",
        )
        .bind(&now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn sqlite_schedule_webhook_retry(
        &self,
        id: &str,
        attempts: u32,
        next_retry_at: DateTime<Utc>,
        last_error: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"UPDATE webhook_outbox
               SET attempts = ?1, next_retry_at = ?2, last_error = ?3, updated_at = ?4
               WHERE id = ?5"#,
        )
        .bind(i64::from(attempts))
        .bind(next_retry_at.to_rfc3339())
        .bind(last_error)
        .bind(&now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn sqlite_mark_webhook_dlq(
        &self,
        id: &str,
        attempts: u32,
        last_error: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"UPDATE webhook_outbox
               SET status = 'DLQ', attempts = ?1, last_error = ?2, updated_at = ?3
               WHERE id = ?4"#,
        )
        .bind(i64::from(attempts))
        .bind(last_error)
        .bind(&now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn sqlite_list_dlq_webhooks(
        &self,
        limit: u32,
    ) -> Result<Vec<WebhookOutboxItem>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM webhook_outbox WHERE status = 'DLQ' ORDER BY updated_at DESC LIMIT ?1",
        )
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_webhook).collect()
    }

    pub(crate) async fn sqlite_count_dlq_webhooks(&self) -> Result<u64, StoreError> {
        let row = sqlx::query("SELECT COUNT(*) as cnt FROM webhook_outbox WHERE status = 'DLQ'")
            .fetch_one(&self.pool)
            .await?;
        let cnt: i64 = row.try_get("cnt")?;
        Ok(cnt.max(0) as u64)
    }

    pub(crate) async fn sqlite_replay_dlq_webhooks(
        &self,
        ids: Option<&[String]>,
        now: DateTime<Utc>,
    ) -> Result<u64, StoreError> {
        let now_iso = now.to_rfc3339();
        match ids {
            None => {
                let res = sqlx::query(
                    r#"UPDATE webhook_outbox
                       SET status = 'PENDING', attempts = 0, next_retry_at = ?1, updated_at = ?1
                       WHERE status = 'DLQ'"#,
                )
                .bind(&now_iso)
                .execute(&self.pool)
                .await?;
                Ok(res.rows_affected())
            }
            Some(list) => {
                let mut total = 0u64;
                let mut tx = self.pool.begin().await?;
                for id in list {
                    let res = sqlx::query(
                        r#"UPDATE webhook_outbox
                           SET status = 'PENDING', attempts = 0, next_retry_at = ?1, updated_at = ?1
                           WHERE id = ?2 AND status = 'DLQ'"#,
                    )
                    .bind(&now_iso)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                    total += res.rows_affected();
                }
                tx.commit().await?;
                Ok(total)
            }
        }
    }
}
