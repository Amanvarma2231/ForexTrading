-- Durable OMS checkpoint store + relaxed close-execution reference
CREATE TABLE IF NOT EXISTS oms_durable_state (
    state_id    TEXT PRIMARY KEY,
    payload     JSONB NOT NULL,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

ALTER TABLE executions DROP CONSTRAINT IF EXISTS executions_order_id_fkey;
