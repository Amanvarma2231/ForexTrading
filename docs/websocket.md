# WebSocket Protocol Specification (`/api/v1/ws`)

## Connection
```
GET /api/v1/ws?token=<access_token>&last_seq=<optional_u64>&symbols=<comma_sep>&rate_ms=<optional_u64>
```

## Mandatory Compatibility Rules
1. All prices, volumes, balances, and P&L values are encoded as **decimal strings** (never JSON floats).
2. All timestamps are **UTC ISO 8601** (`2026-12-15T09:30:00.123Z`).
3. Every server broadcast carries a monotonically increasing `seq` number.
4. On reconnect, if `last_seq` is within the server replay window, missed frames are replayed in order; otherwise the server emits a fresh `snapshot` message.
5. Clients ignore unknown fields; breaking changes move to `/api/v2`.
6. No Tauri-specific or desktop-specific fields appear anywhere in the protocol.

## Server -> Client Envelope
```json
{
  "type": "order.updated",
  "seq": 48213,
  "ts": "2026-12-15T09:30:00.123Z",
  "data": {
    "order_id": "ord_1001",
    "status": "filled",
    "filled_volume": "0.10",
    "avg_price": "1.08452"
  }
}
```

### Event Types
- `snapshot`: `{ quotes, orders, positions, account }`
- `quote.tick`: `QuoteDto`
- `order.updated`: `OrderDto`
- `position.updated`: `PositionDto & { closed?: boolean }`
- `account.updated`: `AccountDto`
- `alert.created`: `{ severity, code, message }`
- `pong`: `{ server_ts }`

## Client -> Server Commands
```json
{
  "type": "subscribe",
  "symbols": ["EURUSD", "GBPUSD"],
  "max_rate_ms": 250,
  "last_seq": 48210
}
```
```json
{
  "type": "ping",
  "client_ts": "2026-12-15T09:30:00.000Z"
}
```
