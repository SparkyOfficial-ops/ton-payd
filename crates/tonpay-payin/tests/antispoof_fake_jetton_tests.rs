use std::sync::Arc;

use serde_json::json;
use tonpay_domain::{
    Asset, CreateInvoiceInput, InvoiceStatus, JettonConfig, NanoAmount, TonAddress,
};
use tonpay_payin::{InvoiceService, PayInConfig, PayInIndexer};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{
    build_text_comment_cell, serialize_boc_base64, CellBuilder, ChainIncomingMessage,
    ChainTransaction, FakeTonTransport, JETTON_TRANSFER_NOTIFICATION_OP,
};

fn build_transfer_notification_boc(amount: u128, sender: &TonAddress, comment: &str) -> String {
    let comment_cell = build_text_comment_cell(comment).unwrap();
    let mut b = CellBuilder::new();
    b.store_uint(u128::from(JETTON_TRANSFER_NOTIFICATION_OP), 32)
        .unwrap();
    b.store_uint(12345, 64).unwrap();
    b.store_coins(amount).unwrap();
    b.store_address(Some(sender)).unwrap();
    b.store_bit(true).unwrap();
    b.store_ref(comment_cell).unwrap();
    serialize_boc_base64(&b.build())
}

/// CRITICAL ANTI-SPOOFING CHAOS TEST:
/// 1. Attacker deploys a fake "USDT" Jetton and sends a `transfer_notification (0x7362d09c)`
///    with the EXACT invoice amount (100 USDT) and EXACT invoice memo from attacker's jetton wallet.
/// 2. `PayInIndexer` MUST reject it because `in_msg.source != expected_jetton_wallet(usdt_master, merchant)`.
/// 3. Bounced messages MUST also be rejected.
/// 4. Authentic `transfer_notification` from `expected_jetton_wallet` marks invoice `PAID`!
#[tokio::test]
async fn chaos_fake_usdt_jetton_spoof_is_rejected_while_authentic_usdt_succeeds() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));

    let merchant = TonAddress::new(0, [0x10; 32]);
    let real_usdt_master = TonAddress::new(0, [0x20; 32]);
    let real_merchant_usdt_wallet = TonAddress::new(0, [0x30; 32]);
    let attacker_fake_usdt_wallet = TonAddress::new(0, [0xde; 32]);
    let payer = TonAddress::new(0, [0x40; 32]);

    transport.set_jetton_wallet(
        real_usdt_master,
        merchant,
        real_merchant_usdt_wallet,
        NanoAmount::ZERO,
    );

    let mut cfg = PayInConfig::new(merchant);
    cfg.jettons = vec![JettonConfig {
        symbol: "USDT".into(),
        master: real_usdt_master,
        decimals: 6,
    }];

    let service = InvoiceService::new(cfg.clone(), Arc::clone(&store) as Arc<dyn Store>);
    let indexer = PayInIndexer::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
    );

    let (payload, _) = service
        .create_invoice(CreateInvoiceInput {
            external_id: "usdt-order-1".into(),
            asset: Asset::jetton(real_usdt_master),
            amount: NanoAmount::new(100_000_000), // 100 USDT
            ttl_sec: 1800,
            metadata: json!({}),
            webhook_url: None,
        })
        .await
        .unwrap();

    let notif_boc = build_transfer_notification_boc(100_000_000, &payer, &payload.comment);

    // 1. ATTACK: Fake USDT from unauthorized jetton wallet!
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_spoof_attack".into(),
            lt: 1000,
            utime: 1_780_000_010,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "msg_spoof".into(),
                source: Some(attacker_fake_usdt_wallet),
                destination: merchant,
                value: NanoAmount::new(1), // 1 nanoton forward_ton
                bounced: false,
                bounce: false,
                body_boc_base64: Some(notif_boc.clone()),
                text_comment: None,
            }),
        },
    );

    let s1 = indexer.poll_once().await.unwrap();
    assert_eq!(s1.spoofs_rejected, 1);
    assert_eq!(s1.payments_applied, 0);
    let inv_after_attack = store
        .get_invoice(&payload.invoice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inv_after_attack.status, InvoiceStatus::Pending);
    assert_eq!(inv_after_attack.received_amount, NanoAmount::ZERO);

    // 2. Bounced message from real wallet MUST also be ignored!
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_bounced".into(),
            lt: 1050,
            utime: 1_780_000_015,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "msg_bounced".into(),
                source: Some(real_merchant_usdt_wallet),
                destination: merchant,
                value: NanoAmount::new(1),
                bounced: true,
                bounce: true,
                body_boc_base64: Some(notif_boc.clone()),
                text_comment: None,
            }),
        },
    );
    let s2 = indexer.poll_once().await.unwrap();
    assert_eq!(s2.payments_applied, 0);
    assert_eq!(
        store
            .get_invoice(&payload.invoice.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        InvoiceStatus::Pending
    );

    // 3. AUTHENTIC USDT from expected_jetton_wallet -> PAID!
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_real_usdt".into(),
            lt: 1100,
            utime: 1_780_000_020,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "msg_real".into(),
                source: Some(real_merchant_usdt_wallet),
                destination: merchant,
                value: NanoAmount::new(1),
                bounced: false,
                bounce: false,
                body_boc_base64: Some(notif_boc),
                text_comment: None,
            }),
        },
    );

    let s3 = indexer.poll_once().await.unwrap();
    assert_eq!(s3.spoofs_rejected, 0);
    assert_eq!(s3.payments_applied, 1);
    let inv_paid = store
        .get_invoice(&payload.invoice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inv_paid.status, InvoiceStatus::Paid);
    assert_eq!(inv_paid.received_amount, NanoAmount::new(100_000_000));
}
