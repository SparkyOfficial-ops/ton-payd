use std::sync::Arc;

use tonpay_crypto::InMemorySigner;
use tonpay_domain::{Asset, BatchState, CreatePayoutInput, NanoAmount, PayoutStatus, TonAddress};
use tonpay_payout::{FlushReason, HighloadGuardEngine, PayoutConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport, SendFault};

/// Deterministic chaos test:
/// 1. `sendBoc` reaches the TON blockchain and executes, THEN the HTTP call times out / process crashes.
/// 2. The original engine is dropped (simulating SIGKILL immediately after `sendBoc`).
/// 3. A brand-new `HighloadGuardEngine` boots against the same persistent store.
/// 4. Startup recovery MUST check on-chain `is_processed(query_id)` -> observe `true` -> mark `CONFIRMED`.
/// 5. Total `send_boc` calls MUST remain strictly 1 (ZERO double-spend!).
#[tokio::test]
async fn chaos_crash_right_after_send_boc_never_double_spends() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer = Arc::new(InMemorySigner::generate());
    let wallet = TonAddress::new(0, [0xaa; 32]);
    transport.set_account(
        wallet,
        NanoAmount::new(100_000_000_000),
        AccountStatus::Active,
    );

    // Inject fault: chain EXECUTES the BoC, then network drops with timeout!
    transport.push_send_fault(SendFault::AcceptOnChainThenTimeout);

    let mut cfg = PayoutConfig::new(wallet);
    cfg.default_webhook_url = Some("https://merchant.example/hooks".into());

    // Boot instance #1
    let engine1 = HighloadGuardEngine::new(
        cfg.clone(),
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
        Arc::clone(&signer) as Arc<dyn tonpay_crypto::PayoutSigner>,
    );
    let (item, created) = engine1
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "withdraw-order-999".into(),
            recipient: TonAddress::new(0, [0xbb; 32]),
            asset: Asset::Ton,
            amount: NanoAmount::new(5_000_000_000),
            comment: Some("withdrawal #999".into()),
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap();
    assert!(created);

    let batch = engine1
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    // Because sendBoc returned Timeout, batch MUST remain in SENDING (NOT repacked!)
    assert_eq!(batch.state, BatchState::Sending);
    assert_eq!(transport.recorded_sends().len(), 1);

    // Simulate abrupt process crash (SIGKILL)
    drop(engine1);

    // Boot fresh instance #2 against same database and transport
    let engine2 = HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
        Arc::clone(&signer) as Arc<dyn tonpay_crypto::PayoutSigner>,
    );

    let report = engine2.recover_on_startup().await.unwrap();
    assert_eq!(report.confirmed_on_chain, 1);
    assert_eq!(report.pre_send_repacked, 0);
    assert_eq!(report.expired_repacked, 0);

    // Verify ZERO additional broadcasts happened
    assert_eq!(transport.recorded_sends().len(), 1);

    // Verify batch & payout item are CONFIRMED and webhook was emitted atomically
    let restored_batch = store.get_batch(&batch.id).await.unwrap().unwrap();
    assert_eq!(restored_batch.state, BatchState::Confirmed);

    let restored_item = store.get_payout(&item.id).await.unwrap().unwrap();
    assert_eq!(restored_item.status, PayoutStatus::Confirmed);

    let webhooks = store
        .fetch_due_webhooks(chrono::Utc::now() + chrono::Duration::seconds(5), 10)
        .await
        .unwrap();
    assert_eq!(webhooks.len(), 1);
    assert_eq!(webhooks[0].event_type.as_str(), "payout.confirmed");
}
