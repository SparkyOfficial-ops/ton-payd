use thiserror::Error;

/// Domain-level validation and invariant errors.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DomainError {
    #[error("invalid amount: {0}")]
    InvalidAmount(String),

    #[error("amount arithmetic overflow")]
    AmountOverflow,

    #[error("amount arithmetic underflow")]
    AmountUnderflow,

    #[error("invalid TON address: {0}")]
    InvalidAddress(String),

    #[error("invalid asset identifier: {0}")]
    InvalidAsset(String),

    #[error("asset not whitelisted: {0}")]
    AssetNotWhitelisted(String),

    #[error("invalid query_id23: {0}")]
    InvalidQueryId(String),

    #[error("invalid state transition from {from} to {to}")]
    InvalidStateTransition { from: String, to: String },

    #[error("validation error: {0}")]
    Validation(String),
}
