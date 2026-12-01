use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Row, Transaction};
use tonpay_domain::{WebhookEventType, WebhookOutboxItem, WebhookStatus};

use crate::postgres::PostgresStore;
use crate::StoreError;

pub(crate) fn pg_row_to_webhook(
    row: &sqlx::postgres::PgRow,
) -> Result<WebhookOutboxItem, StoreError> {
    let event_str: String = row.try_get("event_type")?;
    let payload: serde_json::Value = row.try_get("payload_json")?;
    let attempts: i32 = row.try_get("attempts")?;
    let status_str: String = row.try_get("status")?;

    Ok(WebhookOutboxItem {
        id: row.try_get("id")?,
        event_type: WebhookEventType::from_str(&event_str)?,
        payload_json: payload,
        target_url: row.try_get("target_url")?,
        attempts: attempts.max(0) as u32,
        next_retry_at: row.try_get("next_retry_at")?,
        last_error: row.try_get("last_error")?,
        status: WebhookStatus::from_str(&status_str)?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub(crate) async fn pg_insert_webhook_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    item: &WebhookOutboxItem,
) -> Result<(), StoreError> {
    sqlx::query(
        r#"INSERT INTO webhook_outbox
           (id, event_type, payload_json, target_url, attempts, next_retry_at, last_error, status, created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)"#,
    )
    .bind(&item.id)
    .bind(item.event_type.as_str())
    .bind(&item.payload_json)
    .bind(&item.target_url)
    .bind(item.attempts as i32)
    .bind(item.next_retry_at)
    .bind(&item.last_error)
    .bind(item.status.as_str())
    .bind(item.created_at)
    .bind(item.updated_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

impl PostgresStore {
    pub(crate) async fn pg_insert_webhook_outbox(
        &self,
        item: &WebhookOutboxItem,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        pg_insert_webhook_in_tx(&mut tx, item).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn pg_fetch_due_webhooks(
        &self,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<WebhookOutboxItem>, StoreError> {
        let rows = sqlx::query(
            r#"SELECT * FROM webhook_outbox
               WHERE status = 'PENDING' AND next_retry_at <= $1
               ORDER BY next_retry_at ASC
               LIMIT $2"#,
        )
        .bind(now)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(pg_row_to_webhook).collect()
    }

    pub(crate) async fn pg_mark_webhook_delivered(&self, id: &str) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE webhook_outbox SET status = 'DELIVERED', last_error = NULL, updated_at = $1 WHERE id = $2",
        )
        .bind(Utc::now())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn pg_schedule_webhook_retry(
        &self,
        id: &str,
        attempts: u32,
        next_retry_at: DateTime<Utc>,
        last_error: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            r#"UPDATE webhook_outbox
               SET attempts = $1, next_retry_at = $2, last_error = $3, updated_at = $4
               WHERE id = $5"#,
        )
        .bind(attempts as i32)
        .bind(next_retry_at)
        .bind(last_error)
        .bind(Utc::now())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn pg_mark_webhook_dlq(
        &self,
        id: &str,
        attempts: u32,
        last_error: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            r#"UPDATE webhook_outbox
               SET status = 'DLQ', attempts = $1, last_error = $2, updated_at = $3
               WHERE id = $4"#,
        )
        .bind(attempts as i32)
        .bind(last_error)
        .bind(Utc::now())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn pg_list_dlq_webhooks(
        &self,
        limit: u32,
    ) -> Result<Vec<WebhookOutboxItem>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM webhook_outbox WHERE status = 'DLQ' ORDER BY updated_at DESC LIMIT $1",
        )
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(pg_row_to_webhook).collect()
    }

    pub(crate) async fn pg_count_dlq_webhooks(&self) -> Result<u64, StoreError> {
        let row = sqlx::query("SELECT COUNT(*) AS cnt FROM webhook_outbox WHERE status = 'DLQ'")
            .fetch_one(&self.pool)
            .await?;
        let cnt: i64 = row.try_get("cnt")?;
        Ok(cnt.max(0) as u64)
    }

    pub(crate) async fn pg_replay_dlq_webhooks(
        &self,
        ids: Option<&[String]>,
        now: DateTime<Utc>,
    ) -> Result<u64, StoreError> {
        match ids {
            None => {
                let res = sqlx::query(
                    r#"UPDATE webhook_outbox
                       SET status = 'PENDING', attempts = 0, next_retry_at = $1, updated_at = $1
                       WHERE status = 'DLQ'"#,
                )
                .bind(now)
                .execute(&self.pool)
                .await?;
                Ok(res.rows_affected())
            }
            Some(list) => {
                let res = sqlx::query(
                    r#"UPDATE webhook_outbox
                       SET status = 'PENDING', attempts = 0, next_retry_at = $1, updated_at = $1
                       WHERE status = 'DLQ' AND id = ANY($2)"#,
                )
                .bind(now)
                .bind(list)
                .execute(&self.pool)
                .await?;
                Ok(res.rows_affected())
            }
        }
    }
}
