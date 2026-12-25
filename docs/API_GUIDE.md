# REST API Guide

Interactive OpenAPI 3.1 documentation is automatically served at `GET /docs` (Swagger UI) and `GET /api-docs/openapi.json`.

## Create a Pay-In Invoice

```bash
curl -X POST http://127.0.0.1:8080/api/v1/invoices \
  -H "Authorization: Bearer $TONPAY_INV_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "external_id": "order-2026-1001",
    "asset": "USDT",
    "amount": "25000000",
    "ttl_sec": 1800,
    "metadata": {"user_id": 42}
  }'
```

## Queue an Idempotent Highload v3 Payout

```bash
curl -X POST http://127.0.0.1:8080/api/v1/payouts \
  -H "Authorization: Bearer $TONPAY_PAYOUT_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "idempotency_key": "withdraw-42-991",
    "recipient": "UQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAJKZ",
    "asset": "TON",
    "amount": "5000000000",
    "comment": "Withdrawal #991"
  }'
```

- Repeating with identical parameters returns `200 OK` with the existing payout.
- Repeating the same `idempotency_key` with different parameters returns `409 Conflict`.

## Inspect & Resolve `MANUAL_REVIEW` Batches

```bash
ton-payd batches list --state MANUAL_REVIEW
ton-payd batches inspect bat_01J...
ton-payd batches resolve bat_01J... \
  --resolution safe_repack \
  --note "Verified on tonviewer after timeout: tx absent"
```

## Replay Dead Letter Queue Webhooks

```bash
ton-payd webhooks dlq
ton-payd webhooks replay
```
