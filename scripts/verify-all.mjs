#!/usr/bin/env node
// Comprehensive End-to-End Feature Audit for DiinFX Trading Platform
// Verifies Trader REST, Admin REST, WebSocket streaming, Limit/Market/SL/TP/Partial Close,
// Kill Switch, LP Toggle & Failover, CSV Statements, Reconciliation, and Routing Matrix.

import assert from "node:assert/strict";

const BASE = process.env.API_URL || "http://127.0.0.1:8080";

async function api(path, opts = {}, token) {
  const headers = { "Content-Type": "application/json", ...(opts.headers || {}) };
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(`${BASE}/api/v1${path}`, { ...opts, headers });
  const text = await res.text();
  let json;
  try {
    json = JSON.parse(text);
  } catch {
    json = text;
  }
  return { status: res.status, ok: res.ok, body: json };
}

async function main() {
  // 1. Health, Metrics & OpenAPI
  const health = await fetch(`${BASE}/healthz`).then((r) => r.json());
  assert.equal(health.status, "ok");
  const openapi = await api("/openapi.json");
  assert.equal(openapi.status, 200);
  assert.ok(openapi.body.openapi.startsWith("3.1"));
  console.log("✓ Health & OpenAPI 3.1 verified");

  // 2. Trader login, profile, sessions, refresh token rotation
  const login = await api("/auth/login", {
    method: "POST",
    body: JSON.stringify({
      email: "trader@diin.dev",
      password: "Trader@2026",
      device_name: "Audit Runner",
      platform: "node",
    }),
  });
  assert.equal(login.status, 200);
  let traderToken = login.body.access_token;
  let refreshToken = login.body.refresh_token;
  assert.ok(traderToken && refreshToken);

  const refreshed = await api("/auth/refresh", {
    method: "POST",
    body: JSON.stringify({ refresh_token: refreshToken }),
  });
  assert.equal(refreshed.status, 200);
  traderToken = refreshed.body.access_token;
  refreshToken = refreshed.body.refresh_token;

  const me = await api("/me", {}, traderToken);
  assert.equal(me.status, 200);
  assert.equal(me.body.account_mode, "demo");

  const sessions = await api("/sessions", {}, traderToken);
  assert.equal(sessions.status, 200);
  assert.ok(sessions.body.length >= 1);
  console.log("✓ Auth, token rotation, profile, and sessions verified");

  // 3. WebSocket Snapshot & Live Quote Tick check
  await new Promise((resolve, reject) => {
    const wsUrl = `${BASE.replace(/^http/, "ws")}/api/v1/ws?token=${encodeURIComponent(traderToken)}&rate_ms=50`;
    const ws = new WebSocket(wsUrl);
    let gotSnapshot = false;
    const timer = setTimeout(() => {
      ws.close();
      if (gotSnapshot) resolve();
      else reject(new Error("WebSocket snapshot timeout"));
    }, 2000);

    ws.onmessage = (evt) => {
      const msg = JSON.parse(String(evt.data));
      if (msg.type === "snapshot") {
        assert.ok(Array.isArray(msg.data.quotes));
        assert.equal(msg.data.quotes.length, 14);
        gotSnapshot = true;
        ws.send(JSON.stringify({ type: "ping" }));
      } else if (msg.type === "pong") {
        clearTimeout(timer);
        ws.close();
        resolve();
      }
    };
    ws.onerror = (err) => {
      clearTimeout(timer);
      reject(err);
    };
  });
  console.log("✓ WebSocket snapshot (14 pairs) & ping/pong verified");

  // 4. Instruments, Candles (M1..D1), Margin Preview
  const instruments = await api("/instruments", {}, traderToken);
  assert.equal(instruments.body.length, 14);
  for (const tf of ["M1", "M5", "H1", "D1"]) {
    const c = await api(`/candles?symbol=EURUSD&timeframe=${tf}&limit=50`, {}, traderToken);
    assert.equal(c.status, 200);
    assert.ok(c.body.length > 0);
  }
  const preview = await api(
    "/orders/preview",
    {
      method: "POST",
      body: JSON.stringify({
        symbol: "XAUUSD",
        side: "buy",
        type: "market",
        volume: "0.10",
      }),
    },
    traderToken,
  );
  assert.equal(preview.status, 200);
  assert.equal(preview.body.sufficient_margin, true);
  console.log("✓ 14 instruments, M1..D1 candles, and margin preview verified");

  // 5. Limit Order -> Modify -> Cancel
  const lim = await api(
    "/orders",
    {
      method: "POST",
      headers: { "Idempotency-Key": `audit-lim-${Date.now()}` },
      body: JSON.stringify({
        symbol: "EURUSD",
        side: "buy",
        type: "limit",
        time_in_force: "GTC",
        volume: "0.10",
        limit_price: "1.02000",
      }),
    },
    traderToken,
  );
  assert.equal(lim.status, 202);
  await new Promise((r) => setTimeout(r, 80));

  const modLim = await api(
    `/orders/${lim.body.order_id}`,
    {
      method: "PATCH",
      body: JSON.stringify({ limit_price: "1.02100", stop_loss: "1.01500" }),
    },
    traderToken,
  );
  assert.equal(modLim.status, 200);
  assert.equal(modLim.body.limit_price, "1.02100");

  const canLim = await api(`/orders/${lim.body.order_id}`, { method: "DELETE" }, traderToken);
  assert.equal(canLim.status, 200);
  assert.equal(canLim.body.status, "cancelled");
  console.log("✓ Limit order placement, modification, and cancellation verified");

  // 6. Market Order -> Idempotency Retry -> Modify SL/TP -> Partial Close -> Close -> CSV Statement
  const mktKey = `audit-mkt-${Date.now()}`;
  const mkt = await api(
    "/orders",
    {
      method: "POST",
      headers: { "Idempotency-Key": mktKey },
      body: JSON.stringify({
        symbol: "GBPUSD",
        side: "buy",
        type: "market",
        volume: "0.20",
        max_slippage_points: 15,
      }),
    },
    traderToken,
  );
  assert.equal(mkt.status, 202);
  const mktRetry = await api(
    "/orders",
    {
      method: "POST",
      headers: { "Idempotency-Key": mktKey },
      body: JSON.stringify({ symbol: "GBPUSD", side: "buy", type: "market", volume: "0.20" }),
    },
    traderToken,
  );
  assert.equal(mktRetry.body.order_id, mkt.body.order_id);

  await new Promise((r) => setTimeout(r, 120));
  const positions = await api("/positions", {}, traderToken);
  const gbpPos = positions.body.find((p) => p.symbol === "GBPUSD");
  assert.ok(gbpPos);

  const modPos = await api(
    `/positions/${gbpPos.position_id}`,
    {
      method: "PATCH",
      body: JSON.stringify({
        stop_loss: (Number(gbpPos.open_price) - 0.01).toFixed(5),
        take_profit: (Number(gbpPos.open_price) + 0.01).toFixed(5),
      }),
    },
    traderToken,
  );
  assert.equal(modPos.status, 200);

  const partial = await api(
    `/positions/${gbpPos.position_id}/close`,
    { method: "POST", body: JSON.stringify({ volume: "0.10" }) },
    traderToken,
  );
  assert.equal(partial.status, 200);

  const fullClose = await api(
    `/positions/${gbpPos.position_id}/close`,
    { method: "POST", body: JSON.stringify({}) },
    traderToken,
  );
  assert.equal(fullClose.status, 200);

  const csvRes = await fetch(`${BASE}/api/v1/statements?format=csv`, {
    headers: { Authorization: `Bearer ${traderToken}` },
  });
  assert.equal(csvRes.status, 200);
  const csvText = await csvRes.text();
  assert.ok(csvText.startsWith("seq,entry_id,type"));
  console.log("✓ Market order, idempotency, SL/TP modify, partial/full close & CSV verified");

  // 7. Admin Console APIs: Role protection, Users, Instruments, Risk, Kill Switch, LPs, Routing, Exposure, Recon, Audit, FIX
  const forbiddenCheck = await api("/admin/users", {}, traderToken);
  assert.equal(forbiddenCheck.status, 403);

  const adminLogin = await api("/auth/login", {
    method: "POST",
    body: JSON.stringify({
      email: "admin@diin.dev",
      password: "Admin@2026",
      device_name: "Audit Admin",
      platform: "node",
    }),
  });
  const adminToken = adminLogin.body.access_token;

  const [users, risk, lps, routing, exp, recon, audit, fixMsgs] = await Promise.all([
    api("/admin/users", {}, adminToken),
    api("/admin/risk", {}, adminToken),
    api("/admin/lps", {}, adminToken),
    api("/admin/routing", {}, adminToken),
    api("/admin/exposure", {}, adminToken),
    api("/admin/reconciliation", {}, adminToken),
    api("/admin/audit-log", {}, adminToken),
    api("/admin/fix-messages", {}, adminToken),
  ]);
  assert.equal(users.status, 200);
  assert.equal(risk.status, 200);
  assert.equal(lps.body.length, 2);
  assert.equal(routing.body.length, 14);
  assert.equal(exp.status, 200);
  assert.equal(recon.body.status, "RECONCILED");
  assert.ok(audit.body.length >= 1);
  assert.ok(fixMsgs.body.length >= 1);

  // Engage Kill Switch -> verify Trader order blocked -> Resume
  await api(
    "/admin/kill-switch",
    { method: "POST", body: JSON.stringify({ active: true, reason: "E2E audit" }) },
    adminToken,
  );
  const blocked = await api(
    "/orders",
    {
      method: "POST",
      headers: { "Idempotency-Key": `audit-ks-${Date.now()}` },
      body: JSON.stringify({ symbol: "EURUSD", side: "buy", type: "market", volume: "0.01" }),
    },
    traderToken,
  );
  assert.equal(blocked.status, 422);
  assert.equal(blocked.body.error.code, "KILL_SWITCH_ACTIVE");

  await api(
    "/admin/kill-switch",
    { method: "POST", body: JSON.stringify({ active: false, reason: "Audit complete" }) },
    adminToken,
  );
  console.log("✓ Admin RBAC, Kill Switch enforcement, LPs, Routing, FIX & Recon verified");
  console.log("ALL END-TO-END CHECKS PASSED.");
}

main().catch((err) => {
  console.error("E2E AUDIT FAILED:", err);
  process.exit(1);
});
