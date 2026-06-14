# ton-payd

Open-source, self-hosted payment daemon for the TON ecosystem ("BTCPay Server + Highload Payout Guard for TON").

> **Status**: Early development (v0.1.0 core foundation)

## Goals

- **Pay-In**: Non-custodial TON and TEP-74 Jetton invoicing with strict Jetton wallet anti-spoofing and transactional webhooks.
- **Pay-Out**: Highload Wallet v3 payout engine with ironclad double-spend protection, 23-bit `query_id` slot allocation, and recursive batching (>254 payouts per transaction).
- **Lightweight**: Single static Rust binary targeting < 25 MB RAM.

## License

MIT
