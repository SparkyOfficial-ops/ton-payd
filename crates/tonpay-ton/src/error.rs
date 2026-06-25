use thiserror::Error;

#[derive(Debug, Error)]
pub enum TonError {
    #[error("cell overflow: {0}")]
    CellOverflow(String),

    #[error("cell underflow: {0}")]
    CellUnderflow(String),

    #[error("invalid BoC: {0}")]
    InvalidBoc(String),

    #[error("invalid message: {0}")]
    InvalidMessage(String),

    #[error("rate limited (HTTP 429) by provider {provider}")]
    RateLimited { provider: String },

    #[error("RPC timeout from provider {provider}: {detail}")]
    Timeout { provider: String, detail: String },

    #[error("transport failure on provider {provider}: {detail}")]
    Transport { provider: String, detail: String },

    #[error("RPC provider returned error code {code}: {message}")]
    RpcError { code: i32, message: String },

    #[error("signer error: {0}")]
    Signer(#[from] tonpay_crypto::CryptoError),

    #[error("domain error: {0}")]
    Domain(#[from] tonpay_domain::DomainError),
}

impl TonError {
    /// True if the error indicates an uncertain network outcome after `sendBoc` may have reached the chain.
    pub fn is_ambiguous_send_error(&self) -> bool {
        matches!(
            self,
            Self::RateLimited { .. } | Self::Timeout { .. } | Self::Transport { .. }
        )
    }
}
