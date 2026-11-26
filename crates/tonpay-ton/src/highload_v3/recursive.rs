use std::sync::Arc;

use tonpay_crypto::PayoutSigner;
use tonpay_domain::{NanoAmount, QueryId23};

use crate::cell::Cell;
use crate::highload_v3::actions::{
    build_action_list, OutActionSendMsg, DEFAULT_SEND_MODE, MAX_ACTIONS_PER_LIST,
};
use crate::highload_v3::contract::{
    build_highload_v3_internal_transfer_body, sign_highload_v3_with_action_list, HighloadV3Config,
    SignedHighloadBatch, DEFAULT_SELF_CALL_TON,
};
use crate::message::build_internal_message;
use crate::TonError;

/// Maximum payout transfers per non-terminal chunk in a recursive chain
/// (253 transfers + 1 internal continuation action to self = 254 actions total).
pub const MAX_TRANSFERS_PER_RECURSIVE_CHUNK: usize = MAX_ACTIONS_PER_LIST - 1;

/// Extra TON attached per recursive internal self-call hop to cover forwarding + execution gas.
pub const RECURSIVE_HOP_GAS_TON: NanoAmount = NanoAmount(15_000_000); // 0.015 TON per hop

/// Computes how many recursive hops (0 for <=254 actions) are needed for `action_count` transfers.
pub fn recursive_depth_for_actions(action_count: usize) -> u32 {
    if action_count <= MAX_ACTIONS_PER_LIST {
        return 0;
    }
    let remaining_after_tail = action_count - MAX_ACTIONS_PER_LIST;
    remaining_after_tail.div_ceil(MAX_TRANSFERS_PER_RECURSIVE_CHUNK) as u32
}

/// Estimates total TON attached to the root self-call message (covers all recursive hops).
pub fn estimate_recursive_self_call_ton(action_count: usize) -> Result<NanoAmount, TonError> {
    let depth = u128::from(recursive_depth_for_actions(action_count));
    let extra = RECURSIVE_HOP_GAS_TON.checked_mul(depth)?;
    Ok(DEFAULT_SELF_CALL_TON.checked_add(extra)?)
}

/// Builds a recursive Highload Wallet v3 action tree supporting >254 transfers (500–1000+)
/// inside a single external transaction.
///
/// Whenever `actions.len() > 254`, chunks are split into `[253, 253, ..., <=254]`.
/// Starting from the tail chunk, each parent chunk appends a 254th `OutActionSendMsg` sending
/// an internal message (`op = 0xae42e5a4`) back to `config.wallet_address` carrying the next
/// `OutList` cell.
pub fn build_recursive_action_tree(
    config: &HighloadV3Config,
    query_id: QueryId23,
    actions: &[OutActionSendMsg],
) -> Result<(Arc<Cell>, u32), TonError> {
    if actions.is_empty() {
        return Err(TonError::InvalidMessage(
            "cannot build recursive action tree with zero actions".into(),
        ));
    }
    if actions.len() <= MAX_ACTIONS_PER_LIST {
        return Ok((build_action_list(actions)?, 0));
    }

    // Partition into chunks of 253 except the final chunk which can hold up to 254.
    let mut chunks: Vec<&[OutActionSendMsg]> = Vec::new();
    let mut offset = 0usize;
    while offset < actions.len() {
        let remaining = actions.len() - offset;
        if remaining <= MAX_ACTIONS_PER_LIST {
            chunks.push(&actions[offset..]);
            break;
        }
        chunks.push(&actions[offset..offset + MAX_TRANSFERS_PER_RECURSIVE_CHUNK]);
        offset += MAX_TRANSFERS_PER_RECURSIVE_CHUNK;
    }

    let depth = (chunks.len() - 1) as u32;
    // Build from tail backwards
    let mut current_list = build_action_list(chunks.last().expect("non-empty"))?;
    let base_qid = u64::from(query_id.to_raw());

    for (hop_from_end, chunk) in chunks[..chunks.len() - 1].iter().rev().enumerate() {
        let hop_num = (hop_from_end + 1) as u64;
        let hop_ton = DEFAULT_SELF_CALL_TON
            .checked_add(RECURSIVE_HOP_GAS_TON.checked_mul(u128::from(hop_num))?)?;
        let internal_qid = (base_qid << 8) | (hop_num & 0xff);
        let continuation_body =
            build_highload_v3_internal_transfer_body(internal_qid, current_list)?;
        let continuation_msg = build_internal_message(
            false,
            &config.wallet_address,
            hop_ton,
            Some(continuation_body),
            None,
        )?;
        let continuation_action = OutActionSendMsg {
            send_mode: DEFAULT_SEND_MODE,
            message: continuation_msg,
        };

        let mut extended = Vec::with_capacity(chunk.len() + 1);
        extended.extend_from_slice(chunk);
        extended.push(continuation_action);
        debug_assert!(extended.len() <= MAX_ACTIONS_PER_LIST);
        current_list = build_action_list(&extended)?;
    }

    Ok((current_list, depth))
}

/// Builds and signs a Highload Wallet v3 external message supporting arbitrarily large batches
/// (>254 transfers) via recursive internal action lists.
pub async fn build_highload_v3_recursive_external_message(
    config: &HighloadV3Config,
    signer: &dyn PayoutSigner,
    query_id: QueryId23,
    created_at_unix: i64,
    actions: &[OutActionSendMsg],
) -> Result<SignedHighloadBatch, TonError> {
    let (root_actions, depth) = build_recursive_action_tree(config, query_id, actions)?;
    let root_self_call_ton = estimate_recursive_self_call_ton(actions.len())?;

    sign_highload_v3_with_action_list(
        config,
        signer,
        query_id,
        created_at_unix,
        root_actions,
        root_self_call_ton,
        actions.len(),
        depth,
    )
    .await
}
