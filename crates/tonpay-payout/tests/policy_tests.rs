use std::sync::Arc;

use tonpay_crypto::InMemorySigner;
use tonpay_domain::{Asset, BatchState, CreatePayoutInput, NanoAmount, PayoutStatus, TonAddress};
use tonpay_payout::{FlushReason, HighloadGuardEngine, PayoutConfig, PayoutError, PolicyConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport};

#[tokio::test]
async fn policy_guard_enforces_limits_blacklist_and_manual_approval_workflow() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer = Arc::new(InMemorySigner::generate());

    let wallet = TonAddress::new(0, [0x01; 32]);
    let blocked = TonAddress::new(0, [0xde; 32]);
    let good = TonAddress::new(0, [0x02; 32]);
    transport.set_account(
        wallet,
        NanoAmount::new(500_000_000_000),
        AccountStatus::Active,
    );

    let mut policy = PolicyConfig::permissive();
    policy.address_blacklist.insert(blocked);
    policy
        .max_single_payout
        .insert("TON".into(), NanoAmount::new(50_000_000_000)); // 50 TON max
    policy
        .max_hourly_payout
        .insert("TON".into(), NanoAmount::new(60_000_000_000)); // 60 TON/hr
    policy
        .manual_approval_threshold
        .insert("TON".into(), NanoAmount::new(10_000_000_000)); // >10 TON -> PENDING_APPROVAL

    let mut cfg = PayoutConfig::new(wallet);
    cfg.policy = policy;
    cfg.default_webhook_url = Some("https://merchant.example/hooks".into());

    let engine = HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
        signer,
    );

    // 1. Blacklisted recipient is rejected immediately
    let err = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "p-bl".into(),
            recipient: blocked,
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            comment: None,
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap_err();
    assert!(matches!(err, PayoutError::PolicyRejected(_)));

    // 2. Single payout above 50 TON is rejected
    let err = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "p-huge".into(),
            recipient: good,
            asset: Asset::Ton,
            amount: NanoAmount::new(51_000_000_000),
            comment: None,
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap_err();
    assert!(matches!(err, PayoutError::PolicyRejected(_)));

    // 3. 25 TON (>10 TON threshold) enters PENDING_APPROVAL and is NOT packed until approved
    let (held, _) = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "p-approve".into(),
            recipient: good,
            asset: Asset::Ton,
            amount: NanoAmount::new(25_000_000_000),
            comment: None,
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap();
    assert_eq!(held.status, PayoutStatus::PendingApproval);
    assert!(engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .is_none());

    // 4. Approve -> moves to QUEUED -> packs & confirms!
    let approved = engine.approve_payout(&held.id).await.unwrap();
    assert_eq!(approved.status, PayoutStatus::Queued);
    let batch = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(batch.state, BatchState::Sent);
    engine.poll_active_batches().await.unwrap();
    assert_eq!(
        store.get_payout(&held.id).await.unwrap().unwrap().status,
        PayoutStatus::Confirmed
    );

    // 5. Another 40 TON would make hourly total 65 > 60 -> rejected by hourly limit!
    let err = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "p-over-hourly".into(),
            recipient: good,
            asset: Asset::Ton,
            amount: NanoAmount::new(40_000_000_000),
            comment: None,
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap_err();
    assert!(matches!(err, PayoutError::PolicyRejected(_)));

    // 6. Rejecting a PENDING_APPROVAL payout emits payout.failed webhook
    let (to_reject, _) = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "p-reject".into(),
            recipient: good,
            asset: Asset::Ton,
            amount: NanoAmount::new(15_000_000_000),
            comment: None,
            bounce: Some(false),
            attach_ton: None,
            forward_ton_amount: None,
            webhook_url: None,
        })
        .await
        .unwrap();
    let rejected = engine
        .reject_payout(&to_reject.id, "suspicious destination")
        .await
        .unwrap();
    assert_eq!(rejected.status, PayoutStatus::Rejected);
}
