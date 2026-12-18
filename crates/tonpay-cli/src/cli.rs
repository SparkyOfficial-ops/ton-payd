use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// ton-payd — Open-source self-hosted TON Pay-In & Highload Wallet v3 Pay-Out daemon.
#[derive(Debug, Parser)]
#[command(name = "ton-payd", version, about, long_about = None)]
pub struct Cli {
    /// Path to TOML configuration file (overridable via TONPAY_* environment variables).
    #[arg(short, long, env = "TONPAY_CONFIG", default_value = "ton-payd.toml")]
    pub config: PathBuf,

    /// Emit structured JSON logs for Loki/Grafana.
    #[arg(long, env = "TONPAY_JSON_LOGS", default_value_t = false)]
    pub json_logs: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run the ton-payd daemon (REST API, Swagger /docs, /metrics, Pay-In indexer, Pay-Out engine, Webhook worker).
    Serve {
        /// Enable the embedded Web Admin Operations Console at /ui.
        #[arg(long, env = "TONPAY_ENABLE_UI")]
        enable_ui: Option<bool>,
    },

    /// Generate an encrypted Argon2id + AES-256-GCM keystore and starter ton-payd.toml config.
    Init {
        /// Output directory for keystore and config files.
        #[arg(short, long, default_value = ".")]
        output_dir: PathBuf,

        /// Passphrase encrypting the generated Highload v3 keystore (or via TONPAY_KEYSTORE_PASSPHRASE).
        #[arg(long, env = "TONPAY_KEYSTORE_PASSPHRASE")]
        passphrase: String,

        /// Highload v3 subwallet_id (default 0x10ad = 4269).
        #[arg(long, default_value_t = 4269)]
        subwallet_id: u32,

        /// Overwrite existing config/keystore files.
        #[arg(long, default_value_t = false)]
        force: bool,
    },

    /// Generate a standalone encrypted Highload Wallet v3 Ed25519 keystore.
    Keygen {
        /// Destination path for the encrypted keystore JSON file.
        #[arg(short, long, default_value = "wallet.keystore.json")]
        output: PathBuf,

        /// Passphrase for Argon2id + AES-256-GCM encryption.
        #[arg(long, env = "TONPAY_KEYSTORE_PASSPHRASE")]
        passphrase: String,

        /// Highload v3 subwallet_id (default 0x10ad = 4269).
        #[arg(long, default_value_t = 4269)]
        subwallet_id: u32,
    },

    /// Display live wallet balances, 23-bit query_id slot utilization, MANUAL_REVIEW count, and DLQ status.
    Status {
        /// Override daemon API base URL (e.g., http://127.0.0.1:8080).
        #[arg(long, env = "TONPAY_API_URL")]
        api_url: Option<String>,
        /// Admin Bearer API key.
        #[arg(long, env = "TONPAY_API_KEY")]
        api_key: Option<String>,
    },

    /// Inspect and resolve Highload Wallet v3 payout batches (including MANUAL_REVIEW).
    Batches {
        #[command(subcommand)]
        action: BatchAction,
    },

    /// Gracefully flush queued payouts and wait for active batches to finalize.
    Drain {
        #[arg(long, env = "TONPAY_API_URL")]
        api_url: Option<String>,
        #[arg(long, env = "TONPAY_API_KEY")]
        api_key: Option<String>,
    },

    /// Manage Dead Letter Queue (DLQ) webhooks.
    Webhooks {
        #[command(subcommand)]
        action: WebhookAction,
    },

    /// Validate a ton-payd.toml configuration file without starting the daemon.
    Validate,
}

#[derive(Debug, Subcommand)]
pub enum BatchAction {
    /// List payout batches (optionally filtered by state such as MANUAL_REVIEW).
    List {
        #[arg(long)]
        state: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: u32,
        #[arg(long, env = "TONPAY_API_URL")]
        api_url: Option<String>,
        #[arg(long, env = "TONPAY_API_KEY")]
        api_key: Option<String>,
    },
    /// Inspect a batch, its payout items, and live on-chain `is_processed(query_id)` state.
    Inspect {
        batch_id: String,
        #[arg(long, env = "TONPAY_API_URL")]
        api_url: Option<String>,
        #[arg(long, env = "TONPAY_API_KEY")]
        api_key: Option<String>,
    },
    /// Deliberately resolve a MANUAL_REVIEW batch (`mark_confirmed`, `safe_repack`, or `mark_failed`).
    Resolve {
        batch_id: String,
        #[arg(long)]
        resolution: String,
        #[arg(long)]
        note: String,
        #[arg(long, env = "TONPAY_API_URL")]
        api_url: Option<String>,
        #[arg(long, env = "TONPAY_API_KEY")]
        api_key: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum WebhookAction {
    /// Replay failed webhooks from the Dead Letter Queue (DLQ).
    Replay {
        /// Optional specific webhook IDs (replays all DLQ items if omitted).
        ids: Vec<String>,
        #[arg(long, env = "TONPAY_API_URL")]
        api_url: Option<String>,
        #[arg(long, env = "TONPAY_API_KEY")]
        api_key: Option<String>,
    },
    /// List webhooks currently sitting in the DLQ.
    Dlq {
        #[arg(long, default_value_t = 50)]
        limit: u32,
        #[arg(long, env = "TONPAY_API_URL")]
        api_url: Option<String>,
        #[arg(long, env = "TONPAY_API_KEY")]
        api_key: Option<String>,
    },
}
