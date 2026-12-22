# Diin Forex Trading Platform (Rust + Tauri + React)

End-to-end multi-LP Forex trading platform built strictly API-first:
- **Desktop Terminal (`apps/terminal`)**: Tauri 2.x + React + TypeScript + Zustand + TradingView Lightweight Charts (M1–D1, MA, EMA, RSI, MACD, Market Watch, Order Ticket, Margin Preview, Blotter, CSV/PDF Statements, Saved Layouts, Keyboard Shortcuts).
- **Web Admin Panel (`apps/admin`)**: React + TypeScript risk desk console (Users/Roles, Instruments/Markup/Swaps, Risk Limits, Global Kill Switch, LP Health & FIX 4.4 Raw Message Inspector, Exposure, Audit Log, Daily Reconciliation).
- **Rust Backend (`services/server`)**: Tokio + Axum REST `/api/v1` + WebSocket `/api/v1/ws`, Argon2id + RFC-6238 TOTP 2FA + JWT/rotating refresh tokens, OpenAPI 3.1 (`utoipa`), Prometheus `/metrics`, PostgreSQL/TimescaleDB migrations (`migrations/001_init.sql`) with embedded low-latency OMS state fallback.
- **Core Rust Crates (`crates/`)**:
  - `domain`: `rust_decimal` money/margin/P&L math & strict order state machine.
  - `protocol`: Versioned `/api/v1` REST & WebSocket DTOs (decimal strings, UTC ISO 8601, no Tauri-specific fields).
  - `lp-core`, `lp-sim`, `lp-fix`: `LiquidityProvider` async trait, Simulator LP (`LP-SIM-A`), FIX 4.4 codec & Bridge LP (`LP-FIX-B`).
  - `aggregator`, `risk`, `oms`: Best bid/ask aggregation, stale/crossed/outlier filtering, smart order routing with confirmed-reject failover, pre-trade risk checks, idempotency deduplication, append-only ledger.

> **Compliance Gate (India / RBI ETP Directions, 2025):** `DEMO_MODE=true` is enforced by default. Only demo LP accounts are permitted; no real client money until legal counsel and RBI authorization are cleared.

## Quick Start

### 1. Prerequisites
- Rust stable (`rustup`), MSVC C++ Build Tools & WebView2 (Windows)
- Node.js 22 LTS & `pnpm`
- Optional: Docker & PostgreSQL/TimescaleDB

### 2. Run Backend Server
```bash
cargo run --bin forex-server
# Listens on http://127.0.0.1:8080
# OpenAPI 3.1: http://127.0.0.1:8080/api/v1/openapi.json
# Metrics:     http://127.0.0.1:8080/metrics
```

### 3. Run Desktop Terminal & Admin Panel
```bash
pnpm install
pnpm dev:terminal   # Web UI on http://localhost:5173 (or `pnpm --filter @forex/terminal tauri dev` for native Tauri window)
pnpm dev:admin      # Admin console on http://localhost:5174
```

### 4. Headless Mobile-Readiness Trade Script (No Desktop App)
```bash
node scripts/trade-via-api.mjs
# or PowerShell: ./scripts/trade-via-api.ps1
# or bash:       ./scripts/trade-via-api.sh
```

## Demo Credentials
- **Trader (standard)**: `trader@diin.dev` / `Trader@2026`
- **Trader (2FA TOTP)**: `trader2fa@diin.dev` / `Trader@2026` (Secret: `JBSWY3DPEHPK3PXP`)
- **Admin / Risk Desk**: `admin@diin.dev` / `Admin@2026`
