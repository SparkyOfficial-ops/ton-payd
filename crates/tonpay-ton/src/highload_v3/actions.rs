use std::sync::Arc;

use tonpay_domain::{NanoAmount, TonAddress};

use crate::cell::{Cell, CellBuilder};
use crate::message::{build_internal_message, StateInit};
use crate::TonError;

/// TVM `action_send_msg#0ec3c86d` tag in `OutList`.
pub const ACTION_SEND_MSG_TAG: u32 = 0x0ec3_c86d;
/// Standard send mode: pay transfer fees separately (+1) and ignore action errors (+2) = 3.
pub const DEFAULT_SEND_MODE: u8 = 3;
/// Maximum number of actions in a single TVM `OutList` (Highload v3 limit before recursion).
pub const MAX_ACTIONS_PER_LIST: usize = 254;

/// A single outbound transfer action to be packed into a Highload Wallet v3 `OutList`.
#[derive(Debug, Clone)]
pub struct OutActionSendMsg {
    pub send_mode: u8,
    pub message: Arc<Cell>,
}

impl OutActionSendMsg {
    pub fn simple_transfer(
        dest: &TonAddress,
        amount: NanoAmount,
        bounce: bool,
        body: Option<Arc<Cell>>,
        state_init: Option<&StateInit>,
    ) -> Result<Self, TonError> {
        let message = build_internal_message(bounce, dest, amount, body, state_init)?;
        Ok(Self {
            send_mode: DEFAULT_SEND_MODE,
            message,
        })
    }

    pub fn with_mode(mut self, mode: u8) -> Self {
        self.send_mode = mode;
        self
    }
}

/// Encodes up to 254 `OutActionSendMsg` entries into a TVM `OutList` linked list of cells:
/// `out_list$_ {n:#} prev:^(OutList n) action:OutAction = OutList (n + 1);`
pub fn build_action_list(actions: &[OutActionSendMsg]) -> Result<Arc<Cell>, TonError> {
    if actions.len() > MAX_ACTIONS_PER_LIST {
        return Err(TonError::InvalidMessage(format!(
            "single Highload v3 action list supports at most {MAX_ACTIONS_PER_LIST} actions, got {} (use recursive builder)",
            actions.len()
        )));
    }
    let mut head = Cell::empty();
    for action in actions {
        let mut b = CellBuilder::new();
        b.store_ref(head)?;
        b.store_uint(u128::from(ACTION_SEND_MSG_TAG), 32)?;
        b.store_uint(u128::from(action.send_mode), 8)?;
        b.store_ref(Arc::clone(&action.message))?;
        head = b.build();
    }
    Ok(head)
}
