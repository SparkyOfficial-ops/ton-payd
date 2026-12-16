use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::json;
use tonpay_api::{build_router, init_prometheus_recorder, AppState};
use tonpay_crypto::{ApiScope, HashedApiKey};
use tonpay_domain::TonAddress;
use tonpay_payin::{InvoiceService, PayInConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{FakeTonTransport, TonTransport};
use tower::ServiceExt;

async fn test_app_payin_only() -> axum::Router {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport: Arc<dyn TonTransport> = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0xaa; 32]);
    let inv_svc = Arc::new(InvoiceService::new(
        PayInConfig::new(merchant),
        Arc::clone(&store),
    ));

    let keys = vec![
        HashedApiKey::from_plaintext("inv-only", "sk_inv", vec![ApiScope::InvoicesAll]),
        HashedApiKey::from_plaintext("admin", "sk_admin", vec![ApiScope::Admin]),
    ];

    build_router(AppState {
        store,
        transport,
        invoice_service: Some(inv_svc),
        payout_engine: None, // Zero-trust Pay-In-only mode!
        api_keys: Arc::new(keys),
        prometheus: init_prometheus_recorder(),
        enable_ui: true,
    })
}

#[tokio::test]
async fn bearer_auth_enforces_scopes_and_zero_trust_payin_only_mode() {
    let app = test_app_payin_only().await;

    // Missing auth -> 401
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/invoices")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Invoices key can read invoices (200), but NOT access admin webhooks DLQ (403)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/invoices")
                .header("Authorization", "Bearer sk_inv")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/webhooks/dlq")
                .header("Authorization", "Bearer sk_inv")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // Admin calling POST /api/v1/payouts in Pay-In-only mode -> 503 Service Unavailable
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/payouts")
                .header("Authorization", "Bearer sk_admin")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({
                        "idempotency_key": "k1",
                        "recipient": TonAddress::new(0, [0xbb; 32]).to_non_bounceable(),
                        "asset": "TON",
                        "amount": "1000000000"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}
