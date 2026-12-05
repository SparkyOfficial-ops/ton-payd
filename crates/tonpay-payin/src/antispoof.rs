use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use tokio::sync::RwLock;
use tonpay_domain::{JettonConfig, JettonWalletCacheEntry, TonAddress};
use tonpay_store::Store;
use tonpay_ton::TonTransport;
use tracing::{info, warn};

use crate::PayInError;

/// Strict TEP-74 Jetton anti-spoofing verifier.
///
/// In TON, anyone can deploy a fake "USDT" Jetton contract and send a `transfer_notification`
/// (`0x7362d09c`) with arbitrary `amount` and `forward_payload` directly to a merchant address.
///
/// This verifier resolves and caches the authentic `expected_jetton_wallet(jetton_master, merchant_address)`
/// for every whitelisted Jetton master and builds a strict reverse lookup `jetton_wallet -> jetton_master`.
/// A `transfer_notification` is accepted ONLY if `in_msg.source` exactly equals the verified Jetton wallet!
pub struct JettonAntiSpoofVerifier {
    merchant_address: TonAddress,
    jettons: Vec<JettonConfig>,
    store: Arc<dyn Store>,
    transport: Arc<dyn TonTransport>,
    /// Reverse lookup map: authentic `expected_jetton_wallet -> jetton_master`.
    wallet_to_master: RwLock<HashMap<TonAddress, TonAddress>>,
}

impl JettonAntiSpoofVerifier {
    pub fn new(
        merchant_address: TonAddress,
        jettons: Vec<JettonConfig>,
        store: Arc<dyn Store>,
        transport: Arc<dyn TonTransport>,
    ) -> Self {
        Self {
            merchant_address,
            jettons,
            store,
            transport,
            wallet_to_master: RwLock::new(HashMap::new()),
        }
    }

    /// Resolves and warms `expected_jetton_wallet(master, merchant_address)` for all whitelisted Jettons.
    pub async fn warm_whitelisted_wallets(&self) -> Result<(), PayInError> {
        let mut map = self.wallet_to_master.write().await;
        for jetton in &self.jettons {
            let expected_wallet = match self
                .store
                .get_cached_jetton_wallet(&jetton.master, &self.merchant_address)
                .await?
            {
                Some(cached) => cached,
                None => {
                    let resolved = self
                        .transport
                        .get_jetton_wallet_address(&jetton.master, &self.merchant_address)
                        .await?;
                    self.store
                        .put_cached_jetton_wallet(&JettonWalletCacheEntry {
                            jetton_master: jetton.master,
                            owner_address: self.merchant_address,
                            jetton_wallet_address: resolved,
                            updated_at: Utc::now(),
                        })
                        .await?;
                    resolved
                }
            };
            info!(
                symbol = %jetton.symbol,
                master = %jetton.master.to_bounceable(),
                expected_jetton_wallet = %expected_wallet.to_bounceable(),
                "registered authentic Jetton wallet for anti-spoofing"
            );
            map.insert(expected_wallet, jetton.master);
        }
        Ok(())
    }

    /// Verifies whether `in_msg_source` is the genuine `expected_jetton_wallet` of a whitelisted Jetton.
    /// Returns `Some(jetton_master)` ONLY on an exact cryptographic address match; `None` otherwise!
    pub async fn verify_jetton_wallet_source(
        &self,
        in_msg_source: &TonAddress,
    ) -> Result<Option<TonAddress>, PayInError> {
        // Ensure cache is warmed at least once if jettons are configured
        if !self.jettons.is_empty() && self.wallet_to_master.read().await.is_empty() {
            self.warm_whitelisted_wallets().await?;
        }
        let guard = self.wallet_to_master.read().await;
        if let Some(&master) = guard.get(in_msg_source) {
            return Ok(Some(master));
        }

        warn!(
            spoofed_source = %in_msg_source.to_bounceable(),
            merchant = %self.merchant_address.to_bounceable(),
            "SECURITY: rejected TEP-74 transfer_notification from unauthorized/spoofed Jetton wallet!"
        );
        metrics::counter!("tonpay_payin_spoof_rejected_total").increment(1);
        Ok(None)
    }
}
