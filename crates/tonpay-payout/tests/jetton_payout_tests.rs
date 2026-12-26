use std::sync::Arc;

use tonpay_crypto::InMemorySigner;
use tonpay_domain::{Asset, BatchState, CreatePayoutInput, NanoAmount, PayoutStatus, TonAddress};
use tonpay_payout::{FlushReason, HighloadGuardEngine, PayoutConfig, PayoutError};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport};

#[tokio::test]
async fn jetton_payout_checks_balance_caches_wallet_and_confirms() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer = Arc::new(InMemorySigner::generate());

    let wallet = TonAddress::new(0, [0x41; 32]);
    let usdt_master = TonAddress::new(0, [0x51; 32]);
    let hl_usdt_wallet = TonAddress::new(0, [0x61; 32]);

    transport.set_account(
        wallet,
        NanoAmount::new(10_000_000_000),
        AccountStatus::Active,
    );
    // Start with insufficient USDT balance (5 USDT)
    transport.set_jetton_wallet(
        usdt_master,
        wallet,
        hl_usdt_wallet,
        NanoAmount::new(5_000_000),
    );

    let engine = HighloadGuardEngine::new(
        PayoutConfig::new(wallet),
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
        signer,
    );

    let (item, _) = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "usdt-payout-1".into(),
            recipient: TonAddress::new(0, [0x71; 32]),
            asset: Asset::jetton(usdt_master),
            amount: NanoAmount::new(10_000_000), // 10 USDT
            comment: Some("usdt withdrawal".into()),
            bounce: None,
            attach_ton: Some(NanoAmount::new(60_000_000)),
            forward_ton_amount: Some(NanoAmount::new(1)),
            webhook_url: None,
        })
        .await
        .unwrap();

    // Preflight MUST fail and safely return item to QUEUED
    let err = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap_err();
    assert!(matches!(err, PayoutError::InsufficientJettonBalance { .. }));
    assert_eq!(
        store.get_payout(&item.id).await.unwrap().unwrap().status,
        PayoutStatus::Queued
    );
    // Jetton wallet was resolved and cached in SQLite!
    assert_eq!(
        store
            .get_cached_jetton_wallet(&usdt_master, &wallet)
            .await
            .unwrap(),
        Some(hl_usdt_wallet)
    );

    // Top up USDT balance to 100 USDT -> batch now packs, sends, and confirms!
    transport.set_jetton_wallet(
        usdt_master,
        wallet,
        hl_usdt_wallet,
        NanoAmount::new(100_000_000),
    );
    let batch = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(batch.state, BatchState::Sent);

    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_batch(&batch.id).await.unwrap().unwrap().state,
        BatchState::Confirmed
    );
    assert_eq!(
        store.get_payout(&item.id).await.unwrap().unwrap().status,
        PayoutStatus::Confirmed
    );
}
