use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use chrono::Utc;
use serde_json::{json, Value};
use tonpay_api::{build_router, init_prometheus_recorder, AppState};
use tonpay_crypto::{ApiScope, HashedApiKey, InMemorySigner, PayoutSigner};
use tonpay_domain::{
    Asset, CreatePayoutInput, NanoAmount, TonAddress, WebhookEventType, WebhookOutboxItem,
    WebhookStatus,
};
use tonpay_payout::{FlushReason, HighloadGuardEngine, PayoutConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{AccountStatus, FakeTonTransport, SendFault, TonError, TonTransport};
use tower::ServiceExt;

#[tokio::test]
async fn batches_inspect_resolve_webhooks_dlq_replay_and_status_routes() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let fake = Arc::new(FakeTonTransport::new(1_780_000_000));
    let wallet = TonAddress::new(0, [0xa1; 32]);
    fake.set_account(
        wallet,
        NanoAmount::new(80_000_000_000),
        AccountStatus::Active,
    );

    let mut cfg = PayoutConfig::new(wallet);
    cfg.max_expiry_check_errors = 1;
    let signer: Arc<dyn PayoutSigner> = Arc::new(InMemorySigner::generate());
    let engine = Arc::new(HighloadGuardEngine::new(
        cfg,
        Arc::clone(&store),
        Arc::clone(&fake) as Arc<dyn TonTransport>,
        signer,
    ));

    // Create a MANUAL_REVIEW batch and a DLQ webhook
    fake.push_send_fault(SendFault::RateLimited429);
    engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: "api-mr-1".into(),
            recipient: TonAddress::new(0, [0xa2; 32]),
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
    let batch = engine
        .pack_and_send_one_batch(FlushReason::ForcedDrain)
        .await
        .unwrap()
        .unwrap();
    fake.advance_time(400);
    fake.push_is_processed_fault(TonError::Timeout {
        provider: "fake".into(),
        detail: "err".into(),
    });
    engine.poll_active_batches().await.unwrap();

    let now = Utc::now();
    store
        .insert_webhook_outbox(&WebhookOutboxItem {
            id: "wh_dlq_api".into(),
            event_type: WebhookEventType::BatchManualReview,
            payload_json: json!({"batch_id": batch.id}),
            target_url: "https://example.com/hook".into(),
            attempts: 10,
            next_retry_at: now,
            last_error: Some("timeout".into()),
            status: WebhookStatus::Dlq,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();

    let app = build_router(AppState {
        store: Arc::clone(&store),
        transport: Arc::clone(&fake) as Arc<dyn TonTransport>,
        invoice_service: None,
        payout_engine: Some(engine),
        api_keys: Arc::new(vec![HashedApiKey::from_plaintext(
            "admin",
            "sk_admin",
            vec![ApiScope::Admin],
        )]),
        prometheus: init_prometheus_recorder(),
        enable_ui: false, // verify /ui returns 404 when disabled
    });

    // /ui disabled -> 404
    let ui_resp = app
        .clone()
        .oneshot(Request::builder().uri("/ui").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(ui_resp.status(), StatusCode::NOT_FOUND);

    // /healthz & /readyz
    let h = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(h.status(), StatusCode::OK);

    // /api/v1/status shows manual_review_batches=1 & webhook_dlq_count=1
    let st_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/status")
                .header("Authorization", "Bearer sk_admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let st: Value =
        serde_json::from_slice(&to_bytes(st_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(st["manual_review_batches"], 1);
    assert_eq!(st["webhook_dlq_count"], 1);

    // Inspect batch
    let insp_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/batches/{}", batch.id))
                .header("Authorization", "Bearer sk_admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(insp_resp.status(), StatusCode::OK);

    // Resolve batch
    let res_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/batches/{}/resolve", batch.id))
                .header("Authorization", "Bearer sk_admin")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({ "resolution": "safe_repack", "note": "checked" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_resp.status(), StatusCode::OK);

    // Replay DLQ webhooks
    let rep_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/webhooks/replay")
                .header("Authorization", "Bearer sk_admin")
                .header("Content-Type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    let rep: Value =
        serde_json::from_slice(&to_bytes(rep_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(rep["replayed"], 1);
}
