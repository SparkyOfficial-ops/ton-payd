use std::sync::Arc;

use serde_json::json;
use tonpay_domain::{Asset, CreateInvoiceInput, InvoiceStatus, NanoAmount, TonAddress};
use tonpay_payin::{InvoiceService, PayInConfig, PayInIndexer};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{ChainIncomingMessage, ChainTransaction, FakeTonTransport};

#[tokio::test]
async fn indexer_resumes_from_persisted_cursor_after_downtime_without_missing_or_duplicating() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0x55; 32]);
    let payer = TonAddress::new(0, [0x66; 32]);

    let cfg = PayInConfig::new(merchant);
    let service = InvoiceService::new(cfg.clone(), Arc::clone(&store) as Arc<dyn Store>);

    let (inv1, _) = service
        .create_invoice(CreateInvoiceInput {
            external_id: "ord-1".into(),
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            ttl_sec: 3600,
            metadata: json!({}),
            webhook_url: None,
        })
        .await
        .unwrap();
    let (inv2, _) = service
        .create_invoice(CreateInvoiceInput {
            external_id: "ord-2".into(),
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            ttl_sec: 3600,
            metadata: json!({}),
            webhook_url: None,
        })
        .await
        .unwrap();

    // First instance indexes tx #1
    let indexer1 = PayInIndexer::new(
        cfg.clone(),
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
    );
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_1".into(),
            lt: 1000,
            utime: 1_780_000_010,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "m1".into(),
                source: Some(payer),
                destination: merchant,
                value: NanoAmount::ONE_TON,
                bounced: false,
                bounce: false,
                body_boc_base64: None,
                text_comment: Some(inv1.comment.clone()),
            }),
        },
    );
    indexer1.poll_once().await.unwrap();
    assert_eq!(
        store
            .get_indexer_cursor(&merchant)
            .await
            .unwrap()
            .unwrap()
            .last_lt,
        1000
    );

    // Simulate process downtime; tx #2 arrives on-chain while indexer is offline
    drop(indexer1);
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_2".into(),
            lt: 2000,
            utime: 1_780_000_500,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "m2".into(),
                source: Some(payer),
                destination: merchant,
                value: NanoAmount::ONE_TON,
                bounced: false,
                bounce: false,
                body_boc_base64: None,
                text_comment: Some(inv2.comment.clone()),
            }),
        },
    );

    // Fresh instance boots -> reads cursor (lt=1000) -> catches up tx #2 only!
    let indexer2 = PayInIndexer::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
    );
    let stats = indexer2.poll_once().await.unwrap();
    assert_eq!(stats.fetched_txs, 1);
    assert_eq!(stats.payments_applied, 1);

    assert_eq!(
        store
            .get_invoice(&inv1.invoice.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        InvoiceStatus::Paid
    );
    assert_eq!(
        store
            .get_invoice(&inv2.invoice.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        InvoiceStatus::Paid
    );
    assert_eq!(
        store
            .get_indexer_cursor(&merchant)
            .await
            .unwrap()
            .unwrap()
            .last_lt,
        2000
    );
}
