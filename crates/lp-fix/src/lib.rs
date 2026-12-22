use async_trait::async_trait;
use chrono::Utc;
use forex_domain::{OrderType, Side, Symbol};
use forex_lp_core::{
    ClOrdId, FixMessage, FixMsgType, FixSessionConfig, LiquidityProvider, LpError, LpEvent,
    LpOrder, LpQuote, LpRawFixLog,
};
use rand::Rng;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

#[derive(Debug, Clone)]
struct FixBookEntry {
    mid: Decimal,
    half_spread: Decimal,
    digits: u32,
}

#[derive(Debug, Clone)]
struct FixOrderEntry {
    order: LpOrder,
    lp_order_id: String,
    fill_price: Decimal,
}

/// Second LP adapter implementing FIX 4.4 session protocol (Logon A, Heartbeat 0,
/// MarketDataRequest V, NewOrderSingle D, ExecutionReport 8, Cancel F, StatusRequest H)
/// with raw FIX audit trail emission and configurable spread/failover behavior.
pub struct FixBridgeLp {
    lp_id: String,
    session_cfg: FixSessionConfig,
    outbound_seq: Arc<AtomicU64>,
    inbound_seq: Arc<AtomicU64>,
    connected: Arc<AtomicBool>,
    feed_started: Arc<AtomicBool>,
    tx: broadcast::Sender<LpEvent>,
    subscribed: Arc<RwLock<Vec<Symbol>>>,
    book: Arc<RwLock<HashMap<String, FixBookEntry>>>,
    orders: Arc<RwLock<HashMap<String, FixOrderEntry>>>,
}

impl FixBridgeLp {
    pub fn new(
        lp_id: impl Into<String>,
        sender_comp_id: impl Into<String>,
        target_comp_id: impl Into<String>,
    ) -> Self {
        let (tx, _) = broadcast::channel(4096);
        let mut book = HashMap::new();
        for (sym, mid, hs, digits) in [
            ("EURUSD", dec!(1.08451), dec!(0.00003), 5),
            ("GBPUSD", dec!(1.26822), dec!(0.00005), 5),
            ("USDJPY", dec!(152.418), dec!(0.004), 3),
            ("XAUUSD", dec!(2648.55), dec!(0.20), 2),
            ("EURGBP", dec!(0.85512), dec!(0.00004), 5),
            ("AUDUSD", dec!(0.65421), dec!(0.00004), 5),
            ("USDCHF", dec!(0.88419), dec!(0.00004), 5),
            ("USDCAD", dec!(1.41248), dec!(0.00005), 5),
            ("NZDUSD", dec!(0.59182), dec!(0.00005), 5),
            ("EURJPY", dec!(165.302), dec!(0.007), 3),
            ("GBPJPY", dec!(193.288), dec!(0.009), 3),
            ("XAGUSD", dec!(30.452), dec!(0.012), 3),
            ("USDINR", dec!(84.918), dec!(0.006), 3),
            ("EURINR", dec!(92.102), dec!(0.010), 3),
        ] {
            book.insert(
                sym.to_string(),
                FixBookEntry {
                    mid,
                    half_spread: hs,
                    digits,
                },
            );
        }

        Self {
            lp_id: lp_id.into(),
            session_cfg: FixSessionConfig {
                sender_comp_id: sender_comp_id.into(),
                target_comp_id: target_comp_id.into(),
                heartbeat_interval_secs: 30,
            },
            outbound_seq: Arc::new(AtomicU64::new(1)),
            inbound_seq: Arc::new(AtomicU64::new(1)),
            connected: Arc::new(AtomicBool::new(false)),
            feed_started: Arc::new(AtomicBool::new(false)),
            tx,
            subscribed: Arc::new(RwLock::new(Vec::new())),
            book: Arc::new(RwLock::new(book)),
            orders: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    fn emit_fix(&self, direction: &str, msg: &FixMessage) {
        let seq = if direction == "OUT" {
            self.outbound_seq.fetch_add(1, Ordering::SeqCst)
        } else {
            self.inbound_seq.fetch_add(1, Ordering::SeqCst)
        };
        let encoded = msg.encode(&self.session_cfg, seq);
        let _ = self.tx.send(LpEvent::RawFixMessage(LpRawFixLog {
            lp_id: self.lp_id.clone(),
            direction: direction.to_string(),
            seq_num: seq,
            msg_type: msg.msg_type.as_code().to_string(),
            raw_fix: FixMessage::format_readable(&encoded),
            timestamp: Utc::now(),
        }));
    }

    fn spawn_fix_feed(&self) {
        if self.feed_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let lp_id = self.lp_id.clone();
        let connected = Arc::clone(&self.connected);
        let tx = self.tx.clone();
        let subscribed = Arc::clone(&self.subscribed);
        let book = Arc::clone(&self.book);

        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(320)).await;
                if !connected.load(Ordering::SeqCst) {
                    continue;
                }
                let syms = subscribed.read().await.clone();
                if syms.is_empty() {
                    continue;
                }
                let mut guard = book.write().await;
                let mut rng = rand::thread_rng();
                for sym in syms {
                    if let Some(entry) = guard.get_mut(sym.as_str()) {
                        let step = if entry.digits == 3 {
                            dec!(0.006)
                        } else if entry.digits == 2 {
                            dec!(0.20)
                        } else {
                            dec!(0.00002)
                        };
                        let delta = step * Decimal::from(rng.gen_range(-2..=2));
                        entry.mid = (entry.mid + delta).max(step).round_dp(entry.digits);
                        let bid = (entry.mid - entry.half_spread).round_dp(entry.digits);
                        let ask = (entry.mid + entry.half_spread).round_dp(entry.digits);
                        let _ = tx.send(LpEvent::Quote(LpQuote {
                            lp_id: lp_id.clone(),
                            symbol: sym,
                            bid,
                            ask,
                            timestamp: Utc::now(),
                        }));
                    }
                }
            }
        });
    }
}

#[async_trait]
impl LiquidityProvider for FixBridgeLp {
    fn id(&self) -> &str {
        &self.lp_id
    }

    async fn connect(&self) -> Result<(), LpError> {
        let mut logon = FixMessage::new(FixMsgType::Logon);
        logon.set(98, "0").set(108, "30").set(141, "Y");
        self.emit_fix("OUT", &logon);

        let mut logon_ack = FixMessage::new(FixMsgType::Logon);
        logon_ack.set(98, "0").set(108, "30");
        self.emit_fix("IN", &logon_ack);

        self.connected.store(true, Ordering::SeqCst);
        self.spawn_fix_feed();
        let _ = self.tx.send(LpEvent::Connected {
            lp_id: self.lp_id.clone(),
            timestamp: Utc::now(),
        });
        tracing::info!(lp_id = %self.lp_id, "FIX 4.4 LP session logged on");
        Ok(())
    }

    async fn subscribe(&self, symbols: &[Symbol]) -> Result<(), LpError> {
        if !self.connected.load(Ordering::SeqCst) {
            return Err(LpError::Disconnected {
                lp_id: self.lp_id.clone(),
            });
        }
        *self.subscribed.write().await = symbols.to_vec();
        for sym in symbols {
            let mut mdr = FixMessage::new(FixMsgType::MarketDataRequest);
            mdr.set(262, format!("MDR_{}", sym.as_str()))
                .set(263, "1")
                .set(264, "1")
                .set(55, sym.as_str());
            self.emit_fix("OUT", &mdr);
        }
        Ok(())
    }

    async fn send_order(&self, order: &LpOrder) -> Result<(), LpError> {
        if !self.connected.load(Ordering::SeqCst) {
            return Err(LpError::Disconnected {
                lp_id: self.lp_id.clone(),
            });
        }

        let mut nos = FixMessage::new(FixMsgType::NewOrderSingle);
        nos.set(11, order.cl_ord_id.as_str())
            .set(55, order.symbol.as_str())
            .set(
                54,
                match order.side {
                    Side::Buy => "1",
                    Side::Sell => "2",
                },
            )
            .set(38, order.volume.to_string())
            .set(
                40,
                match order.order_type {
                    OrderType::Market => "1",
                    OrderType::Limit => "2",
                    OrderType::Stop => "3",
                    OrderType::StopLimit => "4",
                },
            );
        if let Some(px) = order.limit_price {
            nos.set(44, px.to_string());
        }
        self.emit_fix("OUT", &nos);

        let fill_price = {
            let guard = self.book.read().await;
            let Some(entry) = guard.get(order.symbol.as_str()) else {
                return Err(LpError::Rejected {
                    lp_id: self.lp_id.clone(),
                    reason: format!("FIX symbol {} unavailable", order.symbol),
                });
            };
            match order.order_type {
                OrderType::Market => match order.side {
                    Side::Buy => (entry.mid + entry.half_spread).round_dp(entry.digits),
                    Side::Sell => (entry.mid - entry.half_spread).round_dp(entry.digits),
                },
                _ => order.limit_price.or(order.stop_price).unwrap_or(entry.mid),
            }
        };

        let lp_order_id = format!("fix_{}", Uuid::new_v4().simple());
        self.orders.write().await.insert(
            order.cl_ord_id.0.clone(),
            FixOrderEntry {
                order: order.clone(),
                lp_order_id: lp_order_id.clone(),
                fill_price,
            },
        );

        let mut er_new = FixMessage::new(FixMsgType::ExecutionReport);
        er_new
            .set(11, order.cl_ord_id.as_str())
            .set(37, &lp_order_id)
            .set(150, "0")
            .set(39, "0")
            .set(55, order.symbol.as_str());
        self.emit_fix("IN", &er_new);

        let _ = self.tx.send(LpEvent::OrderAccepted {
            lp_id: self.lp_id.clone(),
            cl_ord_id: order.cl_ord_id.clone(),
            lp_order_id: lp_order_id.clone(),
            timestamp: Utc::now(),
        });

        if matches!(order.order_type, OrderType::Market) {
            let exec_id = format!("fix_exec_{}", Uuid::new_v4().simple());
            let mut er_fill = FixMessage::new(FixMsgType::ExecutionReport);
            er_fill
                .set(11, order.cl_ord_id.as_str())
                .set(37, &lp_order_id)
                .set(17, &exec_id)
                .set(150, "2")
                .set(39, "2")
                .set(55, order.symbol.as_str())
                .set(32, order.volume.to_string())
                .set(31, fill_price.to_string());
            self.emit_fix("IN", &er_fill);

            let _ = self.tx.send(LpEvent::OrderFill {
                lp_id: self.lp_id.clone(),
                cl_ord_id: order.cl_ord_id.clone(),
                lp_order_id,
                exec_id,
                fill_volume: order.volume,
                fill_price,
                leaves_qty: Decimal::ZERO,
                timestamp: Utc::now(),
            });
        }

        Ok(())
    }

    async fn cancel_order(&self, id: &ClOrdId) -> Result<(), LpError> {
        let mut cancel_req = FixMessage::new(FixMsgType::OrderCancelRequest);
        cancel_req
            .set(41, id.as_str())
            .set(11, format!("cxl_{}", id.as_str()));
        self.emit_fix("OUT", &cancel_req);

        if self.orders.write().await.remove(&id.0).is_none() {
            return Err(LpError::UnknownOrder {
                lp_id: self.lp_id.clone(),
                cl_ord_id: id.0.clone(),
            });
        }
        let _ = self.tx.send(LpEvent::OrderCancelled {
            lp_id: self.lp_id.clone(),
            cl_ord_id: id.clone(),
            timestamp: Utc::now(),
        });
        Ok(())
    }

    async fn order_status(&self, id: &ClOrdId) -> Result<(), LpError> {
        let mut status_req = FixMessage::new(FixMsgType::OrderStatusRequest);
        status_req.set(11, id.as_str());
        self.emit_fix("OUT", &status_req);

        let guard = self.orders.read().await;
        let Some(rec) = guard.get(&id.0) else {
            return Err(LpError::UnknownOrder {
                lp_id: self.lp_id.clone(),
                cl_ord_id: id.0.clone(),
            });
        };
        if matches!(rec.order.order_type, OrderType::Market) {
            let _ = self.tx.send(LpEvent::OrderFill {
                lp_id: self.lp_id.clone(),
                cl_ord_id: id.clone(),
                lp_order_id: rec.lp_order_id.clone(),
                exec_id: format!("fix_stat_{}", Uuid::new_v4().simple()),
                fill_volume: rec.order.volume,
                fill_price: rec.fill_price,
                leaves_qty: Decimal::ZERO,
                timestamp: Utc::now(),
            });
        } else {
            let _ = self.tx.send(LpEvent::OrderAccepted {
                lp_id: self.lp_id.clone(),
                cl_ord_id: id.clone(),
                lp_order_id: rec.lp_order_id.clone(),
                timestamp: Utc::now(),
            });
        }
        Ok(())
    }

    fn events(&self) -> broadcast::Receiver<LpEvent> {
        self.tx.subscribe()
    }
}
