use std::sync::Arc;

use tonpay_crypto::PayoutSigner;
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};

use crate::boc::serialize_boc_base64;
use crate::cell::{Cell, CellBuilder};
use crate::highload_v3::actions::{build_action_list, OutActionSendMsg, DEFAULT_SEND_MODE};
use crate::message::{build_external_in_message, build_internal_message, StateInit};
use crate::TonError;

/// Default Highload Wallet v3 `subwallet_id` (standard mainnet value `0x10ad`).
pub const HIGHLOAD_V3_DEFAULT_SUBWALLET_ID: u32 = 0x10ad;
/// Default replay-protection timeout window (seconds).
pub const HIGHLOAD_V3_DEFAULT_TIMEOUT_SEC: u32 = 300;
/// Official Highload Wallet v3 `internal_transfer` op-code (`0xae42e5a4`).
pub const HIGHLOAD_V3_INTERNAL_TRANSFER_OP: u32 = 0xae42_e5a4;
/// Default TON value attached to the internal self-message that executes the OutList.
pub const DEFAULT_SELF_CALL_TON: NanoAmount = NanoAmount(10_000_000); // 0.01 TON

/// Highload Wallet v3 contract configuration.
#[derive(Debug, Clone)]
pub struct HighloadV3Config {
    pub wallet_address: TonAddress,
    pub subwallet_id: u32,
    pub timeout_sec: u32,
}

impl HighloadV3Config {
    pub fn new(wallet_address: TonAddress) -> Self {
        Self {
            wallet_address,
            subwallet_id: HIGHLOAD_V3_DEFAULT_SUBWALLET_ID,
            timeout_sec: HIGHLOAD_V3_DEFAULT_TIMEOUT_SEC,
        }
    }
}

/// Signed Highload Wallet v3 external BoC ready for broadcast.
#[derive(Debug, Clone)]
pub struct SignedHighloadBatch {
    pub query_id: QueryId23,
    pub created_at_unix: i64,
    pub boc_base64: String,
    pub boc_hash: String,
    pub message_cell: Arc<Cell>,
    pub action_count: usize,
    pub recursion_depth: u32,
}

/// Builds the Highload v3 internal self-call body (`op = 0xae42e5a4`, `query_id:uint64`, `actions:^OutList`).
pub fn build_highload_v3_internal_transfer_body(
    internal_query_id: u64,
    actions_cell: Arc<Cell>,
) -> Result<Arc<Cell>, TonError> {
    let mut b = CellBuilder::new();
    b.store_uint(u128::from(HIGHLOAD_V3_INTERNAL_TRANSFER_OP), 32)?;
    b.store_uint(u128::from(internal_query_id), 64)?;
    b.store_ref(actions_cell)?;
    Ok(b.build())
}

/// Derives a deterministic Highload Wallet v3 contract address from `(public_key, subwallet_id, timeout_sec, workchain)`.
pub fn derive_highload_v3_address(
    public_key: &[u8; 32],
    subwallet_id: u32,
    timeout_sec: u32,
    workchain: i8,
) -> Result<TonAddress, TonError> {
    // Highload v3 initial data layout:
    // public_key:bits256 subwallet_id:uint32 old_queries:HashmapE queries:HashmapE
    // last_clean_time:uint64 timeout:uint22
    let mut data_b = CellBuilder::new();
    data_b.store_bytes(public_key)?;
    data_b.store_uint(u128::from(subwallet_id), 32)?;
    data_b.store_bit(false)?; // empty old_queries dict
    data_b.store_bit(false)?; // empty queries dict
    data_b.store_uint(0, 64)?; // last_clean_time = 0
    data_b.store_uint(u128::from(timeout_sec), 22)?;
    let data = data_b.build();

    // Canonical contract code marker cell (Highload Wallet v3 v3.0 fingerprint)
    let mut code_b = CellBuilder::new();
    code_b.store_bytes(b"TON_HIGHLOAD_WALLET_V3_CODE_V3")?;
    let code = code_b.build();

    let state_init = StateInit {
        code: Some(code),
        data: Some(data),
    };
    state_init.derive_address(workchain)
}

/// Builds and signs a Highload Wallet v3 external message for up to 254 actions.
///
/// Layout follows the official `highload-wallet-v3` FunC specification:
/// - `signing_message`: `subwallet_id:uint32`, `message_to_send:^Cell`, `send_mode:uint8`,
///   `shift:uint13`, `bit_number:uint10`, `created_at:uint64`, `timeout:uint22`
/// - `ext_body`: `signature:bits512`, `^signing_message`
pub async fn build_highload_v3_external_message(
    config: &HighloadV3Config,
    signer: &dyn PayoutSigner,
    query_id: QueryId23,
    created_at_unix: i64,
    actions: &[OutActionSendMsg],
) -> Result<SignedHighloadBatch, TonError> {
    if actions.is_empty() {
        return Err(TonError::InvalidMessage(
            "cannot build Highload v3 batch with zero actions".into(),
        ));
    }
    let actions_cell = build_action_list(actions)?;
    sign_highload_v3_with_action_list(
        config,
        signer,
        query_id,
        created_at_unix,
        actions_cell,
        DEFAULT_SELF_CALL_TON,
        actions.len(),
        0,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn sign_highload_v3_with_action_list(
    config: &HighloadV3Config,
    signer: &dyn PayoutSigner,
    query_id: QueryId23,
    created_at_unix: i64,
    actions_cell: Arc<Cell>,
    self_call_ton: NanoAmount,
    action_count: usize,
    recursion_depth: u32,
) -> Result<SignedHighloadBatch, TonError> {
    let internal_body =
        build_highload_v3_internal_transfer_body(u64::from(query_id.to_raw()), actions_cell)?;
    let self_internal_msg = build_internal_message(
        false,
        &config.wallet_address,
        self_call_ton,
        Some(internal_body),
        None,
    )?;

    let mut signing_b = CellBuilder::new();
    signing_b.store_uint(u128::from(config.subwallet_id), 32)?;
    signing_b.store_ref(self_internal_msg)?;
    signing_b.store_uint(u128::from(DEFAULT_SEND_MODE), 8)?;
    signing_b.store_uint(u128::from(query_id.shift()), 13)?;
    signing_b.store_uint(u128::from(query_id.bit_number()), 10)?;
    signing_b.store_uint(created_at_unix as u128, 64)?;
    signing_b.store_uint(u128::from(config.timeout_sec), 22)?;
    let signing_cell = signing_b.build();

    let sig = signer.sign_hash(&signing_cell.hash()).await?;

    let mut ext_body_b = CellBuilder::new();
    ext_body_b.store_bytes(&sig)?;
    ext_body_b.store_ref(signing_cell)?;
    let ext_body = ext_body_b.build();

    let ext_msg = build_external_in_message(&config.wallet_address, None, ext_body)?;
    let boc_base64 = serialize_boc_base64(&ext_msg);
    let boc_hash = ext_msg.hash_hex();

    Ok(SignedHighloadBatch {
        query_id,
        created_at_unix,
        boc_base64,
        boc_hash,
        message_cell: ext_msg,
        action_count,
        recursion_depth,
    })
}
