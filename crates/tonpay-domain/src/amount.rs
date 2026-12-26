use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::DomainError;

/// Integer amount in smallest token units (nanotons for TON, base units for Jettons).
///
/// Never uses floating-point arithmetic. Serializes to JSON as a decimal string to preserve
/// exact precision across JavaScript, Python, and other JSON consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct NanoAmount(pub u128);

impl NanoAmount {
    pub const ZERO: Self = Self(0);
    pub const ONE_TON: Self = Self(1_000_000_000);

    #[inline]
    pub const fn new(value: u128) -> Self {
        Self(value)
    }

    #[inline]
    pub const fn as_u128(self) -> u128 {
        self.0
    }

    #[inline]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub fn checked_add(self, rhs: Self) -> Result<Self, DomainError> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(DomainError::AmountOverflow)
    }

    pub fn checked_sub(self, rhs: Self) -> Result<Self, DomainError> {
        self.0
            .checked_sub(rhs.0)
            .map(Self)
            .ok_or(DomainError::AmountUnderflow)
    }

    pub fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }

    pub fn checked_mul(self, factor: u128) -> Result<Self, DomainError> {
        self.0
            .checked_mul(factor)
            .map(Self)
            .ok_or(DomainError::AmountOverflow)
    }

    /// Computes basis-points tolerance (1 bps = 0.01%) using exact integer division.
    pub fn bps_tolerance(self, bps: u32) -> Result<Self, DomainError> {
        let scaled = self
            .0
            .checked_mul(u128::from(bps))
            .ok_or(DomainError::AmountOverflow)?;
        Ok(Self(scaled / 10_000))
    }

    /// Formats using `decimals` places without floating point (e.g., 9 for TON, 6 for USDT).
    pub fn format_decimal(self, decimals: u32) -> String {
        if decimals == 0 {
            return self.0.to_string();
        }
        let scale = 10u128.pow(decimals);
        let whole = self.0 / scale;
        let frac = self.0 % scale;
        if frac == 0 {
            return whole.to_string();
        }
        let frac_str = format!("{:0width$}", frac, width = decimals as usize);
        let trimmed = frac_str.trim_end_matches('0');
        format!("{whole}.{trimmed}")
    }

    /// Parses a decimal string (e.g. `"1.25"`) into base units given `decimals` without floats.
    pub fn parse_decimal(input: &str, decimals: u32) -> Result<Self, DomainError> {
        let s = input.trim();
        if s.is_empty() || s.starts_with('-') {
            return Err(DomainError::InvalidAmount(format!(
                "invalid decimal amount '{input}'"
            )));
        }
        let mut parts = s.split('.');
        let whole_str = parts.next().unwrap_or("");
        let frac_str = parts.next();
        if parts.next().is_some() {
            return Err(DomainError::InvalidAmount(format!(
                "multiple decimal points in '{input}'"
            )));
        }
        let whole: u128 = if whole_str.is_empty() {
            0
        } else {
            whole_str.parse().map_err(|_| {
                DomainError::InvalidAmount(format!("invalid integer part in '{input}'"))
            })?
        };
        let scale = 10u128
            .checked_pow(decimals)
            .ok_or(DomainError::AmountOverflow)?;
        let mut total = whole
            .checked_mul(scale)
            .ok_or(DomainError::AmountOverflow)?;

        if let Some(frac) = frac_str {
            if frac.len() > decimals as usize {
                return Err(DomainError::InvalidAmount(format!(
                    "too many fractional digits in '{input}' (max {decimals})"
                )));
            }
            if !frac.is_empty() {
                if !frac.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(DomainError::InvalidAmount(format!(
                        "non-digit fractional part in '{input}'"
                    )));
                }
                let pad = decimals as usize - frac.len();
                let frac_val: u128 = frac.parse().map_err(|_| {
                    DomainError::InvalidAmount(format!("invalid fractional part in '{input}'"))
                })?;
                let frac_scaled = frac_val
                    .checked_mul(10u128.pow(pad as u32))
                    .ok_or(DomainError::AmountOverflow)?;
                total = total
                    .checked_add(frac_scaled)
                    .ok_or(DomainError::AmountOverflow)?;
            }
        }
        Ok(Self(total))
    }

    /// Safely converts to `i64` when needed by SQLite integer columns (rejects overflow).
    pub fn to_i64(self) -> Result<i64, DomainError> {
        i64::try_from(self.0).map_err(|_| DomainError::AmountOverflow)
    }
}

impl fmt::Display for NanoAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for NanoAmount {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        let val = trimmed
            .parse::<u128>()
            .map_err(|_| DomainError::InvalidAmount(format!("invalid integer amount '{s}'")))?;
        Ok(Self(val))
    }
}

impl From<u64> for NanoAmount {
    fn from(v: u64) -> Self {
        Self(u128::from(v))
    }
}

impl From<u128> for NanoAmount {
    fn from(v: u128) -> Self {
        Self(v)
    }
}

impl Serialize for NanoAmount {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for NanoAmount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NanoVisitor;
        impl<'de> serde::de::Visitor<'de> for NanoVisitor {
            type Value = NanoAmount;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a non-negative integer or decimal string in base units")
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(NanoAmount(u128::from(v)))
            }

            fn visit_u128<E: serde::de::Error>(self, v: u128) -> Result<Self::Value, E> {
                Ok(NanoAmount(v))
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                NanoAmount::from_str(v).map_err(E::custom)
            }
        }
        deserializer.deserialize_any(NanoVisitor)
    }
}
