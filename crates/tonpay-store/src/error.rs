use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("idempotency key conflict: request parameters differ from existing record")]
    IdempotencyConflict,

    #[error("record not found: {0}")]
    NotFound(String),

    #[error("invalid state transition: {0}")]
    InvalidState(String),

    #[error("no 23-bit query_id slots currently available (all 8,380,416 slots allocated or cooling down)")]
    NoAvailableQueryIdSlots,

    #[error("database error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),

    #[error("domain decoding error: {0}")]
    Domain(#[from] tonpay_domain::DomainError),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}
