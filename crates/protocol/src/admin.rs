use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AdminUserDto {
    pub user_id: String,
    pub email: String,
    pub full_name: String,
    pub role: String,
    pub group: String,
    pub two_fa_enabled: bool,
    pub status: String,
    pub account_id: String,
    pub balance: String,
    pub equity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateUserAdminRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateInstrumentAdminRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_lot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_lot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markup_pips: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swap_long: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swap_short: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trading_hours: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RiskLimitsDto {
    pub kill_switch_active: bool,
    pub max_order_lots: String,
    pub max_net_exposure_lots: String,
    pub max_price_deviation_pips: String,
    pub margin_call_level_pct: String,
    pub stop_out_level_pct: String,
    pub stale_quote_ms: u64,
    pub demo_mode_enforced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateRiskLimitsRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_order_lots: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_net_exposure_lots: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_price_deviation_pips: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_call_level_pct: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_out_level_pct: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale_quote_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct KillSwitchRequest {
    pub active: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LpHealthDto {
    pub lp_id: String,
    pub protocol: String,
    pub connected: bool,
    pub enabled: bool,
    pub avg_latency_ms: u64,
    pub fill_ratio_pct: String,
    pub quotes_per_sec: u64,
    pub orders_sent: u64,
    pub orders_rejected: u64,
    pub priority_weight: u32,
    pub last_heartbeat: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LpToggleRequest {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ExposureRowDto {
    pub symbol: String,
    pub long_lots: String,
    pub short_lots: String,
    pub net_lots: String,
    pub net_notional_usd: String,
    pub unrealized_pnl: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AuditLogDto {
    pub audit_id: String,
    pub actor_id: String,
    pub actor_role: String,
    pub action: String,
    pub target_type: String,
    pub target_id: String,
    pub details_json: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReconciliationReportDto {
    pub generated_at: DateTime<Utc>,
    pub internal_orders_count: usize,
    pub internal_executions_count: usize,
    pub total_client_balance: String,
    pub total_client_equity: String,
    pub total_net_exposure_usd: String,
    pub unmatched_orders: Vec<String>,
    pub ledger_balanced: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RoutingSnapshotDto {
    pub symbol: String,
    pub best_buy_lp: Option<String>,
    pub best_sell_lp: Option<String>,
    pub bid: Option<String>,
    pub ask: Option<String>,
    pub spread_pips: Option<String>,
}
