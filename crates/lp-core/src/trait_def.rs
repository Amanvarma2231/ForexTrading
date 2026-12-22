use async_trait::async_trait;
use chrono::{DateTime, Utc};
use forex_domain::{OrderType, Side, Symbol, TimeInForce};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::broadcast;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ClOrdId(pub String);

impl ClOrdId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Error, Clone)]
pub enum LpError {
    #[error("LP '{lp_id}' disconnected")]
    Disconnected { lp_id: String },

    #[error("LP '{lp_id}' rejected order: {reason}")]
    Rejected { lp_id: String, reason: String },

    #[error("LP '{lp_id}' request timed out for order {cl_ord_id}")]
    Timeout { lp_id: String, cl_ord_id: String },

    #[error("LP '{lp_id}' unknown order {cl_ord_id}")]
    UnknownOrder { lp_id: String, cl_ord_id: String },

    #[error("LP '{lp_id}' protocol error: {message}")]
    Protocol { lp_id: String, message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LpOrder {
    pub cl_ord_id: ClOrdId,
    pub symbol: Symbol,
    pub side: Side,
    pub order_type: OrderType,
    pub time_in_force: TimeInForce,
    pub volume: Decimal,
    pub limit_price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
    pub max_slippage_points: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LpQuote {
    pub lp_id: String,
    pub symbol: Symbol,
    pub bid: Decimal,
    pub ask: Decimal,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LpRawFixLog {
    pub lp_id: String,
    pub direction: String,
    pub seq_num: u64,
    pub msg_type: String,
    pub raw_fix: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LpEvent {
    Connected {
        lp_id: String,
        timestamp: DateTime<Utc>,
    },
    Disconnected {
        lp_id: String,
        reason: String,
        timestamp: DateTime<Utc>,
    },
    Quote(LpQuote),
    OrderAccepted {
        lp_id: String,
        cl_ord_id: ClOrdId,
        lp_order_id: String,
        timestamp: DateTime<Utc>,
    },
    OrderFill {
        lp_id: String,
        cl_ord_id: ClOrdId,
        lp_order_id: String,
        exec_id: String,
        fill_volume: Decimal,
        fill_price: Decimal,
        leaves_qty: Decimal,
        timestamp: DateTime<Utc>,
    },
    OrderRejected {
        lp_id: String,
        cl_ord_id: ClOrdId,
        reason: String,
        timestamp: DateTime<Utc>,
    },
    OrderCancelled {
        lp_id: String,
        cl_ord_id: ClOrdId,
        timestamp: DateTime<Utc>,
    },
    RawFixMessage(LpRawFixLog),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LpStats {
    pub lp_id: String,
    pub protocol: String,
    pub connected: bool,
    pub enabled: bool,
    pub avg_latency_ms: u64,
    pub fill_ratio_pct: Decimal,
    pub quotes_per_sec: u64,
    pub orders_sent: u64,
    pub orders_rejected: u64,
    pub priority_weight: u32,
    pub last_heartbeat: DateTime<Utc>,
}

/// Core Liquidity Provider abstraction required by architecture spec (Section 7).
#[async_trait]
pub trait LiquidityProvider: Send + Sync {
    fn id(&self) -> &str;
    async fn connect(&self) -> Result<(), LpError>;
    async fn subscribe(&self, symbols: &[Symbol]) -> Result<(), LpError>;
    async fn send_order(&self, order: &LpOrder) -> Result<(), LpError>;
    async fn cancel_order(&self, id: &ClOrdId) -> Result<(), LpError>;
    async fn order_status(&self, id: &ClOrdId) -> Result<(), LpError>;
    fn events(&self) -> broadcast::Receiver<LpEvent>;
}
