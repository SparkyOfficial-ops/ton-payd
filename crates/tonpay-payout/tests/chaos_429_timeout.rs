use std::sync::Arc;

use tonpay_crypto::InMemorySigner;
use tonpay_domain::{
    Asset, BatchState, CreatePayoutInput, ManualReviewResolution, NanoAmount, PayoutStatus,
    TonAddress,
};
use tonpay_payout::{FlushReason, HighloadGuardEngine, PayoutConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport, SendFault, TonError};

/// Deterministic chaos test:
/// 1. `sendBoc` fails with HTTP 429 (ambiguous outcome).
/// 2. Batch stays in `SENDING` during the entire timeout window — NEVER repacked!
/// 3. After timeout + grace elapses, on-chain `is_processed` keeps failing with RPC errors (ambiguous).
/// 4. Engine MUST escalate to `MANUAL_REVIEW` + emit `batch.manual_review` alert webhook (ZERO auto-repack!).
/// 5. Operator inspects and resolves `SafeRepack` -> item returns to `QUEUED` and succeeds cleanly with a new query_id!
#[tokio::test]
async fn chaos_429_and_post_expiry_ambiguity_escalates_to_manual_review() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer = Arc::new(InMemorySigner::generate());
    let wallet = TonAddress::new(0, [0xcc; 32]);
    transport.set_account(
        wallet,
        NanoAmount::new(50_000_000_000),
        AccountStatus::Active,
    );

    transport.push_send_fault(SendFault::RateLimited429);

    let mut cfg = PayoutConfig::new(wallet);
    cfg.wallet_timeout_sec = 300;
    cfg.expiry_check_grace_sec = 10;
    cfg.max_expiry_check_errors = 2;
    cfg.default_webhook_url = Some("https://ops.example/alerts".into());

    let engine = HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
        Arc::clone(&signer) as Arc<dyn tonpay_crypto::PayoutSigner>,
    );

    let (item, _) = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "payout-429-test".into(),
            recipient: TonAddress::new(0, [0xdd; 32]),
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            comment: None,
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap();

    let b1 = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(b1.state, BatchState::Sending);

    // Advance within timeout window: MUST NOT repack
    transport.advance_time(150);
    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_batch(&b1.id).await.unwrap().unwrap().state,
        BatchState::Sending
    );

    // Advance past timeout + grace, and inject consecutive RPC errors on `is_processed`
    transport.advance_time(200);
    transport.push_is_processed_fault(TonError::Timeout {
        provider: "fake".into(),
        detail: "rpc unavailable #1".into(),
    });
    transport.push_is_processed_fault(TonError::Timeout {
        provider: "fake".into(),
        detail: "rpc unavailable #2".into(),
    });

    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_batch(&b1.id).await.unwrap().unwrap().state,
        BatchState::ExpiredChecking
    );

    engine.poll_active_batches().await.unwrap();
    let mr_batch = store.get_batch(&b1.id).await.unwrap().unwrap();
    assert_eq!(mr_batch.state, BatchState::ManualReview);
    assert_eq!(
        store.get_payout(&item.id).await.unwrap().unwrap().status,
        PayoutStatus::ManualReview
    );

    // Alert webhook MUST have been atomically persisted
    let webhooks = store
        .fetch_due_webhooks(chrono::Utc::now() + chrono::Duration::seconds(5), 10)
        .await
        .unwrap();
    assert!(webhooks
        .iter()
        .any(|w| w.event_type.as_str() == "batch.manual_review"));

    // Operator deliberately resolves as SafeRepack after manual explorer check
    engine
        .resolve_manual_review(
            &b1.id,
            ManualReviewResolution::SafeRepack,
            "verified in tonviewer: tx absent after timeout",
        )
        .await
        .unwrap();

    assert_eq!(
        store.get_payout(&item.id).await.unwrap().unwrap().status,
        PayoutStatus::Queued
    );

    // Next batch packs with a brand-new query_id and confirms cleanly!
    let b2 = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(b2.query_id, b1.query_id);
    assert_eq!(b2.state, BatchState::Sent);

    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_batch(&b2.id).await.unwrap().unwrap().state,
        BatchState::Confirmed
    );
    assert_eq!(
        store.get_payout(&item.id).await.unwrap().unwrap().status,
        PayoutStatus::Confirmed
    );
}

/// Verifies automatic safe repack ONLY when on-chain `is_processed(query_id)` explicitly returns
/// `Ok(false)` strictly AFTER `created_at_unix + timeout_sec + grace`.
#[tokio::test]
async fn expired_batch_with_verified_not_processed_repacks_safely() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer = Arc::new(InMemorySigner::generate());
    let wallet = TonAddress::new(0, [0xee; 32]);
    transport.set_account(
        wallet,
        NanoAmount::new(50_000_000_000),
        AccountStatus::Active,
    );
    transport.push_send_fault(SendFault::DropBeforeChainTimeout);

    let mut cfg = PayoutConfig::new(wallet);
    cfg.wallet_timeout_sec = 120;
    cfg.expiry_check_grace_sec = 10;

    let engine = HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
        Arc::clone(&signer) as Arc<dyn tonpay_crypto::PayoutSigner>,
    );
    engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "safe-repack-1".into(),
            recipient: TonAddress::new(0, [0xef; 32]),
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            comment: None,
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap();

    let b1 = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(b1.state, BatchState::Sending);

    // Advance past timeout + grace; FakeTonTransport returns is_processed=false cleanly
    transport.advance_time(140);
    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_batch(&b1.id).await.unwrap().unwrap().state,
        BatchState::ExpiredSafeToRepack
    );

    // Item is now safely back in QUEUED and gets picked up on next pack
    let b2 = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(b2.query_id, b1.query_id);
    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_batch(&b2.id).await.unwrap().unwrap().state,
        BatchState::Confirmed
    );
}
