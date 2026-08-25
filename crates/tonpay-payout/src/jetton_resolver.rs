use std::sync::Arc;

use chrono::Utc;
use tonpay_domain::{JettonWalletCacheEntry, TonAddress};
use tonpay_store::Store;
use tonpay_ton::TonTransport;

use crate::PayoutError;

/// Resolves and persistently caches the Highload wallet's TEP-74 Jetton Wallet contract address
/// for any whitelisted Jetton Master.
pub struct JettonWalletResolver {
    store: Arc<dyn Store>,
    transport: Arc<dyn TonTransport>,
}

impl JettonWalletResolver {
    pub fn new(store: Arc<dyn Store>, transport: Arc<dyn TonTransport>) -> Self {
        Self { store, transport }
    }

    pub async fn resolve(
        &self,
        jetton_master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<TonAddress, PayoutError> {
        if let Some(cached) = self
            .store
            .get_cached_jetton_wallet(jetton_master, owner)
            .await?
        {
            return Ok(cached);
        }
        let resolved = self
            .transport
            .get_jetton_wallet_address(jetton_master, owner)
            .await?;
        let entry = JettonWalletCacheEntry {
            jetton_master: *jetton_master,
            owner_address: *owner,
            jetton_wallet_address: resolved,
            updated_at: Utc::now(),
        };
        self.store.put_cached_jetton_wallet(&entry).await?;
        Ok(resolved)
    }
}
