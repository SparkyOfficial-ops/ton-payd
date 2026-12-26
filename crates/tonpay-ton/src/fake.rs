use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};

use crate::boc::deserialize_boc_base64;
use crate::transport::{
    AccountState, AccountStatus, ChainTransaction, SendBocResult, TonTransport,
};
use crate::TonError;

/// Scripted fault injected into `FakeTonTransport::send_boc` for deterministic chaos testing.
#[derive(Debug, Clone)]
pub enum SendFault {
    /// Rejects with HTTP 429 WITHOUT executing on-chain.
    RateLimited429,
    /// Executes the BoC on-chain (marks `query_id` processed!), then returns an HTTP timeout
    /// simulating a network drop or process crash right after the node accepted the BoC!
    AcceptOnChainThenTimeout,
    /// Returns an HTTP timeout WITHOUT executing on-chain.
    DropBeforeChainTimeout,
    /// Returns a hard RPC transport error WITHOUT executing on-chain.
    TransportError(String),
}

#[derive(Debug, Clone)]
pub struct RecordedSend {
    pub boc_base64: String,
    pub boc_hash: String,
    pub query_id: Option<QueryId23>,
    pub executed_on_chain: bool,
}

#[derive(Debug, Default)]
struct FakeState {
    chain_time: i64,
    accounts: HashMap<TonAddress, AccountState>,
    jetton_wallets: HashMap<(TonAddress, TonAddress), TonAddress>,
    jetton_balances: HashMap<TonAddress, NanoAmount>,
    processed_queries: HashSet<(TonAddress, u32)>,
    transactions: HashMap<TonAddress, Vec<ChainTransaction>>,
    send_faults: VecDeque<SendFault>,
    is_processed_faults: VecDeque<TonError>,
    recorded_sends: Vec<RecordedSend>,
    auto_confirm_sends: bool,
}

/// Deterministic in-memory TON blockchain simulator for unit, integration, and chaos tests.
#[derive(Debug, Clone)]
pub struct FakeTonTransport {
    state: Arc<Mutex<FakeState>>,
}

impl FakeTonTransport {
    pub fn new(initial_chain_time: i64) -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState {
                chain_time: initial_chain_time,
                auto_confirm_sends: true,
                ..Default::default()
            })),
        }
    }

    pub fn set_chain_time(&self, ts: i64) {
        self.state.lock().unwrap().chain_time = ts;
    }

    pub fn advance_time(&self, delta_sec: i64) -> i64 {
        let mut st = self.state.lock().unwrap();
        st.chain_time += delta_sec;
        st.chain_time
    }

    pub fn set_auto_confirm_sends(&self, enabled: bool) {
        self.state.lock().unwrap().auto_confirm_sends = enabled;
    }

    pub fn set_account(&self, address: TonAddress, balance: NanoAmount, status: AccountStatus) {
        self.state.lock().unwrap().accounts.insert(
            address,
            AccountState {
                address,
                balance,
                status,
                last_lt: 0,
                last_tx_hash: None,
            },
        );
    }

    /// Registers a deterministic or explicit Jetton Wallet address for `(master, owner)`.
    pub fn set_jetton_wallet(
        &self,
        master: TonAddress,
        owner: TonAddress,
        wallet: TonAddress,
        balance: NanoAmount,
    ) {
        let mut st = self.state.lock().unwrap();
        st.jetton_wallets.insert((master, owner), wallet);
        st.jetton_balances.insert(wallet, balance);
    }

    pub fn mark_query_processed(&self, wallet: TonAddress, query_id: QueryId23) {
        self.state
            .lock()
            .unwrap()
            .processed_queries
            .insert((wallet, query_id.to_raw()));
    }

    pub fn push_send_fault(&self, fault: SendFault) {
        self.state.lock().unwrap().send_faults.push_back(fault);
    }

    pub fn push_is_processed_fault(&self, err: TonError) {
        self.state
            .lock()
            .unwrap()
            .is_processed_faults
            .push_back(err);
    }

    pub fn push_transaction(&self, account: TonAddress, tx: ChainTransaction) {
        let mut st = self.state.lock().unwrap();
        let entry = st.transactions.entry(account).or_default();
        entry.push(tx);
        entry.sort_by_key(|t| t.lt);
    }

    pub fn recorded_sends(&self) -> Vec<RecordedSend> {
        self.state.lock().unwrap().recorded_sends.clone()
    }

    pub fn deterministic_jetton_wallet(master: &TonAddress, owner: &TonAddress) -> TonAddress {
        let mut h = Sha256::new();
        h.update(b"tonpay:fake_jetton_wallet:");
        h.update(master.to_raw().as_bytes());
        h.update(b":");
        h.update(owner.to_raw().as_bytes());
        let digest = h.finalize();
        let mut hash = [0u8; 32];
        hash.copy_from_slice(&digest);
        TonAddress::new(0, hash)
    }
}

/// Extracts `(dest_wallet, query_id)` from a signed Highload v3 external-in BoC if structured as expected.
fn extract_highload_dest_and_query_id(boc_b64: &str) -> Option<(TonAddress, QueryId23)> {
    let root = deserialize_boc_base64(boc_b64).ok()?;
    let mut r = root.reader();
    let tag = r.load_uint(2).ok()?;
    if tag != 0b10 {
        return None;
    }
    let _src = r.load_address().ok()?;
    let dest = r.load_address().ok()??;
    // External body is stored as the last ref: 512-bit signature + ref(signing_message)
    let body = root.refs().last()?;
    let inner = body.refs().first()?;
    let mut ir = inner.reader();
    let _subwallet_id = ir.load_uint(32).ok()?;
    let _send_mode = ir.load_uint(8).ok()?;
    let shift = ir.load_uint(13).ok()? as u16;
    let bit_number = ir.load_uint(10).ok()? as u16;
    let qid = QueryId23::new(shift, bit_number).ok()?;
    Some((dest, qid))
}

#[async_trait]
impl TonTransport for FakeTonTransport {
    fn provider_name(&self) -> &str {
        "fake-ton-transport"
    }

    async fn get_chain_time(&self) -> Result<i64, TonError> {
        Ok(self.state.lock().unwrap().chain_time)
    }

    async fn get_account_state(&self, address: &TonAddress) -> Result<AccountState, TonError> {
        let st = self.state.lock().unwrap();
        Ok(st.accounts.get(address).cloned().unwrap_or(AccountState {
            address: *address,
            balance: NanoAmount::ZERO,
            status: AccountStatus::Uninit,
            last_lt: 0,
            last_tx_hash: None,
        }))
    }

    async fn send_boc(&self, boc_base64: &str) -> Result<SendBocResult, TonError> {
        let root = deserialize_boc_base64(boc_base64)?;
        let boc_hash = root.hash_hex();
        let parsed_hl = extract_highload_dest_and_query_id(boc_base64);

        let mut st = self.state.lock().unwrap();
        if let Some(fault) = st.send_faults.pop_front() {
            match fault {
                SendFault::RateLimited429 => {
                    st.recorded_sends.push(RecordedSend {
                        boc_base64: boc_base64.to_string(),
                        boc_hash,
                        query_id: parsed_hl.map(|(_, q)| q),
                        executed_on_chain: false,
                    });
                    return Err(TonError::RateLimited {
                        provider: "fake-ton-transport".into(),
                    });
                }
                SendFault::DropBeforeChainTimeout => {
                    st.recorded_sends.push(RecordedSend {
                        boc_base64: boc_base64.to_string(),
                        boc_hash,
                        query_id: parsed_hl.map(|(_, q)| q),
                        executed_on_chain: false,
                    });
                    return Err(TonError::Timeout {
                        provider: "fake-ton-transport".into(),
                        detail: "simulated drop before chain receipt".into(),
                    });
                }
                SendFault::AcceptOnChainThenTimeout => {
                    if let Some((dest, qid)) = parsed_hl {
                        st.processed_queries.insert((dest, qid.to_raw()));
                    }
                    st.recorded_sends.push(RecordedSend {
                        boc_base64: boc_base64.to_string(),
                        boc_hash,
                        query_id: parsed_hl.map(|(_, q)| q),
                        executed_on_chain: true,
                    });
                    return Err(TonError::Timeout {
                        provider: "fake-ton-transport".into(),
                        detail: "simulated HTTP timeout AFTER chain accepted BoC".into(),
                    });
                }
                SendFault::TransportError(msg) => {
                    st.recorded_sends.push(RecordedSend {
                        boc_base64: boc_base64.to_string(),
                        boc_hash,
                        query_id: parsed_hl.map(|(_, q)| q),
                        executed_on_chain: false,
                    });
                    return Err(TonError::Transport {
                        provider: "fake-ton-transport".into(),
                        detail: msg,
                    });
                }
            }
        }

        let executed = st.auto_confirm_sends;
        if executed {
            if let Some((dest, qid)) = parsed_hl {
                st.processed_queries.insert((dest, qid.to_raw()));
            }
        }
        st.recorded_sends.push(RecordedSend {
            boc_base64: boc_base64.to_string(),
            boc_hash: boc_hash.clone(),
            query_id: parsed_hl.map(|(_, q)| q),
            executed_on_chain: executed,
        });

        Ok(SendBocResult {
            boc_hash,
            provider: "fake-ton-transport".into(),
        })
    }

    async fn is_highload_query_processed(
        &self,
        wallet_address: &TonAddress,
        query_id: QueryId23,
    ) -> Result<bool, TonError> {
        let mut st = self.state.lock().unwrap();
        if let Some(err) = st.is_processed_faults.pop_front() {
            return Err(err);
        }
        Ok(st
            .processed_queries
            .contains(&(*wallet_address, query_id.to_raw())))
    }

    async fn get_jetton_wallet_address(
        &self,
        jetton_master: &TonAddress,
        owner: &TonAddress,
    ) -> Result<TonAddress, TonError> {
        let st = self.state.lock().unwrap();
        if let Some(&addr) = st.jetton_wallets.get(&(*jetton_master, *owner)) {
            return Ok(addr);
        }
        Ok(Self::deterministic_jetton_wallet(jetton_master, owner))
    }

    async fn get_jetton_balance(&self, jetton_wallet: &TonAddress) -> Result<NanoAmount, TonError> {
        let st = self.state.lock().unwrap();
        Ok(st
            .jetton_balances
            .get(jetton_wallet)
            .copied()
            .unwrap_or(NanoAmount::ZERO))
    }

    async fn get_transactions_after(
        &self,
        address: &TonAddress,
        after_lt: Option<i64>,
        _after_hash: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChainTransaction>, TonError> {
        let st = self.state.lock().unwrap();
        let txs = st
            .transactions
            .get(address)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|tx| match after_lt {
                Some(lt) => tx.lt > lt,
                None => true,
            })
            .take(limit)
            .collect();
        Ok(txs)
    }
}
