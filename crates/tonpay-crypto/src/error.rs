use thiserror::Error;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("key derivation failed: {0}")]
    Kdf(String),

    #[error("encryption failed: {0}")]
    Encryption(String),

    #[error("decryption failed (wrong password or corrupted keystore)")]
    Decryption,

    #[error("invalid key material: {0}")]
    InvalidKey(String),

    #[error("keystore I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("keystore serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("invalid webhook signature: {0}")]
    InvalidSignature(String),

    #[error("remote signer error: {0}")]
    RemoteSigner(String),
}
