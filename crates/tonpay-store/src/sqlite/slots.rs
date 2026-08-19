use sqlx::{Row, Sqlite, Transaction};
use tonpay_domain::{QueryId23, TonAddress};

use crate::sqlite::SqliteStore;
use crate::StoreError;

/// Allocates a free or cooled-down 23-bit `(shift, bit_number)` slot inside an active SQLite transaction.
///
/// Strategy:
/// 1. First look for any `RELEASED` slot whose `available_after_unix <= now_unix` (deterministic reuse).
/// 2. Otherwise allocate the next sequential `(shift, bit_number)` beyond the highest existing slot
///    for this wallet, strictly skipping `bit_number == 1023` via `QueryId23::next()`.
pub(crate) async fn allocate_slot_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    wallet: &TonAddress,
    batch_id: &str,
    now_unix: i64,
) -> Result<QueryId23, StoreError> {
    let wallet_raw = wallet.to_raw();

    // 1. Reuse cooled-down released slot if available
    if let Some(row) = sqlx::query(
        r#"SELECT shift, bit_number FROM query_id_slots
           WHERE wallet_address = ?1 AND state = 'RELEASED' AND available_after_unix <= ?2
           ORDER BY available_after_unix ASC, shift ASC, bit_number ASC
           LIMIT 1"#,
    )
    .bind(&wallet_raw)
    .bind(now_unix)
    .fetch_optional(&mut **tx)
    .await?
    {
        let shift: i64 = row.try_get("shift")?;
        let bit_number: i64 = row.try_get("bit_number")?;
        let qid = QueryId23::new(shift as u16, bit_number as u16)?;

        sqlx::query(
            r#"UPDATE query_id_slots
               SET batch_id = ?1, state = 'ALLOCATED', available_after_unix = 0
               WHERE wallet_address = ?2 AND shift = ?3 AND bit_number = ?4"#,
        )
        .bind(batch_id)
        .bind(&wallet_raw)
        .bind(shift)
        .bind(bit_number)
        .execute(&mut **tx)
        .await?;
        return Ok(qid);
    }

    // 2. Allocate fresh slot beyond max allocated `(shift, bit_number)`
    let next_qid = if let Some(row) = sqlx::query(
        r#"SELECT shift, bit_number FROM query_id_slots
           WHERE wallet_address = ?1
           ORDER BY shift DESC, bit_number DESC
           LIMIT 1"#,
    )
    .bind(&wallet_raw)
    .fetch_optional(&mut **tx)
    .await?
    {
        let shift: i64 = row.try_get("shift")?;
        let bit_number: i64 = row.try_get("bit_number")?;
        let max_existing = QueryId23::new(shift as u16, bit_number as u16)?;
        if max_existing.shift() == QueryId23::MAX_SHIFT
            && max_existing.bit_number() == QueryId23::MAX_BIT_NUMBER
        {
            return Err(StoreError::NoAvailableQueryIdSlots);
        }
        max_existing.next()
    } else {
        QueryId23::new(0, 0)?
    };

    sqlx::query(
        r#"INSERT INTO query_id_slots
           (wallet_address, shift, bit_number, batch_id, state, available_after_unix)
           VALUES (?1, ?2, ?3, ?4, 'ALLOCATED', 0)"#,
    )
    .bind(&wallet_raw)
    .bind(i64::from(next_qid.shift()))
    .bind(i64::from(next_qid.bit_number()))
    .bind(batch_id)
    .execute(&mut **tx)
    .await?;

    Ok(next_qid)
}

pub(crate) async fn release_slot_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    wallet: &TonAddress,
    query_id: QueryId23,
    available_after_unix: i64,
) -> Result<(), StoreError> {
    sqlx::query(
        r#"UPDATE query_id_slots
           SET state = 'RELEASED', batch_id = NULL, available_after_unix = ?1
           WHERE wallet_address = ?2 AND shift = ?3 AND bit_number = ?4"#,
    )
    .bind(available_after_unix)
    .bind(wallet.to_raw())
    .bind(i64::from(query_id.shift()))
    .bind(i64::from(query_id.bit_number()))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

impl SqliteStore {
    pub(crate) async fn sqlite_allocate_single_slot(
        &self,
        wallet: &TonAddress,
        batch_id: &str,
        now_unix: i64,
    ) -> Result<QueryId23, StoreError> {
        let mut tx = self.pool.begin().await?;
        let qid = allocate_slot_in_tx(&mut tx, wallet, batch_id, now_unix).await?;
        tx.commit().await?;
        Ok(qid)
    }

    pub(crate) async fn sqlite_release_slot(
        &self,
        wallet: &TonAddress,
        query_id: QueryId23,
        available_after_unix: i64,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        release_slot_in_tx(&mut tx, wallet, query_id, available_after_unix).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn sqlite_count_unavailable_slots(
        &self,
        wallet: &TonAddress,
        now_unix: i64,
    ) -> Result<u64, StoreError> {
        let row = sqlx::query(
            r#"SELECT COUNT(*) as cnt FROM query_id_slots
               WHERE wallet_address = ?1
                 AND (state = 'ALLOCATED' OR (state = 'RELEASED' AND available_after_unix > ?2))"#,
        )
        .bind(wallet.to_raw())
        .bind(now_unix)
        .fetch_one(&self.pool)
        .await?;
        let cnt: i64 = row.try_get("cnt")?;
        Ok(cnt.max(0) as u64)
    }
}
