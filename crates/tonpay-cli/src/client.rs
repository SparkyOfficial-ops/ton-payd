use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde_json::Value;

/// Lightweight admin HTTP client used by `ton-payd status|batches|drain|webhooks` CLI subcommands.
pub struct AdminApiClient {
    base_url: String,
    api_key: String,
    http: Client,
}

impl AdminApiClient {
    pub fn new(base_url: String, api_key: String) -> Result<Self> {
        let http = Client::builder()
            .user_agent("ton-payd-cli/0.3")
            .build()
            .context("failed to construct HTTP client")?;
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            http,
        })
    }

    pub async fn get_json(&self, path: &str) -> Result<Value> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&self.api_key)
            .send()
            .await
            .with_context(|| format!("GET {url} failed"))?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            bail!("GET {url} failed with HTTP {status}: {text}");
        }
        Ok(serde_json::from_str(&text)?)
    }

    pub async fn post_json(&self, path: &str, body: Option<Value>) -> Result<Value> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self.http.post(&url).bearer_auth(&self.api_key);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req
            .send()
            .await
            .with_context(|| format!("POST {url} failed"))?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            bail!("POST {url} failed with HTTP {status}: {text}");
        }
        Ok(serde_json::from_str(&text)?)
    }
}
