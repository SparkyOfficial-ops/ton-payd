use chrono::{DateTime, Utc};
use sqlx::Row;
use tonpay_domain::{IndexerCursor, JettonWalletCacheEntry, TonAddress};

use crate::sqlite::SqliteStore;
use crate::StoreError;

impl SqliteStore {
    pub(crate) async fn sqlite_get_indexer_cursor(
        &self,
        account: &TonAddress,
    ) -> Result<Option<IndexerCursor>, StoreError> {
        let row = sqlx::query("SELECT * FROM indexer_cursors WHERE account_address = ?1")
            .bind(account.to_raw())
            .fetch_optional(&self.pool)
            .await?;
        match row {
            None => Ok(None),
            Some(r) => {
                let updated_str: String = r.try_get("updated_at")?;
                Ok(Some(IndexerCursor {
                    account_address: *account,
                    last_lt: r.try_get("last_lt")?,
                    last_tx_hash: r.try_get("last_tx_hash")?,
                    updated_at: DateTime::parse_from_rfc3339(&updated_str)
                        .map_err(|e| StoreError::InvalidState(e.to_string()))?
                        .with_timezone(&Utc),
                }))
            }
        }
    }

    pub(crate) async fn sqlite_upsert_indexer_cursor(
        &self,
        cursor: &IndexerCursor,
    ) -> Result<(), StoreError> {
        sqlx::query(
            r#"INSERT INTO indexer_cursors (account_address, last_lt, last_tx_hash, updated_at)
               VALUES (?1, ?2, ?3, ?4)
               ON CONFLICT(account_address) DO UPDATE SET
                   last_lt = excluded.last_lt,
                   last_tx_hash = excluded.last_tx_hash,
                   updated_at = excluded.updated_at"#,
        )
        .bind(cursor.account_address.to_raw())
        .bind(cursor.last_lt)
        .bind(&cursor.last_tx_hash)
        .bind(cursor.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn sqlite_get_cached_jetton_wallet(
        &self,
        master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<Option<TonAddress>, StoreError> {
        let row = sqlx::query(
            r#"SELECT jetton_wallet_address FROM jetton_wallet_cache
               WHERE jetton_master = ?1 AND owner_address = ?2"#,
        )
        .bind(master.to_raw())
        .bind(owner.to_raw())
        .fetch_optional(&self.pool)
        .await?;
        match row {
            None => Ok(None),
            Some(r) => {
                let s: String = r.try_get("jetton_wallet_address")?;
                Ok(Some(TonAddress::parse(&s)?))
            }
        }
    }

    pub(crate) async fn sqlite_put_cached_jetton_wallet(
        &self,
        entry: &JettonWalletCacheEntry,
    ) -> Result<(), StoreError> {
        sqlx::query(
            r#"INSERT INTO jetton_wallet_cache
               (jetton_master, owner_address, jetton_wallet_address, updated_at)
               VALUES (?1, ?2, ?3, ?4)
               ON CONFLICT(jetton_master, owner_address) DO UPDATE SET
                   jetton_wallet_address = excluded.jetton_wallet_address,
                   updated_at = excluded.updated_at"#,
        )
        .bind(entry.jetton_master.to_raw())
        .bind(entry.owner_address.to_raw())
        .bind(entry.jetton_wallet_address.to_raw())
        .bind(entry.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
