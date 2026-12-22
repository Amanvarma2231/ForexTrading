use chrono::Utc;
use forex_domain::{Account, AccountMode, AccountStatus, Instrument, Symbol};
use forex_oms::OrderManagementSystem;
use forex_protocol::{
    AccountDto, ExecutionDto, InstrumentDto, LedgerEntryDto, OrderDto, PositionDto, QuoteDto,
};
use prometheus::{Encoder, IntCounter, Registry, TextEncoder};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

use crate::auth::{hash_password, SessionRecord, TwoFaChallenge, UserRecord};
use crate::config::ServerConfig;

#[derive(Debug, Clone)]
pub struct SequencedBroadcast {
    pub seq: u64,
    pub account_id: Option<String>,
    pub symbol: Option<String>,
    pub msg_type: String,
    pub json_payload: String,
}

pub struct Metrics {
    pub registry: Registry,
    pub orders_submitted: IntCounter,
    pub quotes_broadcast: IntCounter,
    pub ws_connections: IntCounter,
}

impl Metrics {
    pub fn new() -> Self {
        let registry = Registry::new();
        let orders_submitted =
            IntCounter::new("forex_orders_submitted_total", "Total orders submitted")
                .unwrap_or_else(|_| {
                    IntCounter::new("orders_fallback", "fallback")
                        .unwrap_or_else(|_| unreachable!())
                });
        let quotes_broadcast =
            IntCounter::new("forex_quotes_broadcast_total", "Total quotes broadcast")
                .unwrap_or_else(|_| {
                    IntCounter::new("quotes_fallback", "fallback")
                        .unwrap_or_else(|_| unreachable!())
                });
        let ws_connections =
            IntCounter::new("forex_ws_connections_total", "Total WebSocket connections")
                .unwrap_or_else(|_| {
                    IntCounter::new("ws_fallback", "fallback").unwrap_or_else(|_| unreachable!())
                });

        let _ = registry.register(Box::new(orders_submitted.clone()));
        let _ = registry.register(Box::new(quotes_broadcast.clone()));
        let _ = registry.register(Box::new(ws_connections.clone()));

        Self {
            registry,
            orders_submitted,
            quotes_broadcast,
            ws_connections,
        }
    }

    pub fn render(&self) -> String {
        let encoder = TextEncoder::new();
        let metric_families = self.registry.gather();
        let mut buffer = Vec::new();
        if encoder.encode(&metric_families, &mut buffer).is_ok() {
            String::from_utf8_lossy(&buffer).to_string()
        } else {
            String::new()
        }
    }
}

pub struct AppState {
    pub config: ServerConfig,
    pub oms: Arc<OrderManagementSystem>,
    pub users: Arc<RwLock<HashMap<String, UserRecord>>>,
    pub sessions: Arc<RwLock<HashMap<String, SessionRecord>>>,
    pub two_fa_challenges: Arc<RwLock<HashMap<String, TwoFaChallenge>>>,
    pub ws_seq: Arc<AtomicU64>,
    pub ws_history: Arc<RwLock<VecDeque<SequencedBroadcast>>>,
    pub ws_tx: broadcast::Sender<SequencedBroadcast>,
    pub metrics: Arc<Metrics>,
}

impl AppState {
    pub async fn seed_demo_data(&self) {
        let trader_hash = hash_password("Trader@2026").unwrap_or_default();
        let trader_2fa_hash = hash_password("Trader@2026").unwrap_or_default();
        let admin_hash = hash_password("Admin@2026").unwrap_or_default();

        let trader = UserRecord {
            user_id: "usr_trader_1".into(),
            email: "trader@diin.dev".into(),
            full_name: "Arjun Mehta (Demo Trader)".into(),
            password_hash: trader_hash,
            role: "trader".into(),
            group: "retail_demo".into(),
            two_fa_enabled: false,
            totp_secret_base32: Some("JBSWY3DPEHPK3PXP".into()),
            status: "active".into(),
            account_id: "acc_demo_1001".into(),
        };

        let trader_2fa = UserRecord {
            user_id: "usr_trader_2fa".into(),
            email: "trader2fa@diin.dev".into(),
            full_name: "Priya Nair (2FA Demo)".into(),
            password_hash: trader_2fa_hash,
            role: "trader".into(),
            group: "pro_demo".into(),
            two_fa_enabled: true,
            totp_secret_base32: Some("JBSWY3DPEHPK3PXP".into()),
            status: "active".into(),
            account_id: "acc_demo_1002".into(),
        };

        let admin = UserRecord {
            user_id: "usr_admin_1".into(),
            email: "admin@diin.dev".into(),
            full_name: "Diin Risk & Desk Admin".into(),
            password_hash: admin_hash,
            role: "admin".into(),
            group: "desk_ops".into(),
            two_fa_enabled: false,
            totp_secret_base32: None,
            status: "active".into(),
            account_id: "acc_admin_1000".into(),
        };

        let mut users_guard = self.users.write().await;
        users_guard.insert(trader.user_id.clone(), trader);
        users_guard.insert(trader_2fa.user_id.clone(), trader_2fa);
        users_guard.insert(admin.user_id.clone(), admin);
        drop(users_guard);

        for (acc_id, uid, bal) in [
            ("acc_demo_1001", "usr_trader_1", dec!(50000.00)),
            ("acc_demo_1002", "usr_trader_2fa", dec!(75000.00)),
            ("acc_admin_1000", "usr_admin_1", dec!(100000.00)),
        ] {
            self.oms
                .seed_account(Account {
                    account_id: acc_id.into(),
                    user_id: uid.into(),
                    mode: AccountMode::Demo,
                    status: AccountStatus::Active,
                    currency: "USD".into(),
                    balance: bal,
                    equity: bal,
                    margin_used: Decimal::ZERO,
                    free_margin: bal,
                    margin_level_pct: None,
                    unrealized_pnl: Decimal::ZERO,
                    realized_pnl_today: Decimal::ZERO,
                    leverage: 30,
                    margin_call_level_pct: dec!(100.00),
                    stop_out_level_pct: dec!(50.00),
                    updated_at: Utc::now(),
                })
                .await;
        }
    }

    pub async fn publish_ws_event(
        &self,
        msg_type: &str,
        account_id: Option<String>,
        symbol: Option<String>,
        data_json: serde_json::Value,
    ) {
        let seq = self.ws_seq.fetch_add(1, Ordering::SeqCst);
        let envelope = serde_json::json!({
            "type": msg_type,
            "seq": seq,
            "ts": Utc::now(),
            "data": data_json,
        });
        let payload = envelope.to_string();
        let item = SequencedBroadcast {
            seq,
            account_id,
            symbol,
            msg_type: msg_type.to_string(),
            json_payload: payload,
        };

        {
            let mut hist = self.ws_history.write().await;
            hist.push_back(item.clone());
            while hist.len() > 2000 {
                hist.pop_front();
            }
        }
        let _ = self.ws_tx.send(item);
    }
}

pub fn default_instruments() -> Vec<Instrument> {
    let make = |sym: &str,
                desc: &str,
                digits: u32,
                pip_size: Decimal,
                contract_size: Decimal,
                margin_rate: Decimal,
                swap_long: Decimal,
                swap_short: Decimal| Instrument {
        symbol: Symbol::new(sym).unwrap_or_else(|_| unreachable!()),
        description: desc.into(),
        base_currency: sym[..3].to_string(),
        quote_currency: sym[3..6].to_string(),
        digits,
        pip_size,
        contract_size,
        min_lot: dec!(0.01),
        max_lot: dec!(50.00),
        lot_step: dec!(0.01),
        margin_rate,
        markup_pips: dec!(0.2),
        swap_long,
        swap_short,
        trading_hours: "Sun 22:00 - Fri 22:00 UTC".into(),
        enabled: true,
    };

    vec![
        make(
            "EURUSD",
            "Euro / US Dollar",
            5,
            dec!(0.0001),
            dec!(100000),
            dec!(0.0333),
            dec!(-4.8),
            dec!(1.9),
        ),
        make(
            "GBPUSD",
            "British Pound / US Dollar",
            5,
            dec!(0.0001),
            dec!(100000),
            dec!(0.0333),
            dec!(-3.2),
            dec!(0.8),
        ),
        make(
            "USDJPY",
            "US Dollar / Japanese Yen",
            3,
            dec!(0.01),
            dec!(100000),
            dec!(0.0333),
            dec!(5.4),
            dec!(-8.1),
        ),
        make(
            "USDCHF",
            "US Dollar / Swiss Franc",
            5,
            dec!(0.0001),
            dec!(100000),
            dec!(0.0333),
            dec!(3.1),
            dec!(-5.5),
        ),
        make(
            "USDCAD",
            "US Dollar / Canadian Dollar",
            5,
            dec!(0.0001),
            dec!(100000),
            dec!(0.0333),
            dec!(1.4),
            dec!(-4.2),
        ),
        make(
            "AUDUSD",
            "Australian Dollar / US Dollar",
            5,
            dec!(0.0001),
            dec!(100000),
            dec!(0.0333),
            dec!(-2.9),
            dec!(0.7),
        ),
        make(
            "NZDUSD",
            "New Zealand Dollar / US Dollar",
            5,
            dec!(0.0001),
            dec!(100000),
            dec!(0.0333),
            dec!(-2.4),
            dec!(0.5),
        ),
        make(
            "EURGBP",
            "Euro / British Pound",
            5,
            dec!(0.0001),
            dec!(100000),
            dec!(0.0333),
            dec!(-2.1),
            dec!(0.4),
        ),
        make(
            "EURJPY",
            "Euro / Japanese Yen",
            3,
            dec!(0.01),
            dec!(100000),
            dec!(0.0333),
            dec!(2.8),
            dec!(-6.2),
        ),
        make(
            "GBPJPY",
            "British Pound / Japanese Yen",
            3,
            dec!(0.01),
            dec!(100000),
            dec!(0.0333),
            dec!(3.4),
            dec!(-7.1),
        ),
        make(
            "XAUUSD",
            "Gold Spot / US Dollar",
            2,
            dec!(0.01),
            dec!(100),
            dec!(0.0500),
            dec!(-12.5),
            dec!(3.2),
        ),
        make(
            "XAGUSD",
            "Silver Spot / US Dollar",
            3,
            dec!(0.001),
            dec!(5000),
            dec!(0.0500),
            dec!(-6.2),
            dec!(1.1),
        ),
        make(
            "USDINR",
            "US Dollar / Indian Rupee",
            3,
            dec!(0.01),
            dec!(100000),
            dec!(0.0500),
            dec!(-4.0),
            dec!(1.2),
        ),
        make(
            "EURINR",
            "Euro / Indian Rupee",
            3,
            dec!(0.01),
            dec!(100000),
            dec!(0.0500),
            dec!(-5.1),
            dec!(1.4),
        ),
    ]
}

pub fn map_instrument(i: &Instrument) -> InstrumentDto {
    InstrumentDto {
        symbol: i.symbol.to_string(),
        description: i.description.clone(),
        base_currency: i.base_currency.clone(),
        quote_currency: i.quote_currency.clone(),
        digits: i.digits,
        pip_size: i.pip_size.to_string(),
        contract_size: i.contract_size.to_string(),
        min_lot: i.min_lot.to_string(),
        max_lot: i.max_lot.to_string(),
        lot_step: i.lot_step.to_string(),
        margin_rate: i.margin_rate.to_string(),
        markup_pips: i.markup_pips.to_string(),
        swap_long: i.swap_long.to_string(),
        swap_short: i.swap_short.to_string(),
        trading_hours: i.trading_hours.clone(),
        enabled: i.enabled,
    }
}

pub fn map_quote(q: &forex_domain::Quote, stale: bool) -> QuoteDto {
    QuoteDto {
        symbol: q.symbol.to_string(),
        bid: q.bid.to_string(),
        ask: q.ask.to_string(),
        spread_pips: q.spread_pips.to_string(),
        high_24h: q.high_24h.to_string(),
        low_24h: q.low_24h.to_string(),
        lp_id: q.lp_id.clone(),
        stale,
        timestamp: q.timestamp,
    }
}

pub fn map_order(o: &forex_domain::Order) -> OrderDto {
    OrderDto {
        order_id: o.order_id.clone(),
        client_order_id: o.client_order_id.clone(),
        symbol: o.symbol.to_string(),
        side: o.side.to_string(),
        order_type: o.order_type.to_string(),
        time_in_force: o.time_in_force.to_string(),
        volume: o.volume.to_string(),
        filled_volume: o.filled_volume.to_string(),
        remaining_volume: o.remaining_volume.to_string(),
        limit_price: o.limit_price.map(|v| v.to_string()),
        stop_price: o.stop_price.map(|v| v.to_string()),
        max_slippage_points: o.max_slippage_points,
        stop_loss: o.stop_loss.map(|v| v.to_string()),
        take_profit: o.take_profit.map(|v| v.to_string()),
        avg_fill_price: o.avg_fill_price.map(|v| v.to_string()),
        status: o.status.to_string(),
        lp_id: o.lp_id.clone(),
        reject_reason: o.reject_reason.clone(),
        created_at: o.created_at,
        updated_at: o.updated_at,
    }
}

pub fn map_position(p: &forex_domain::Position) -> PositionDto {
    PositionDto {
        position_id: p.position_id.clone(),
        symbol: p.symbol.to_string(),
        side: p.side.to_string(),
        volume: p.volume.to_string(),
        open_price: p.open_price.to_string(),
        current_price: p.current_price.to_string(),
        stop_loss: p.stop_loss.map(|v| v.to_string()),
        take_profit: p.take_profit.map(|v| v.to_string()),
        swap: p.swap.to_string(),
        commission: p.commission.to_string(),
        unrealized_pnl: p.unrealized_pnl.to_string(),
        lp_id: p.lp_id.clone(),
        opened_at: p.opened_at,
        updated_at: p.updated_at,
    }
}

pub fn map_account(a: &Account, kill_switch_active: bool) -> AccountDto {
    AccountDto {
        account_id: a.account_id.clone(),
        mode: match a.mode {
            AccountMode::Demo => "demo".into(),
            AccountMode::Live => "live".into(),
        },
        status: match a.status {
            AccountStatus::Active => "active".into(),
            AccountStatus::MarginCall => "margin_call".into(),
            AccountStatus::Suspended => "suspended".into(),
            AccountStatus::Closed => "closed".into(),
        },
        currency: a.currency.clone(),
        balance: a.balance.to_string(),
        equity: a.equity.to_string(),
        margin_used: a.margin_used.to_string(),
        free_margin: a.free_margin.to_string(),
        margin_level_pct: a.margin_level_pct.map(|v| v.to_string()),
        unrealized_pnl: a.unrealized_pnl.to_string(),
        realized_pnl_today: a.realized_pnl_today.to_string(),
        leverage: a.leverage,
        margin_call_level_pct: a.margin_call_level_pct.to_string(),
        stop_out_level_pct: a.stop_out_level_pct.to_string(),
        kill_switch_active,
        updated_at: a.updated_at,
    }
}

pub fn map_execution(e: &forex_domain::Execution) -> ExecutionDto {
    ExecutionDto {
        execution_id: e.execution_id.clone(),
        order_id: e.order_id.clone(),
        lp_order_id: e.lp_order_id.clone(),
        lp_id: e.lp_id.clone(),
        symbol: e.symbol.to_string(),
        side: e.side.to_string(),
        volume: e.volume.to_string(),
        price: e.price.to_string(),
        commission: e.commission.to_string(),
        executed_at: e.executed_at,
    }
}

pub fn map_ledger(l: &forex_domain::LedgerEntry) -> LedgerEntryDto {
    LedgerEntryDto {
        seq: l.seq,
        entry_id: l.entry_id.clone(),
        entry_type: format!("{:?}", l.entry_type).to_ascii_lowercase(),
        amount: l.amount.to_string(),
        balance_after: l.balance_after.to_string(),
        reference_id: l.reference_id.clone(),
        description: l.description.clone(),
        created_at: l.created_at,
    }
}
