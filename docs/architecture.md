# Architecture, FIX Evaluation & Design Notes

## 1. API-First Layered Architecture
- **Clients (`apps/terminal`, `apps/admin`, future mobile app)**: Communicate exclusively via public `/api/v1` REST + `/api/v1/ws` WebSocket. No database credentials, no LP secrets, and no business logic live on clients.
- **Tauri Desktop Core (`apps/terminal/src-tauri`)**: Bridges public WebSocket ticks into the React UI using Tauri 2.x Channels batched every **50 ms**, stores rotating refresh tokens in the OS keychain (`keyring`), and enforces a strict CSP + capability manifest.
- **Rust Backend (`services/server`)**: Axum + Tokio REST/WS server, Argon2id hashing, RFC-6238 TOTP 2FA, short-lived JWT + rotating refresh tokens, Prometheus `/metrics`, OpenAPI 3.1 (`utoipa`).
- **Financial Precision**: All money, margin, P&L, pip, and price arithmetic uses `rust_decimal::Decimal` (`crates/domain`), never `f64`.

## 2. FIX 4.4 Engine Evaluation (QuickFIX Gateway vs Rust Crates)
- **QuickFIX / C++ or Go Gateway**: Battle-tested FIX 4.4 session recovery, dictionary validation, and broker certifications. Best choice when connecting to Tier-1 prime brokers requiring strict vendor FIX dialects.
- **Native Rust Codec (`crates/lp-core::fix`)**: Eliminates FFI/sidecar hops, shares `rust_decimal` types directly, and gives sub-millisecond serialization inside Tokio.
- **Hybrid Recommendation**: Start with our `LiquidityProvider` async trait + native Rust FIX 4.4 codec (`crates/lp-fix`) for Simulator & standard FIX bridges; swap or front with a QuickFIX gateway behind the same `LiquidityProvider` trait when onboarding LPs with non-standard custom repeating groups.

## 3. Compliance Gate (India / RBI)
- Per RBI caution notices and RBI ETP Directions, 2025, `DEMO_MODE=true` is enforced at both configuration and risk-engine layers (`RiskRejection::ComplianceDemoOnly`), blocking real client money or live LP routing until legal counsel and RBI authorization are obtained.
