use sqlx::Row;
use tonpay_domain::{IndexerCursor, JettonWalletCacheEntry, TonAddress};

use crate::postgres::PostgresStore;
use crate::StoreError;

impl PostgresStore {
    pub(crate) async fn pg_get_indexer_cursor(
        &self,
        account: &TonAddress,
    ) -> Result<Option<IndexerCursor>, StoreError> {
        let row = sqlx::query("SELECT * FROM indexer_cursors WHERE account_address = $1")
            .bind(account.to_raw())
            .fetch_optional(&self.pool)
            .await?;
        match row {
            None => Ok(None),
            Some(r) => Ok(Some(IndexerCursor {
                account_address: *account,
                last_lt: r.try_get("last_lt")?,
                last_tx_hash: r.try_get("last_tx_hash")?,
                updated_at: r.try_get("updated_at")?,
            })),
        }
    }

    pub(crate) async fn pg_upsert_indexer_cursor(
        &self,
        cursor: &IndexerCursor,
    ) -> Result<(), StoreError> {
        sqlx::query(
            r#"INSERT INTO indexer_cursors (account_address, last_lt, last_tx_hash, updated_at)
               VALUES ($1, $2, $3, $4)
               ON CONFLICT (account_address) DO UPDATE SET
                   last_lt = EXCLUDED.last_lt,
                   last_tx_hash = EXCLUDED.last_tx_hash,
                   updated_at = EXCLUDED.updated_at"#,
        )
        .bind(cursor.account_address.to_raw())
        .bind(cursor.last_lt)
        .bind(&cursor.last_tx_hash)
        .bind(cursor.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn pg_get_cached_jetton_wallet(
        &self,
        master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<Option<TonAddress>, StoreError> {
        let row = sqlx::query(
            r#"SELECT jetton_wallet_address FROM jetton_wallet_cache
               WHERE jetton_master = $1 AND owner_address = $2"#,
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

    pub(crate) async fn pg_put_cached_jetton_wallet(
        &self,
        entry: &JettonWalletCacheEntry,
    ) -> Result<(), StoreError> {
        sqlx::query(
            r#"INSERT INTO jetton_wallet_cache
               (jetton_master, owner_address, jetton_wallet_address, updated_at)
               VALUES ($1, $2, $3, $4)
               ON CONFLICT (jetton_master, owner_address) DO UPDATE SET
                   jetton_wallet_address = EXCLUDED.jetton_wallet_address,
                   updated_at = EXCLUDED.updated_at"#,
        )
        .bind(entry.jetton_master.to_raw())
        .bind(entry.owner_address.to_raw())
        .bind(entry.jetton_wallet_address.to_raw())
        .bind(entry.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
