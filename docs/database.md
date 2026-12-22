# DiinFX Permanent Database Architecture & Setup Guide

DiinFX persists accounts, balances, orders, fills, open positions, ledger entries, audit events, and OMS idempotency state using **dual-mode durable persistence** (`services/server/src/db.rs`):

1. **PostgreSQL Primary Storage (Permanent Cloud / Docker DB)**
   - Activated automatically whenever `DATABASE_URL` starts with `postgres://` or `postgresql://`.
   - On startup, `sqlx::migrate!("./migrations")` applies:
     - `001_init.sql` (`users`, `accounts`, `devices`, `instruments`, `orders`, `executions`, `positions`, `ledger`, `audit_log`, `fix_messages`, `ticks`)
     - `002_oms_durable.sql` (`oms_durable_state` JSONB snapshot table + relaxed execution FK for position closes)
   - Every 2 seconds (and on graceful `Ctrl+C` shutdown), the backend runs an atomic PostgreSQL transaction (`sync_snapshot_to_postgres`) upserting `oms_durable_state`, `users`, `instruments`, `accounts`, `orders`, `executions`, `positions`, `ledger`, and `audit_log`.
   - On server restart, `load_durable_state` restores the full OMS state directly from `oms_durable_state` first.

2. **Local Atomic Disk Snapshot (Zero-Config Local Persistence)**
   - Always maintained alongside PostgreSQL (or standalone when `DATABASE_URL` is omitted).
   - Writes atomically via temporary `.tmp` file + rename to `OMS_SNAPSHOT_PATH` (default: `data/oms_snapshot.json`, excluded from Git via `.gitignore`).
   - If PostgreSQL is not configured or unavailable on startup, `load_durable_state` restores from this local file.

## Connecting a Permanent Free Cloud PostgreSQL Database (Recommended: Neon or Supabase)

1. Create a free PostgreSQL database on **Neon** (`https://neon.tech`) or **Supabase** (`https://supabase.com`).
2. Copy the PostgreSQL connection string (`postgresql://...?sslmode=require`).
3. **For Local Testing:**
   - Copy `.env.example` to `.env` (never commit `.env`).
   - Set `DATABASE_URL=postgresql://...` in `.env`.
   - Start `forex-server` — migrations apply automatically and data persists permanently in Postgres + `data/oms_snapshot.json`.
4. **For Cloud Backend Deployment (Render / Railway / Fly.io):**
   - If using `render.yaml`, Render provisions `diinfx-db` and injects `DATABASE_URL` automatically (note: Render Free Postgres expires after 30 days; swap `DATABASE_URL` to Neon for permanent free cloud storage).
   - Set `DATABASE_URL` in your backend host's environment variables and redeploy.
