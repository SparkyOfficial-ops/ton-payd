use std::sync::Arc;

use chrono::{Duration, Utc};
use serde_json::json;
use tonpay_domain::{Asset, Invoice, InvoiceStatus, NanoAmount, TonAddress};
use tonpay_payin::{format_binary_memo, PayInConfig, PayInIndexer};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{
    build_binary_comment_cell, serialize_boc_base64, ChainIncomingMessage, ChainTransaction,
    FakeTonTransport, TonTransport,
};

#[tokio::test]
async fn binary_comment_query_id_tag_reconciles_ton_invoice() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0x41; 32]);
    let payer = TonAddress::new(0, [0x42; 32]);

    let tag = 0x0000_1234_5678_9abcu64;
    let now = Utc::now();
    let inv = Invoice {
        id: "inv_bin_1".into(),
        external_id: "ext_bin_1".into(),
        merchant_address: merchant,
        asset: Asset::Ton,
        expected_amount: NanoAmount::ONE_TON,
        received_amount: NanoAmount::ZERO,
        memo: format_binary_memo(tag),
        status: InvoiceStatus::Pending,
        expires_at: now + Duration::minutes(30),
        metadata: json!({}),
        webhook_url: None,
        created_at: now,
        updated_at: now,
    };
    store.create_invoice_idempotent(&inv).await.unwrap();

    let boc = serialize_boc_base64(&build_binary_comment_cell(tag).unwrap());
    transport.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_bin".into(),
            lt: 500,
            utime: 1_780_000_010,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "m_bin".into(),
                source: Some(payer),
                destination: merchant,
                value: NanoAmount::ONE_TON,
                bounced: false,
                bounce: false,
                body_boc_base64: Some(boc),
                text_comment: None,
            }),
        },
    );

    let indexer = PayInIndexer::new(
        PayInConfig::new(merchant),
        Arc::clone(&store),
        Arc::clone(&transport) as Arc<dyn TonTransport>,
    );
    let stats = indexer.poll_once().await.unwrap();
    assert_eq!(stats.payments_applied, 1);
    assert_eq!(
        store
            .get_invoice("inv_bin_1")
            .await
            .unwrap()
            .unwrap()
            .status,
        InvoiceStatus::Paid
    );
}
