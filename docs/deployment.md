# Global Production Deployment Guide — DiinFX

This platform is structured for **zero-friction global deployment** across cloud PaaS providers (Render, Fly.io, Vercel) or any Linux VPS via Docker Compose + TLS.

> **Compliance Gate:** Keep `DEMO_MODE=true` until RBI / local regulatory licensing, KYC/AML, and LP production onboarding are cleared by legal counsel.

---

## Option 1: One-Click Cloud Blueprint (Render.com — Recommended)
1. Push your repository to GitHub (`https://github.com/Amanvarma2231/ForexTrading`).
2. Open **https://dashboard.render.com/blueprints** → **New Blueprint Instance** → select `Amanvarma2231/ForexTrading`.
3. Render reads [`render.yaml`](../render.yaml) and provisions:
   - `diinfx-db` (PostgreSQL)
   - `diinfx-server` (Rust Axum REST + WebSocket API)
   - `diinfx-terminal` (Global Trading Terminal web app)
   - `diinfx-admin` (Admin & Risk Console)
4. Copy the live `diinfx-server` URL (e.g. `https://diinfx-server.onrender.com`) and set `VITE_API_URL` in both `diinfx-terminal` and `diinfx-admin` environment settings, then trigger a redeploy.

---

## Option 2: Vercel (Frontend) + Fly.io (Rust Backend)
### A. Deploy Rust Backend to Fly.io
```bash
fly launch --no-deploy    # uses fly.toml (region: sin / Singapore; add fra/iad for EU/US)
fly secrets set JWT_SECRET="$(openssl rand -hex 32)"
fly deploy
```
### B. Deploy Terminal & Admin to Vercel
1. Import `Amanvarma2231/ForexTrading` into **https://vercel.com/new**.
2. Create **Project 1 (Terminal)**:
   - Root Directory: `apps/terminal`
   - Build Command: `cd ../.. && corepack enable && pnpm install && pnpm --filter @forex/terminal build`
   - Output Directory: `dist`
   - Env Var: `VITE_API_URL=https://diinfx-server.fly.dev`
3. Create **Project 2 (Admin)**:
   - Root Directory: `apps/admin`
   - Build Command: `cd ../.. && corepack enable && pnpm install && pnpm --filter @forex/admin build`
   - Output Directory: `dist`
   - Env Var: `VITE_API_URL=https://diinfx-server.fly.dev`

---

## Option 3: Self-Hosted Global VPS (Docker Compose + HTTPS)
Works on Ubuntu / Debian (AWS EC2, DigitalOcean, Hetzner, Oracle Cloud):
```bash
git clone https://github.com/Amanvarma2231/ForexTrading.git
cd ForexTrading
export JWT_SECRET="$(openssl rand -hex 32)"
export POSTGRES_PASSWORD="$(openssl rand -hex 16)"
docker compose -f infra/docker-compose.yml up -d --build
```
- **Terminal Web UI** (with built-in `/api/v1` & WebSocket proxy): `http://<VPS_IP>/`
- **Admin Console**: `http://<VPS_IP>:5174/`
- **Backend API**: `http://<VPS_IP>:8080/api/v1/openapi.json`
- **Grafana Monitoring**: `http://<VPS_IP>:3000/`
- Place Caddy or Cloudflare Tunnel in front of port `80` / `5174` for automatic HTTPS (`wss://` WebSocket).

---

## Option 4: Desktop Native Installers (Tauri 2.x)
On Windows (MSVC + WebView2), macOS, or Linux:
```bash
pnpm --filter @forex/terminal tauri build
```
Generates signed/distributable installers under `apps/terminal/src-tauri/target/release/bundle/`.
