-- ton-payd SQLite WAL initial schema

CREATE TABLE IF NOT EXISTS invoices (
    id TEXT PRIMARY KEY NOT NULL,
    external_id TEXT NOT NULL UNIQUE,
    merchant_address TEXT NOT NULL,
    asset TEXT NOT NULL,
    expected_amount TEXT NOT NULL,
    received_amount TEXT NOT NULL DEFAULT '0',
    memo TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    metadata TEXT NOT NULL DEFAULT '{}',
    webhook_url TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_invoices_status_expires ON invoices(status, expires_at);
CREATE INDEX IF NOT EXISTS idx_invoices_created ON invoices(created_at DESC);

CREATE TABLE IF NOT EXISTS incoming_txs (
    tx_hash TEXT NOT NULL,
    msg_hash TEXT NOT NULL,
    lt INTEGER NOT NULL,
    source TEXT NOT NULL,
    asset TEXT NOT NULL,
    amount TEXT NOT NULL,
    memo TEXT,
    invoice_id TEXT,
    processed_at TEXT NOT NULL,
    PRIMARY KEY (tx_hash, msg_hash)
);

CREATE INDEX IF NOT EXISTS idx_incoming_txs_invoice ON incoming_txs(invoice_id);
CREATE INDEX IF NOT EXISTS idx_incoming_txs_lt ON incoming_txs(lt);

CREATE TABLE IF NOT EXISTS indexer_cursors (
    account_address TEXT PRIMARY KEY NOT NULL,
    last_lt INTEGER NOT NULL,
    last_tx_hash TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS payout_batches (
    id TEXT PRIMARY KEY NOT NULL,
    wallet_address TEXT NOT NULL,
    query_id INTEGER NOT NULL,
    shift INTEGER NOT NULL,
    bit_number INTEGER NOT NULL,
    created_at_unix INTEGER NOT NULL,
    timeout_sec INTEGER NOT NULL,
    boc_hash TEXT,
    boc_base64 TEXT,
    state TEXT NOT NULL,
    error_reason TEXT,
    item_count INTEGER NOT NULL DEFAULT 0,
    released_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_payout_batches_wallet_state ON payout_batches(wallet_address, state);
CREATE INDEX IF NOT EXISTS idx_payout_batches_created ON payout_batches(created_at DESC);

CREATE TABLE IF NOT EXISTS payout_items (
    id TEXT PRIMARY KEY NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    request_fingerprint TEXT NOT NULL,
    batch_id TEXT REFERENCES payout_batches(id),
    recipient TEXT NOT NULL,
    asset TEXT NOT NULL,
    amount TEXT NOT NULL,
    comment TEXT,
    bounce INTEGER NOT NULL DEFAULT 0,
    attach_ton TEXT,
    forward_ton_amount TEXT,
    status TEXT NOT NULL,
    error_reason TEXT,
    webhook_url TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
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
    available_after_unix INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (wallet_address, shift, bit_number)
);

CREATE INDEX IF NOT EXISTS idx_query_id_slots_reusable
    ON query_id_slots(wallet_address, state, available_after_unix);

CREATE TABLE IF NOT EXISTS webhook_outbox (
    id TEXT PRIMARY KEY NOT NULL,
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    target_url TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_retry_at TEXT NOT NULL,
    last_error TEXT,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_webhook_outbox_due
    ON webhook_outbox(status, next_retry_at ASC);

CREATE TABLE IF NOT EXISTS jetton_wallet_cache (
    jetton_master TEXT NOT NULL,
    owner_address TEXT NOT NULL,
    jetton_wallet_address TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (jetton_master, owner_address)
);

CREATE TABLE IF NOT EXISTS deposit_addresses (
    address TEXT PRIMARY KEY NOT NULL,
    subwallet_id INTEGER NOT NULL UNIQUE,
    invoice_id TEXT NOT NULL,
    sweep_status TEXT NOT NULL DEFAULT 'IDLE',
    created_at TEXT NOT NULL
);
