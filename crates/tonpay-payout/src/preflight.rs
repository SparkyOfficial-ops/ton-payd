use std::collections::HashMap;
use std::sync::Arc;

use tonpay_domain::{Asset, NanoAmount, PayoutItem, TonAddress};
use tonpay_ton::{estimate_recursive_self_call_ton, TonTransport};

use crate::config::PayoutConfig;
use crate::jetton_resolver::JettonWalletResolver;
use crate::PayoutError;

/// Preflight balance & gas check outcome containing resolved Jetton Wallet addresses for the batch.
#[derive(Debug, Clone)]
pub struct PreflightResult {
    pub required_ton: NanoAmount,
    pub available_ton: NanoAmount,
    pub jetton_wallets: HashMap<TonAddress, TonAddress>,
    pub recipient_bounce_overrides: HashMap<String, bool>,
}

/// Financial safety preflight checker executed BEFORE signing/broadcasting any payout batch.
///
/// Validates:
/// - Sufficient TON balance covering direct TON transfers + Jetton `attach_ton` + per-action gas + reserve
/// - Sufficient TEP-74 Jetton balance for every Jetton master included in the batch
/// - Automatic `bounce = false` protection when sending native TON to uninitialized addresses
pub struct PreflightChecker {
    config: PayoutConfig,
    transport: Arc<dyn TonTransport>,
    jetton_resolver: Arc<JettonWalletResolver>,
}

impl PreflightChecker {
    pub fn new(
        config: PayoutConfig,
        transport: Arc<dyn TonTransport>,
        jetton_resolver: Arc<JettonWalletResolver>,
    ) -> Self {
        Self {
            config,
            transport,
            jetton_resolver,
        }
    }

    pub async fn check_batch(&self, items: &[PayoutItem]) -> Result<PreflightResult, PayoutError> {
        let recursive_self_call = estimate_recursive_self_call_ton(items.len())?;
        let mut required_ton = self
            .config
            .gas_reserve_nano
            .checked_add(recursive_self_call)?;
        let mut jetton_totals: HashMap<TonAddress, NanoAmount> = HashMap::new();
        let mut recipient_bounce_overrides = HashMap::new();

        for item in items {
            required_ton = required_ton.checked_add(self.config.gas_per_action_nano)?;
            match &item.asset {
                Asset::Ton => {
                    required_ton = required_ton.checked_add(item.amount)?;
                    // Safety guard: if bounce=true was requested for a simple transfer, check whether
                    // destination is uninitialized and force bounce=false so funds aren't bounced back.
                    if item.bounce {
                        let dest_state = self.transport.get_account_state(&item.recipient).await?;
                        if !dest_state.status.is_active() {
                            recipient_bounce_overrides.insert(item.id.clone(), false);
                        }
                    }
                }
                Asset::Jetton { master } => {
                    let attach = item
                        .attach_ton
                        .unwrap_or(self.config.default_jetton_attach_ton);
                    required_ton = required_ton.checked_add(attach)?;
                    let entry = jetton_totals.entry(*master).or_insert(NanoAmount::ZERO);
                    *entry = entry.checked_add(item.amount)?;
                }
            }
        }

        let wallet_state = self
            .transport
            .get_account_state(&self.config.wallet_address)
            .await?;
        metrics::gauge!("tonpay_wallet_balance_nano", "asset" => "TON")
            .set(wallet_state.balance.as_u128() as f64);

        if wallet_state.balance < required_ton {
            return Err(PayoutError::InsufficientTonBalance {
                required: required_ton.as_u128(),
                available: wallet_state.balance.as_u128(),
            });
        }

        let mut jetton_wallets = HashMap::new();
        for (master, needed) in jetton_totals {
            let jw = self
                .jetton_resolver
                .resolve(&master, &self.config.wallet_address)
                .await?;
            let bal = self.transport.get_jetton_balance(&jw).await?;
            metrics::gauge!("tonpay_wallet_balance_nano", "asset" => master.to_raw())
                .set(bal.as_u128() as f64);
            if bal < needed {
                return Err(PayoutError::InsufficientJettonBalance {
                    master: master.to_raw(),
                    required: needed.as_u128(),
                    available: bal.as_u128(),
                });
            }
            jetton_wallets.insert(master, jw);
        }

        Ok(PreflightResult {
            required_ton,
            available_ton: wallet_state.balance,
            jetton_wallets,
            recipient_bounce_overrides,
        })
    }
}
