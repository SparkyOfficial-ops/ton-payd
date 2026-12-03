use std::sync::Arc;

use crate::postgres::PostgresStore;
use crate::sqlite::SqliteStore;
use crate::traits::Store;
use crate::StoreError;

/// Opens either a `SqliteStore` (`sqlite://...`) or `PostgresStore` (`postgres://...` / `postgresql://...`).
pub async fn open_store(
    database_url: &str,
    max_connections: u32,
) -> Result<Arc<dyn Store>, StoreError> {
    let trimmed = database_url.trim();
    if trimmed.starts_with("postgres://") || trimmed.starts_with("postgresql://") {
        let pg = PostgresStore::connect(trimmed, max_connections).await?;
        Ok(Arc::new(pg))
    } else if trimmed.starts_with("sqlite:") {
        let sq = SqliteStore::connect(trimmed).await?;
        Ok(Arc::new(sq))
    } else {
        Err(StoreError::InvalidState(format!(
            "unsupported database_url scheme '{trimmed}' (expected sqlite:// or postgres://)"
        )))
    }
}
