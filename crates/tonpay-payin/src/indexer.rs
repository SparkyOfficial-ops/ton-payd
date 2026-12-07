use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tonpay_domain::IndexerCursor;
use tonpay_store::Store;
use tonpay_ton::TonTransport;
use tracing::{info, warn};

use crate::antispoof::JettonAntiSpoofVerifier;
use crate::config::PayInConfig;
use crate::expiry::InvoiceExpirySweeper;
use crate::matcher::{InvoiceMatcher, MatchResult};
use crate::parser::{parse_chain_transaction, ParseOutcome};
use crate::PayInError;

/// Telemetry summary of one Pay-In indexing pass.
#[derive(Debug, Default, Clone)]
pub struct PollStats {
    pub fetched_txs: usize,
    pub payments_applied: usize,
    pub duplicates_ignored: usize,
    pub spoofs_rejected: usize,
    pub invoices_expired: usize,
    pub lag_seconds: i64,
}

/// Incremental cursor-based Pay-In transaction indexer (`(last_lt, last_tx_hash)` persisted in DB).
///
/// Survives restarts and extended downtime without missing transactions or double-crediting payments.
pub struct PayInIndexer {
    config: PayInConfig,
    store: Arc<dyn Store>,
    transport: Arc<dyn TonTransport>,
    antispoof: Arc<JettonAntiSpoofVerifier>,
    matcher: Arc<InvoiceMatcher>,
    expiry: Arc<InvoiceExpirySweeper>,
}

impl PayInIndexer {
    pub fn new(
        config: PayInConfig,
        store: Arc<dyn Store>,
        transport: Arc<dyn TonTransport>,
    ) -> Self {
        let antispoof = Arc::new(JettonAntiSpoofVerifier::new(
            config.merchant_address,
            config.jettons.clone(),
            Arc::clone(&store),
            Arc::clone(&transport),
        ));
        let matcher = Arc::new(InvoiceMatcher::new(config.clone(), Arc::clone(&store)));
        let expiry = Arc::new(InvoiceExpirySweeper::new(
            Arc::clone(&store),
            config.default_webhook_url.clone(),
        ));
        Self {
            config,
            store,
            transport,
            antispoof,
            matcher,
            expiry,
        }
    }

    pub fn antispoof(&self) -> &JettonAntiSpoofVerifier {
        &self.antispoof
    }

    /// Executes one deterministic indexing + expiry pass.
    pub async fn poll_once(&self) -> Result<PollStats, PayInError> {
        let mut stats = PollStats::default();
        let cursor = self
            .store
            .get_indexer_cursor(&self.config.merchant_address)
            .await?;

        let after_lt = cursor.as_ref().map(|c| c.last_lt);
        let after_hash = cursor.as_ref().map(|c| c.last_tx_hash.as_str());

        let txs = self
            .transport
            .get_transactions_after(
                &self.config.merchant_address,
                after_lt,
                after_hash,
                self.config.fetch_limit,
            )
            .await?;
        stats.fetched_txs = txs.len();

        let mut latest_lt = after_lt.unwrap_or(0);
        let mut latest_hash = cursor.map(|c| c.last_tx_hash).unwrap_or_default();
        let mut latest_utime: Option<i64> = None;

        for tx in &txs {
            match parse_chain_transaction(tx, &self.antispoof).await? {
                ParseOutcome::Payment(payment) => {
                    match self.matcher.apply_payment(&payment).await? {
                        MatchResult::InvoiceUpdated { .. } => stats.payments_applied += 1,
                        MatchResult::DuplicateIgnored => stats.duplicates_ignored += 1,
                        MatchResult::UnmatchedRecorded => {}
                    }
                }
                ParseOutcome::RejectedSpoofedJetton { .. } => {
                    stats.spoofs_rejected += 1;
                }
                ParseOutcome::IgnoredBounced
                | ParseOutcome::IgnoredNoIncomingMsg
                | ParseOutcome::IgnoredZeroValue => {}
            }

            if tx.lt >= latest_lt {
                latest_lt = tx.lt;
                latest_hash = tx.tx_hash.clone();
                latest_utime = Some(tx.utime);
            }
        }

        if !txs.is_empty() {
            self.store
                .upsert_indexer_cursor(&IndexerCursor {
                    account_address: self.config.merchant_address,
                    last_lt: latest_lt,
                    last_tx_hash: latest_hash,
                    updated_at: Utc::now(),
                })
                .await?;
        }

        // Update Prometheus `tonpay_indexer_lag_seconds`
        let chain_time = self
            .transport
            .get_chain_time()
            .await
            .unwrap_or_else(|_| Utc::now().timestamp());
        let lag = latest_utime
            .map(|u| (chain_time - u).max(0))
            .unwrap_or(0);
        stats.lag_seconds = lag;
        metrics::gauge!("tonpay_indexer_lag_seconds").set(lag as f64);

        // Sweep overdue invoices
        let expired = self.expiry.sweep_at(Utc::now()).await?;
        stats.invoices_expired = expired.len();

        Ok(stats)
    }

    /// Background Pay-In indexing worker for `ton-payd serve`.
    pub async fn run_loop(
        self: Arc<Self>,
        mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), PayInError> {
        if let Err(e) = self.antispoof.warm_whitelisted_wallets().await {
            warn!(error = %e, "initial Jetton wallet cache warm-up failed; will retry on first transfer");
        }
        info!(
            merchant = %self.config.merchant_address.to_bounceable(),
            "PayInIndexer started (non-custodial)"
        );

        let interval = Duration::from_millis(self.config.poll_interval_ms.max(250));
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        info!("PayInIndexer shutting down");
                        break;
                    }
                }
                _ = tokio::time::sleep(interval) => {
                    if let Err(e) = self.poll_once().await {
                        warn!(error = %e, "PayInIndexer poll_once failed");
                    }
                }
            }
        }
        Ok(())
    }
}
