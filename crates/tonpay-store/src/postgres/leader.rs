use std::collections::HashMap;

use sha2::{Digest, Sha256};
use sqlx::pool::PoolConnection;
use sqlx::{Postgres, Row};
use tokio::sync::Mutex;
use tonpay_domain::TonAddress;
use tracing::info;

use crate::StoreError;

/// Computes a deterministic 64-bit PostgreSQL advisory lock key for a Highload wallet address.
pub fn wallet_advisory_lock_key(wallet: &TonAddress) -> i64 {
    let mut h = Sha256::new();
    h.update(b"ton-payd:highload-leader:");
    h.update(wallet.to_raw().as_bytes());
    let digest = h.finalize();
    i64::from_be_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

/// Manages pinned PostgreSQL session connections holding `pg_advisory_lock` per wallet.
///
/// If a replica crashes in Kubernetes, PostgreSQL immediately drops the TCP session and
/// releases the advisory lock so a standby replica can cleanly take over.
#[derive(Default)]
pub struct PgLeaderLocks {
    held: Mutex<HashMap<TonAddress, PoolConnection<Postgres>>>,
}

impl PgLeaderLocks {
    pub async fn try_acquire(
        &self,
        pool: &sqlx::PgPool,
        wallet: &TonAddress,
    ) -> Result<bool, StoreError> {
        let mut guard = self.held.lock().await;
        if guard.contains_key(wallet) {
            return Ok(true);
        }
        let mut conn = pool.acquire().await?;
        let key = wallet_advisory_lock_key(wallet);
        let row = sqlx::query("SELECT pg_try_advisory_lock($1) AS acquired")
            .bind(key)
            .fetch_one(&mut *conn)
            .await?;
        let acquired: bool = row.try_get("acquired")?;
        if acquired {
            info!(
                wallet = %wallet.to_bounceable(),
                lock_key = key,
                "acquired PostgreSQL advisory leader lock"
            );
            guard.insert(*wallet, conn);
        }
        Ok(acquired)
    }

    pub async fn release(&self, wallet: &TonAddress) -> Result<(), StoreError> {
        let mut guard = self.held.lock().await;
        if let Some(mut conn) = guard.remove(wallet) {
            let key = wallet_advisory_lock_key(wallet);
            let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
                .bind(key)
                .execute(&mut *conn)
                .await;
            info!(
                wallet = %wallet.to_bounceable(),
                lock_key = key,
                "released PostgreSQL advisory leader lock"
            );
        }
        Ok(())
    }
}
