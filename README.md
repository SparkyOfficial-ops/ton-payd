# ton-payd

**Open-source, self-hosted payment daemon for the TON ecosystem** — *"BTCPay Server + Highload Payout Guard for TON"* in a single static Rust binary (< 25 MB RAM, zero OpenSSL, zero JVM/Node/Python/C++ `tonlibjson`).

[![CI](https://github.com/SparkyOfficial-ops/ton-payd/actions/workflows/ci.yml/badge.svg)](https://github.com/SparkyOfficial-ops/ton-payd/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

## Why ton-payd?

Built for Telegram Mini Apps, crypto bots, exchanges, gaming platforms, AI agents, and merchants who want full sovereignty over TON & USDT payments without paying 1–3% gateway fees or re-implementing Highload Wallet v3 crash safety from scratch.

### 1. Non-Custodial Pay-In Engine (`tonpay-payin`)
- **Zero-trust by design**: Pay-In-only mode loads **zero** private keys — monitors merchant public address(es) only.
- **Native TON & TEP-74 Jettons (USDT, etc.)**: idempotent `POST /api/v1/invoices` returning `pay_address`, unique `tp_<ulid>` memo, `ton://transfer/...` deeplink, TonConnect v2 `sendTransaction` JSON, pure-Rust SVG QR, and built-in Hosted Checkout (`/pay/{invoice_id}`).
- **Strict Jetton Anti-Spoofing**: every TEP-74 `transfer_notification (0x7362d09c)` verifies `in_msg.source == expected_jetton_wallet(jetton_master, merchant_address)` and `!bounced` — completely closing fake-USDT spoofing attacks.
- **Crash-proof cursor indexing**: incremental `(lt, tx_hash)` cursor + `(tx_hash, msg_hash)` primary-key deduplication guarantees zero missed payments and zero double credits across downtime.
- **Full Invoice Lifecycle**: `PENDING → PARTIAL → PAID | OVERPAID | EXPIRED` with exact integer basis-point tolerance.

### 2. Highload Wallet v3 Pay-Out Guard (`tonpay-payout`)
- **Ironclad Double-Spend Protection**: state machine `PACKING → SIGNED → SENDING → SENT → CONFIRMED | EXPIRED_CHECKING → EXPIRED_SAFE_TO_REPACK | MANUAL_REVIEW`. Once a batch crosses the write-ahead `SENDING` barrier, it is **never** automatically repacked under a new `query_id` upon HTTP timeout, 429, or SIGKILL unless `chain_time > created_at + timeout + grace` AND on-chain `is_processed(query_id) == false`. Ambiguity escalates to `MANUAL_REVIEW` + Prometheus alert.
- **Safe 23-Bit `query_id` Allocator**: `shift ∈ [0..8191]` (13 bits), `bit_number ∈ [0..1022]` (bit `1023` strictly excluded), with durable cooldown `released_at + wallet_timeout + safety_margin`.
- **Recursive Batches (>254 Transfers)**: automatically chains internal self-calls (`op = 0xae42e5a4`) on the 254th action to pack 500–1,000+ payouts into a single external transaction.
- **Financial Policy Guard**: preflight TON gas + Jetton balance checks, per-tx/hourly/daily spend caps, `PENDING_APPROVAL` manual approval threshold, address allow/blocklists, and automatic `bounce = false` protection for uninitialized destinations.

### 3. Transactional Outbox Webhooks, Security & Observability
- **Transactional Outbox**: `invoice.*`, `payout.*`, and `batch.manual_review` events commit inside the same SQL transaction as state transitions; signed with `X-TonPay-Signature: t=<ts>,v1=<hmac_sha256>`, 10-step 24h exponential backoff, and DLQ replay.
- **Security-First Key Management**: Argon2id + AES-256-GCM encrypted keystore with `secrecy` + `zeroize` in memory, or isolated mTLS/HTTP `RemoteSigner` (HSM/KMS).
- **Storage & Split-Brain Guard**: zero-config **SQLite WAL** for single-node or **PostgreSQL** (`NUMERIC(39,0)` + `pg_advisory_lock` leader election) for HA Kubernetes.
- **API, UI & Telemetry**: Axum REST v1, OpenAPI 3.1 Swagger UI (`/docs`), scoped Bearer API keys (`invoices:*`, `payouts:*`, `admin`), Prometheus `/metrics`, built-in Hosted Checkout (`/pay/{id}`), and optional Admin Console (`/ui`).

## Quick Start

```bash
# 1. Build static binary
cargo build --release --bin ton-payd

# 2. Initialize encrypted Highload v3 keystore + starter config
export TONPAY_KEYSTORE_PASSPHRASE="choose-a-strong-passphrase"
./target/release/ton-payd init --output-dir ./data

# 3. Start daemon (Swagger UI: /docs, Admin Console: /ui, Metrics: /metrics)
./target/release/ton-payd --config ./data/ton-payd.toml serve --enable-ui=true
```

### Turnkey Docker Stack (Postgres + Prometheus + Grafana)

```bash
cd deploy
docker compose up -d --build
```

## CLI Commands

```bash
ton-payd init --output-dir ./data        # Generate Argon2id keystore & config
ton-payd keygen -o wallet.keystore.json  # Generate standalone encrypted keystore
ton-payd validate                        # Validate TOML + ENV configuration
ton-payd serve [--enable-ui=true]        # Run daemon
ton-payd status                          # Wallet balances, 23-bit slot ratio, lag, DLQ
ton-payd batches list [--state MANUAL_REVIEW]
ton-payd batches inspect <batch_id>
ton-payd batches resolve <batch_id> --resolution safe_repack --note "verified on-chain"
ton-payd drain                           # Graceful flush & finalize active batches
ton-payd webhooks replay [id...]         # Replay failed webhooks from DLQ
```

## Documentation

- [Architecture & Workspace Map](docs/ARCHITECTURE.md)
- [Highload Wallet v3 Double-Spend Invariants](docs/HIGHLOAD_V3_INVARIANTS.md)
- [TEP-74 Jetton Anti-Spoofing Deep Dive](docs/PAYIN_ANTISPOOF.md)
- [Security & Key Management](docs/SECURITY.md)
- [REST API Guide](docs/API_GUIDE.md)
- [Deployment & Kubernetes Leader Election](docs/DEPLOYMENT.md)
- [Prometheus Metrics & Alerting Runbook](docs/METRICS_AND_ALERTS.md)
- [TypeScript TMA Bot Example](examples/ts-tma-bot/README.md) & [Python aiogram 3 Example](examples/python-aiogram/README.md)

## Testing (Unit, Property & Deterministic Chaos)

```bash
cargo test --workspace
```

Covers 23-bit allocator `proptest` suites, crash-after-`sendBoc` recovery, HTTP 429 storms & post-expiry `MANUAL_REVIEW` escalation, 1,000-transfer recursive Highload v3 BoC signing, fake-USDT Jetton spoof attacks, duplicate API 409 conflicts, and full E2E Pay-In → Webhook → Pay-Out flows.

## License

MIT — see [LICENSE](LICENSE).
