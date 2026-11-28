use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::{Certificate, Client, Identity};
use serde::{Deserialize, Serialize};
use tokio::sync::OnceCell;

use crate::signer::{verify_ed25519_hash, PayoutSigner};
use crate::CryptoError;

/// Configuration for an isolated HSM / RemoteSigner service (HTTP or mTLS).
///
/// Even if the API server is compromised, private keys never reside in the daemon's RAM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteSignerConfig {
    pub endpoint_url: String,
    pub bearer_token: Option<String>,
    pub client_identity_pem_path: Option<PathBuf>,
    pub ca_cert_pem_path: Option<PathBuf>,
    pub timeout_ms: u64,
}

#[derive(Debug, Deserialize)]
struct PublicKeyResponse {
    public_key_hex: String,
}

#[derive(Debug, Serialize)]
struct SignHashRequest<'a> {
    hash_hex: &'a str,
}

#[derive(Debug, Deserialize)]
struct SignHashResponse {
    signature_hex: String,
}

/// Remote Ed25519 signer delegating 32-byte hash signing over mTLS/HTTPS to an isolated KMS/HSM.
pub struct RemoteSigner {
    config: RemoteSignerConfig,
    http: Client,
    cached_pubkey: OnceCell<[u8; 32]>,
}

impl RemoteSigner {
    pub fn new(config: RemoteSignerConfig) -> Result<Self, CryptoError> {
        let mut builder = Client::builder()
            .timeout(Duration::from_millis(config.timeout_ms.max(500)))
            .user_agent("ton-payd-remote-signer/0.2");

        if let Some(ca_path) = &config.ca_cert_pem_path {
            let ca_pem = std::fs::read(ca_path)?;
            let cert = Certificate::from_pem(&ca_pem)
                .map_err(|e| CryptoError::RemoteSigner(format!("invalid CA cert PEM: {e}")))?;
            builder = builder.add_root_certificate(cert);
        }

        if let Some(id_path) = &config.client_identity_pem_path {
            let id_pem = std::fs::read(id_path)?;
            let identity = Identity::from_pem(&id_pem).map_err(|e| {
                CryptoError::RemoteSigner(format!("invalid mTLS client identity PEM: {e}"))
            })?;
            builder = builder.identity(identity);
        }

        let http = builder
            .build()
            .map_err(|e| CryptoError::RemoteSigner(e.to_string()))?;

        Ok(Self {
            config,
            http,
            cached_pubkey: OnceCell::new(),
        })
    }

    async fn fetch_public_key(&self) -> Result<[u8; 32], CryptoError> {
        let url = format!(
            "{}/v1/public-key",
            self.config.endpoint_url.trim_end_matches('/')
        );
        let mut req = self.http.get(&url);
        if let Some(tok) = &self.config.bearer_token {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| CryptoError::RemoteSigner(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(CryptoError::RemoteSigner(format!(
                "remote signer GET /v1/public-key returned HTTP {}",
                resp.status()
            )));
        }
        let body: PublicKeyResponse = resp
            .json()
            .await
            .map_err(|e| CryptoError::RemoteSigner(format!("invalid pubkey JSON: {e}")))?;
        let bytes = hex::decode(body.public_key_hex.trim())
            .map_err(|e| CryptoError::InvalidKey(e.to_string()))?;
        if bytes.len() != 32 {
            return Err(CryptoError::InvalidKey(format!(
                "expected 32-byte public key, got {}",
                bytes.len()
            )));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&bytes);
        Ok(arr)
    }
}

#[async_trait]
impl PayoutSigner for RemoteSigner {
    async fn public_key(&self) -> Result<[u8; 32], CryptoError> {
        let pk = self
            .cached_pubkey
            .get_or_try_init(|| self.fetch_public_key())
            .await?;
        Ok(*pk)
    }

    async fn sign_hash(&self, message_hash: &[u8; 32]) -> Result<[u8; 64], CryptoError> {
        let pk = self.public_key().await?;
        let url = format!("{}/v1/sign", self.config.endpoint_url.trim_end_matches('/'));
        let payload = SignHashRequest {
            hash_hex: &hex::encode(message_hash),
        };
        let mut req = self.http.post(&url).json(&payload);
        if let Some(tok) = &self.config.bearer_token {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| CryptoError::RemoteSigner(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(CryptoError::RemoteSigner(format!(
                "remote signer POST /v1/sign returned HTTP {}",
                resp.status()
            )));
        }
        let body: SignHashResponse = resp
            .json()
            .await
            .map_err(|e| CryptoError::RemoteSigner(format!("invalid sign JSON: {e}")))?;
        let sig_bytes = hex::decode(body.signature_hex.trim())
            .map_err(|e| CryptoError::InvalidSignature(e.to_string()))?;
        if sig_bytes.len() != 64 {
            return Err(CryptoError::InvalidSignature(format!(
                "expected 64-byte signature, got {}",
                sig_bytes.len()
            )));
        }
        let mut sig = [0u8; 64];
        sig.copy_from_slice(&sig_bytes);

        // Always verify remote signature locally before broadcasting!
        verify_ed25519_hash(&pk, message_hash, &sig)?;
        Ok(sig)
    }

    fn signer_kind(&self) -> &'static str {
        "remote_mtls_signer"
    }
}
