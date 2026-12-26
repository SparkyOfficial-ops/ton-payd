use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};
use tracing::warn;

use crate::toncenter::{ToncenterClient, ToncenterEndpointConfig};
use crate::transport::{AccountState, ChainTransaction, SendBocResult, TonTransport};
use crate::TonError;

/// Multi-endpoint Toncenter pool with round-robin balancing and automatic 429/timeout failover.
pub struct ToncenterPool {
    clients: Vec<Arc<ToncenterClient>>,
    cursor: AtomicUsize,
}

impl ToncenterPool {
    pub fn from_configs(configs: Vec<ToncenterEndpointConfig>) -> Result<Self, TonError> {
        if configs.is_empty() {
            return Err(TonError::Transport {
                provider: "toncenter-pool".into(),
                detail: "at least one Toncenter endpoint must be configured".into(),
            });
        }
        let mut clients = Vec::with_capacity(configs.len());
        for cfg in configs {
            clients.push(Arc::new(ToncenterClient::new(cfg)?));
        }
        Ok(Self {
            clients,
            cursor: AtomicUsize::new(0),
        })
    }

    fn ordered_clients(&self) -> Vec<Arc<ToncenterClient>> {
        let start = self.cursor.fetch_add(1, Ordering::Relaxed) % self.clients.len();
        let mut out = Vec::with_capacity(self.clients.len());
        for i in 0..self.clients.len() {
            out.push(Arc::clone(&self.clients[(start + i) % self.clients.len()]));
        }
        out
    }

    async fn run_with_failover<T, F, Fut>(&self, op: &'static str, mut f: F) -> Result<T, TonError>
    where
        F: FnMut(Arc<ToncenterClient>) -> Fut,
        Fut: std::future::Future<Output = Result<T, TonError>>,
    {
        let mut last_err = None;
        for client in self.ordered_clients() {
            match f(Arc::clone(&client)).await {
                Ok(val) => return Ok(val),
                Err(err) => {
                    let retryable = matches!(
                        err,
                        TonError::RateLimited { .. }
                            | TonError::Timeout { .. }
                            | TonError::Transport { .. }
                    );
                    warn!(
                        provider = client.name(),
                        operation = op,
                        error = %err,
                        retryable,
                        "Toncenter endpoint failed; attempting failover"
                    );
                    last_err = Some(err);
                    if !retryable {
                        break;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| TonError::Transport {
            provider: "toncenter-pool".into(),
            detail: "no endpoints available".into(),
        }))
    }
}

#[async_trait]
impl TonTransport for ToncenterPool {
    fn provider_name(&self) -> &str {
        "toncenter-pool"
    }

    async fn get_chain_time(&self) -> Result<i64, TonError> {
        self.run_with_failover(
            "get_chain_time",
            |c| async move { c.get_chain_time().await },
        )
        .await
    }

    async fn get_account_state(&self, address: &TonAddress) -> Result<AccountState, TonError> {
        let addr = *address;
        self.run_with_failover("get_account_state", move |c| async move {
            c.get_account_state(&addr).await
        })
        .await
    }

    async fn send_boc(&self, boc_base64: &str) -> Result<SendBocResult, TonError> {
        let boc = boc_base64.to_string();
        self.run_with_failover("send_boc", move |c| {
            let boc_clone = boc.clone();
            async move { c.send_boc(&boc_clone).await }
        })
        .await
    }

    async fn is_highload_query_processed(
        &self,
        wallet_address: &TonAddress,
        query_id: QueryId23,
    ) -> Result<bool, TonError> {
        let addr = *wallet_address;
        self.run_with_failover("is_highload_query_processed", move |c| async move {
            c.is_highload_query_processed(&addr, query_id).await
        })
        .await
    }

    async fn get_jetton_wallet_address(
        &self,
        jetton_master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<TonAddress, TonError> {
        let master = *jetton_master;
        let own = *owner;
        self.run_with_failover("get_jetton_wallet_address", move |c| async move {
            c.get_jetton_wallet_address(&master, &own).await
        })
        .await
    }

    async fn get_jetton_balance(&self, jetton_wallet: &TonAddress) -> Result<NanoAmount, TonError> {
        let jw = *jetton_wallet;
        self.run_with_failover("get_jetton_balance", move |c| async move {
            c.get_jetton_balance(&jw).await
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
        self.run_with_failover("get_transactions_after", move |c| {
            let hash_clone = hash_owned.clone();
            async move {
                c.get_transactions_after(&addr, after_lt, hash_clone.as_deref(), limit)
                    .await
            }
        })
        .await
    }
}
