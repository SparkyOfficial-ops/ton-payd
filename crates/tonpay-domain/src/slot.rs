use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{DomainError, QueryId23, TonAddress};

/// Allocation state of a 23-bit Highload v3 `query_id` slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SlotState {
    Allocated,
    Released,
}

impl SlotState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allocated => "ALLOCATED",
            Self::Released => "RELEASED",
        }
    }
}

impl fmt::Display for SlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SlotState {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "ALLOCATED" => Ok(Self::Allocated),
            "RELEASED" => Ok(Self::Released),
            other => Err(DomainError::Validation(format!(
                "unknown slot state '{other}'"
            ))),
        }
    }
}

/// Persisted `query_id_slots` entry enforcing cooldown `released_at + wallet_timeout + safety_margin`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryIdSlot {
    pub wallet_address: TonAddress,
    pub query_id: QueryId23,
    pub batch_id: Option<String>,
    pub state: SlotState,
    pub available_after_unix: i64,
}

impl QueryIdSlot {
    /// A slot may only be reused once it is `Released` AND `now_unix >= available_after_unix`.
    pub fn is_reusable_at(&self, now_unix: i64) -> bool {
        self.state == SlotState::Released && now_unix >= self.available_after_unix
    }
}
