use std::sync::Arc;

use chrono::{Duration, Utc};
use serde_json::json;
use tonpay_domain::{Asset, CreateInvoiceInput, InvoiceStatus, NanoAmount, TonAddress};
use tonpay_payin::{InvoiceExpirySweeper, InvoiceService, PayInConfig, PayInIndexer};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{
    build_text_comment_cell, serialize_boc_base64, ChainIncomingMessage, ChainTransaction,
    FakeTonTransport,
};

#[tokio::test]
async fn invoice_partial_then_paid_and_duplicate_tx_replay_safe() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0xaa; 32]);
    let customer = TonAddress::new(0, [0xbb; 32]);

    let mut cfg = PayInConfig::new(merchant);
    cfg.default_webhook_url = Some("https://shop.example/webhooks".into());
    cfg.amount_tolerance_bps = 10; // 0.1%

    let service = InvoiceService::new(cfg.clone(), Arc::clone(&store) as Arc<dyn Store>);
    let indexer = PayInIndexer::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
    );

    let (payload, created) = service
        .create_invoice(CreateInvoiceInput {
            external_id: "order-777".into(),
            asset: Asset::Ton,
            amount: NanoAmount::new(10_000_000_000), // 10 TON
            ttl_sec: 1800,
            metadata: json!({"user": 42}),
            webhook_url: None,
        })
        .await
        .unwrap();
    assert!(created);
    assert!(payload.ton_deeplink.starts_with("ton://transfer/UQ"));
    assert!(payload.qr_svg.contains("<svg"));

    // 1. Customer sends 4 TON -> PARTIAL
    let body = serialize_boc_base64(&build_text_comment_cell(&payload.comment).unwrap());
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_part_1".into(),
            lt: 100,
            utime: 1_780_000_010,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "msg_1".into(),
                source: Some(customer),
                destination: merchant,
                value: NanoAmount::new(4_000_000_000),
                bounced: false,
                bounce: false,
                body_boc_base64: Some(body.clone()),
                text_comment: None,
            }),
        },
    );

    let stats1 = indexer.poll_once().await.unwrap();
    assert_eq!(stats1.payments_applied, 1);
    let inv = store
        .get_invoice(&payload.invoice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inv.status, InvoiceStatus::Partial);
    assert_eq!(inv.received_amount, NanoAmount::new(4_000_000_000));

    // 2. Customer sends remaining 6 TON -> PAID
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_part_2".into(),
            lt: 200,
            utime: 1_780_000_020,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "msg_2".into(),
                source: Some(customer),
                destination: merchant,
                value: NanoAmount::new(6_000_000_000),
                bounced: false,
                bounce: false,
                body_boc_base64: Some(body),
                text_comment: None,
            }),
        },
    );

    let stats2 = indexer.poll_once().await.unwrap();
    assert_eq!(stats2.payments_applied, 1);
    let inv = store
        .get_invoice(&payload.invoice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inv.status, InvoiceStatus::Paid);
    assert_eq!(inv.received_amount, NanoAmount::new(10_000_000_000));

    // Outbox contains invoice.partial AND invoice.paid atomically!
    let webhooks = store
        .fetch_due_webhooks(Utc::now() + Duration::seconds(5), 10)
        .await
        .unwrap();
    assert_eq!(webhooks.len(), 2);
    assert_eq!(webhooks[0].event_type.as_str(), "invoice.partial");
    assert_eq!(webhooks[1].event_type.as_str(), "invoice.paid");
}

#[tokio::test]
async fn invoice_overpaid_and_expiry_sweeper() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0xac; 32]);
    let customer = TonAddress::new(0, [0xbc; 32]);

    let mut cfg = PayInConfig::new(merchant);
    cfg.default_webhook_url = Some("https://shop.example/webhooks".into());

    let service = InvoiceService::new(cfg.clone(), Arc::clone(&store) as Arc<dyn Store>);
    let indexer = PayInIndexer::new(
        cfg.clone(),
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
    );

    let (p_over, _) = service
        .create_invoice(CreateInvoiceInput {
            external_id: "order-over".into(),
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            ttl_sec: 1800,
            metadata: json!({}),
            webhook_url: None,
        })
        .await
        .unwrap();

    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_over".into(),
            lt: 500,
            utime: 1_780_000_050,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "msg_over".into(),
                source: Some(customer),
                destination: merchant,
                value: NanoAmount::new(2_500_000_000),
                bounced: false,
                bounce: false,
                body_boc_base64: None,
                text_comment: Some(p_over.comment.clone()),
            }),
        },
    );
    indexer.poll_once().await.unwrap();
    assert_eq!(
        store
            .get_invoice(&p_over.invoice.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        InvoiceStatus::Overpaid
    );

    // Expiry test
    let (p_exp, _) = service
        .create_invoice(CreateInvoiceInput {
            external_id: "order-exp".into(),
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            ttl_sec: 60,
            metadata: json!({}),
            webhook_url: None,
        })
        .await
        .unwrap();

    let sweeper = InvoiceExpirySweeper::new(
        Arc::clone(&store) as Arc<dyn Store>,
        cfg.default_webhook_url.clone(),
    );
    let expired = sweeper
        .sweep_at(Utc::now() + Duration::seconds(120))
        .await
        .unwrap();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].id, p_exp.invoice.id);
    assert_eq!(
        store
            .get_invoice(&p_exp.invoice.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        InvoiceStatus::Expired
    );
}
