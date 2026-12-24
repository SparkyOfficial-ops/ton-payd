use std::sync::Arc;

use serde_json::json;
use tonpay_domain::{
    Asset, CreateInvoiceInput, InvoiceStatus, JettonConfig, NanoAmount, TonAddress,
};
use tonpay_payin::{InvoiceService, PayInConfig, PayInIndexer};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{ChainIncomingMessage, ChainTransaction, FakeTonTransport, TonTransport};

#[tokio::test]
async fn ton_payment_cannot_credit_usdt_invoice() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0x11; 32]);
    let usdt_master = TonAddress::new(0, [0x22; 32]);
    let payer = TonAddress::new(0, [0x33; 32]);

    let mut cfg = PayInConfig::new(merchant);
    cfg.jettons.push(JettonConfig {
        symbol: "USDT".into(),
        master: usdt_master,
        decimals: 6,
    });

    let service = InvoiceService::new(cfg.clone(), Arc::clone(&store));
    let indexer = PayInIndexer::new(
        cfg,
        Arc::clone(&store),
        Arc::clone(&transport) as Arc<dyn TonTransport>,
    );

    let (payload, _) = service
        .create_invoice(CreateInvoiceInput {
            external_id: "usdt-only-1".into(),
            asset: Asset::jetton(usdt_master),
            amount: NanoAmount::new(10_000_000),
            ttl_sec: 1800,
            metadata: json!({}),
            webhook_url: None,
        })
        .await
        .unwrap();

    // Attacker sends native TON with exact same memo and numeric value!
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_wrong_asset".into(),
            lt: 100,
            utime: 1_780_000_010,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "m_wrong".into(),
                source: Some(payer),
                destination: merchant,
                value: NanoAmount::new(10_000_000),
                bounced: false,
                bounce: false,
                body_boc_base64: None,
                text_comment: Some(payload.comment.clone()),
            }),
        },
    );

    let stats = indexer.poll_once().await.unwrap();
    assert_eq!(stats.payments_applied, 0);

    let inv = store
        .get_invoice(&payload.invoice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inv.status, InvoiceStatus::Pending);
    assert_eq!(inv.received_amount, NanoAmount::ZERO);
}
