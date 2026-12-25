# Security Architecture

## 1. Zero-Trust Pay-In Mode
When the `[payout]` section is omitted from `ton-payd.toml`, `ton-payd` loads **zero** private keys into memory. Only public merchant addresses and whitelisted Jetton master contracts are monitored.

## 2. Encrypted Local Keystore (`Argon2id` + `AES-256-GCM`)
- Generated via `ton-payd init` or `ton-payd keygen`.
- Key derivation uses Argon2id (64 MiB memory, 3 iterations, random 128-bit salt).
- Ed25519 32-byte seed is encrypted with AES-256-GCM using a fresh 96-bit OS CSPRNG nonce.
- In RAM, the seed is wrapped in `secrecy::SecretBox<[u8; 32]>` and immediately zeroized (`zeroize`) on drop.
- File permissions on Unix are restricted to `0600`.

## 3. Isolated `RemoteSigner` (HSM / KMS)
For exchange-grade deployments, configure `[payout.remote_signer]` with mTLS client certificates and CA pinning. The daemon only sends the 32-byte TVM `signing_cell` hash to the remote signer and cryptographically verifies the returned Ed25519 signature against the cached public key before broadcasting.

## 4. Webhook Authenticity & Replay Protection
Every webhook includes:
```text
X-TonPay-Signature: t=<unix_timestamp>,v1=<hex_hmac_sha256>
```
computed over `<ts>.<raw_json_body>`. Receivers must compare signatures in constant time and enforce a timestamp skew window (e.g., 300 seconds).

## 5. Scoped Bearer API Keys
API keys can be stored as `sha256:<hex>` digests in config and verified in constant time (`subtle::ConstantTimeEq`).
- `invoices:read`, `invoices:write`, `invoices:*`
- `payouts:read`, `payouts:write`, `payouts:*`
- `admin` (manual review resolution, payout approvals, drain, DLQ replay)

## 6. Split-Brain Prevention
On PostgreSQL, `HighloadGuardEngine` acquires a session-pinned `pg_try_advisory_lock` derived deterministically from the Highload wallet address. Even if Kubernetes scales to multiple replicas, only one replica ever signs and broadcasts batches for a given wallet.
