use chrono::Utc;
use tonpay_domain::{Asset, NanoAmount, PayoutItem, PayoutStatus, QueryId23, TonAddress};
use tonpay_store::{EnqueuePayoutResult, SqliteStore, Store, StoreError};

fn sample_payout(id: &str, idem: &str, amount: u128, fp: &str) -> PayoutItem {
    let now = Utc::now();
    PayoutItem {
        id: id.into(),
        idempotency_key: idem.into(),
        request_fingerprint: fp.into(),
        batch_id: None,
        recipient: TonAddress::new(0, [0x33; 32]),
        asset: Asset::Ton,
        amount: NanoAmount::new(amount),
        comment: None,
        bounce: false,
        attach_ton: None,
        forward_ton_amount: None,
        status: PayoutStatus::Queued,
        error_reason: None,
        webhook_url: None,
        created_at: now,
        updated_at: now,
    }
}

#[tokio::test]
async fn payout_idempotency_returns_existing_or_409_conflict() {
    let store = SqliteStore::in_memory().await.unwrap();
    let p1 = sample_payout("po_1", "key-1", 1_000_000_000, "fp-a");
    assert!(matches!(
        store.enqueue_payout(&p1).await.unwrap(),
        EnqueuePayoutResult::Created(_)
    ));

    // Same key + same fingerprint -> Existing
    let p1_dup = sample_payout("po_2", "key-1", 1_000_000_000, "fp-a");
    assert!(matches!(
        store.enqueue_payout(&p1_dup).await.unwrap(),
        EnqueuePayoutResult::Existing(ref e) if e.id == "po_1"
    ));

    // Same key + different fingerprint -> IdempotencyConflict (409)
    let p1_conflict = sample_payout("po_3", "key-1", 2_000_000_000, "fp-b");
    assert!(matches!(
        store.enqueue_payout(&p1_conflict).await,
        Err(StoreError::IdempotencyConflict)
    ));
}

#[tokio::test]
async fn slot_allocator_respects_cooldown_before_reuse() {
    let store = SqliteStore::in_memory().await.unwrap();
    let wallet = TonAddress::new(0, [0x99; 32]);

    let s0 = store
        .allocate_single_slot(&wallet, "b0", 1000)
        .await
        .unwrap();
    assert_eq!(s0, QueryId23::new(0, 0).unwrap());

    // Release with cooldown until t = 1360
    store.release_slot(&wallet, s0, 1360).await.unwrap();

    // At t = 1359, s0 is still cooling down -> must allocate fresh slot (0, 1)
    let s1 = store
        .allocate_single_slot(&wallet, "b1", 1359)
        .await
        .unwrap();
    assert_eq!(s1, QueryId23::new(0, 1).unwrap());

    // At t = 1360, s0 cooldown expired -> must reuse s0!
    let s2 = store
        .allocate_single_slot(&wallet, "b2", 1360)
        .await
        .unwrap();
    assert_eq!(s2, s0);
}
