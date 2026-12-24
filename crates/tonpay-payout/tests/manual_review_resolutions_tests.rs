use std::sync::Arc;

use chrono::{Duration, Utc};
use tonpay_crypto::{InMemorySigner, PayoutSigner};
use tonpay_domain::{
    Asset, BatchState, CreatePayoutInput, ManualReviewResolution, NanoAmount, PayoutStatus,
    TonAddress,
};
use tonpay_payout::{FlushReason, HighloadGuardEngine, PayoutConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport, SendFault, TonError, TonTransport};

async fn create_manual_review_batch(
    store: &Arc<dyn Store>,
    transport: &Arc<FakeTonTransport>,
    engine: &HighloadGuardEngine,
    idem_key: &str,
) -> (String, String) {
    transport.push_send_fault(SendFault::RateLimited429);
    let (item, _) = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: idem_key.into(),
            recipient: TonAddress::new(0, [0x91; 32]),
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

    let b = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    transport.advance_time(400);
    transport.push_is_processed_fault(TonError::Timeout {
        provider: "fake".into(),
        detail: "err".into(),
    });
    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_batch(&b.id).await.unwrap().unwrap().state,
        BatchState::ManualReview
    );
    (b.id, item.id)
}

#[tokio::test]
async fn manual_review_mark_confirmed_and_mark_failed_emit_expected_webhooks() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer: Arc<dyn PayoutSigner> = Arc::new(InMemorySigner::generate());
    let wallet = TonAddress::new(0, [0x90; 32]);
    transport.set_account(
        wallet,
        NanoAmount::new(100_000_000_000),
        AccountStatus::Active,
    );

    let mut cfg = PayoutConfig::new(wallet);
    cfg.max_expiry_check_errors = 1;
    cfg.default_webhook_url = Some("https://ops.example/hooks".into());

    let engine = HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store),
        Arc::clone(&transport) as Arc<dyn TonTransport>,
        signer,
    );

    // 1. MarkConfirmed
    let (b1, p1) = create_manual_review_batch(&store, &transport, &engine, "mr-confirm").await;
    engine
        .resolve_manual_review(
            &b1,
            ManualReviewResolution::MarkConfirmed,
            "seen on explorer",
        )
        .await
        .unwrap();
    assert_eq!(
        store.get_payout(&p1).await.unwrap().unwrap().status,
        PayoutStatus::Confirmed
    );

    // 2. MarkFailed
    let (b2, p2) = create_manual_review_batch(&store, &transport, &engine, "mr-fail").await;
    engine
        .resolve_manual_review(&b2, ManualReviewResolution::MarkFailed, "cancelled by ops")
        .await
        .unwrap();
    assert_eq!(
        store.get_payout(&p2).await.unwrap().unwrap().status,
        PayoutStatus::Failed
    );

    let due = store
        .fetch_due_webhooks(Utc::now() + Duration::seconds(5), 20)
        .await
        .unwrap();
    assert!(due
        .iter()
        .any(|w| w.event_type.as_str() == "payout.confirmed"));
    assert!(due.iter().any(|w| w.event_type.as_str() == "payout.failed"));
}
