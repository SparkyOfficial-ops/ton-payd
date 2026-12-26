use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Fine-grained authorization scopes for REST API Bearer tokens.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApiScope {
    #[serde(rename = "invoices:read")]
    InvoicesRead,
    #[serde(rename = "invoices:write")]
    InvoicesWrite,
    #[serde(rename = "invoices:*")]
    InvoicesAll,
    #[serde(rename = "payouts:read")]
    PayoutsRead,
    #[serde(rename = "payouts:write")]
    PayoutsWrite,
    #[serde(rename = "payouts:*")]
    PayoutsAll,
    #[serde(rename = "admin")]
    Admin,
}

impl ApiScope {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "invoices:read" => Some(Self::InvoicesRead),
            "invoices:write" => Some(Self::InvoicesWrite),
            "invoices:*" => Some(Self::InvoicesAll),
            "payouts:read" => Some(Self::PayoutsRead),
            "payouts:write" => Some(Self::PayoutsWrite),
            "payouts:*" => Some(Self::PayoutsAll),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }

    /// Returns true if `self` grants the `required` scope.
    pub fn grants(&self, required: &ApiScope) -> bool {
        if self == &ApiScope::Admin || self == required {
            return true;
        }
        matches!(
            (self, required),
            (
                ApiScope::InvoicesAll,
                ApiScope::InvoicesRead | ApiScope::InvoicesWrite
            ) | (
                ApiScope::PayoutsAll,
                ApiScope::PayoutsRead | ApiScope::PayoutsWrite
            )
        )
    }
}

/// Configured API key stored internally as a SHA-256 digest for constant-time verification.
#[derive(Debug, Clone)]
pub struct HashedApiKey {
    pub name: String,
    pub key_hash: [u8; 32],
    pub scopes: Vec<ApiScope>,
}

impl HashedApiKey {
    pub fn from_plaintext(
        name: impl Into<String>,
        plaintext_key: &str,
        scopes: Vec<ApiScope>,
    ) -> Self {
        Self {
            name: name.into(),
            key_hash: sha256_bytes(plaintext_key.as_bytes()),
            scopes,
        }
    }

    pub fn from_sha256_hex(
        name: impl Into<String>,
        hash_hex: &str,
        scopes: Vec<ApiScope>,
    ) -> Option<Self> {
        let decoded = hex::decode(hash_hex).ok()?;
        if decoded.len() != 32 {
            return None;
        }
        let mut key_hash = [0u8; 32];
        key_hash.copy_from_slice(&decoded);
        Some(Self {
            name: name.into(),
            key_hash,
            scopes,
        })
    }

    pub fn matches_token(&self, candidate_token: &str) -> bool {
        let candidate_hash = sha256_bytes(candidate_token.as_bytes());
        bool::from(self.key_hash.ct_eq(&candidate_hash))
    }

    pub fn has_scope(&self, required: &ApiScope) -> bool {
        self.scopes.iter().any(|s| s.grants(required))
    }
}

pub fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(input);
    let out = h.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}
