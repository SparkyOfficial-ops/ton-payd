use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tonpay_api::{build_router, init_prometheus_recorder, AppState};
use tonpay_crypto::{EncryptedKeystore, PayoutSigner, RemoteSigner};
use tonpay_payin::{InvoiceService, PayInIndexer};
use tonpay_payout::HighloadGuardEngine;
use tonpay_store::open_store;
use tonpay_ton::{AdnlLiteClientTransport, FailoverTonTransport, TonTransport, ToncenterPool};
use tonpay_webhook::WebhookWorker;
use tracing::{error, info};

use crate::config::AppConfig;

pub async fn run_serve(cfg: AppConfig, enable_ui_override: Option<bool>) -> Result<()> {
    let store = open_store(&cfg.database.url, cfg.database.max_connections)
        .await
        .context("failed to initialize database store")?;
    info!(
        backend = store.backend_name(),
        "database connected and migrated"
    );

    // Build multi-provider failover TON transport (optional ADNL LiteServers + Toncenter HTTP pool)
    let mut providers: Vec<Arc<dyn TonTransport>> = Vec::new();
    for adnl in &cfg.transport.adnl_liteservers {
        providers.push(Arc::new(AdnlLiteClientTransport::new(adnl.clone())));
    }
    if !cfg.transport.toncenter_endpoints.is_empty() {
        let pool = ToncenterPool::from_configs(cfg.transport.toncenter_endpoints.clone())?;
        providers.push(Arc::new(pool));
    }
    let transport: Arc<dyn TonTransport> = Arc::new(FailoverTonTransport::new(
        providers,
        cfg.transport.failover_threshold,
        Duration::from_secs(cfg.transport.failover_cooldown_sec),
    )?);

    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    // Optional Pay-In module (Zero-Trust: requires NO private keys)
    let mut invoice_service = None;
    let mut worker_handles = Vec::new();
    if let Some(payin_cfg) = cfg.to_payin_config()? {
        let svc = Arc::new(InvoiceService::new(payin_cfg.clone(), Arc::clone(&store)));
        let indexer = Arc::new(PayInIndexer::new(
            payin_cfg,
            Arc::clone(&store),
            Arc::clone(&transport),
        ));
        invoice_service = Some(svc);
        let rx = shutdown_rx.clone();
        worker_handles.push(tokio::spawn(async move {
            if let Err(e) = indexer.run_loop(rx).await {
                error!(error = %e, "PayInIndexer terminated with error");
            }
        }));
    }

    // Optional Pay-Out Highload v3 Guard module (only loads signer if `[payout]` is configured)
    let mut payout_engine = None;
    if let (Some(payout_sec), Some(payout_cfg)) = (&cfg.payout, cfg.to_payout_config()?) {
        let signer: Arc<dyn PayoutSigner> = if let Some(remote_cfg) = &payout_sec.remote_signer {
            info!(endpoint = %remote_cfg.endpoint_url, "initializing RemoteSigner (HSM/mTLS)");
            Arc::new(RemoteSigner::new(remote_cfg.clone())?)
        } else {
            let ks_path = payout_sec
                .keystore_path
                .as_ref()
                .context("payout.keystore_path missing")?;
            let passphrase =
                std::env::var(&payout_sec.keystore_passphrase_env).with_context(|| {
                    format!(
                        "missing keystore passphrase env var '{}'",
                        payout_sec.keystore_passphrase_env
                    )
                })?;
            let ks = EncryptedKeystore::load_from_path(ks_path)
                .with_context(|| format!("failed to load keystore {}", ks_path.display()))?;
            let in_mem = ks
                .decrypt_signer(&passphrase)
                .context("failed to decrypt wallet keystore")?;
            info!(
                public_key = %ks.public_key_hex,
                "decrypted local Argon2id+AES-256-GCM Highload v3 keystore"
            );
            Arc::new(in_mem)
        };

        let engine = Arc::new(HighloadGuardEngine::new(
            payout_cfg,
            Arc::clone(&store),
            Arc::clone(&transport),
            signer,
        ));
        payout_engine = Some(Arc::clone(&engine));
        let rx = shutdown_rx.clone();
        worker_handles.push(tokio::spawn(async move {
            if let Err(e) = engine.run_loop(rx).await {
                error!(error = %e, "HighloadGuardEngine terminated with error");
            }
        }));
    } else {
        info!("Pay-Out module disabled — running in zero-trust Pay-In-only mode (no private keys in RAM)");
    }

    // Transactional Outbox Webhook worker
    let webhook_worker = Arc::new(WebhookWorker::new(
        cfg.to_webhook_config(),
        Arc::clone(&store),
    )?);
    let wh_rx = shutdown_rx.clone();
    worker_handles.push(tokio::spawn(async move {
        if let Err(e) = webhook_worker.run_loop(wh_rx).await {
            error!(error = %e, "WebhookWorker terminated with error");
        }
    }));

    let api_keys = Arc::new(cfg.build_api_keys()?);
    let enable_ui = enable_ui_override.unwrap_or(cfg.server.enable_ui);
    let state = AppState {
        store,
        transport,
        invoice_service,
        payout_engine,
        api_keys,
        prometheus: init_prometheus_recorder(),
        enable_ui,
    };

    let router = build_router(state);
    let listener = TcpListener::bind(&cfg.server.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", cfg.server.bind_addr))?;

    info!(
        bind_addr = %cfg.server.bind_addr,
        swagger = format!("http://{}/docs", cfg.server.bind_addr),
        metrics = format!("http://{}/metrics", cfg.server.bind_addr),
        ui_enabled = enable_ui,
        "ton-payd HTTP server listening"
    );

    let shutdown_signal = async move {
        let _ = tokio::signal::ctrl_c().await;
        info!("received Ctrl-C / SIGINT; initiating graceful drain and shutdown");
        let _ = shutdown_tx.send(true);
    };

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal)
        .await?;

    for h in worker_handles {
        let _ = h.await;
    }
    info!("ton-payd exited cleanly");
    Ok(())
}
