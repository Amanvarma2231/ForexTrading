#!/usr/bin/env node
// Proves the complete trade flow works through the public /api/v1 API alone
// (no desktop/Tauri app required), ready for a future mobile client.

const BASE_URL = process.env.API_URL || "http://127.0.0.1:8080";

async function req(path, opts = {}, token) {
  const headers = { "Content-Type": "application/json", ...(opts.headers || {}) };
  if (token) headers["Authorization"] = `Bearer ${token}`;
  const res = await fetch(`${BASE_URL}/api/v1${path}`, { ...opts, headers });
  const body = await res.json();
  if (!res.ok) {
    throw new Error(`${path} failed (${res.status}): ${JSON.stringify(body)}`);
  }
  return body;
}

async function main() {
  console.log("1. Logging in as mobile client...");
  const login = await req("/auth/login", {
    method: "POST",
    body: JSON.stringify({
      email: process.env.DEMO_EMAIL || "trader@diin.dev",
      password: process.env.DEMO_PASSWORD || "Trader@2026",
      device_name: "Mobile API Client",
      platform: "ios",
    }),
  });
  const token = login.access_token;
  if (!token) throw new Error("Expected access_token");
  console.log("   Authenticated. Session:", login.session_id);

  console.log("2. Fetching instruments & live quotes...");
  const [instruments, quotes] = await Promise.all([
    req("/instruments", {}, token),
    req("/quotes", {}, token),
  ]);
  console.log(`   Loaded ${instruments.length} instruments, ${quotes.length} live quotes.`);

  console.log("3. Previewing margin for 0.10 EURUSD BUY...");
  const preview = await req(
    "/orders/preview",
    {
      method: "POST",
      body: JSON.stringify({
        symbol: "EURUSD",
        side: "buy",
        type: "market",
        volume: "0.10",
      }),
    },
    token,
  );
  console.log("   Preview:", preview);

  const idemKey = `mobile-${Date.now()}`;
  console.log("4. Placing market order with Idempotency-Key:", idemKey);
  const accepted = await req(
    "/orders",
    {
      method: "POST",
      headers: { "Idempotency-Key": idemKey },
      body: JSON.stringify({
        symbol: "EURUSD",
        side: "buy",
        type: "market",
        volume: "0.10",
        max_slippage_points: 10,
      }),
    },
    token,
  );
  console.log("   Accepted:", accepted);

  // Idempotency retry check
  const retry = await req(
    "/orders",
    {
      method: "POST",
      headers: { "Idempotency-Key": idemKey },
      body: JSON.stringify({
        symbol: "EURUSD",
        side: "buy",
        type: "market",
        volume: "0.10",
      }),
    },
    token,
  );
  if (retry.order_id !== accepted.order_id) {
    throw new Error("Idempotency check failed!");
  }
  console.log("   Idempotency retry returned identical order_id:", retry.order_id);

  await new Promise((r) => setTimeout(r, 150));

  const positions = await req("/positions", {}, token);
  console.log("5. Open positions:", positions);

  if (positions.length > 0) {
    const posId = positions[0].position_id;
    console.log("6. Closing position:", posId);
    const closed = await req(
      `/positions/${posId}/close`,
      { method: "POST", body: JSON.stringify({}) },
      token,
    );
    console.log("   Closed:", closed);
  }

  const account = await req("/account", {}, token);
  console.log("7. Final account snapshot:", {
    mode: account.mode,
    balance: account.balance,
    equity: account.equity,
    free_margin: account.free_margin,
  });
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
