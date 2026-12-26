use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use tonpay_api::{build_router, init_prometheus_recorder, AppState};
use tonpay_crypto::{ApiScope, HashedApiKey};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{FakeTonTransport, TonTransport};
use tower::ServiceExt;

#[tokio::test]
async fn openapi_json_swagger_metrics_and_embedded_ui_pages_serve_cleanly() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport: Arc<dyn TonTransport> = Arc::new(FakeTonTransport::new(1_780_000_000));

    let app = build_router(AppState {
        store,
        transport,
        invoice_service: None,
        payout_engine: None,
        api_keys: Arc::new(vec![HashedApiKey::from_plaintext(
            "admin",
            "sk_admin",
            vec![ApiScope::Admin],
        )]),
        prometheus: init_prometheus_recorder(),
        enable_ui: true,
    });

    // OpenAPI 3.1 spec
    let openapi = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api-docs/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(openapi.status(), StatusCode::OK);
    let body = String::from_utf8_lossy(&to_bytes(openapi.into_body(), usize::MAX).await.unwrap())
        .into_owned();
    assert!(body.contains("/api/v1/invoices"));
    assert!(body.contains("/api/v1/payouts"));

    // Prometheus /metrics
    metrics::gauge!("tonpay_manual_review_batches").set(0.0);
    let metrics_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(metrics_resp.status(), StatusCode::OK);
    let m_text = String::from_utf8_lossy(
        &to_bytes(metrics_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .into_owned();
    assert!(m_text.contains("tonpay_manual_review_batches"));

    // Embedded Hosted Checkout HTML
    let pay = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/pay/inv_demo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pay.status(), StatusCode::OK);

    // Embedded Admin Console HTML + CSS asset
    let ui = app
        .clone()
        .oneshot(Request::builder().uri("/ui").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(ui.status(), StatusCode::OK);

    let css = app
        .oneshot(
            Request::builder()
                .uri("/ui/assets/styles.css")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(css.status(), StatusCode::OK);
}
