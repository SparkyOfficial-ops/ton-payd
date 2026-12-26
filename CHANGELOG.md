# Changelog

All notable changes to `ton-payd` are documented here.

## [0.3.0] - 2026-12-26

### Added
- Embedded Hosted Checkout page (`/pay/{invoice_id}`) with QR SVG, `ton://transfer/...` deeplink, TonConnect JSON payload, and live payment progress polling.
- Embedded Operations Console (`/ui`, opt-in via `--enable-ui`) with live balances, 23-bit slot utilization, `MANUAL_REVIEW` resolution modal, payout approval controls, and DLQ replay.
- `PolicyGuard` financial fuses: per-tx max, rolling hourly/daily spend caps, `PENDING_APPROVAL` threshold with approve/reject API, and destination whitelist/blacklist.
- `RemoteSigner` (HTTP/mTLS) for isolated HSM/KMS signing with local Ed25519 signature verification.
- `AdnlLiteClientTransport` packet framing & `FailoverTonTransport` multi-provider circuit breaker.
- Turnkey Docker distroless image, `docker-compose.yml` (Postgres + Prometheus + Grafana dashboard + alert rules), Kubernetes manifest, and TypeScript/Python SDK examples.

## [0.2.0] - 2026-12-10

### Added
- `tonpay-payin`: non-custodial TON & TEP-74 Jetton invoice service, incremental `(lt, hash)` cursor indexer, strict `expected_jetton_wallet` anti-spoofing verifier, `(tx_hash, msg_hash)` deduplication, expiry sweeper, and deterministic `subwallet_id` deposit address derivation.
- `tonpay-webhook`: Transactional Outbox worker with `X-TonPay-Signature: t=<ts>,v1=<hmac_sha256>`, 10-step 24h exponential backoff, and DLQ replay.
- Recursive Highload Wallet v3 internal action lists supporting >254 transfers (500–1000+ payouts in a single external transaction).
- `PostgresStore` with exact `NUMERIC(39,0)` monetary columns and session-pinned `pg_advisory_lock` leader election.
- `tonpay-api` (Axum REST v1, OpenAPI 3.1 Swagger UI at `/docs`, scoped Bearer API keys, Prometheus `/metrics`) and `ton-payd` CLI binary.

## [0.1.0] - 2026-08-31

### Added
- Core Cargo workspace (`tonpay-domain`, `tonpay-crypto`, `tonpay-ton`, `tonpay-store`, `tonpay-payout`).
- Pure-Rust TVM Cell, BoC (`0xb5ee9c72` + CRC32C), TON address CRC16-CCITT codec, Highload v3 builder (up to 254 actions), and TEP-74 codec.
- `SqliteStore` (WAL mode) and `HighloadGuardEngine` with write-ahead `SENDING` barrier, 23-bit `query_id` cooldown allocator, `AdaptiveBatcher`, and deterministic crash/429 chaos tests.
