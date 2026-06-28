use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};

use crate::TonError;

/// On-chain account state summary needed for preflight checks and bounce safety.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountState {
    pub address: TonAddress,
    pub balance: NanoAmount,
    pub status: AccountStatus,
    pub last_lt: i64,
    pub last_tx_hash: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AccountStatus {
    Active,
    Uninit,
    Frozen,
    Nonexist,
}

impl AccountStatus {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Incoming internal message extracted from an on-chain TON transaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainIncomingMessage {
    pub msg_hash: String,
    pub source: Option<TonAddress>,
    pub destination: TonAddress,
    pub value: NanoAmount,
    pub bounced: bool,
    pub bounce: bool,
    pub body_boc_base64: Option<String>,
    pub text_comment: Option<String>,
}

/// On-chain TON transaction returned by the transport layer for Pay-In indexing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainTransaction {
    pub tx_hash: String,
    pub lt: i64,
    pub utime: i64,
    pub in_msg: Option<ChainIncomingMessage>,
}

/// Result of broadcasting an external BoC message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendBocResult {
    pub boc_hash: String,
    pub provider: String,
}

/// Unified asynchronous transport to the TON blockchain.
///
/// Implemented by:
/// - `ToncenterTransport` (HTTP v2/v3 with multi-endpoint pool, rate limiter & failover)
/// - `FailoverTonTransport` (multi-provider wrapper)
/// - `AdnlLiteClientTransport` (direct ADNL liteserver interface)
/// - `FakeTonTransport` (deterministic in-memory network simulator for unit & chaos tests)
#[async_trait]
pub trait TonTransport: Send + Sync {
    fn provider_name(&self) -> &str;

    /// Returns current blockchain masterchain Unix timestamp (seconds).
    async fn get_chain_time(&self) -> Result<i64, TonError>;

    /// Fetches TON balance & contract status (`active`, `uninit`, `frozen`, `nonexist`).
    async fn get_account_state(&self, address: &TonAddress) -> Result<AccountState, TonError>;

    /// Broadcasts a signed external message BoC (base64 encoded).
    async fn send_boc(&self, boc_base64: &str) -> Result<SendBocResult, TonError>;

    /// Runs Highload Wallet v3 `is_processed(query_id, need_clean)` get-method.
    async fn is_highload_query_processed(
        &self,
        wallet_address: &TonAddress,
        query_id: QueryId23,
    ) -> Result<bool, TonError>;

    /// Runs TEP-74 `get_wallet_address(owner)` on a Jetton Master contract.
    async fn get_jetton_wallet_address(
        &self,
        jetton_master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<TonAddress, TonError>;

    /// Runs TEP-74 `get_wallet_data()` on a Jetton Wallet contract to read token balance.
    async fn get_jetton_balance(&self, jetton_wallet: &TonAddress) -> Result<NanoAmount, TonError>;

    /// Fetches transactions for `address` newer than `(after_lt, after_hash)`, ordered ascending by `lt`.
    async fn get_transactions_after(
        &self,
        address: &TonAddress,
        after_lt: Option<i64>,
        after_hash: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChainTransaction>, TonError>;
}
