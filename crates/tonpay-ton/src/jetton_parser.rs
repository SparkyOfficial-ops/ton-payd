use tonpay_domain::{NanoAmount, TonAddress};

use crate::boc::deserialize_boc_base64;
use crate::cell::Cell;
use crate::jetton::JETTON_TRANSFER_NOTIFICATION_OP;
use crate::message::{parse_binary_comment_cell, parse_text_comment_cell};
use crate::TonError;

/// Decoded TEP-74 `transfer_notification#7362d09c` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JettonTransferNotification {
    pub query_id: u64,
    pub amount: NanoAmount,
    pub sender: TonAddress,
    pub forward_comment: Option<String>,
    pub forward_binary_tag: Option<u64>,
}

/// Parses a TEP-74 `transfer_notification#7362d09c` cell, extracting both inline and ref `forward_payload`.
///
/// SECURITY NOTE: Callers MUST verify `in_msg.source == expected_jetton_wallet(jetton_master, merchant_address)`
/// before trusting the parsed notification!
pub fn parse_jetton_transfer_notification(
    cell: &Cell,
) -> Result<Option<JettonTransferNotification>, TonError> {
    let mut r = cell.reader();
    if r.remaining_bits() < 32 {
        return Ok(None);
    }
    let opcode = r.load_uint(32)? as u32;
    if opcode != JETTON_TRANSFER_NOTIFICATION_OP {
        return Ok(None);
    }

    let query_id = r.load_uint(64)? as u64;
    let amount = NanoAmount::new(r.load_coins()?);
    let sender = r
        .load_address()?
        .ok_or_else(|| TonError::InvalidMessage("transfer_notification missing sender".into()))?;

    let mut forward_comment = None;
    let mut forward_binary_tag = None;

    if r.remaining_bits() >= 1 {
        let is_ref = r.load_bit()?;
        if is_ref {
            if let Some(payload_cell) = cell.refs().first() {
                forward_comment = parse_text_comment_cell(payload_cell);
                if forward_comment.is_none() {
                    forward_binary_tag = parse_binary_comment_cell(payload_cell);
                }
            }
        } else if r.remaining_bits() >= 32 {
            let fwd_op = r.load_uint(32)? as u32;
            if fwd_op == crate::message::TEXT_COMMENT_OPCODE {
                let rem_bytes = r.remaining_bits() / 8;
                if rem_bytes > 0 {
                    let bytes = r.load_bytes(rem_bytes)?;
                    forward_comment = String::from_utf8(bytes).ok();
                }
            } else if fwd_op == crate::message::BINARY_COMMENT_OPCODE && r.remaining_bits() >= 64 {
                forward_binary_tag = Some(r.load_uint(64)? as u64);
            }
        }
    }

    Ok(Some(JettonTransferNotification {
        query_id,
        amount,
        sender,
        forward_comment,
        forward_binary_tag,
    }))
}

pub fn parse_jetton_transfer_notification_boc(
    boc_base64: &str,
) -> Result<Option<JettonTransferNotification>, TonError> {
    let cell = deserialize_boc_base64(boc_base64)?;
    parse_jetton_transfer_notification(&cell)
}
