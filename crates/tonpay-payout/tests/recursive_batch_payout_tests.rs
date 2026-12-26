use std::sync::Arc;

use tonpay_crypto::InMemorySigner;
use tonpay_domain::{Asset, BatchState, CreatePayoutInput, NanoAmount, PayoutStatus, TonAddress};
use tonpay_payout::{FlushReason, HighloadGuardEngine, PayoutConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport};

/// End-to-end test packing 300 payouts (>254 limit!) into ONE recursive Highload v3 external batch.
#[tokio::test]
async fn engine_packs_300_payouts_into_single_recursive_highload_batch() {
    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let signer = Arc::new(InMemorySigner::generate());
    let wallet = TonAddress::new(0, [0x88; 32]);
    // 100 TON balance (plenty for 300 * 0.05 TON + gas)
    transport.set_account(
        wallet,
        NanoAmount::new(100_000_000_000),
        AccountStatus::Active,
    );

    let mut cfg = PayoutConfig::new(wallet);
    cfg.max_batch_size = 500;

    let engine = HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store) as Arc<dyn Store>,
        Arc::clone(&transport) as Arc<dyn tonpay_ton::TonTransport>,
        signer,
    );

    for i in 0..300u32 {
        let mut h = [0u8; 32];
        h[0..4].copy_from_slice(&i.to_be_bytes());
        engine
            .enqueue_payout(CreatePayoutInput {
                idempotency_key: format!("mass-payout-{i}"),
                recipient: TonAddress::new(0, h),
                asset: Asset::Ton,
                amount: NanoAmount::new(50_000_000), // 0.05 TON
                comment: None,
                bounce: Some(false),
                attach_ton: None,
                forward_ton_amount: None,
                webhook_url: None,
            })
            .await
            .unwrap();
    }

    let batch = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(batch.item_count, 300);
    assert_eq!(batch.state, BatchState::Sent);
    assert_eq!(transport.recorded_sends().len(), 1);

    engine.poll_active_batches().await.unwrap();
    let confirmed_items = store
        .list_payouts(Some(PayoutStatus::Confirmed), 500, 0)
        .await
        .unwrap();
    assert_eq!(confirmed_items.len(), 300);
}
