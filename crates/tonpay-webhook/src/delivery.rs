use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use tonpay_crypto::{sign_webhook_payload, SIGNATURE_HEADER};
use tonpay_domain::WebhookOutboxItem;

use crate::WebhookError;

pub const EVENT_HEADER: &str = "X-TonPay-Event";
pub const DELIVERY_ID_HEADER: &str = "X-TonPay-Delivery-Id";

/// HTTP webhook sender attaching `X-TonPay-Signature: t=<ts>,v1=<hmac_sha256>`.
pub struct WebhookDeliverer {
    http: Client,
    hmac_secret: String,
}

impl WebhookDeliverer {
    pub fn new(hmac_secret: String, request_timeout_ms: u64) -> Result<Self, WebhookError> {
        let http = Client::builder()
            .timeout(Duration::from_millis(request_timeout_ms.max(500)))
            .user_agent("ton-payd-webhook/0.2")
            .build()
            .map_err(|e| WebhookError::HttpClient(e.to_string()))?;
        Ok(Self { http, hmac_secret })
    }

    pub async fn deliver(&self, item: &WebhookOutboxItem) -> Result<(), String> {
        let body = serde_json::to_vec(&item.payload_json)
            .map_err(|e| format!("payload serialize failed: {e}"))?;
        let ts = Utc::now().timestamp();
        let signature = sign_webhook_payload(&self.hmac_secret, ts, &body);

        let resp = self
            .http
            .post(&item.target_url)
            .header("Content-Type", "application/json")
            .header(EVENT_HEADER, item.event_type.as_str())
            .header(DELIVERY_ID_HEADER, &item.id)
            .header(SIGNATURE_HEADER, signature)
            .body(body)
            .send()
            .await
            .map_err(|e| format!("HTTP send error: {e}"))?;

        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            let text = resp.text().await.unwrap_or_default();
            let snippet: String = text.chars().take(200).collect();
            Err(format!(
                "HTTP {} from receiver: {}",
                status.as_u16(),
                snippet
            ))
        }
    }
}
