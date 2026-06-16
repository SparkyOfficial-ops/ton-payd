use std::fmt;
use std::str::FromStr;

use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::DomainError;

const BOUNCEABLE_TAG: u8 = 0x11;
const NON_BOUNCEABLE_TAG: u8 = 0x51;
const TESTNET_FLAG: u8 = 0x80;

/// Canonical TON smart-contract / wallet address (`workchain:hash`).
///
/// Internally normalized to `(workchain, 32-byte account_id)` so comparisons are immune to
/// bounceable vs non-bounceable or raw vs user-friendly encoding differences.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TonAddress {
    pub workchain: i8,
    pub hash: [u8; 32],
}

impl TonAddress {
    pub const fn new(workchain: i8, hash: [u8; 32]) -> Self {
        Self { workchain, hash }
    }

    pub const fn zero(workchain: i8) -> Self {
        Self {
            workchain,
            hash: [0u8; 32],
        }
    }

    /// Formats in canonical raw form: `<workchain>:<64 lowercase hex>`.
    pub fn to_raw(&self) -> String {
        format!("{}:{}", self.workchain, hex::encode(self.hash))
    }

    /// Formats in user-friendly base64url (TEP-2) format with CRC16-CCITT checksum.
    pub fn to_user_friendly(&self, bounceable: bool, testnet: bool) -> String {
        let mut raw = [0u8; 36];
        let mut tag = if bounceable {
            BOUNCEABLE_TAG
        } else {
            NON_BOUNCEABLE_TAG
        };
        if testnet {
            tag |= TESTNET_FLAG;
        }
        raw[0] = tag;
        raw[1] = self.workchain as u8;
        raw[2..34].copy_from_slice(&self.hash);
        let crc = crc16_ccitt(&raw[..34]);
        raw[34] = (crc >> 8) as u8;
        raw[35] = (crc & 0xff) as u8;
        URL_SAFE.encode(raw)
    }

    /// Standard bounceable mainnet user-friendly address (`EQ...`).
    pub fn to_bounceable(&self) -> String {
        self.to_user_friendly(true, false)
    }

    /// Standard non-bounceable mainnet user-friendly address (`UQ...`).
    pub fn to_non_bounceable(&self) -> String {
        self.to_user_friendly(false, false)
    }

    /// Parses either raw (`0:abcd...` / `-1:abcd...`) or user-friendly base64/base64url (`EQ...`, `UQ...`, `kQ...`, `0Q...`).
    pub fn parse(input: &str) -> Result<Self, DomainError> {
        let s = input.trim();
        if s.is_empty() {
            return Err(DomainError::InvalidAddress("empty address".into()));
        }
        if let Some((wc_str, hex_str)) = s.split_once(':') {
            let workchain: i8 = wc_str.parse().map_err(|_| {
                DomainError::InvalidAddress(format!("invalid workchain '{wc_str}'"))
            })?;
            if workchain != 0 && workchain != -1 {
                return Err(DomainError::InvalidAddress(format!(
                    "unsupported workchain {workchain}"
                )));
            }
            if hex_str.len() != 64 {
                return Err(DomainError::InvalidAddress(format!(
                    "expected 64 hex chars, got {}",
                    hex_str.len()
                )));
            }
            let bytes = hex::decode(hex_str).map_err(|e| {
                DomainError::InvalidAddress(format!("invalid hex in raw address: {e}"))
            })?;
            let mut hash = [0u8; 32];
            hash.copy_from_slice(&bytes);
            return Ok(Self { workchain, hash });
        }

        // User-friendly base64 / base64url (48 chars -> 36 bytes)
        let decoded = URL_SAFE
            .decode(s)
            .or_else(|_| URL_SAFE_NO_PAD.decode(s))
            .or_else(|_| STANDARD.decode(s))
            .map_err(|e| {
                DomainError::InvalidAddress(format!("invalid base64 address '{s}': {e}"))
            })?;
        if decoded.len() != 36 {
            return Err(DomainError::InvalidAddress(format!(
                "expected 36 decoded bytes, got {}",
                decoded.len()
            )));
        }

        let tag = decoded[0] & !TESTNET_FLAG;
        if tag != BOUNCEABLE_TAG && tag != NON_BOUNCEABLE_TAG {
            return Err(DomainError::InvalidAddress(format!(
                "invalid address tag 0x{:02x}",
                decoded[0]
            )));
        }

        let expected_crc = crc16_ccitt(&decoded[..34]);
        let actual_crc = u16::from_be_bytes([decoded[34], decoded[35]]);
        if expected_crc != actual_crc {
            return Err(DomainError::InvalidAddress(format!(
                "checksum mismatch: expected 0x{expected_crc:04x}, got 0x{actual_crc:04x}"
            )));
        }

        let workchain = decoded[1] as i8;
        if workchain != 0 && workchain != -1 {
            return Err(DomainError::InvalidAddress(format!(
                "unsupported workchain {workchain}"
            )));
        }
        let mut hash = [0u8; 32];
        hash.copy_from_slice(&decoded[2..34]);
        Ok(Self { workchain, hash })
    }
}

/// CRC16-CCITT (XModem, polynomial 0x1021, initial value 0x0000) used by TON user-friendly addresses.
pub fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

impl fmt::Display for TonAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_bounceable())
    }
}

impl fmt::Debug for TonAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TonAddress({})", self.to_raw())
    }
}

impl FromStr for TonAddress {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for TonAddress {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_raw())
    }
}

impl<'de> Deserialize<'de> for TonAddress {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        TonAddress::parse(&s).map_err(serde::de::Error::custom)
    }
}
