use std::sync::Arc;

use chrono::Utc;
use tonpay_domain::{Asset, NanoAmount, PayoutItem, PayoutStatus, TonAddress};
use tonpay_payout::{JettonWalletResolver, PayoutConfig, PreflightChecker};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport, TonTransport};

#[tokio::test]
async fn preflight_forces_bounce_false_for_uninitialized_recipients() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport = Arc::new(FakeTonTransport::new(1_780_000_000));
    let wallet = TonAddress::new(0, [0x01; 32]);
    let uninit_dest = TonAddress::new(0, [0x02; 32]);
    let active_dest = TonAddress::new(0, [0x03; 32]);

    transport.set_account(
        wallet,
        NanoAmount::new(50_000_000_000),
        AccountStatus::Active,
    );
    transport.set_account(uninit_dest, NanoAmount::ZERO, AccountStatus::Uninit);
    transport.set_account(active_dest, NanoAmount::ONE_TON, AccountStatus::Active);

    let resolver = Arc::new(JettonWalletResolver::new(
        Arc::clone(&store),
        Arc::clone(&transport) as Arc<dyn TonTransport>,
    ));
    let checker = PreflightChecker::new(
        PayoutConfig::new(wallet),
        Arc::clone(&transport) as Arc<dyn TonTransport>,
        resolver,
    );

    let now = Utc::now();
    let items = vec![
        PayoutItem {
            id: "po_uninit".into(),
            idempotency_key: "k1".into(),
            request_fingerprint: "f1".into(),
            batch_id: None,
            recipient: uninit_dest,
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            comment: None,
            bounce: true, // caller requested bounce=true, but destination is Uninit!
            attach_ton: None,
            forward_ton_amount: None,
            status: PayoutStatus::Packing,
            error_reason: None,
            webhook_url: None,
            created_at: now,
            updated_at: now,
        },
        PayoutItem {
            id: "po_active".into(),
            idempotency_key: "k2".into(),
            request_fingerprint: "f2".into(),
            batch_id: None,
            recipient: active_dest,
            asset: Asset::Ton,
            amount: NanoAmount::ONE_TON,
            comment: None,
            bounce: true,
            attach_ton: None,
            forward_ton_amount: None,
            status: PayoutStatus::Packing,
            error_reason: None,
            webhook_url: None,
            created_at: now,
            updated_at: now,
        },
    ];

    let pf = checker.check_batch(&items).await.unwrap();
    assert_eq!(pf.recipient_bounce_overrides.get("po_uninit"), Some(&false));
    assert_eq!(pf.recipient_bounce_overrides.get("po_active"), None);
}
