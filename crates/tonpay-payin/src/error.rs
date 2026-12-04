use thiserror::Error;

#[derive(Debug, Error)]
pub enum PayInError {
    #[error("invalid invoice request: {0}")]
    InvalidRequest(String),

    #[error("invoice not found: {0}")]
    NotFound(String),

    #[error("domain error: {0}")]
    Domain(#[from] tonpay_domain::DomainError),

    #[error("store error: {0}")]
    Store(#[from] tonpay_store::StoreError),

    #[error("TON transport/protocol error: {0}")]
    Ton(#[from] tonpay_ton::TonError),
}
