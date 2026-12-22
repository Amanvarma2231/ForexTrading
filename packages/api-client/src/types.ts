export interface ApiErrorEnvelope {
  error: {
    code: string;
    message: string;
    request_id: string;
  };
}

export interface LoginRequest {
  email: string;
  password: string;
  device_name: string;
  platform: string;
}

export interface LoginResponse {
  requires_2fa: boolean;
  challenge_token?: string;
  access_token?: string;
  refresh_token?: string;
  expires_in?: number;
  session_id?: string;
}

export interface AuthTokensResponse {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  session_id: string;
}

export interface UserProfileDto {
  user_id: string;
  email: string;
  full_name: string;
  role: string;
  group: string;
  two_fa_enabled: boolean;
  account_mode: string;
  compliance_banner: string;
}

export interface SessionDto {
  session_id: string;
  device_name: string;
  platform: string;
  created_at: string;
  last_seen_at: string;
  current: boolean;
}

export interface InstrumentDto {
  symbol: string;
  description: string;
  base_currency: string;
  quote_currency: string;
  digits: number;
  pip_size: string;
  contract_size: string;
  min_lot: string;
  max_lot: string;
  lot_step: string;
  margin_rate: string;
  markup_pips: string;
  swap_long: string;
  swap_short: string;
  trading_hours: string;
  enabled: boolean;
}

export interface QuoteDto {
  symbol: string;
  bid: string;
  ask: string;
  spread_pips: string;
  high_24h: string;
  low_24h: string;
  lp_id: string;
  stale: boolean;
  timestamp: string;
}

export interface CandleDto {
  time: number;
  open_time: string;
  open: string;
  high: string;
  low: string;
  close: string;
  volume: string;
}

export interface OrderPreviewRequest {
  symbol: string;
  side: "buy" | "sell";
  type: "market" | "limit" | "stop" | "stop_limit";
  volume: string;
  limit_price?: string;
  stop_price?: string;
}

export interface OrderPreviewResponse {
  symbol: string;
  estimated_price: string;
  required_margin: string;
  free_margin_after: string;
  pip_value: string;
  estimated_commission: string;
  sufficient_margin: boolean;
}

export interface PlaceOrderRequest {
  symbol: string;
  side: "buy" | "sell";
  type: "market" | "limit" | "stop" | "stop_limit";
  volume: string;
  time_in_force?: "GTC" | "IOC" | "FOK" | "DAY";
  limit_price?: string;
  stop_price?: string;
  max_slippage_points?: number;
  stop_loss?: string;
  take_profit?: string;
}

export interface PlaceOrderAcceptedResponse {
  order_id: string;
  status: string;
}

export interface OrderDto {
  order_id: string;
  client_order_id: string;
  symbol: string;
  side: "buy" | "sell";
  type: string;
  time_in_force: string;
  volume: string;
  filled_volume: string;
  remaining_volume: string;
  limit_price?: string;
  stop_price?: string;
  max_slippage_points?: number;
  stop_loss?: string;
  take_profit?: string;
  avg_fill_price?: string;
  status: string;
  lp_id?: string;
  reject_reason?: string;
  created_at: string;
  updated_at: string;
}

export interface PositionDto {
  position_id: string;
  symbol: string;
  side: "buy" | "sell";
  volume: string;
  open_price: string;
  current_price: string;
  stop_loss?: string;
  take_profit?: string;
  swap: string;
  commission: string;
  unrealized_pnl: string;
  lp_id: string;
  opened_at: string;
  updated_at: string;
}

export interface AccountDto {
  account_id: string;
  mode: string;
  status: string;
  currency: string;
  balance: string;
  equity: string;
  margin_used: string;
  free_margin: string;
  margin_level_pct?: string;
  unrealized_pnl: string;
  realized_pnl_today: string;
  leverage: number;
  margin_call_level_pct: string;
  stop_out_level_pct: string;
  kill_switch_active: boolean;
  updated_at: string;
}

export interface ExecutionDto {
  execution_id: string;
  order_id: string;
  lp_order_id: string;
  lp_id: string;
  symbol: string;
  side: string;
  volume: string;
  price: string;
  commission: string;
  executed_at: string;
}

export interface LedgerEntryDto {
  seq: number;
  entry_id: string;
  entry_type: string;
  amount: string;
  balance_after: string;
  reference_id: string;
  description: string;
  created_at: string;
}

export interface StatementResponse {
  account: AccountDto;
  generated_at: string;
  executions: ExecutionDto[];
  ledger: LedgerEntryDto[];
}

export interface AdminUserDto {
  user_id: string;
  email: string;
  full_name: string;
  role: string;
  group: string;
  two_fa_enabled: boolean;
  status: string;
  account_id: string;
  balance: string;
  equity: string;
}

export interface RiskLimitsDto {
  kill_switch_active: boolean;
  max_order_lots: string;
  max_net_exposure_lots: string;
  max_price_deviation_pips: string;
  margin_call_level_pct: string;
  stop_out_level_pct: string;
  stale_quote_ms: number;
  demo_mode_enforced: boolean;
}

export interface LpHealthDto {
  lp_id: string;
  protocol: string;
  connected: boolean;
  enabled: boolean;
  avg_latency_ms: number;
  fill_ratio_pct: string;
  quotes_per_sec: number;
  orders_sent: number;
  orders_rejected: number;
  priority_weight: number;
  last_heartbeat: string;
}

export interface ExposureRowDto {
  symbol: string;
  long_lots: string;
  short_lots: string;
  net_lots: string;
  net_notional_usd: string;
  unrealized_pnl: string;
}

export interface AuditLogDto {
  audit_id: string;
  actor_id: string;
  actor_role: string;
  action: string;
  target_type: string;
  target_id: string;
  details_json: string;
  created_at: string;
}

export interface ReconciliationReportDto {
  generated_at: string;
  internal_orders_count: number;
  internal_executions_count: number;
  total_client_balance: string;
  total_client_equity: string;
  total_net_exposure_usd: string;
  unmatched_orders: string[];
  ledger_balanced: boolean;
  status: string;
}

export interface RawFixLogDto {
  lp_id: string;
  direction: string;
  seq_num: number;
  msg_type: string;
  raw_fix: string;
  timestamp: string;
}

export interface WsEnvelope<T = unknown> {
  type: string;
  seq: number;
  ts: string;
  data: T;
}

export interface EnrollTwoFaResponse {
  secret_base32: string;
  otpauth_uri: string;
}

export interface RoutingSnapshotDto {
  symbol: string;
  best_buy_lp?: string;
  best_sell_lp?: string;
  bid?: string;
  ask?: string;
  spread_pips?: string;
}
