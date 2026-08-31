# Highload Wallet v3 Double-Spend Invariants

`ton-payd` treats Highload Wallet v3 payouts as a safety-critical state machine where a crash, HTTP 429 storm, network timeout, or container restart must **never** cause a double-spend.

## 1. 23-Bit `query_id` Slot Allocation

Highload Wallet v3 partitions `query_id` into:
- `shift`: 13 bits (`0..=8191`)
- `bit_number`: 10 bits (`0..=1022`; bit `1023` is reserved by the official FunC contract)

Total usable concurrent slots: `8192 * 1023 = 8,380,416`.

**Cooldown Invariant**: A released slot is persisted in `query_id_slots` with:
```text
available_after_unix = released_at_unix + wallet_timeout_sec + slot_safety_margin_sec
```
No allocator call may reuse a slot before `now_unix >= available_after_unix`.

## 2. Write-Ahead `SENDING` Barrier

```text
PACKING ──► SIGNED ──► SENDING ──► SENT ──► CONFIRMED
   │           │          │          │
   │           │          └────┬─────┘
   ▼           ▼               ▼
EXPIRED_SAFE_TO_REPACK   EXPIRED_CHECKING ──► CONFIRMED
                               │     │
                               │     └──► EXPIRED_SAFE_TO_REPACK
                               │          (ONLY if chain_time > created_at + timeout + grace
                               │           AND is_processed(query_id) == Ok(false))
                               └──► MANUAL_REVIEW
                                    (if RPC errors / ambiguity persist after expiry)
```

### Ironclad Rule
1. `SENDING` is committed to durable storage **before** calling `TonTransport::send_boc`.
2. Any batch that has ever entered `SENDING` is **never** automatically repacked with a new `query_id` upon HTTP timeout, 429, network drop, or process restart.
3. Automatic repack is only permitted after `chain_time > created_at_unix + timeout_sec + expiry_check_grace_sec` AND on-chain `is_processed(query_id)` explicitly returns `false`.
4. If on-chain status remains ambiguous past expiry, the batch escalates to `MANUAL_REVIEW`, increments `tonpay_manual_review_batches`, and emits a `batch.manual_review` webhook via the Transactional Outbox.
