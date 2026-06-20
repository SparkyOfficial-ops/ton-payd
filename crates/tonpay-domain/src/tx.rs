use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{Asset, NanoAmount, TonAddress};

/// Deduplicated incoming on-chain payment record keyed uniquely by `(tx_hash, msg_hash)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingTx {
    pub tx_hash: String,
    pub msg_hash: String,
    pub lt: i64,
    pub source: TonAddress,
    pub asset: Asset,
    pub amount: NanoAmount,
    pub memo: Option<String>,
    pub invoice_id: Option<String>,
    pub processed_at: DateTime<Utc>,
}

/// Persistent incremental cursor `(lt, tx_hash)` per monitored TON account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexerCursor {
    pub account_address: TonAddress,
    pub last_lt: i64,
    pub last_tx_hash: String,
    pub updated_at: DateTime<Utc>,
}

/// Cached mapping `(jetton_master, owner_address) -> jetton_wallet_address`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JettonWalletCacheEntry {
    pub jetton_master: TonAddress,
    pub owner_address: TonAddress,
    pub jetton_wallet_address: TonAddress,
    pub updated_at: DateTime<Utc>,
}
