use std::path::Path;

use anyhow::{Context, Result};
use serde_json::json;

use crate::cli::{BatchAction, WebhookAction};
use crate::client::AdminApiClient;
use crate::config::AppConfig;

fn resolve_client(
    config_path: &Path,
    api_url_opt: Option<String>,
    api_key_opt: Option<String>,
) -> Result<AdminApiClient> {
    let cfg = AppConfig::load(config_path).ok();
    let url = api_url_opt
        .or_else(|| cfg.as_ref().map(|c| c.server.public_base_url.clone()))
        .unwrap_or_else(|| "http://127.0.0.1:8080".to_string());
    let key = api_key_opt
        .or_else(|| {
            cfg.as_ref()
                .and_then(|c| c.api_keys.first())
                .map(|k| k.key.clone())
        })
        .context("missing --api-key / TONPAY_API_KEY")?;
    AdminApiClient::new(url, key)
}

pub async fn run_status(
    config_path: &Path,
    api_url: Option<String>,
    api_key: Option<String>,
) -> Result<()> {
    let client = resolve_client(config_path, api_url, api_key)?;
    let val = client.get_json("/api/v1/status").await?;
    println!("{}", serde_json::to_string_pretty(&val)?);
    Ok(())
}

pub async fn run_drain(
    config_path: &Path,
    api_url: Option<String>,
    api_key: Option<String>,
) -> Result<()> {
    let client = resolve_client(config_path, api_url, api_key)?;
    let val = client.post_json("/api/v1/batches/drain", None).await?;
    println!("{}", serde_json::to_string_pretty(&val)?);
    Ok(())
}

pub async fn run_batches(config_path: &Path, action: BatchAction) -> Result<()> {
    match action {
        BatchAction::List {
            state,
            limit,
            api_url,
            api_key,
        } => {
            let client = resolve_client(config_path, api_url, api_key)?;
            let mut path = format!("/api/v1/batches?limit={limit}");
            if let Some(st) = state {
                path.push_str(&format!("&state={st}"));
            }
            let val = client.get_json(&path).await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        BatchAction::Inspect {
            batch_id,
            api_url,
            api_key,
        } => {
            let client = resolve_client(config_path, api_url, api_key)?;
            let val = client
                .get_json(&format!("/api/v1/batches/{batch_id}"))
                .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        BatchAction::Resolve {
            batch_id,
            resolution,
            note,
            api_url,
            api_key,
        } => {
            let client = resolve_client(config_path, api_url, api_key)?;
            let val = client
                .post_json(
                    &format!("/api/v1/batches/{batch_id}/resolve"),
                    Some(json!({ "resolution": resolution, "note": note })),
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
    }
    Ok(())
}

pub async fn run_webhooks(config_path: &Path, action: WebhookAction) -> Result<()> {
    match action {
        WebhookAction::Dlq {
            limit,
            api_url,
            api_key,
        } => {
            let client = resolve_client(config_path, api_url, api_key)?;
            let val = client
                .get_json(&format!("/api/v1/webhooks/dlq?limit={limit}"))
                .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        WebhookAction::Replay {
            ids,
            api_url,
            api_key,
        } => {
            let client = resolve_client(config_path, api_url, api_key)?;
            let body = if ids.is_empty() {
                json!({})
            } else {
                json!({ "ids": ids })
            };
            let val = client
                .post_json("/api/v1/webhooks/replay", Some(body))
                .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
    }
    Ok(())
}
