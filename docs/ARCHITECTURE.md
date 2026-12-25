# ton-payd Architecture

`ton-payd` is organized as a 9-crate Rust workspace compiling into a single static binary (< 25 MB RAM at steady state, zero OpenSSL, zero C++ `tonlibjson`).

## Workspace Layout

```text
ton-payd/
├── migrations/
│   ├── sqlite/         # SQLite WAL schema
│   └── postgres/       # PostgreSQL NUMERIC(39,0) schema
├── crates/
│   ├── tonpay-domain   # NanoAmount (u128), TonAddress, Asset, QueryId23, state machines
│   ├── tonpay-crypto   # PayoutSigner, Argon2id+AES-GCM keystore, RemoteSigner, HMAC, API scopes
│   ├── tonpay-ton      # Pure-Rust TVM Cell/BoC, Highload v3 (+recursive >254), TEP-74, Toncenter/ADNL/Fake
│   ├── tonpay-store    # Store trait + SqliteStore (WAL) & PostgresStore (pg_advisory_lock)
│   ├── tonpay-payout   # HighloadGuardEngine, 23-bit allocator, AdaptiveBatcher, PolicyGuard, crash recovery
│   ├── tonpay-payin    # Cursor-based indexer, Jetton anti-spoofing, invoice matcher, HD deposit addresses
│   ├── tonpay-webhook  # Transactional Outbox worker, HMAC-SHA256 delivery, 24h backoff, DLQ replay
│   ├── tonpay-api      # Axum REST v1, Swagger UI (/docs), Prometheus /metrics, embedded /pay & /ui
│   └── tonpay-cli      # Final binary `ton-payd` (serve, init, keygen, status, batches, drain, webhooks)
├── web/                # Embedded Hosted Checkout & Admin Console (rust-embed)
├── deploy/             # Distroless Dockerfile, Compose stack, Prometheus/Grafana/K8s
└── examples/           # TypeScript (grammy/Hono) and Python (aiogram 3/httpx) integrations
```

## Runtime Dataflow

```mermaid
flowchart LR
    Client["Merchant / Bot / TMA"] -->|REST + Bearer Scope| API["tonpay-api (Axum)"]
    Customer["TON Wallet"] -->|ton:// / TonConnect| Chain["TON Blockchain"]
    Chain -->|getTransactions cursor| PayIn["tonpay-payin Indexer"]
    PayIn -->|Atomic SQL Tx| Store["SQLite WAL / Postgres"]
    API -->|Invoices & Payouts| Store
    Store -->|QUEUED + 23-bit Slot| Payout["tonpay-payout Guard"]
    Payout -->|Sign Hash| Signer["Keystore / RemoteSigner"]
    Payout -->|sendBoc + is_processed| Chain
    Store -->|Transactional Outbox| Webhook["tonpay-webhook Worker"]
    Webhook -->|HMAC X-TonPay-Signature| Client
```
