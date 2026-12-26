use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tonpay_api::{build_router, init_prometheus_recorder, AppState};
use tonpay_crypto::{ApiScope, HashedApiKey};
use tonpay_domain::{JettonConfig, TonAddress};
use tonpay_payin::{InvoiceService, PayInConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{FakeTonTransport, TonTransport};
use tower::ServiceExt;

#[tokio::test]
async fn create_fetch_qr_and_public_checkout_invoice_endpoints() {
    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let transport: Arc<dyn TonTransport> = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0x11; 32]);
    let usdt = TonAddress::new(0, [0x22; 32]);

    let mut cfg = PayInConfig::new(merchant);
    cfg.jettons.push(JettonConfig {
        symbol: "USDT".into(),
        master: usdt,
        decimals: 6,
    });
    let inv_svc = Arc::new(InvoiceService::new(cfg, Arc::clone(&store)));

    let app = build_router(AppState {
        store,
        transport,
        invoice_service: Some(inv_svc),
        payout_engine: None,
        api_keys: Arc::new(vec![HashedApiKey::from_plaintext(
            "inv",
            "sk_inv",
            vec![ApiScope::InvoicesAll],
        )]),
        prometheus: init_prometheus_recorder(),
        enable_ui: true,
    });

    // Create invoice -> 201 Created
    let body = json!({
        "amount": "25000000",
        "asset": "USDT",
        "ttl_sec": 900,
        "external_id": "tma-order-42",
        "metadata": { "tg_user": 12345 }
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/invoices")
                .header("Authorization", "Bearer sk_inv")
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let created: Value =
        serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    let inv_id = created["invoice"]["id"].as_str().unwrap().to_string();
    assert!(created["ton_deeplink"]
        .as_str()
        .unwrap()
        .contains("jetton="));
    assert!(created["qr_svg"].as_str().unwrap().contains("<svg"));

    // Idempotent repeat -> 200 OK with same invoice ID
    let resp2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/invoices")
                .header("Authorization", "Bearer sk_inv")
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);

    // SVG QR endpoint
    let qr_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/invoices/{inv_id}/qr.svg"))
                .header("Authorization", "Bearer sk_inv")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(qr_resp.status(), StatusCode::OK);
    let qr_bytes = to_bytes(qr_resp.into_body(), usize::MAX).await.unwrap();
    assert!(String::from_utf8_lossy(&qr_bytes).contains("<svg"));

    // Public checkout JSON endpoint (no auth required)
    let pub_resp = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/public/invoices/{inv_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_resp.status(), StatusCode::OK);
}
