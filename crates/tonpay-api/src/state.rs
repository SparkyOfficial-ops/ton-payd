use std::sync::Arc;

use metrics_exporter_prometheus::PrometheusHandle;
use tonpay_crypto::HashedApiKey;
use tonpay_payin::InvoiceService;
use tonpay_payout::HighloadGuardEngine;
use tonpay_store::Store;
use tonpay_ton::TonTransport;

/// Shared application state injected into Axum handlers.
#[derive(Clone)]
pub struct AppState {
    pub store: Arc<dyn Store>,
    pub transport: Arc<dyn TonTransport>,
    pub invoice_service: Option<Arc<InvoiceService>>,
    pub payout_engine: Option<Arc<HighloadGuardEngine>>,
    pub api_keys: Arc<Vec<HashedApiKey>>,
    pub prometheus: PrometheusHandle,
    pub enable_ui: bool,
}
