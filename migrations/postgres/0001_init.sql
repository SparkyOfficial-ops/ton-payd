-- ton-payd PostgreSQL initial schema
-- All monetary amounts are stored strictly as NUMERIC(39, 0) (exact u128 base units; never float).

CREATE TABLE IF NOT EXISTS invoices (
    id TEXT PRIMARY KEY,
    external_id TEXT NOT NULL UNIQUE,
    merchant_address TEXT NOT NULL,
    asset TEXT NOT NULL,
    expected_amount NUMERIC(39, 0) NOT NULL,
    received_amount NUMERIC(39, 0) NOT NULL DEFAULT 0,
    memo TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    webhook_url TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_invoices_status_expires ON invoices(status, expires_at);
CREATE INDEX IF NOT EXISTS idx_invoices_created ON invoices(created_at DESC);

CREATE TABLE IF NOT EXISTS incoming_txs (
    tx_hash TEXT NOT NULL,
    msg_hash TEXT NOT NULL,
    lt BIGINT NOT NULL,
    source TEXT NOT NULL,
    asset TEXT NOT NULL,
    amount NUMERIC(39, 0) NOT NULL,
    memo TEXT,
    invoice_id TEXT,
    processed_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (tx_hash, msg_hash)
);

CREATE INDEX IF NOT EXISTS idx_incoming_txs_invoice ON incoming_txs(invoice_id);
CREATE INDEX IF NOT EXISTS idx_incoming_txs_lt ON incoming_txs(lt);

CREATE TABLE IF NOT EXISTS indexer_cursors (
    account_address TEXT PRIMARY KEY,
    last_lt BIGINT NOT NULL,
    last_tx_hash TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS payout_batches (
    id TEXT PRIMARY KEY,
    wallet_address TEXT NOT NULL,
    query_id INTEGER NOT NULL,
    shift INTEGER NOT NULL,
    bit_number INTEGER NOT NULL,
    created_at_unix BIGINT NOT NULL,
    timeout_sec INTEGER NOT NULL,
    boc_hash TEXT,
    boc_base64 TEXT,
    state TEXT NOT NULL,
    error_reason TEXT,
    item_count INTEGER NOT NULL DEFAULT 0,
    released_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_payout_batches_wallet_state ON payout_batches(wallet_address, state);
CREATE INDEX IF NOT EXISTS idx_payout_batches_created ON payout_batches(created_at DESC);

CREATE TABLE IF NOT EXISTS payout_items (
    id TEXT PRIMARY KEY,
    idempotency_key TEXT NOT NULL UNIQUE,
    request_fingerprint TEXT NOT NULL,
    batch_id TEXT REFERENCES payout_batches(id),
    recipient TEXT NOT NULL,
    asset TEXT NOT NULL,
    amount NUMERIC(39, 0) NOT NULL,
    comment TEXT,
    bounce BOOLEAN NOT NULL DEFAULT FALSE,
    attach_ton NUMERIC(39, 0),
    forward_ton_amount NUMERIC(39, 0),
    status TEXT NOT NULL,
    error_reason TEXT,
    webhook_url TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_payout_items_status_created ON payout_items(status, created_at ASC);
CREATE INDEX IF NOT EXISTS idx_payout_items_batch ON payout_items(batch_id);
CREATE INDEX IF NOT EXISTS idx_payout_items_asset_created ON payout_items(asset, created_at);

CREATE TABLE IF NOT EXISTS query_id_slots (
    wallet_address TEXT NOT NULL,
    shift INTEGER NOT NULL,
    bit_number INTEGER NOT NULL,
    batch_id TEXT,
    state TEXT NOT NULL,
    available_after_unix BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (wallet_address, shift, bit_number)
);

CREATE INDEX IF NOT EXISTS idx_query_id_slots_reusable
    ON query_id_slots(wallet_address, state, available_after_unix);

CREATE TABLE IF NOT EXISTS webhook_outbox (
    id TEXT PRIMARY KEY,
    event_type TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    target_url TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_retry_at TIMESTAMPTZ NOT NULL,
    last_error TEXT,
    status TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_webhook_outbox_due
    ON webhook_outbox(status, next_retry_at ASC);

CREATE TABLE IF NOT EXISTS jetton_wallet_cache (
    jetton_master TEXT NOT NULL,
    owner_address TEXT NOT NULL,
    jetton_wallet_address TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (jetton_master, owner_address)
);

CREATE TABLE IF NOT EXISTS deposit_addresses (
    address TEXT PRIMARY KEY,
    subwallet_id BIGINT NOT NULL UNIQUE,
    invoice_id TEXT NOT NULL,
    sweep_status TEXT NOT NULL DEFAULT 'IDLE',
    created_at TIMESTAMPTZ NOT NULL
);
