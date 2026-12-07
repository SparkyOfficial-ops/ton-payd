use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_ton::{CellBuilder, StateInit};

use crate::PayInError;

/// Phase 2 unique deposit address derivation (`subwallet_id` based deterministic wallets).
///
/// Enables exchange withdrawals where users cannot attach a payment comment/memo:
/// each invoice receives a deterministic subwallet address derived from `(deposit_pubkey, subwallet_id)`.
#[derive(Debug, Clone)]
pub struct DepositAddressDeriver {
    deposit_public_key: [u8; 32],
    workchain: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedDepositAddress {
    pub subwallet_id: u32,
    pub address: TonAddress,
}

/// Planned sweep operation transferring collected funds from a unique deposit subwallet
/// back to the merchant's primary treasury address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepPlan {
    pub from_deposit_address: TonAddress,
    pub subwallet_id: u32,
    pub to_treasury_address: TonAddress,
    pub sweep_amount: NanoAmount,
    pub keep_storage_reserve: NanoAmount,
}

impl DepositAddressDeriver {
    pub fn new(deposit_public_key: [u8; 32], workchain: i8) -> Self {
        Self {
            deposit_public_key,
            workchain,
        }
    }

    /// Derives a unique wallet v4r2-style deterministic deposit contract address for `subwallet_id`.
    pub fn derive(&self, subwallet_id: u32) -> Result<DerivedDepositAddress, PayInError> {
        let mut data_b = CellBuilder::new();
        data_b.store_uint(0, 32)?; // seqno = 0
        data_b.store_uint(u128::from(subwallet_id), 32)?;
        data_b.store_bytes(&self.deposit_public_key)?;
        data_b.store_bit(false)?; // empty plugins dict

        let mut code_b = CellBuilder::new();
        code_b.store_bytes(b"TON_WALLET_V4R2_DEPOSIT_CODE")?;

        let state_init = StateInit {
            code: Some(code_b.build()),
            data: Some(data_b.build()),
        };
        let address = state_init.derive_address(self.workchain)?;
        Ok(DerivedDepositAddress {
            subwallet_id,
            address,
        })
    }

    /// Builds a sweep plan if `current_balance` exceeds `min_sweep_threshold + reserve`.
    pub fn plan_sweep(
        &self,
        deposit: &DerivedDepositAddress,
        treasury: TonAddress,
        current_balance: NanoAmount,
        storage_reserve: NanoAmount,
        min_sweep_threshold: NanoAmount,
    ) -> Option<SweepPlan> {
        let sweepable = current_balance.saturating_sub(storage_reserve);
        if sweepable < min_sweep_threshold {
            return None;
        }
        Some(SweepPlan {
            from_deposit_address: deposit.address,
            subwallet_id: deposit.subwallet_id,
            to_treasury_address: treasury,
            sweep_amount: sweepable,
            keep_storage_reserve: storage_reserve,
        })
    }
}
