use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use governor::clock::DefaultClock;
use governor::state::{InMemoryState, NotKeyed};
use governor::{Quota, RateLimiter};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};

use crate::boc::{deserialize_boc_base64, serialize_boc_base64};
use crate::cell::CellBuilder;
use crate::transport::{
    AccountState, AccountStatus, ChainIncomingMessage, ChainTransaction, SendBocResult,
    TonTransport,
};
use crate::TonError;

/// Configuration for a single Toncenter v2/v3 HTTP RPC endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToncenterEndpointConfig {
    pub name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    /// Token-bucket requests per second cap to prevent HTTP 429 storms.
    pub max_rps: u32,
    pub timeout_ms: u64,
}

impl ToncenterEndpointConfig {
    pub fn new(name: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: None,
            max_rps: 5,
            timeout_ms: 10_000,
        }
    }
}

/// Single rate-limited Toncenter HTTP v2/v3 client (uses `rustls-tls`, zero OpenSSL).
pub struct ToncenterClient {
    config: ToncenterEndpointConfig,
    http: Client,
    limiter: Arc<RateLimiter<NotKeyed, InMemoryState, DefaultClock>>,
}

impl ToncenterClient {
    pub fn new(config: ToncenterEndpointConfig) -> Result<Self, TonError> {
        let http = Client::builder()
            .timeout(Duration::from_millis(config.timeout_ms.max(500)))
            .user_agent("ton-payd/0.1")
            .build()
            .map_err(|e| TonError::Transport {
                provider: config.name.clone(),
                detail: e.to_string(),
            })?;
        let rps = NonZeroU32::new(config.max_rps.max(1)).expect("non-zero");
        let limiter = Arc::new(RateLimiter::direct(Quota::per_second(rps)));
        Ok(Self {
            config,
            http,
            limiter,
        })
    }

    pub fn name(&self) -> &str {
        &self.config.name
    }

    async fn wait_rate_limit(&self) {
        self.limiter.until_ready().await;
    }

    async fn post_json(&self, path: &str, body: Value) -> Result<Value, TonError> {
        self.wait_rate_limit().await;
        let url = format!("{}/{}", self.config.base_url, path.trim_start_matches('/'));
        let mut req = self.http.post(&url).json(&body);
        if let Some(key) = &self.config.api_key {
            req = req.header("X-API-Key", key);
        }
        let resp = req.send().await.map_err(|e| self.classify_reqwest_err(e))?;
        self.handle_response(resp).await
    }

    async fn get_json(&self, path: &str, query: &[(&str, String)]) -> Result<Value, TonError> {
        self.wait_rate_limit().await;
        let url = format!("{}/{}", self.config.base_url, path.trim_start_matches('/'));
        let mut req = self.http.get(&url).query(query);
        if let Some(key) = &self.config.api_key {
            req = req.header("X-API-Key", key);
        }
        let resp = req.send().await.map_err(|e| self.classify_reqwest_err(e))?;
        self.handle_response(resp).await
    }

    fn classify_reqwest_err(&self, err: reqwest::Error) -> TonError {
        metrics::counter!(
            "tonpay_rpc_errors_total",
            "provider" => self.config.name.clone(),
            "code" => if err.is_timeout() { "timeout" } else { "network" }
        )
        .increment(1);
        if err.is_timeout() {
            TonError::Timeout {
                provider: self.config.name.clone(),
                detail: err.to_string(),
            }
        } else {
            TonError::Transport {
                provider: self.config.name.clone(),
                detail: err.to_string(),
            }
        }
    }

    async fn handle_response(&self, resp: reqwest::Response) -> Result<Value, TonError> {
        let status = resp.status();
        if status.as_u16() == 429 {
            metrics::counter!(
                "tonpay_rpc_errors_total",
                "provider" => self.config.name.clone(),
                "code" => "429"
            )
            .increment(1);
            return Err(TonError::RateLimited {
                provider: self.config.name.clone(),
            });
        }
        if !status.is_success() {
            let code = status.as_u16();
            let text = resp.text().await.unwrap_or_default();
            metrics::counter!(
                "tonpay_rpc_errors_total",
                "provider" => self.config.name.clone(),
                "code" => code.to_string()
            )
            .increment(1);
            return Err(TonError::RpcError {
                code: i32::from(code),
                message: text,
            });
        }
        let val: Value = resp.json().await.map_err(|e| TonError::Transport {
            provider: self.config.name.clone(),
            detail: format!("invalid JSON response: {e}"),
        })?;
        if val.get("ok").and_then(Value::as_bool) == Some(false) {
            let code = val.get("code").and_then(Value::as_i64).unwrap_or(-1) as i32;
            let message = val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown Toncenter RPC error")
                .to_string();
            return Err(TonError::RpcError { code, message });
        }
        Ok(val)
    }

    async fn run_get_method(
        &self,
        address: &TonAddress,
        method: &str,
        stack: Value,
    ) -> Result<Value, TonError> {
        let payload = json!({
            "address": address.to_raw(),
            "method": method,
            "stack": stack,
        });
        let resp = self.post_json("runGetMethod", payload).await?;
        let result = resp.get("result").cloned().unwrap_or(resp);
        let exit_code = result.get("exit_code").and_then(Value::as_i64).unwrap_or(0);
        if exit_code != 0 {
            return Err(TonError::RpcError {
                code: exit_code as i32,
                message: format!("runGetMethod({method}) failed with TVM exit_code={exit_code}"),
            });
        }
        Ok(result)
    }
}

#[async_trait]
impl TonTransport for ToncenterClient {
    fn provider_name(&self) -> &str {
        &self.config.name
    }

    async fn get_chain_time(&self) -> Result<i64, TonError> {
        let resp = self.get_json("getMasterchainInfo", &[]).await?;
        let result = resp.get("result").unwrap_or(&resp);
        if let Some(ts) = result
            .pointer("/last/gen_utime")
            .or_else(|| result.get("utime"))
            .and_then(Value::as_i64)
        {
            return Ok(ts);
        }
        Ok(chrono::Utc::now().timestamp())
    }

    async fn get_account_state(&self, address: &TonAddress) -> Result<AccountState, TonError> {
        let resp = self
            .get_json("getAddressInformation", &[("address", address.to_raw())])
            .await?;
        let result = resp.get("result").unwrap_or(&resp);
        let balance_str = result
            .get("balance")
            .and_then(|v| {
                v.as_str()
                    .map(String::from)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .unwrap_or_else(|| "0".to_string());
        let balance: NanoAmount = balance_str.parse()?;
        let status = match result
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("uninitialized")
        {
            "active" => AccountStatus::Active,
            "frozen" => AccountStatus::Frozen,
            "nonexist" => AccountStatus::Nonexist,
            _ => AccountStatus::Uninit,
        };
        let last_lt = result
            .pointer("/last_transaction_id/lt")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| v.as_i64())
            })
            .unwrap_or(0);
        let last_tx_hash = result
            .pointer("/last_transaction_id/hash")
            .and_then(Value::as_str)
            .map(String::from);

        Ok(AccountState {
            address: *address,
            balance,
            status,
            last_lt,
            last_tx_hash,
        })
    }

    async fn send_boc(&self, boc_base64: &str) -> Result<SendBocResult, TonError> {
        let resp = self
            .post_json("sendBocReturnHash", json!({ "boc": boc_base64 }))
            .await?;
        let boc_hash = resp
            .pointer("/result/hash")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| {
                deserialize_boc_base64(boc_base64)
                    .map(|c| c.hash_hex())
                    .unwrap_or_default()
            });
        Ok(SendBocResult {
            boc_hash,
            provider: self.config.name.clone(),
        })
    }

    async fn is_highload_query_processed(
        &self,
        wallet_address: &TonAddress,
        query_id: QueryId23,
    ) -> Result<bool, TonError> {
        let stack = json!([
            ["num", format!("0x{:x}", query_id.to_raw())],
            ["num", "0x0"]
        ]);
        let res = self
            .run_get_method(wallet_address, "is_processed", stack)
            .await?;
        let val = parse_stack_num(&res, 0).ok_or_else(|| TonError::RpcError {
            code: -1,
            message: "is_processed returned empty stack".into(),
        })?;
        // TVM true is -1 (0xffffffff...) and false is 0
        Ok(val != 0)
    }

    async fn get_jetton_wallet_address(
        &self,
        jetton_master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<TonAddress, TonError> {
        let mut b = CellBuilder::new();
        b.store_address(Some(owner))?;
        let owner_slice_boc = serialize_boc_base64(&b.build());
        let stack = json!([["tvm.Slice", owner_slice_boc]]);
        let res = self
            .run_get_method(jetton_master, "get_wallet_address", stack)
            .await?;
        let boc = parse_stack_cell_boc(&res, 0).ok_or_else(|| TonError::RpcError {
            code: -1,
            message: "get_wallet_address returned no cell".into(),
        })?;
        let cell = deserialize_boc_base64(&boc)?;
        let mut reader = cell.reader();
        reader
            .load_address()?
            .ok_or_else(|| TonError::InvalidMessage("get_wallet_address returned addr_none".into()))
    }

    async fn get_jetton_balance(&self, jetton_wallet: &TonAddress) -> Result<NanoAmount, TonError> {
        let res = self
            .run_get_method(jetton_wallet, "get_wallet_data", json!([]))
            .await?;
        let bal = parse_stack_u128(&res, 0).ok_or_else(|| TonError::RpcError {
            code: -1,
            message: "get_wallet_data returned invalid balance".into(),
        })?;
        Ok(NanoAmount::new(bal))
    }

    async fn get_transactions_after(
        &self,
        address: &TonAddress,
        after_lt: Option<i64>,
        _after_hash: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChainTransaction>, TonError> {
        let resp = self
            .get_json(
                "getTransactions",
                &[
                    ("address", address.to_raw()),
                    ("limit", limit.to_string()),
                    ("archival", "false".to_string()),
                ],
            )
            .await?;
        let arr = resp
            .get("result")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut txs = Vec::new();
        for item in arr {
            let lt = item
                .pointer("/transaction_id/lt")
                .and_then(|v| {
                    v.as_str()
                        .and_then(|s| s.parse::<i64>().ok())
                        .or_else(|| v.as_i64())
                })
                .unwrap_or(0);
            if let Some(min_lt) = after_lt {
                if lt <= min_lt {
                    continue;
                }
            }
            let tx_hash = item
                .pointer("/transaction_id/hash")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let utime = item.get("utime").and_then(Value::as_i64).unwrap_or(0);

            let in_msg = item.get("in_msg").and_then(|im| {
                let dest_str = im.get("destination").and_then(Value::as_str)?;
                let destination = TonAddress::parse(dest_str).ok()?;
                let source = im
                    .get("source")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .and_then(|s| TonAddress::parse(s).ok());
                let val_str = im
                    .get("value")
                    .and_then(|v| {
                        v.as_str()
                            .map(String::from)
                            .or_else(|| v.as_u64().map(|n| n.to_string()))
                    })
                    .unwrap_or_else(|| "0".to_string());
                let value = val_str.parse::<NanoAmount>().unwrap_or(NanoAmount::ZERO);
                let msg_hash = im
                    .get("hash")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| format!("{tx_hash}:in"));
                let bounced = im.get("bounced").and_then(Value::as_bool).unwrap_or(false);
                let bounce = im.get("bounce").and_then(Value::as_bool).unwrap_or(false);
                let body_boc_base64 = im
                    .pointer("/msg_data/body")
                    .and_then(Value::as_str)
                    .map(String::from);
                let text_comment = im
                    .get("message")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from);

                Some(ChainIncomingMessage {
                    msg_hash,
                    source,
                    destination,
                    value,
                    bounced,
                    bounce,
                    body_boc_base64,
                    text_comment,
                })
            });

            txs.push(ChainTransaction {
                tx_hash,
                lt,
                utime,
                in_msg,
            });
        }
        txs.sort_by_key(|t| t.lt);
        Ok(txs)
    }
}

fn parse_stack_num(result: &Value, index: usize) -> Option<i128> {
    let entry = result.get("stack")?.as_array()?.get(index)?.as_array()?;
    let raw = entry.get(1)?.as_str()?;
    let trimmed = raw.trim();
    if let Some(neg) = trimmed.strip_prefix("-0x") {
        i128::from_str_radix(neg, 16).ok().map(|v| -v)
    } else if let Some(hex_s) = trimmed.strip_prefix("0x") {
        i128::from_str_radix(hex_s, 16).ok()
    } else {
        trimmed.parse::<i128>().ok()
    }
}

fn parse_stack_u128(result: &Value, index: usize) -> Option<u128> {
    let entry = result.get("stack")?.as_array()?.get(index)?.as_array()?;
    let raw = entry.get(1)?.as_str()?.trim();
    if let Some(hex_s) = raw.strip_prefix("0x") {
        u128::from_str_radix(hex_s, 16).ok()
    } else {
        raw.parse::<u128>().ok()
    }
}

fn parse_stack_cell_boc(result: &Value, index: usize) -> Option<String> {
    let entry = result.get("stack")?.as_array()?.get(index)?.as_array()?;
    let obj = entry.get(1)?;
    obj.get("bytes")
        .or_else(|| obj.pointer("/object/data/b64"))
        .and_then(Value::as_str)
        .map(String::from)
}
