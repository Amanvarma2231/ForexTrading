#!/usr/bin/env bash
set -euo pipefail

API_URL="${API_URL:-http://127.0.0.1:8080}"
IDEM_KEY="curl-mobile-$(date +%s)"

echo "1) Login via /api/v1/auth/login"
TOKEN=$(curl -sS -X POST "$API_URL/api/v1/auth/login" \
  -H "Content-Type: application/json" \
  -d '{"email":"trader@diin.dev","password":"Trader@2026","device_name":"curl-mobile","platform":"android"}' \
  | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8')); if(!d.access_token) process.exit(1); console.log(d.access_token);")

echo "2) Instruments"
curl -sS "$API_URL/api/v1/instruments" -H "Authorization: Bearer $TOKEN" | head -c 250
echo ""

echo "3) Place 0.10 EURUSD BUY (Idempotency-Key: $IDEM_KEY)"
curl -sS -X POST "$API_URL/api/v1/orders" \
  -H "Authorization: Bearer $TOKEN" \
  -H "Idempotency-Key: $IDEM_KEY" \
  -H "Content-Type: application/json" \
  -d '{"symbol":"EURUSD","side":"buy","type":"market","volume":"0.10","max_slippage_points":10}'
echo ""

sleep 0.2
echo "4) Positions"
curl -sS "$API_URL/api/v1/positions" -H "Authorization: Bearer $TOKEN"
echo ""
