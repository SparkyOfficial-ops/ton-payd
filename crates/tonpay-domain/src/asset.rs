use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{DomainError, TonAddress};

/// Supported payment assets: native TON or a TEP-74 Jetton identified by its master contract.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Asset {
    Ton,
    Jetton { master: TonAddress },
}

impl Asset {
    pub fn jetton(master: TonAddress) -> Self {
        Self::Jetton { master }
    }

    pub fn is_ton(&self) -> bool {
        matches!(self, Self::Ton)
    }

    pub fn jetton_master(&self) -> Option<TonAddress> {
        match self {
            Self::Ton => None,
            Self::Jetton { master } => Some(*master),
        }
    }

    /// Canonical storage & metrics key (`"TON"` or `"JETTON:<wc>:<hex>"`).
    pub fn canonical_id(&self) -> String {
        match self {
            Self::Ton => "TON".to_string(),
            Self::Jetton { master } => format!("JETTON:{}", master.to_raw()),
        }
    }
}

impl fmt::Display for Asset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.canonical_id())
    }
}

impl FromStr for Asset {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("TON") {
            return Ok(Self::Ton);
        }
        let addr_part = trimmed
            .strip_prefix("JETTON:")
            .or_else(|| trimmed.strip_prefix("jetton:"))
            .unwrap_or(trimmed);
        let master = TonAddress::parse(addr_part).map_err(|_| {
            DomainError::InvalidAsset(format!(
                "expected 'TON' or Jetton master address, got '{s}'"
            ))
        })?;
        Ok(Self::Jetton { master })
    }
}

impl Serialize for Asset {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.canonical_id())
    }
}

impl<'de> Deserialize<'de> for Asset {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Asset::from_str(&s).map_err(serde::de::Error::custom)
    }
}

/// Metadata for a whitelisted TEP-74 Jetton.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JettonConfig {
    pub symbol: String,
    pub master: TonAddress,
    pub decimals: u8,
}

/// Strict whitelist of permitted Jetton master contracts to prevent fake-token invoices/payouts.
#[derive(Debug, Clone, Default)]
pub struct AssetWhitelist {
    by_master: HashMap<TonAddress, JettonConfig>,
    by_symbol: HashMap<String, TonAddress>,
}

impl AssetWhitelist {
    pub fn new(jettons: Vec<JettonConfig>) -> Self {
        let mut by_master = HashMap::new();
        let mut by_symbol = HashMap::new();
        for cfg in jettons {
            by_symbol.insert(cfg.symbol.to_uppercase(), cfg.master);
            by_master.insert(cfg.master, cfg);
        }
        Self {
            by_master,
            by_symbol,
        }
    }

    /// Resolves either `"TON"`, a whitelisted symbol (e.g. `"USDT"`), or a whitelisted master address.
    pub fn resolve(&self, raw: &str) -> Result<Asset, DomainError> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("TON") {
            return Ok(Asset::Ton);
        }
        if let Some(&master) = self.by_symbol.get(&trimmed.to_uppercase()) {
            return Ok(Asset::Jetton { master });
        }
        let parsed = Asset::from_str(trimmed)?;
        self.validate(&parsed)?;
        Ok(parsed)
    }

    pub fn validate(&self, asset: &Asset) -> Result<(), DomainError> {
        match asset {
            Asset::Ton => Ok(()),
            Asset::Jetton { master } => {
                if self.by_master.contains_key(master) {
                    Ok(())
                } else {
                    Err(DomainError::AssetNotWhitelisted(master.to_raw()))
                }
            }
        }
    }

    pub fn get_jetton(&self, master: &TonAddress) -> Option<&JettonConfig> {
        self.by_master.get(master)
    }

    pub fn all_jettons(&self) -> impl Iterator<Item = &JettonConfig> {
        self.by_master.values()
    }
}
