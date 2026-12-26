use tonpay_domain::TonAddress;

use crate::TonError;

/// Maximum data bits allowed in a single TVM Cell (1023 bits).
pub const MAX_CELL_BITS: usize = 1023;
/// Maximum child references allowed in a single TVM Cell.
pub const MAX_CELL_REFS: usize = 4;

/// MSB-first bit buffer used to construct TVM Cells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bit_len: usize,
}

impl BitWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bit_len(&self) -> usize {
        self.bit_len
    }

    pub fn remaining_bits(&self) -> usize {
        MAX_CELL_BITS.saturating_sub(self.bit_len)
    }

    pub fn store_bit(&mut self, bit: bool) -> Result<&mut Self, TonError> {
        if self.bit_len >= MAX_CELL_BITS {
            return Err(TonError::CellOverflow(format!(
                "cannot store bit: cell already at {MAX_CELL_BITS} bits"
            )));
        }
        let byte_idx = self.bit_len / 8;
        let bit_offset = 7 - (self.bit_len % 8);
        if byte_idx == self.bytes.len() {
            self.bytes.push(0);
        }
        if bit {
            self.bytes[byte_idx] |= 1 << bit_offset;
        }
        self.bit_len += 1;
        Ok(self)
    }

    pub fn store_uint(&mut self, value: u128, bits: usize) -> Result<&mut Self, TonError> {
        if bits > 128 {
            return Err(TonError::CellOverflow(format!(
                "store_uint bits={bits} exceeds 128"
            )));
        }
        if self.bit_len + bits > MAX_CELL_BITS {
            return Err(TonError::CellOverflow(format!(
                "cannot store {bits} bits (used={})",
                self.bit_len
            )));
        }
        for i in (0..bits).rev() {
            let bit = ((value >> i) & 1) != 0;
            self.store_bit(bit)?;
        }
        Ok(self)
    }

    pub fn store_int(&mut self, value: i128, bits: usize) -> Result<&mut Self, TonError> {
        if bits == 0 || bits > 128 {
            return Err(TonError::CellOverflow(format!(
                "store_int invalid bit width {bits}"
            )));
        }
        let unsigned = value as u128;
        self.store_uint(unsigned, bits)
    }

    pub fn store_bytes(&mut self, data: &[u8]) -> Result<&mut Self, TonError> {
        let bits = data.len() * 8;
        if self.bit_len + bits > MAX_CELL_BITS {
            return Err(TonError::CellOverflow(format!(
                "cannot store {} bytes (used={} bits)",
                data.len(),
                self.bit_len
            )));
        }
        if self.bit_len % 8 == 0 {
            self.bytes.extend_from_slice(data);
            self.bit_len += bits;
        } else {
            for &b in data {
                self.store_uint(u128::from(b), 8)?;
            }
        }
        Ok(self)
    }

    /// Encodes TON VarUInteger 16 (Grams / Coins): 4-bit length in bytes followed by big-endian bytes.
    pub fn store_coins(&mut self, amount: u128) -> Result<&mut Self, TonError> {
        if amount == 0 {
            return self.store_uint(0, 4);
        }
        let be = amount.to_be_bytes();
        let first_nonzero = be.iter().position(|&b| b != 0).unwrap_or(15);
        let slice = &be[first_nonzero..];
        let len = slice.len();
        if len > 15 {
            return Err(TonError::CellOverflow(
                "coins amount exceeds VarUInteger 16 capacity".into(),
            ));
        }
        self.store_uint(len as u128, 4)?;
        self.store_bytes(slice)
    }

    /// Encodes TON `MsgAddress`: `addr_none` (`00`) or `addr_std` (`10` + `0` anycast + `i8` wc + 256-bit hash).
    pub fn store_address(&mut self, addr: Option<&TonAddress>) -> Result<&mut Self, TonError> {
        match addr {
            None => self.store_uint(0b00, 2),
            Some(a) => {
                self.store_uint(0b10, 2)?;
                self.store_bit(false)?; // no anycast
                self.store_int(i128::from(a.workchain), 8)?;
                self.store_bytes(&a.hash)
            }
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Returns augmented byte representation (padded with `1` bit then `0`s if not byte-aligned)
    /// as mandated by TVM Cell hashing and BoC serialization.
    pub fn to_augmented_bytes(&self) -> Vec<u8> {
        let byte_len = self.bit_len.div_ceil(8);
        let mut out = self.bytes.clone();
        out.resize(byte_len, 0);
        let rem = self.bit_len % 8;
        if rem != 0 {
            let last = out.last_mut().expect("non-empty when rem != 0");
            let mask = 0xffu8 << (8 - rem);
            *last = (*last & mask) | (1 << (7 - rem));
        }
        out
    }

    pub fn into_parts(self) -> (Vec<u8>, usize) {
        (self.bytes, self.bit_len)
    }
}

/// MSB-first cursor over a TVM Cell's data bits.
#[derive(Debug, Clone)]
pub struct BitReader<'a> {
    bytes: &'a [u8],
    bit_len: usize,
    cursor: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(bytes: &'a [u8], bit_len: usize) -> Self {
        Self {
            bytes,
            bit_len,
            cursor: 0,
        }
    }

    pub fn remaining_bits(&self) -> usize {
        self.bit_len.saturating_sub(self.cursor)
    }

    pub fn load_bit(&mut self) -> Result<bool, TonError> {
        if self.cursor >= self.bit_len {
            return Err(TonError::CellUnderflow(
                "unexpected end of cell bits".into(),
            ));
        }
        let byte = self.bytes[self.cursor / 8];
        let bit_offset = 7 - (self.cursor % 8);
        self.cursor += 1;
        Ok(((byte >> bit_offset) & 1) != 0)
    }

    pub fn load_uint(&mut self, bits: usize) -> Result<u128, TonError> {
        if bits > 128 {
            return Err(TonError::CellUnderflow(format!(
                "load_uint bits={bits} exceeds 128"
            )));
        }
        if self.remaining_bits() < bits {
            return Err(TonError::CellUnderflow(format!(
                "needed {bits} bits, only {} remaining",
                self.remaining_bits()
            )));
        }
        let mut val: u128 = 0;
        for _ in 0..bits {
            val = (val << 1) | u128::from(self.load_bit()?);
        }
        Ok(val)
    }

    pub fn load_int(&mut self, bits: usize) -> Result<i128, TonError> {
        if bits == 0 || bits > 128 {
            return Err(TonError::CellUnderflow(format!(
                "load_int invalid bit width {bits}"
            )));
        }
        let raw = self.load_uint(bits)?;
        if bits == 128 {
            return Ok(raw as i128);
        }
        let sign_bit = 1u128 << (bits - 1);
        if (raw & sign_bit) != 0 {
            let mask = (!0u128) << bits;
            Ok((raw | mask) as i128)
        } else {
            Ok(raw as i128)
        }
    }

    pub fn load_bytes(&mut self, len: usize) -> Result<Vec<u8>, TonError> {
        let bits = len * 8;
        if self.remaining_bits() < bits {
            return Err(TonError::CellUnderflow(format!(
                "needed {len} bytes ({bits} bits), only {} bits remaining",
                self.remaining_bits()
            )));
        }
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.load_uint(8)? as u8);
        }
        Ok(out)
    }

    pub fn load_coins(&mut self) -> Result<u128, TonError> {
        let len = self.load_uint(4)? as usize;
        if len == 0 {
            return Ok(0);
        }
        let bytes = self.load_bytes(len)?;
        let mut value: u128 = 0;
        for b in bytes {
            value = (value << 8) | u128::from(b);
        }
        Ok(value)
    }

    pub fn load_address(&mut self) -> Result<Option<TonAddress>, TonError> {
        let tag = self.load_uint(2)?;
        match tag {
            0b00 => Ok(None),
            0b10 => {
                let anycast = self.load_bit()?;
                if anycast {
                    return Err(TonError::InvalidMessage(
                        "anycast addresses are not supported".into(),
                    ));
                }
                let wc = self.load_int(8)? as i8;
                let hash_vec = self.load_bytes(32)?;
                let mut hash = [0u8; 32];
                hash.copy_from_slice(&hash_vec);
                Ok(Some(TonAddress::new(wc, hash)))
            }
            other => Err(TonError::InvalidMessage(format!(
                "unsupported MsgAddress tag 0b{other:02b}"
            ))),
        }
    }
}
