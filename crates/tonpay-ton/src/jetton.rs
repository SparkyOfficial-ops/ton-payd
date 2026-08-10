use std::sync::Arc;

use tonpay_domain::{NanoAmount, TonAddress};

use crate::cell::{Cell, CellBuilder};
use crate::message::build_text_comment_cell;
use crate::TonError;

/// TEP-74 Jetton `transfer` op-code (`0x0f8a7ea5`).
pub const JETTON_TRANSFER_OP: u32 = 0x0f8a_7ea5;
/// TEP-74 Jetton `transfer_notification` op-code (`0x7362d09c`).
pub const JETTON_TRANSFER_NOTIFICATION_OP: u32 = 0x7362_d09c;

/// Default TON attached to a TEP-74 `transfer` message (0.05 TON).
pub const DEFAULT_JETTON_ATTACH_TON: NanoAmount = NanoAmount(50_000_000);
/// Default TON forwarded to the recipient with `transfer_notification` (1 nanoton).
pub const DEFAULT_JETTON_FORWARD_TON: NanoAmount = NanoAmount(1);

/// Parameters for encoding a TEP-74 `transfer#0f8a7ea5` internal message body.
#[derive(Debug, Clone)]
pub struct JettonTransferParams {
    pub query_id: u64,
    pub amount: NanoAmount,
    pub destination: TonAddress,
    pub response_destination: TonAddress,
    pub forward_ton_amount: NanoAmount,
    pub forward_comment: Option<String>,
}

/// Builds a TEP-74 compliant `transfer#0f8a7ea5` body cell.
///
/// TL-B:
/// ```text
/// transfer#0f8a7ea5 query_id:uint64 amount:(VarUInteger 16) destination:MsgAddress
///   response_destination:MsgAddress custom_payload:(Maybe ^Cell)
///   forward_ton_amount:(VarUInteger 16) forward_payload:(Either Cell ^Cell) = InternalMsgBody;
/// ```
pub fn build_jetton_transfer_body(params: &JettonTransferParams) -> Result<Arc<Cell>, TonError> {
    let mut b = CellBuilder::new();
    b.store_uint(u128::from(JETTON_TRANSFER_OP), 32)?;
    b.store_uint(u128::from(params.query_id), 64)?;
    b.store_coins(params.amount.as_u128())?;
    b.store_address(Some(&params.destination))?;
    b.store_address(Some(&params.response_destination))?;
    b.store_bit(false)?; // custom_payload = nothing
    b.store_coins(params.forward_ton_amount.as_u128())?;

    if let Some(comment) = &params.forward_comment {
        let comment_cell = build_text_comment_cell(comment)?;
        b.store_bit(true)?; // Either::Right (^Cell)
        b.store_ref(comment_cell)?;
    } else {
        b.store_bit(false)?; // empty inline forward_payload
    }
    Ok(b.build())
}
