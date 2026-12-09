use thiserror::Error;

#[derive(Debug, Error)]
pub enum WebhookError {
    #[error("HTTP client build error: {0}")]
    HttpClient(String),

    #[error("store error: {0}")]
    Store(#[from] tonpay_store::StoreError),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}
