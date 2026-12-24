use std::sync::Arc;

use tonpay_crypto::{InMemorySigner, PayoutSigner};
use tonpay_domain::{Asset, BatchState, CreatePayoutInput, NanoAmount, PayoutStatus, TonAddress};
use tonpay_payout::{HighloadGuardEngine, PayoutConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport, TonTransport};

/// Verifies that if a crash occurs BEFORE reaching `SENDING` (while `PACKING` or `SIGNED`),
/// startup recovery immediately returns the items to `QUEUED` without waiting for expiry.
#[tokio::test]
async fn crash_during_packing_or_signed_before_send_requeues_immediately_on_startup() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer: Arc<dyn PayoutSigner> = Arc::new(InMemorySigner::generate());
    let wallet = TonAddress::new(0, [0x21; 32]);
    transport.set_account(
        wallet,
        NanoAmount::new(50_000_000_000),
        AccountStatus::Active,
    );

    let cfg = PayoutConfig::new(wallet);
    let engine = HighloadGuardEngine::new(
        cfg.clone(),
        Arc::clone(&store),
        Arc::clone(&transport) as Arc<dyn TonTransport>,
        Arc::clone(&signer),
    );

    let (item, _) = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "pre-send-crash-1".into(),
            recipient: TonAddress::new(0, [0x22; 32]),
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

    // Manually advance DB to SIGNED (simulating crash right after signing, BEFORE mark_batch_sending)
    let (batch, _) = store
        .allocate_slot_and_pack_batch(&wallet, "bat_presend", 300, 1_780_000_000, 10)
        .await
        .unwrap()
        .unwrap();
    store
        .mark_batch_signed(&batch.id, 1_780_000_000, "hash_pre", "boc_pre")
        .await
        .unwrap();

    // Fresh startup recovery sees SIGNED (never reached SENDING) -> safe immediate repack!
    let report = engine.recover_on_startup().await.unwrap();
    assert_eq!(report.pre_send_repacked, 1);
    assert_eq!(
        store.get_batch(&batch.id).await.unwrap().unwrap().state,
        BatchState::ExpiredSafeToRepack
    );
    assert_eq!(
        store.get_payout(&item.id).await.unwrap().unwrap().status,
        PayoutStatus::Queued
    );
}
