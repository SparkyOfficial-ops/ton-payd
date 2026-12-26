use std::sync::Arc;

use chrono::Utc;
use serde_json::json;
use tonpay_crypto::{verify_webhook_signature, SIGNATURE_HEADER};
use tonpay_domain::{WebhookEventType, WebhookOutboxItem, WebhookStatus};
use tonpay_store::{SqliteStore, Store};
use tonpay_webhook::{WebhookConfig, WebhookWorker, DELIVERY_ID_HEADER, EVENT_HEADER};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn webhook_worker_delivers_signed_hmac_payload() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/hook"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let now = Utc::now();
    let item = WebhookOutboxItem {
        id: "wh_delivery_1".into(),
        event_type: WebhookEventType::InvoicePaid,
        payload_json: json!({"event": "invoice.paid", "invoice_id": "inv_1"}),
        target_url: format!("{}/hook", server.uri()),
        attempts: 0,
        next_retry_at: now,
        last_error: None,
        status: WebhookStatus::Pending,
        created_at: now,
        updated_at: now,
    };
    store.insert_webhook_outbox(&item).await.unwrap();

    let secret = "whsec_super_secret";
    let worker = WebhookWorker::new(
        WebhookConfig::new(secret),
        Arc::clone(&store) as Arc<dyn Store>,
    )
    .unwrap();

    let report = worker.process_due_once().await.unwrap();
    assert_eq!(report.delivered, 1);
    assert_eq!(report.moved_to_dlq, 0);

    let received = server.received_requests().await.unwrap();
    assert_eq!(received.len(), 1);
    let req = &received[0];
    assert_eq!(
        req.headers.get(EVENT_HEADER).unwrap().to_str().unwrap(),
        "invoice.paid"
    );
    assert_eq!(
        req.headers
            .get(DELIVERY_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap(),
        "wh_delivery_1"
    );
    let sig = req.headers.get(SIGNATURE_HEADER).unwrap().to_str().unwrap();
    verify_webhook_signature(secret, sig, &req.body, Utc::now().timestamp(), 60).unwrap();
}
