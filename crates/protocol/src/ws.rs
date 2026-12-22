use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::rest::{AccountDto, OrderDto, PositionDto, QuoteDto};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WsEnvelope<T> {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub seq: u64,
    pub ts: DateTime<Utc>,
    pub data: T,
}

impl<T> WsEnvelope<T> {
    pub fn new(msg_type: impl Into<String>, seq: u64, data: T) -> Self {
        Self {
            msg_type: msg_type.into(),
            seq,
            ts: Utc::now(),
            data,
        }
    }
}

/// Client -> Server control frame over WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientCommand {
    Subscribe {
        symbols: Vec<String>,
        #[serde(default)]
        max_rate_ms: Option<u64>,
        #[serde(default)]
        last_seq: Option<u64>,
    },
    Ping {
        #[serde(default)]
        client_ts: Option<DateTime<Utc>>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WsSnapshotData {
    pub quotes: Vec<QuoteDto>,
    pub orders: Vec<OrderDto>,
    pub positions: Vec<PositionDto>,
    pub account: AccountDto,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WsAlertData {
    pub severity: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WsPongData {
    pub server_ts: DateTime<Utc>,
}
