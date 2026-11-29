use std::collections::HashMap;
use std::sync::Arc;

use tonpay_crypto::PayoutSigner;
use tonpay_domain::{Asset, PayoutBatch, PayoutItem, TonAddress};
use tonpay_ton::{
    build_highload_v3_recursive_external_message, build_jetton_transfer_body,
    build_text_comment_cell, HighloadV3Config, JettonTransferParams, OutActionSendMsg,
    SignedHighloadBatch,
};

use crate::config::PayoutConfig;
use crate::preflight::PreflightResult;
use crate::PayoutError;

/// Converts queued `PayoutItem`s (native TON & TEP-74 Jettons) into Highload v3 `OutActionSendMsg`s
/// and signs the external BoC via `PayoutSigner`.
pub struct BatchPacker {
    config: PayoutConfig,
    signer: Arc<dyn PayoutSigner>,
}

impl BatchPacker {
    pub fn new(config: PayoutConfig, signer: Arc<dyn PayoutSigner>) -> Self {
        Self { config, signer }
    }

    pub fn build_actions(
        &self,
        batch: &PayoutBatch,
        items: &[PayoutItem],
        preflight: &PreflightResult,
    ) -> Result<Vec<OutActionSendMsg>, PayoutError> {
        let mut actions = Vec::with_capacity(items.len());
        let base_qid = u64::from(batch.query_id.to_raw());

        for (idx, item) in items.iter().enumerate() {
            match &item.asset {
                Asset::Ton => {
                    let bounce = preflight
                        .recipient_bounce_overrides
                        .get(&item.id)
                        .copied()
                        .unwrap_or(item.bounce);
                    let body = match &item.comment {
                        Some(c) if !c.is_empty() => Some(build_text_comment_cell(c)?),
                        _ => None,
                    };
                    actions.push(OutActionSendMsg::simple_transfer(
                        &item.recipient,
                        item.amount,
                        bounce,
                        body,
                        None,
                    )?);
                }
                Asset::Jetton { master } => {
                    let jw = preflight.jetton_wallets.get(master).ok_or_else(|| {
                        PayoutError::InvalidState(format!(
                            "missing resolved jetton wallet for master {}",
                            master.to_raw()
                        ))
                    })?;
                    let attach_ton = item
                        .attach_ton
                        .unwrap_or(self.config.default_jetton_attach_ton);
                    let forward_ton = item
                        .forward_ton_amount
                        .unwrap_or(self.config.default_jetton_forward_ton);
                    let body = build_jetton_transfer_body(&JettonTransferParams {
                        query_id: (base_qid << 16) | (idx as u64 & 0xffff),
                        amount: item.amount,
                        destination: item.recipient,
                        response_destination: self.config.wallet_address,
                        forward_ton_amount: forward_ton,
                        forward_comment: item.comment.clone(),
                    })?;
                    // Jetton Wallet contract call MUST be bounceable (true) so failed calls refund gas.
                    actions.push(OutActionSendMsg::simple_transfer(
                        jw,
                        attach_ton,
                        true,
                        Some(body),
                        None,
                    )?);
                }
            }
        }
        Ok(actions)
    }

    pub async fn pack_and_sign(
        &self,
        batch: &PayoutBatch,
        items: &[PayoutItem],
        preflight: &PreflightResult,
        chain_time_unix: i64,
    ) -> Result<SignedHighloadBatch, PayoutError> {
        let actions = self.build_actions(batch, items, preflight)?;
        let hl_cfg = HighloadV3Config {
            wallet_address: self.config.wallet_address,
            subwallet_id: self.config.subwallet_id,
            timeout_sec: self.config.wallet_timeout_sec,
        };
        let signed = build_highload_v3_recursive_external_message(
            &hl_cfg,
            self.signer.as_ref(),
            batch.query_id,
            chain_time_unix,
            &actions,
        )
        .await?;
        Ok(signed)
    }

    pub fn extract_jetton_map(preflight: &PreflightResult) -> &HashMap<TonAddress, TonAddress> {
        &preflight.jetton_wallets
    }
}
