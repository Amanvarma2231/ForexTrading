-- Diin Forex Trading Platform - PostgreSQL + TimescaleDB Schema
-- Compliance Gate: Demo accounts only until RBI ETP Directions, 2025 clearance.

CREATE TABLE IF NOT EXISTS users (
    user_id         TEXT PRIMARY KEY,
    email           TEXT UNIQUE NOT NULL,
    full_name       TEXT NOT NULL,
    password_hash   TEXT NOT NULL,
    role            TEXT NOT NULL DEFAULT 'trader',
    user_group      TEXT NOT NULL DEFAULT 'retail_demo',
    totp_secret     TEXT,
    two_fa_enabled  BOOLEAN NOT NULL DEFAULT FALSE,
    status          TEXT NOT NULL DEFAULT 'active',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS accounts (
    account_id              TEXT PRIMARY KEY,
    user_id                 TEXT NOT NULL REFERENCES users(user_id),
    mode                    TEXT NOT NULL DEFAULT 'demo',
    status                  TEXT NOT NULL DEFAULT 'active',
    currency                TEXT NOT NULL DEFAULT 'USD',
    balance                 NUMERIC(20, 6) NOT NULL,
    leverage                INTEGER NOT NULL DEFAULT 30,
    margin_call_level_pct   NUMERIC(10, 2) NOT NULL DEFAULT 100.00,
    stop_out_level_pct      NUMERIC(10, 2) NOT NULL DEFAULT 50.00,
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS devices (
    session_id          TEXT PRIMARY KEY,
    user_id             TEXT NOT NULL REFERENCES users(user_id),
    device_name         TEXT NOT NULL,
    platform            TEXT NOT NULL,
    refresh_token_hash  TEXT NOT NULL,
    push_token          TEXT,
    revoked             BOOLEAN NOT NULL DEFAULT FALSE,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_seen_at        TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS instruments (
    symbol          TEXT PRIMARY KEY,
    description     TEXT NOT NULL,
    base_currency   TEXT NOT NULL,
    quote_currency  TEXT NOT NULL,
    digits          INTEGER NOT NULL,
    pip_size        NUMERIC(18, 8) NOT NULL,
    contract_size   NUMERIC(18, 4) NOT NULL,
    min_lot         NUMERIC(18, 4) NOT NULL,
    max_lot         NUMERIC(18, 4) NOT NULL,
    lot_step        NUMERIC(18, 4) NOT NULL,
    margin_rate     NUMERIC(18, 6) NOT NULL,
    markup_pips     NUMERIC(18, 4) NOT NULL,
    swap_long       NUMERIC(18, 4) NOT NULL,
    swap_short      NUMERIC(18, 4) NOT NULL,
    trading_hours   TEXT NOT NULL,
    enabled         BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE TABLE IF NOT EXISTS orders (
    order_id            TEXT PRIMARY KEY,
    account_id          TEXT NOT NULL REFERENCES accounts(account_id),
    user_id             TEXT NOT NULL REFERENCES users(user_id),
    client_order_id     TEXT UNIQUE NOT NULL,
    idempotency_key     TEXT NOT NULL,
    symbol              TEXT NOT NULL REFERENCES instruments(symbol),
    side                TEXT NOT NULL,
    order_type          TEXT NOT NULL,
    time_in_force       TEXT NOT NULL,
    volume              NUMERIC(18, 4) NOT NULL,
    filled_volume       NUMERIC(18, 4) NOT NULL DEFAULT 0,
    limit_price         NUMERIC(20, 8),
    stop_price          NUMERIC(20, 8),
    max_slippage_points INTEGER,
    stop_loss           NUMERIC(20, 8),
    take_profit         NUMERIC(20, 8),
    avg_fill_price      NUMERIC(20, 8),
    status              TEXT NOT NULL,
    lp_id               TEXT,
    reject_reason       TEXT,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (account_id, idempotency_key)
);

CREATE TABLE IF NOT EXISTS executions (
    execution_id    TEXT PRIMARY KEY,
    order_id        TEXT NOT NULL REFERENCES orders(order_id),
    account_id      TEXT NOT NULL REFERENCES accounts(account_id),
    lp_order_id     TEXT NOT NULL,
    lp_id           TEXT NOT NULL,
    symbol          TEXT NOT NULL,
    side            TEXT NOT NULL,
    volume          NUMERIC(18, 4) NOT NULL,
    price           NUMERIC(20, 8) NOT NULL,
    commission      NUMERIC(20, 6) NOT NULL,
    executed_at     TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS positions (
    position_id     TEXT PRIMARY KEY,
    account_id      TEXT NOT NULL REFERENCES accounts(account_id),
    symbol          TEXT NOT NULL REFERENCES instruments(symbol),
    side            TEXT NOT NULL,
    volume          NUMERIC(18, 4) NOT NULL,
    open_price      NUMERIC(20, 8) NOT NULL,
    stop_loss       NUMERIC(20, 8),
    take_profit     NUMERIC(20, 8),
    swap            NUMERIC(20, 6) NOT NULL DEFAULT 0,
    commission      NUMERIC(20, 6) NOT NULL DEFAULT 0,
    lp_id           TEXT NOT NULL,
    opened_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Append-only financial ledger
CREATE TABLE IF NOT EXISTS ledger (
    seq             BIGSERIAL PRIMARY KEY,
    entry_id        TEXT UNIQUE NOT NULL,
    account_id      TEXT NOT NULL REFERENCES accounts(account_id),
    entry_type      TEXT NOT NULL,
    amount          NUMERIC(20, 6) NOT NULL,
    balance_after   NUMERIC(20, 6) NOT NULL,
    reference_id    TEXT NOT NULL,
    description     TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS audit_log (
    audit_id        TEXT PRIMARY KEY,
    actor_id        TEXT NOT NULL,
    actor_role      TEXT NOT NULL,
    action          TEXT NOT NULL,
    target_type     TEXT NOT NULL,
    target_id       TEXT NOT NULL,
    details_json    JSONB NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS fix_messages (
    id              BIGSERIAL PRIMARY KEY,
    lp_id           TEXT NOT NULL,
    direction       TEXT NOT NULL,
    seq_num         BIGINT NOT NULL,
    msg_type        TEXT NOT NULL,
    raw_fix         TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- TimescaleDB tick series table (hypertable created when TimescaleDB extension is active)
CREATE TABLE IF NOT EXISTS ticks (
    ts              TIMESTAMPTZ NOT NULL,
    symbol          TEXT NOT NULL,
    lp_id           TEXT NOT NULL,
    bid             NUMERIC(20, 8) NOT NULL,
    ask             NUMERIC(20, 8) NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ticks_symbol_ts ON ticks (symbol, ts DESC);
CREATE INDEX IF NOT EXISTS idx_orders_account_created ON orders (account_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_ledger_account_seq ON ledger (account_id, seq DESC);

-- Enable TimescaleDB hypertable automatically when extension is available
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_available_extensions WHERE name = 'timescaledb') THEN
        CREATE EXTENSION IF NOT EXISTS timescaledb;
        PERFORM create_hypertable('ticks', 'ts', if_not_exists => TRUE);
    END IF;
END $$;
