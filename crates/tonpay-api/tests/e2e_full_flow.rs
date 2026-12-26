use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tonpay_api::{build_router, init_prometheus_recorder, AppState};
use tonpay_crypto::{
    verify_webhook_signature, ApiScope, HashedApiKey, InMemorySigner, PayoutSigner,
    SIGNATURE_HEADER,
};
use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_payin::{InvoiceService, PayInConfig, PayInIndexer};
use tonpay_payout::{HighloadGuardEngine, PayoutConfig};
use tonpay_store::{SqliteStore, Store};
use tonpay_ton::{
    AccountStatus, ChainIncomingMessage, ChainTransaction, FakeTonTransport, TonTransport,
};
use tonpay_webhook::{WebhookConfig, WebhookWorker};
use tower::ServiceExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Full end-to-end integration test exercising Pay-In + Pay-Out + Webhook Outbox + REST API together.
#[tokio::test]
async fn e2e_payin_invoice_to_signed_webhook_and_payout_batch_confirmation() {
    let hook_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/events"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&hook_server)
        .await;

    let store: Arc<dyn Store> = Arc::new(SqliteStore::in_memory().await.unwrap());
    let fake = Arc::new(FakeTonTransport::new(1_780_000_000));
    let merchant = TonAddress::new(0, [0x0a; 32]);
    let payout_wallet = TonAddress::new(0, [0x0b; 32]);
    let user = TonAddress::new(0, [0x0c; 32]);
    fake.set_account(
        payout_wallet,
        NanoAmount::new(100_000_000_000),
        AccountStatus::Active,
    );

    let mut payin_cfg = PayInConfig::new(merchant);
    payin_cfg.default_webhook_url = Some(format!("{}/events", hook_server.uri()));
    let inv_svc = Arc::new(InvoiceService::new(payin_cfg.clone(), Arc::clone(&store)));
    let indexer = PayInIndexer::new(
        payin_cfg,
        Arc::clone(&store),
        Arc::clone(&fake) as Arc<dyn TonTransport>,
    );

    let mut payout_cfg = PayoutConfig::new(payout_wallet);
    payout_cfg.default_webhook_url = Some(format!("{}/events", hook_server.uri()));
    let signer: Arc<dyn PayoutSigner> = Arc::new(InMemorySigner::generate());
    let engine = Arc::new(HighloadGuardEngine::new(
        payout_cfg,
        Arc::clone(&store),
        Arc::clone(&fake) as Arc<dyn TonTransport>,
        signer,
    ));

    let secret = "whsec_e2e_test";
    let wh_worker = WebhookWorker::new(WebhookConfig::new(secret), Arc::clone(&store)).unwrap();

    let app = build_router(AppState {
        store: Arc::clone(&store),
        transport: Arc::clone(&fake) as Arc<dyn TonTransport>,
        invoice_service: Some(inv_svc),
        payout_engine: Some(engine),
        api_keys: Arc::new(vec![HashedApiKey::from_plaintext(
            "admin",
            "sk_e2e",
            vec![ApiScope::Admin],
        )]),
        prometheus: init_prometheus_recorder(),
        enable_ui: true,
    });

    // 1. Create invoice via API
    let r = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/invoices")
                .header("Authorization", "Bearer sk_e2e")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({
                        "amount": "3000000000",
                        "asset": "TON",
                        "ttl_sec": 600,
                        "external_id": "e2e-inv-1"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CREATED);
    let inv_resp: Value =
        serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap();
    let memo = inv_resp["comment"].as_str().unwrap().to_string();

    // 2. User pays on-chain -> PayInIndexer reconciles -> emits invoice.paid
    fake.push_transaction(
        merchant,
        ChainTransaction {
            tx_hash: "tx_e2e_in".into(),
            lt: 9001,
            utime: 1_780_000_010,
            in_msg: Some(ChainIncomingMessage {
                msg_hash: "msg_e2e_in".into(),
                source: Some(user),
                destination: merchant,
                value: NanoAmount::new(3_000_000_000),
                bounced: false,
                bounce: false,
                body_boc_base64: None,
                text_comment: Some(memo),
            }),
        },
    );
    indexer.poll_once().await.unwrap();

    // 3. Queue payout via API & drain -> confirms -> emits payout.confirmed
    let r_po = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/payouts")
                .header("Authorization", "Bearer sk_e2e")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({
                        "idempotency_key": "e2e-po-1",
                        "recipient": user.to_non_bounceable(),
                        "asset": "TON",
                        "amount": "2000000000"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_po.status(), StatusCode::CREATED);

    let r_drain = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/batches/drain")
                .header("Authorization", "Bearer sk_e2e")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_drain.status(), StatusCode::OK);

    // 4. Deliver all outbox webhooks and verify HMAC-SHA256 signatures
    let report = wh_worker.process_due_once().await.unwrap();
    assert_eq!(report.delivered, 2);

    let received = hook_server.received_requests().await.unwrap();
    assert_eq!(received.len(), 2);
    for req in received {
        let sig = req.headers.get(SIGNATURE_HEADER).unwrap().to_str().unwrap();
        verify_webhook_signature(secret, sig, &req.body, chrono::Utc::now().timestamp(), 60)
            .unwrap();
    }
}
