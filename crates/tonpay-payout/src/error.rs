use thiserror::Error;

#[derive(Debug, Error)]
pub enum PayoutError {
    #[error("idempotency key conflict: parameters differ from existing payout")]
    IdempotencyConflict,

    #[error(
        "insufficient TON balance: required {required} nanoTON, available {available} nanoTON"
    )]
    InsufficientTonBalance { required: u128, available: u128 },

    #[error(
        "insufficient Jetton balance for {master}: required {required}, available {available}"
    )]
    InsufficientJettonBalance {
        master: String,
        required: u128,
        available: u128,
    },

    #[error("policy rejected payout: {0}")]
    PolicyRejected(String),

    #[error("leader lock could not be acquired for wallet {0} (split-brain guard)")]
    LeaderLockFailed(String),

    #[error("batch not found: {0}")]
    BatchNotFound(String),

    #[error("payout not found: {0}")]
    PayoutNotFound(String),

    #[error("invalid state: {0}")]
    InvalidState(String),

    #[error("store error: {0}")]
    Store(#[from] tonpay_store::StoreError),

    #[error("TON protocol error: {0}")]
    Ton(#[from] tonpay_ton::TonError),

    #[error("domain error: {0}")]
    Domain(#[from] tonpay_domain::DomainError),
}
