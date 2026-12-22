#!/usr/bin/env node
// Load & latency verification script for Section 8 targets (p99 order processing & quote streaming).

const BASE_URL = process.env.API_URL || "http://127.0.0.1:8080";
const WORKERS = Number(process.env.LOAD_WORKERS || 25);
const ORDERS_PER_WORKER = Number(process.env.ORDERS_PER_WORKER || 4);

async function postJson(path, body, token, extraHeaders = {}) {
  const headers = { "Content-Type": "application/json", ...extraHeaders };
  if (token) headers.Authorization = `Bearer ${token}`;
  const start = performance.now();
  const res = await fetch(`${BASE_URL}/api/v1${path}`, {
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
  const elapsedMs = performance.now() - start;
  return { ok: res.ok, status: res.status, elapsedMs, body: await res.json() };
}

async function runWorker(id, latencies) {
  const login = await postJson("/auth/login", {
    email: "trader@diin.dev",
    password: "Trader@2026",
    device_name: `load-worker-${id}`,
    platform: "load-test",
  });
  const token = login.body?.access_token;
  if (!token) throw new Error(`Worker ${id} failed login`);

  for (let i = 0; i < ORDERS_PER_WORKER; i++) {
    const res = await postJson(
      "/orders",
      {
        symbol: "EURUSD",
        side: i % 2 === 0 ? "buy" : "sell",
        type: "market",
        volume: "0.01",
      },
      token,
      { "Idempotency-Key": `load-${id}-${i}-${Date.now()}` },
    );
    if (res.ok) latencies.push(res.elapsedMs);
  }
}

async function main() {
  const latencies = [];
  const t0 = performance.now();
  await Promise.all(
    Array.from({ length: WORKERS }, (_, idx) => runWorker(idx, latencies)),
  );
  const totalSec = (performance.now() - t0) / 1000;
  latencies.sort((a, b) => a - b);
  const p50 = latencies[Math.floor(latencies.length * 0.5)] || 0;
  const p99 = latencies[Math.floor(latencies.length * 0.99)] || 0;
  console.log({
    workers: WORKERS,
    orders_completed: latencies.length,
    total_sec: totalSec.toFixed(2),
    p50_ms: p50.toFixed(2),
    p99_ms: p99.toFixed(2),
  });
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
