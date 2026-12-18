use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use figment::providers::{Env, Format, Serialized, Toml};
use figment::Figment;
use serde::{Deserialize, Serialize};
use tonpay_crypto::{ApiScope, HashedApiKey, RemoteSignerConfig};
use tonpay_domain::{JettonConfig, NanoAmount, TonAddress};
use tonpay_payin::PayInConfig;
use tonpay_payout::{PayoutConfig, PolicyConfig};
use tonpay_ton::{AdnlLiteserverEndpoint, ToncenterEndpointConfig};
use tonpay_webhook::WebhookConfig;

/// Top-level `ton-payd` configuration loaded via `figment` from TOML + `TONPAY_*` env vars.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub transport: TransportConfig,
    #[serde(default)]
    pub payin: Option<PayInSection>,
    #[serde(default)]
    pub payout: Option<PayoutSection>,
    pub webhook: WebhookSection,
    #[serde(default)]
    pub api_keys: Vec<ApiKeyConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub public_base_url: String,
    #[serde(default)]
    pub enable_ui: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseConfig {
    pub url: String,
    #[serde(default = "default_pg_pool")]
    pub max_connections: u32,
}

fn default_pg_pool() -> u32 {
    16
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransportConfig {
    #[serde(default)]
    pub toncenter_endpoints: Vec<ToncenterEndpointConfig>,
    #[serde(default)]
    pub adnl_liteservers: Vec<AdnlLiteserverEndpoint>,
    #[serde(default = "default_failover_threshold")]
    pub failover_threshold: u32,
    #[serde(default = "default_failover_cooldown_sec")]
    pub failover_cooldown_sec: u64,
}

fn default_failover_threshold() -> u32 {
    3
}

fn default_failover_cooldown_sec() -> u64 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayInSection {
    pub merchant_address: String,
    #[serde(default = "default_memo_prefix")]
    pub memo_prefix: String,
    #[serde(default = "default_ttl_sec")]
    pub default_ttl_sec: u64,
    #[serde(default)]
    pub amount_tolerance_bps: u32,
    #[serde(default = "default_poll_ms")]
    pub poll_interval_ms: u64,
    #[serde(default = "default_fetch_limit")]
    pub fetch_limit: usize,
    pub default_webhook_url: Option<String>,
    #[serde(default)]
    pub jettons: Vec<JettonEntry>,
}

fn default_memo_prefix() -> String {
    "tp_".into()
}
fn default_ttl_sec() -> u64 {
    1800
}
fn default_poll_ms() -> u64 {
    2000
}
fn default_fetch_limit() -> usize {
    50
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JettonEntry {
    pub symbol: String,
    pub master: String,
    pub decimals: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoutSection {
    pub wallet_address: String,
    #[serde(default = "default_subwallet_id")]
    pub subwallet_id: u32,
    #[serde(default = "default_timeout_sec")]
    pub wallet_timeout_sec: u32,
    #[serde(default = "default_safety_margin_sec")]
    pub slot_safety_margin_sec: u32,
    #[serde(default = "default_max_batch_size")]
    pub max_batch_size: usize,
    #[serde(default = "default_max_wait_ms")]
    pub max_wait_ms: u64,
    #[serde(default = "default_poll_ms")]
    pub poll_interval_ms: u64,
    #[serde(default = "default_gas_reserve")]
    pub gas_reserve_nano: String,
    pub default_webhook_url: Option<String>,
    /// Local Argon2id + AES-256-GCM keystore path (mutually exclusive with `remote_signer`).
    pub keystore_path: Option<PathBuf>,
    /// Environment variable holding the keystore passphrase (defaults to `TONPAY_KEYSTORE_PASSPHRASE`).
    #[serde(default = "default_passphrase_env")]
    pub keystore_passphrase_env: String,
    /// Optional isolated mTLS/HTTP remote signer configuration.
    pub remote_signer: Option<RemoteSignerConfig>,
    #[serde(default)]
    pub policy: PolicyConfig,
}

fn default_subwallet_id() -> u32 {
    0x10ad
}
fn default_timeout_sec() -> u32 {
    300
}
fn default_safety_margin_sec() -> u32 {
    60
}
fn default_max_batch_size() -> usize {
    254
}
fn default_max_wait_ms() -> u64 {
    2000
}
fn default_gas_reserve() -> String {
    "100000000".into()
}
fn default_passphrase_env() -> String {
    "TONPAY_KEYSTORE_PASSPHRASE".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookSection {
    pub hmac_secret: String,
    #[serde(default = "default_max_attempts")]
    pub max_attempts: u32,
    #[serde(default = "default_wh_poll_ms")]
    pub poll_interval_ms: u64,
    #[serde(default = "default_wh_timeout_ms")]
    pub request_timeout_ms: u64,
}

fn default_max_attempts() -> u32 {
    10
}
fn default_wh_poll_ms() -> u64 {
    1000
}
fn default_wh_timeout_ms() -> u64 {
    8000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyConfig {
    pub name: String,
    /// Plaintext key (dev/convenience) OR `sha256:<64hex>` for hashed secrets.
    pub key: String,
    pub scopes: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server: ServerConfig {
                bind_addr: "127.0.0.1:8080".into(),
                public_base_url: "http://127.0.0.1:8080".into(),
                enable_ui: false,
            },
            database: DatabaseConfig {
                url: "sqlite://ton-payd.db".into(),
                max_connections: 16,
            },
            transport: TransportConfig {
                toncenter_endpoints: vec![ToncenterEndpointConfig::new(
                    "toncenter-mainnet",
                    "https://toncenter.com/api/v2",
                )],
                adnl_liteservers: Vec::new(),
                failover_threshold: 3,
                failover_cooldown_sec: 30,
            },
            payin: None,
            payout: None,
            webhook: WebhookSection {
                hmac_secret: "change-me-webhook-secret".into(),
                max_attempts: 10,
                poll_interval_ms: 1000,
                request_timeout_ms: 8000,
            },
            api_keys: Vec::new(),
        }
    }
}

impl AppConfig {
    /// Loads configuration from defaults -> TOML file (if present) -> `TONPAY_*` env variables
    /// (nested fields separated by `__`, e.g., `TONPAY_DATABASE__URL`).
    pub fn load(path: &Path) -> Result<Self> {
        let mut figment = Figment::from(Serialized::defaults(AppConfig::default()));
        if path.exists() {
            figment = figment.merge(Toml::file(path));
        }
        figment = figment.merge(Env::prefixed("TONPAY_").split("__"));
        let cfg: AppConfig = figment
            .extract()
            .with_context(|| format!("failed to parse config from {}", path.display()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        if self.transport.toncenter_endpoints.is_empty() && self.transport.adnl_liteservers.is_empty() {
            bail!("at least one Toncenter endpoint or ADNL liteserver must be configured");
        }
        if let Some(payin) = &self.payin {
            TonAddress::parse(&payin.merchant_address)
                .context("invalid payin.merchant_address")?;
            for j in &payin.jettons {
                TonAddress::parse(&j.master)
                    .with_context(|| format!("invalid jetton master address for {}", j.symbol))?;
            }
        }
        if let Some(payout) = &self.payout {
            TonAddress::parse(&payout.wallet_address)
                .context("invalid payout.wallet_address")?;
            if payout.keystore_path.is_none() && payout.remote_signer.is_none() {
                bail!("payout section requires either keystore_path or remote_signer");
            }
        }
        Ok(())
    }

    pub fn build_api_keys(&self) -> Result<Vec<HashedApiKey>> {
        let mut out = Vec::with_capacity(self.api_keys.len());
        for entry in &self.api_keys {
            let mut scopes = Vec::new();
            for s in &entry.scopes {
                let parsed = ApiScope::parse(s)
                    .with_context(|| format!("invalid API scope '{s}' on key '{}'", entry.name))?;
                scopes.push(parsed);
            }
            let hashed = if let Some(hex_digest) = entry.key.strip_prefix("sha256:") {
                HashedApiKey::from_sha256_hex(&entry.name, hex_digest, scopes)
                    .with_context(|| format!("invalid sha256 digest on key '{}'", entry.name))?
            } else {
                HashedApiKey::from_plaintext(&entry.name, &entry.key, scopes)
            };
            out.push(hashed);
        }
        Ok(out)
    }

    pub fn to_payin_config(&self) -> Result<Option<PayInConfig>> {
        let Some(sec) = &self.payin else {
            return Ok(None);
        };
        let merchant = TonAddress::parse(&sec.merchant_address)?;
        let mut jettons = Vec::with_capacity(sec.jettons.len());
        for j in &sec.jettons {
            jettons.push(JettonConfig {
                symbol: j.symbol.clone(),
                master: TonAddress::parse(&j.master)?,
                decimals: j.decimals,
            });
        }
        let mut cfg = PayInConfig::new(merchant);
        cfg.public_base_url = self.server.public_base_url.clone();
        cfg.memo_prefix = sec.memo_prefix.clone();
        cfg.default_ttl_sec = sec.default_ttl_sec;
        cfg.amount_tolerance_bps = sec.amount_tolerance_bps;
        cfg.poll_interval_ms = sec.poll_interval_ms;
        cfg.fetch_limit = sec.fetch_limit;
        cfg.default_webhook_url = sec.default_webhook_url.clone();
        cfg.jettons = jettons;
        Ok(Some(cfg))
    }

    pub fn to_payout_config(&self) -> Result<Option<PayoutConfig>> {
        let Some(sec) = &self.payout else {
            return Ok(None);
        };
        let wallet = TonAddress::parse(&sec.wallet_address)?;
        let mut cfg = PayoutConfig::new(wallet);
        cfg.subwallet_id = sec.subwallet_id;
        cfg.wallet_timeout_sec = sec.wallet_timeout_sec;
        cfg.slot_safety_margin_sec = sec.slot_safety_margin_sec;
        cfg.max_batch_size = sec.max_batch_size;
        cfg.max_wait_ms = sec.max_wait_ms;
        cfg.poll_interval_ms = sec.poll_interval_ms;
        cfg.gas_reserve_nano = sec.gas_reserve_nano.parse::<NanoAmount>()?;
        cfg.default_webhook_url = sec.default_webhook_url.clone();
        cfg.policy = sec.policy.clone();
        Ok(Some(cfg))
    }

    pub fn to_webhook_config(&self) -> WebhookConfig {
        let mut cfg = WebhookConfig::new(&self.webhook.hmac_secret);
        cfg.max_attempts = self.webhook.max_attempts;
        cfg.poll_interval_ms = self.webhook.poll_interval_ms;
        cfg.request_timeout_ms = self.webhook.request_timeout_ms;
        cfg
    }
}
