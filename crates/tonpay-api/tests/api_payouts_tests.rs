use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tonpay_api::{build_router, init_prometheus_recorder, AppState};
use tonpay_crypto::{ApiScope, HashedApiKey, InMemorySigner, PayoutSigner};
use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_payout::{HighloadGuardEngine, PayoutConfig, PolicyConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport, TonTransport};
use tower::ServiceExt;

#[tokio::test]
async fn payout_api_handles_idempotency_409_approval_and_drain() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let fake = Arc::new(FakeTonTransport::new(1_780_000_000));
    let wallet = TonAddress::new(0, [0x77; 32]);
    let recipient = TonAddress::new(0, [0x88; 32]);
    fake.set_account(
        wallet,
        NanoAmount::new(200_000_000_000),
        AccountStatus::Active,
    );

    let mut policy = PolicyConfig::permissive();
    policy
        .manual_approval_threshold
        .insert("TON".into(), NanoAmount::new(10_000_000_000));
    let mut cfg = PayoutConfig::new(wallet);
    cfg.policy = policy;

    let signer: Arc<dyn PayoutSigner> = Arc::new(InMemorySigner::generate());
    let engine = Arc::new(HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store),
        Arc::clone(&fake) as Arc<dyn TonTransport>,
        signer,
    ));

    let app = build_router(AppState {
        store,
        transport: Arc::clone(&fake) as Arc<dyn TonTransport>,
        invoice_service: None,
        payout_engine: Some(engine),
        api_keys: Arc::new(vec![HashedApiKey::from_plaintext(
            "admin",
            "sk_admin",
            vec![ApiScope::Admin],
        )]),
        prometheus: init_prometheus_recorder(),
        enable_ui: true,
    });

    // Queue payout above approval threshold (20 TON)
    let req_body = json!({
        "idempotency_key": "po-api-1",
        "recipient": recipient.to_non_bounceable(),
        "asset": "TON",
        "amount": "20000000000"
    });
    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/payouts")
                .header("Authorization", "Bearer sk_admin")
                .header("Content-Type", "application/json")
                .body(Body::from(req_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.status(), StatusCode::CREATED);
    let po: Value =
        serde_json::from_slice(&to_bytes(r1.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(po["status"], "PENDING_APPROVAL");
    let po_id = po["id"].as_str().unwrap().to_string();

    // Same idempotency_key with different amount -> 409 Conflict!
    let conflict_body = json!({
        "idempotency_key": "po-api-1",
        "recipient": recipient.to_non_bounceable(),
        "asset": "TON",
        "amount": "21000000000"
    });
    let r_conflict = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/payouts")
                .header("Authorization", "Bearer sk_admin")
                .header("Content-Type", "application/json")
                .body(Body::from(conflict_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_conflict.status(), StatusCode::CONFLICT);

    // Approve payout -> QUEUED
    let r_app = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/payouts/{po_id}/approve"))
                .header("Authorization", "Bearer sk_admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_app.status(), StatusCode::OK);

    // Drain batches -> flushes and confirms!
    let r_drain = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/batches/drain")
                .header("Authorization", "Bearer sk_admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_drain.status(), StatusCode::OK);

    let r_get = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/payouts/{po_id}"))
                .header("Authorization", "Bearer sk_admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let po_final: Value =
        serde_json::from_slice(&to_bytes(r_get.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(po_final["status"], "CONFIRMED");
}
