use std::sync::Arc;

use tonpay_domain::{NanoAmount, TonAddress};

use crate::cell::{Cell, CellBuilder};
use crate::TonError;

/// Standard TON text comment opcode (32 zero bits).
pub const TEXT_COMMENT_OPCODE: u32 = 0x0000_0000;
/// Binary comment opcode prefix used for compact query_id invoice tagging.
pub const BINARY_COMMENT_OPCODE: u32 = 0x2167_da4b;

/// TON contract StateInit (`code` + `data`) used for address derivation and deployments.
#[derive(Debug, Clone)]
pub struct StateInit {
    pub code: Option<Arc<Cell>>,
    pub data: Option<Arc<Cell>>,
}

impl StateInit {
    pub fn to_cell(&self) -> Result<Arc<Cell>, TonError> {
        let mut b = CellBuilder::new();
        b.store_bit(false)?; // split_depth = none
        b.store_bit(false)?; // special = none
        match &self.code {
            Some(c) => {
                b.store_bit(true)?;
                b.store_ref(Arc::clone(c))?;
            }
            None => {
                b.store_bit(false)?;
            }
        }
        match &self.data {
            Some(d) => {
                b.store_bit(true)?;
                b.store_ref(Arc::clone(d))?;
            }
            None => {
                b.store_bit(false)?;
            }
        }
        b.store_bit(false)?; // library = none
        Ok(b.build())
    }

    pub fn derive_address(&self, workchain: i8) -> Result<TonAddress, TonError> {
        let cell = self.to_cell()?;
        Ok(TonAddress::new(workchain, cell.hash()))
    }
}

/// Builds a standard TON UTF-8 text comment cell (`opcode = 0x00000000` + snake-chained bytes).
pub fn build_text_comment_cell(comment: &str) -> Result<Arc<Cell>, TonError> {
    let bytes = comment.as_bytes();
    let max_first = 123usize; // (1023 - 32) / 8 = 123 bytes
    let (head, tail) = if bytes.len() <= max_first {
        (bytes, &[][..])
    } else {
        (&bytes[..max_first], &bytes[max_first..])
    };
    let mut b = CellBuilder::new();
    b.store_uint(u128::from(TEXT_COMMENT_OPCODE), 32)?;
    b.store_bytes(head)?;
    if !tail.is_empty() {
        b.store_ref(build_snake_bytes_cell(tail)?)?;
    }
    Ok(b.build())
}

fn build_snake_bytes_cell(bytes: &[u8]) -> Result<Arc<Cell>, TonError> {
    let max_chunk = 127usize;
    let (head, tail) = if bytes.len() <= max_chunk {
        (bytes, &[][..])
    } else {
        (&bytes[..max_chunk], &bytes[max_chunk..])
    };
    let mut b = CellBuilder::new();
    b.store_bytes(head)?;
    if !tail.is_empty() {
        b.store_ref(build_snake_bytes_cell(tail)?)?;
    }
    Ok(b.build())
}

/// Parses a TON text comment cell (`0x00000000` + snake UTF-8). Returns `None` if opcode != 0.
pub fn parse_text_comment_cell(cell: &Cell) -> Option<String> {
    let mut r = cell.reader();
    if r.remaining_bits() < 32 {
        return None;
    }
    let opcode = r.load_uint(32).ok()? as u32;
    if opcode != TEXT_COMMENT_OPCODE {
        return None;
    }
    let mut out = Vec::new();
    let rem_bytes = r.remaining_bits() / 8;
    if rem_bytes > 0 {
        out.extend_from_slice(&r.load_bytes(rem_bytes).ok()?);
    }
    let mut next_ref = cell.refs().first().cloned();
    let mut hops = 0;
    while let Some(c) = next_ref {
        hops += 1;
        if hops > 32 {
            break;
        }
        let mut cr = c.reader();
        let n = cr.remaining_bits() / 8;
        if n > 0 {
            out.extend_from_slice(&cr.load_bytes(n).ok()?);
        }
        next_ref = c.refs().first().cloned();
    }
    String::from_utf8(out).ok()
}

/// Builds a compact binary comment cell (`BINARY_COMMENT_OPCODE` + `u64` tag).
pub fn build_binary_comment_cell(tag: u64) -> Result<Arc<Cell>, TonError> {
    let mut b = CellBuilder::new();
    b.store_uint(u128::from(BINARY_COMMENT_OPCODE), 32)?;
    b.store_uint(u128::from(tag), 64)?;
    Ok(b.build())
}

/// Parses a binary comment cell tag.
pub fn parse_binary_comment_cell(cell: &Cell) -> Option<u64> {
    let mut r = cell.reader();
    if r.remaining_bits() < 96 {
        return None;
    }
    let opcode = r.load_uint(32).ok()? as u32;
    if opcode != BINARY_COMMENT_OPCODE {
        return None;
    }
    r.load_uint(64).ok().map(|v| v as u64)
}

/// Builds a TON `MessageRelaxed` internal message cell (`int_msg_info$0`).
pub fn build_internal_message(
    bounce: bool,
    dest: &TonAddress,
    value: NanoAmount,
    body: Option<Arc<Cell>>,
    state_init: Option<&StateInit>,
) -> Result<Arc<Cell>, TonError> {
    let mut b = CellBuilder::new();
    b.store_bit(false)?; // int_msg_info$0
    b.store_bit(true)?; // ihr_disabled = 1
    b.store_bit(bounce)?; // bounce
    b.store_bit(false)?; // bounced = 0
    b.store_address(None)?; // src = addr_none (filled by TVM)
    b.store_address(Some(dest))?; // dest
    b.store_coins(value.as_u128())?; // value: grams
    b.store_bit(false)?; // extra_currencies = none
    b.store_coins(0)?; // ihr_fee
    b.store_coins(0)?; // fwd_fee
    b.store_uint(0, 64)?; // created_lt
    b.store_uint(0, 32)?; // created_at

    match state_init {
        Some(si) => {
            b.store_bit(true)?; // init present
            b.store_bit(true)?; // stored as ref (Either ^StateInit)
            b.store_ref(si.to_cell()?)?;
        }
        None => {
            b.store_bit(false)?; // init = nothing
        }
    }

    match body {
        Some(body_cell) => {
            // Store body as ref if it wouldn't fit inline cleanly
            if b.remaining_bits() > body_cell.bit_len() + 1
                && b.remaining_refs() >= body_cell.refs().len()
                && body_cell.bit_len() <= 256
                && body_cell.refs().is_empty()
            {
                b.store_bit(false)?; // inline body
                let mut r = body_cell.reader();
                for _ in 0..body_cell.bit_len() {
                    b.store_bit(r.load_bit()?)?;
                }
            } else {
                b.store_bit(true)?; // ref body
                b.store_ref(body_cell)?;
            }
        }
        None => {
            b.store_bit(false)?; // empty inline body
        }
    }
    Ok(b.build())
}

/// Builds a TON external-in message (`ext_in_msg_info$10`) used to send signed Highload v3 BoCs.
pub fn build_external_in_message(
    dest: &TonAddress,
    state_init: Option<&StateInit>,
    body: Arc<Cell>,
) -> Result<Arc<Cell>, TonError> {
    let mut b = CellBuilder::new();
    b.store_uint(0b10, 2)?; // ext_in_msg_info$10
    b.store_address(None)?; // src = addr_none
    b.store_address(Some(dest))?; // dest
    b.store_coins(0)?; // import_fee = 0

    match state_init {
        Some(si) => {
            b.store_bit(true)?;
            b.store_bit(true)?;
            b.store_ref(si.to_cell()?)?;
        }
        None => {
            b.store_bit(false)?;
        }
    }

    b.store_bit(true)?; // body as ref
    b.store_ref(body)?;
    Ok(b.build())
}
