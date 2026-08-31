# Changelog

All notable changes to `ton-payd` are documented here.

## [0.1.0] - 2026-08-31

### Added
- Cargo workspace core crates: `tonpay-domain`, `tonpay-crypto`, `tonpay-ton`, `tonpay-store`, `tonpay-payout`.
- Pure-Rust TVM Cell, BitString, Bag of Cells (`0xb5ee9c72` + CRC32C), TON address CRC16-CCITT codec, and TEP-74 Jetton message builder/parser.
- Highload Wallet v3 external message builder & signer (up to 254 transfers per batch).
- Multi-endpoint Toncenter HTTP client with `governor` token-bucket rate limiting and automatic 429 failover.
- `FakeTonTransport` deterministic simulator with scripted fault injection (`RateLimited429`, `AcceptOnChainThenTimeout`, `DropBeforeChainTimeout`).
- SQLite WAL storage engine (`SqliteStore`) with atomic transactions for idempotent payout queues, 23-bit `query_id_slots`, batch transitions, and Transactional Outbox.
- `HighloadGuardEngine` with write-ahead `SENDING` barrier, startup crash recovery, preflight balance/gas checks, `AdaptiveBatcher`, and `MANUAL_REVIEW` operator resolution.
- Property tests (`proptest`) for 23-bit `query_id` invariants and deterministic chaos tests for crash-after-`sendBoc` and 429/timeout storms.
