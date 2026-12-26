# Prometheus Metrics & Alerting Runbook

All metrics are exposed at `GET /metrics` in Prometheus text exposition format.

| Metric | Labels | Description |
|---|---|---|
| `tonpay_wallet_balance_nano` | `asset` | Current Highload wallet balance in integer base units (`TON` or Jetton master). |
| `tonpay_highload_slot_utilization_ratio` | — | Fraction (`0.0..1.0`) of 23-bit `query_id` slots currently allocated or cooling down. |
| `tonpay_payout_batch_state_total` | `state` | Count of payout batches per state (`PACKING`, `SIGNED`, `SENDING`, `SENT`, `CONFIRMED`, `EXPIRED_CHECKING`, `EXPIRED_SAFE_TO_REPACK`, `MANUAL_REVIEW`). |
| `tonpay_manual_review_batches` | — | **Primary PagerDuty / Telegram alert metric**: batches needing manual operator resolution. |
| `tonpay_indexer_lag_seconds` | — | Seconds behind chain head on the Pay-In indexer. |
| `tonpay_webhook_dlq_total` | — | Number of webhooks sitting in the Dead Letter Queue. |
| `tonpay_rpc_errors_total` | `provider`, `code` | Counter of RPC failures (429, timeout, network, HTTP errors). |
| `tonpay_payin_spoof_rejected_total` | — | Counter of rejected spoofed TEP-74 `transfer_notification` attacks. |

## Alert Runbook: `TonPayManualReviewRequired`
1. Never panic and never manually resend funds before checking on-chain state.
2. Run `ton-payd batches list --state MANUAL_REVIEW` and `ton-payd batches inspect <batch_id>`.
3. Verify on-chain whether the Highload Wallet v3 `query_id` was processed (`is_processed`) and confirm that `now > created_at_unix + timeout_sec`.
4. Run `ton-payd batches resolve <batch_id> --resolution mark_confirmed|safe_repack|mark_failed --note "..."`.
