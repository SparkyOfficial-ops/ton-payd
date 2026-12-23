# Contributing to ton-payd

Thank you for contributing to `ton-payd`!

## Core Engineering Invariants

1. **Zero Floating-Point Money**: Every TON and Jetton amount is represented strictly as integer base units (`NanoAmount(u128)` in Rust, `TEXT` in SQLite, `NUMERIC(39, 0)` in PostgreSQL).
2. **Never Violate the Highload v3 Write-Ahead Barrier**: Any payout batch that reaches `SENDING` must never be automatically repacked with a fresh `query_id` until `chain_time > created_at_unix + timeout_sec + grace` AND `is_processed(query_id) == Ok(false)`.
3. **Zero-Trust Pay-In**: Pay-In code must never require private key material.
4. **Anti-Spoofing First**: Every TEP-74 `transfer_notification` must validate `in_msg.source == expected_jetton_wallet(jetton_master, merchant_address)`.

## Local Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
