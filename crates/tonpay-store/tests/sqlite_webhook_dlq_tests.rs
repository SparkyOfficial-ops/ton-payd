use chrono::Utc;
use serde_json::json;
use tonpay_domain::{
    IndexerCursor, JettonWalletCacheEntry, TonAddress, WebhookEventType, WebhookOutboxItem,
    WebhookStatus,
};
use tonpay_store::{SqliteStore, Store};

#[tokio::test]
async fn sqlite_selective_dlq_replay_and_cursor_upsert() {
    let store = SqliteStore::in_memory().await.unwrap();
    let now = Utc::now();

    for id in ["wh_a", "wh_b"] {
        store
            .insert_webhook_outbox(&WebhookOutboxItem {
                id: id.into(),
                event_type: WebhookEventType::InvoicePaid,
                payload_json: json!({"id": id}),
                target_url: "https://example.com/hook".into(),
                attempts: 10,
                next_retry_at: now,
                last_error: Some("500".into()),
                status: WebhookStatus::Dlq,
                created_at: now,
                updated_at: now,
            })
            .await
            .unwrap();
    }

    assert_eq!(store.count_dlq_webhooks().await.unwrap(), 2);

    // Replay only wh_a
    let count = store
        .replay_dlq_webhooks(Some(&["wh_a".to_string()]), now)
        .await
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(store.count_dlq_webhooks().await.unwrap(), 1);

    // Cursor upsert & jetton cache overwrite
    let acc = TonAddress::new(0, [0x44; 32]);
    let master = TonAddress::new(0, [0x55; 32]);
    let jw1 = TonAddress::new(0, [0x66; 32]);
    let jw2 = TonAddress::new(0, [0x77; 32]);

    store
        .upsert_indexer_cursor(&IndexerCursor {
            account_address: acc,
            last_lt: 100,
            last_tx_hash: "h1".into(),
            updated_at: now,
        })
        .await
        .unwrap();
    store
        .upsert_indexer_cursor(&IndexerCursor {
            account_address: acc,
            last_lt: 250,
            last_tx_hash: "h2".into(),
            updated_at: now,
        })
        .await
        .unwrap();
    assert_eq!(
        store
            .get_indexer_cursor(&acc)
            .await
            .unwrap()
            .unwrap()
            .last_lt,
        250
    );

    store
        .put_cached_jetton_wallet(&JettonWalletCacheEntry {
            jetton_master: master,
            owner_address: acc,
            jetton_wallet_address: jw1,
            updated_at: now,
        })
        .await
        .unwrap();
    store
        .put_cached_jetton_wallet(&JettonWalletCacheEntry {
            jetton_master: master,
            owner_address: acc,
            jetton_wallet_address: jw2,
            updated_at: now,
        })
        .await
        .unwrap();
    assert_eq!(
        store.get_cached_jetton_wallet(&master, &acc).await.unwrap(),
        Some(jw2)
    );
}
