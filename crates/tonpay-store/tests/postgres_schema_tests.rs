use tonpay_domain::TonAddress;
use tonpay_store::postgres::leader::wallet_advisory_lock_key;
use tonpay_store::postgres::POSTGRES_MIGRATION_0001;
use tonpay_store::{open_store, StoreError};

#[test]
fn postgres_migration_uses_exact_numeric_and_required_tables() {
    for table in [
        "invoices",
        "incoming_txs",
        "indexer_cursors",
        "payout_items",
        "payout_batches",
        "query_id_slots",
        "webhook_outbox",
        "jetton_wallet_cache",
    ] {
        assert!(
            POSTGRES_MIGRATION_0001.contains(table),
            "missing table {table} in Postgres migration"
        );
    }
    assert!(POSTGRES_MIGRATION_0001.contains("NUMERIC(39, 0)"));
    assert!(!POSTGRES_MIGRATION_0001.contains("DOUBLE PRECISION"));
    assert!(!POSTGRES_MIGRATION_0001.contains("FLOAT"));
}

#[test]
fn advisory_lock_key_is_deterministic_and_distinct_per_wallet() {
    let w1 = TonAddress::new(0, [0x01; 32]);
    let w2 = TonAddress::new(0, [0x02; 32]);
    assert_eq!(wallet_advisory_lock_key(&w1), wallet_advisory_lock_key(&w1));
    assert_ne!(wallet_advisory_lock_key(&w1), wallet_advisory_lock_key(&w2));
}

#[tokio::test]
async fn open_store_dispatches_sqlite_and_rejects_unknown_scheme() {
    let store = open_store("sqlite::memory:", 4).await.unwrap();
    assert_eq!(store.backend_name(), "sqlite-wal");

    let err = open_store("mysql://localhost/db", 4).await.err().unwrap();
    assert!(matches!(err, StoreError::InvalidState(_)));
}
