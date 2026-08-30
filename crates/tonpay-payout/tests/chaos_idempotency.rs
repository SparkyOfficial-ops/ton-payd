use std::sync::Arc;

use tonpay_crypto::InMemorySigner;
use tonpay_domain::{Asset, CreatePayoutInput, NanoAmount, TonAddress};
use tonpay_payout::{HighloadGuardEngine, PayoutConfig, PayoutError};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::FakeTonTransport;

#[tokio::test]
async fn duplicate_idempotency_key_returns_existing_and_rejects_mismatched_payload() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer = Arc::new(InMemorySigner::generate());
    let wallet = TonAddress::new(0, [0x12; 32]);

    let engine = HighloadGuardEngine::new(
        PayoutConfig::new(wallet),
        Arc::clone(&store) as Arc<dyn Store>,
        transport,
        signer,
    );

    let req = CreatePayoutInput {
        idempotency_key: "idem-001".into(),
        recipient: TonAddress::new(0, [0x34; 32]),
        asset: Asset::Ton,
        amount: NanoAmount::new(2_500_000_000),
        comment: Some("reward".into()),
        bounce: Some(false),
        attach_ton: None,
        forward_ton_amount: None,
        webhook_url: None,
    };

    let (first, created1) = engine.enqueue_payout(req.clone()).await.unwrap();
    assert!(created1);

    let (second, created2) = engine.enqueue_payout(req.clone()).await.unwrap();
    assert!(!created2);
    assert_eq!(first.id, second.id);

    let mut conflict = req;
    conflict.amount = NanoAmount::new(9_999_999_999);
    let err = engine.enqueue_payout(conflict).await.unwrap_err();
    assert!(matches!(err, PayoutError::IdempotencyConflict));
}
