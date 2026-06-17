use std::fmt;

use serde::{Deserialize, Serialize};

use crate::DomainError;

/// Highload Wallet v3 23-bit `query_id` split into:
/// - `shift`: 13 bits (`0..=8191`)
/// - `bit_number`: 10 bits (`0..=1022`; `1023` is reserved by the Highload v3 specification)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct QueryId23 {
    shift: u16,
    bit_number: u16,
}

impl QueryId23 {
    pub const MAX_SHIFT: u16 = 8191;
    pub const MAX_BIT_NUMBER: u16 = 1022;
    pub const RESERVED_BIT_NUMBER: u16 = 1023;
    pub const BITS_PER_SHIFT: u32 = 1023;
    pub const TOTAL_USABLE_SLOTS: u32 = (Self::MAX_SHIFT as u32 + 1) * Self::BITS_PER_SHIFT;

    pub fn new(shift: u16, bit_number: u16) -> Result<Self, DomainError> {
        if shift > Self::MAX_SHIFT {
            return Err(DomainError::InvalidQueryId(format!(
                "shift {shift} exceeds max {}",
                Self::MAX_SHIFT
            )));
        }
        if bit_number > Self::MAX_BIT_NUMBER {
            return Err(DomainError::InvalidQueryId(format!(
                "bit_number {bit_number} exceeds max {} (1023 is reserved by Highload v3)",
                Self::MAX_BIT_NUMBER
            )));
        }
        Ok(Self { shift, bit_number })
    }

    /// Decodes a raw 23-bit integer `(shift << 10) | bit_number`.
    pub fn from_raw(raw: u32) -> Result<Self, DomainError> {
        if raw >= (1 << 23) {
            return Err(DomainError::InvalidQueryId(format!(
                "raw query_id {raw} exceeds 23 bits"
            )));
        }
        let shift = (raw >> 10) as u16;
        let bit_number = (raw & 0x3ff) as u16;
        Self::new(shift, bit_number)
    }

    #[inline]
    pub const fn shift(self) -> u16 {
        self.shift
    }

    #[inline]
    pub const fn bit_number(self) -> u16 {
        self.bit_number
    }

    /// Encodes as 23-bit integer `(shift << 10) | bit_number`.
    #[inline]
    pub const fn to_raw(self) -> u32 {
        ((self.shift as u32) << 10) | (self.bit_number as u32)
    }

    /// Advances to the next valid `(shift, bit_number)` wrapping cleanly and skipping bit 1023.
    pub const fn next(self) -> Self {
        if self.bit_number < Self::MAX_BIT_NUMBER {
            Self {
                shift: self.shift,
                bit_number: self.bit_number + 1,
            }
        } else if self.shift < Self::MAX_SHIFT {
            Self {
                shift: self.shift + 1,
                bit_number: 0,
            }
        } else {
            Self {
                shift: 0,
                bit_number: 0,
            }
        }
    }

    /// Converts linear index `0..TOTAL_USABLE_SLOTS` into a valid `QueryId23`.
    pub fn from_linear_index(idx: u32) -> Result<Self, DomainError> {
        if idx >= Self::TOTAL_USABLE_SLOTS {
            return Err(DomainError::InvalidQueryId(format!(
                "linear index {idx} out of bounds (max {})",
                Self::TOTAL_USABLE_SLOTS - 1
            )));
        }
        let shift = (idx / Self::BITS_PER_SHIFT) as u16;
        let bit_number = (idx % Self::BITS_PER_SHIFT) as u16;
        Self::new(shift, bit_number)
    }

    #[inline]
    pub const fn to_linear_index(self) -> u32 {
        (self.shift as u32) * Self::BITS_PER_SHIFT + (self.bit_number as u32)
    }
}

impl fmt::Display for QueryId23 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "query_id={} (shift={}, bit={})",
            self.to_raw(),
            self.shift,
            self.bit_number
        )
    }
}
