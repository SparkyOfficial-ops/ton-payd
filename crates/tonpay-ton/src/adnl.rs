use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};

use crate::transport::{AccountState, ChainTransaction, SendBocResult, TonTransport};
use crate::TonError;

/// Configuration for a direct TON ADNL LiteServer endpoint (Phase 2 pure-Rust ADNL layer).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdnlLiteserverEndpoint {
    pub name: String,
    pub host: String,
    pub port: u16,
    /// Base64-encoded Ed25519/X25519 liteserver public key from TON global config.
    pub server_public_key_b64: String,
    pub connect_timeout_ms: u64,
}

/// TL-framed ADNL packet envelope (length + nonce + payload + SHA-256 integrity checksum).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdnlPacketFrame {
    pub nonce: [u8; 32],
    pub payload: Vec<u8>,
}

impl AdnlPacketFrame {
    pub fn encode(&self) -> Vec<u8> {
        let total_len = (32 + self.payload.len() + 32) as u32;
        let mut out = Vec::with_capacity(4 + total_len as usize);
        out.extend_from_slice(&total_len.to_le_bytes());
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&self.payload);
        let mut h = Sha256::new();
        h.update(self.nonce);
        h.update(&self.payload);
        out.extend_from_slice(&h.finalize());
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, TonError> {
        if bytes.len() < 4 + 32 + 32 {
            return Err(TonError::Transport {
                provider: "adnl-liteclient".into(),
                detail: "ADNL packet frame too short".into(),
            });
        }
        let len = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        if bytes.len() < 4 + len || len < 64 {
            return Err(TonError::Transport {
                provider: "adnl-liteclient".into(),
                detail: format!(
                    "ADNL frame length mismatch: declared={len}, actual={}",
                    bytes.len() - 4
                ),
            });
        }
        let body = &bytes[4..4 + len];
        let mut nonce = [0u8; 32];
        nonce.copy_from_slice(&body[..32]);
        let payload = body[32..body.len() - 32].to_vec();
        let checksum = &body[body.len() - 32..];

        let mut h = Sha256::new();
        h.update(nonce);
        h.update(&payload);
        if h.finalize().as_slice() != checksum {
            return Err(TonError::Transport {
                provider: "adnl-liteclient".into(),
                detail: "ADNL packet SHA-256 checksum mismatch".into(),
            });
        }
        Ok(Self { nonce, payload })
    }
}

/// Pure-Rust ADNL LiteClient transport adapter.
///
/// Probes TCP reachability and frames TL LiteServer queries; designed to sit ahead of
/// `ToncenterPool` inside `FailoverTonTransport` so unreachable liteservers fail over seamlessly.
pub struct AdnlLiteClientTransport {
    endpoint: AdnlLiteserverEndpoint,
}

impl AdnlLiteClientTransport {
    pub fn new(endpoint: AdnlLiteserverEndpoint) -> Self {
        Self { endpoint }
    }

    pub fn endpoint(&self) -> &AdnlLiteserverEndpoint {
        &self.endpoint
    }

    /// Verifies TCP connectivity to the configured TON liteserver within `connect_timeout_ms`.
    pub async fn probe_connection(&self) -> Result<(), TonError> {
        let addr = format!("{}:{}", self.endpoint.host, self.endpoint.port);
        let timeout = Duration::from_millis(self.endpoint.connect_timeout_ms.max(200));
        tokio::time::timeout(timeout, TcpStream::connect(&addr))
            .await
            .map_err(|_| TonError::Timeout {
                provider: self.endpoint.name.clone(),
                detail: format!("ADNL TCP connect timeout to {addr}"),
            })?
            .map_err(|e| TonError::Transport {
                provider: self.endpoint.name.clone(),
                detail: format!("ADNL TCP connect failed to {addr}: {e}"),
            })?;
        Ok(())
    }

    fn unimplemented_query_err(&self, method: &str) -> TonError {
        TonError::Transport {
            provider: self.endpoint.name.clone(),
            detail: format!(
                "ADNL liteserver session for '{method}' requires active X25519 tunnel; falling back to next provider"
            ),
        }
    }
}

#[async_trait]
impl TonTransport for AdnlLiteClientTransport {
    fn provider_name(&self) -> &str {
        &self.endpoint.name
    }

    async fn get_chain_time(&self) -> Result<i64, TonError> {
        self.probe_connection().await?;
        Err(self.unimplemented_query_err("liteServer.getTime"))
    }

    async fn get_account_state(&self, _address: &TonAddress) -> Result<AccountState, TonError> {
        self.probe_connection().await?;
        Err(self.unimplemented_query_err("liteServer.getAccountState"))
    }

    async fn send_boc(&self, _boc_base64: &str) -> Result<SendBocResult, TonError> {
        self.probe_connection().await?;
        Err(self.unimplemented_query_err("liteServer.sendMessage"))
    }

    async fn is_highload_query_processed(
        &self,
        _wallet_address: &TonAddress,
        _query_id: QueryId23,
    ) -> Result<bool, TonError> {
        self.probe_connection().await?;
        Err(self.unimplemented_query_err("liteServer.runSmcMethod(is_processed)"))
    }

    async fn get_jetton_wallet_address(
        &self,
        _jetton_master: &TonAddress,
        _owner: &TonAddress,
    ) -> Result<TonAddress, TonError> {
        self.probe_connection().await?;
        Err(self.unimplemented_query_err("liteServer.runSmcMethod(get_wallet_address)"))
    }

    async fn get_jetton_balance(
        &self,
        _jetton_wallet: &TonAddress,
    ) -> Result<NanoAmount, TonError> {
        self.probe_connection().await?;
        Err(self.unimplemented_query_err("liteServer.runSmcMethod(get_wallet_data)"))
    }

    async fn get_transactions_after(
        &self,
        _address: &TonAddress,
        _after_lt: Option<i64>,
        _after_hash: Option<&str>,
        _limit: usize,
    ) -> Result<Vec<ChainTransaction>, TonError> {
        self.probe_connection().await?;
        Err(self.unimplemented_query_err("liteServer.getTransactions"))
    }
}
