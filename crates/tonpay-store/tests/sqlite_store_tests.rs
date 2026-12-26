use chrono::{Duration, Utc};
use serde_json::json;
use tempfile::tempdir;
use tonpay_domain::{
    Asset, IncomingTx, Invoice, InvoiceStatus, NanoAmount, TonAddress, WebhookEventType,
    WebhookOutboxItem, WebhookStatus,
};
use tonpay_store::{InvoicePaymentUpdate, SqliteStore, Store};

#[tokio::test]
async fn sqlite_wal_deduplicates_incoming_txs_and_commits_outbox_atomically() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("tonpay.db");
    let url = format!("sqlite://{}", db_path.to_string_lossy().replace('\\', "/"));
    let store = SqliteStore::connect(&url).await.unwrap();

    let now = Utc::now();
    let merchant = TonAddress::new(0, [0x11; 32]);
    let inv = Invoice {
        id: "inv_01".into(),
        external_id: "order-100".into(),
        merchant_address: merchant,
        asset: Asset::Ton,
        expected_amount: NanoAmount::ONE_TON,
        received_amount: NanoAmount::ZERO,
        memo: "tp_01TEST".into(),
        status: InvoiceStatus::Pending,
        expires_at: now + Duration::hours(1),
        metadata: json!({"plan": "pro"}),
        webhook_url: Some("https://merchant.example/hook".into()),
        created_at: now,
        updated_at: now,
    };

    let (created, is_new) = store.create_invoice_idempotent(&inv).await.unwrap();
    assert!(is_new);
    assert_eq!(created.id, "inv_01");

    // Second call with same external_id returns existing invoice idempotently
    let (again, is_new2) = store.create_invoice_idempotent(&inv).await.unwrap();
    assert!(!is_new2);
    assert_eq!(again.id, "inv_01");

    let tx = IncomingTx {
        tx_hash: "tx_abc".into(),
        msg_hash: "msg_1".into(),
        lt: 1001,
        source: TonAddress::new(0, [0x22; 32]),
        asset: Asset::Ton,
        amount: NanoAmount::ONE_TON,
        memo: Some("tp_01TEST".into()),
        invoice_id: Some("inv_01".into()),
        processed_at: now,
    };
    let upd = InvoicePaymentUpdate {
        invoice_id: "inv_01".into(),
        new_received_amount: NanoAmount::ONE_TON,
        new_status: InvoiceStatus::Paid,
        updated_at: now,
    };
    let wh = WebhookOutboxItem {
        id: "wh_01".into(),
        event_type: WebhookEventType::InvoicePaid,
        payload_json: json!({"invoice_id": "inv_01"}),
        target_url: "https://merchant.example/hook".into(),
        attempts: 0,
        next_retry_at: now,
        last_error: None,
        status: WebhookStatus::Pending,
        created_at: now,
        updated_at: now,
    };

    assert!(store
        .record_incoming_payment_tx(&tx, Some(&upd), Some(&wh))
        .await
        .unwrap());

    // Replaying identical (tx_hash, msg_hash) MUST be ignored (no double credit, no duplicate webhook)
    assert!(!store
        .record_incoming_payment_tx(&tx, Some(&upd), Some(&wh))
        .await
        .unwrap());

    let loaded = store.get_invoice("inv_01").await.unwrap().unwrap();
    assert_eq!(loaded.status, InvoiceStatus::Paid);
    assert_eq!(loaded.received_amount, NanoAmount::ONE_TON);

    let due = store
        .fetch_due_webhooks(now + Duration::seconds(1), 10)
        .await
        .unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].id, "wh_01");
}
