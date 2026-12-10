use std::sync::Arc;

use chrono::Utc;
use serde_json::json;
use tonpay_domain::{WebhookEventType, WebhookOutboxItem, WebhookStatus};
use tonpay_store::{SqliteStore, Store};
use tonpay_webhook::{replay_dlq, WebhookConfig, WebhookWorker};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn failing_webhook_retries_moves_to_dlq_and_succeeds_after_replay() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/flaky"))
        .respond_with(ResponseTemplate::new(500).set_body_string("downstream error"))
        .up_to_n_times(2)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/flaky"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let store = Arc::new(SqliteStore::in_memory().await.unwrap());
    let now = Utc::now();
    store
        .insert_webhook_outbox(&WebhookOutboxItem {
            id: "wh_dlq_1".into(),
            event_type: WebhookEventType::BatchManualReview,
            payload_json: json!({"batch_id": "bat_1"}),
            target_url: format!("{}/flaky", server.uri()),
            attempts: 0,
            next_retry_at: now,
            last_error: None,
            status: WebhookStatus::Pending,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();

    let mut cfg = WebhookConfig::new("secret");
    cfg.max_attempts = 2;
    cfg.backoff_schedule_sec = vec![0, 0];

    let worker = WebhookWorker::new(cfg, Arc::clone(&store) as Arc<dyn Store>).unwrap();

    // Attempt 1 -> fails -> scheduled retry
    let r1 = worker.process_due_once().await.unwrap();
    assert_eq!(r1.scheduled_retry, 1);
    assert_eq!(store.count_dlq_webhooks().await.unwrap(), 0);

    // Attempt 2 -> fails -> moved to DLQ!
    let r2 = worker.process_due_once().await.unwrap();
    assert_eq!(r2.moved_to_dlq, 1);
    assert_eq!(store.count_dlq_webhooks().await.unwrap(), 1);

    // Replay from DLQ -> Attempt 3 hits 200 OK!
    let replayed = replay_dlq(store.as_ref(), None).await.unwrap();
    assert_eq!(replayed, 1);
    let r3 = worker.process_due_once().await.unwrap();
    assert_eq!(r3.delivered, 1);
    assert_eq!(store.count_dlq_webhooks().await.unwrap(), 0);
}
