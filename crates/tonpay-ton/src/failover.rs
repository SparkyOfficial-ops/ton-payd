use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};
use tracing::warn;

use crate::transport::{AccountState, ChainTransaction, SendBocResult, TonTransport};
use crate::TonError;

#[derive(Debug, Default)]
struct ProviderHealth {
    consecutive_failures: u32,
    open_until: Option<Instant>,
}

/// Multi-provider `TonTransport` orchestrator with ordered failover and circuit breaking.
///
/// Allows combining heterogeneous providers (e.g., ADNL LiteClient primary -> Toncenter v2/v3 pool).
pub struct FailoverTonTransport {
    providers: Vec<Arc<dyn TonTransport>>,
    health: Vec<Mutex<ProviderHealth>>,
    failure_threshold: u32,
    cooldown: Duration,
}

impl FailoverTonTransport {
    pub fn new(
        providers: Vec<Arc<dyn TonTransport>>,
        failure_threshold: u32,
        cooldown: Duration,
    ) -> Result<Self, TonError> {
        if providers.is_empty() {
            return Err(TonError::Transport {
                provider: "failover-transport".into(),
                detail: "at least one TonTransport provider is required".into(),
            });
        }
        let health = (0..providers.len())
            .map(|_| Mutex::new(ProviderHealth::default()))
            .collect();
        Ok(Self {
            providers,
            health,
            failure_threshold: failure_threshold.max(1),
            cooldown,
        })
    }

    fn is_circuit_open(&self, idx: usize, now: Instant) -> bool {
        let h = self.health[idx].lock().unwrap();
        h.open_until.map(|until| now < until).unwrap_or(false)
    }

    fn record_success(&self, idx: usize) {
        let mut h = self.health[idx].lock().unwrap();
        h.consecutive_failures = 0;
        h.open_until = None;
    }

    fn record_failure(&self, idx: usize, now: Instant) {
        let mut h = self.health[idx].lock().unwrap();
        h.consecutive_failures = h.consecutive_failures.saturating_add(1);
        if h.consecutive_failures >= self.failure_threshold {
            h.open_until = Some(now + self.cooldown);
        }
    }

    async fn execute<T, F, Fut>(&self, op: &'static str, mut f: F) -> Result<T, TonError>
    where
        F: FnMut(Arc<dyn TonTransport>) -> Fut,
        Fut: std::future::Future<Output = Result<T, TonError>>,
    {
        let now = Instant::now();
        let mut candidates: Vec<usize> = (0..self.providers.len())
            .filter(|&i| !self.is_circuit_open(i, now))
            .collect();
        // If every circuit is open, probe all providers anyway so recovery isn't deadlocked.
        if candidates.is_empty() {
            candidates = (0..self.providers.len()).collect();
        }

        let mut last_err = None;
        for idx in candidates {
            let provider = Arc::clone(&self.providers[idx]);
            match f(Arc::clone(&provider)).await {
                Ok(val) => {
                    self.record_success(idx);
                    return Ok(val);
                }
                Err(err) => {
                    self.record_failure(idx, Instant::now());
                    warn!(
                        provider = provider.provider_name(),
                        operation = op,
                        error = %err,
                        "provider failed; trying next provider in failover chain"
                    );
                    last_err = Some(err);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| TonError::Transport {
            provider: "failover-transport".into(),
            detail: "all providers exhausted".into(),
        }))
    }
}

#[async_trait]
impl TonTransport for FailoverTonTransport {
    fn provider_name(&self) -> &str {
        "failover-transport"
    }

    async fn get_chain_time(&self) -> Result<i64, TonError> {
        self.execute(
            "get_chain_time",
            |p| async move { p.get_chain_time().await },
        )
        .await
    }

    async fn get_account_state(&self, address: &TonAddress) -> Result<AccountState, TonError> {
        let addr = *address;
        self.execute("get_account_state", move |p| async move {
            p.get_account_state(&addr).await
        })
        .await
    }

    async fn send_boc(&self, boc_base64: &str) -> Result<SendBocResult, TonError> {
        let boc = boc_base64.to_string();
        self.execute("send_boc", move |p| {
            let boc_c = boc.clone();
            async move { p.send_boc(&boc_c).await }
        })
        .await
    }

    async fn is_highload_query_processed(
        &self,
        wallet_address: &TonAddress,
        query_id: QueryId23,
    ) -> Result<bool, TonError> {
        let addr = *wallet_address;
        self.execute("is_highload_query_processed", move |p| async move {
            p.is_highload_query_processed(&addr, query_id).await
        })
        .await
    }

    async fn get_jetton_wallet_address(
        &self,
        jetton_master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<TonAddress, TonError> {
        let m = *jetton_master;
        let o = *owner;
        self.execute("get_jetton_wallet_address", move |p| async move {
            p.get_jetton_wallet_address(&m, &o).await
        })
        .await
    }

    async fn get_jetton_balance(&self, jetton_wallet: &TonAddress) -> Result<NanoAmount, TonError> {
        let jw = *jetton_wallet;
        self.execute("get_jetton_balance", move |p| async move {
            p.get_jetton_balance(&jw).await
        })
        .await
    }

    async fn get_transactions_after(
        &self,
        address: &TonAddress,
        after_lt: Option<i64>,
        after_hash: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChainTransaction>, TonError> {
        let addr = *address;
        let hash_owned = after_hash.map(String::from);
        self.execute("get_transactions_after", move |p| {
            let h = hash_owned.clone();
            async move {
                p.get_transactions_after(&addr, after_lt, h.as_deref(), limit)
                    .await
            }
        })
        .await
    }
}
