use async_trait::async_trait;
use chrono::Utc;
use forex_domain::{OrderType, Side, Symbol};
use forex_lp_core::{ClOrdId, LiquidityProvider, LpError, LpEvent, LpOrder, LpQuote};
use rand::Rng;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct SimulatorConfig {
    pub lp_id: String,
    pub tick_interval_ms: u64,
    pub fill_delay_ms: u64,
    pub partial_fill_ratio: Option<Decimal>,
    pub reject_next_order: bool,
    pub simulate_timeout_next: bool,
}

impl Default for SimulatorConfig {
    fn default() -> Self {
        Self {
            lp_id: "LP-SIM-A".to_string(),
            tick_interval_ms: 250,
            fill_delay_ms: 12,
            partial_fill_ratio: None,
            reject_next_order: false,
            simulate_timeout_next: false,
        }
    }
}

#[derive(Debug, Clone)]
struct SimBookPrice {
    mid: Decimal,
    half_spread: Decimal,
    pip_step: Decimal,
    digits: u32,
}

#[derive(Debug, Clone)]
struct SimOrderRecord {
    order: LpOrder,
    lp_order_id: String,
    filled_volume: Decimal,
    avg_price: Decimal,
    status_resolved: bool,
}

pub struct SimulatorLp {
    config: Arc<RwLock<SimulatorConfig>>,
    lp_id: String,
    connected: Arc<AtomicBool>,
    feed_started: Arc<AtomicBool>,
    tx: broadcast::Sender<LpEvent>,
    subscribed: Arc<RwLock<Vec<Symbol>>>,
    book: Arc<RwLock<HashMap<String, SimBookPrice>>>,
    orders: Arc<RwLock<HashMap<String, SimOrderRecord>>>,
}

impl SimulatorLp {
    pub fn new(config: SimulatorConfig) -> Self {
        let (tx, _) = broadcast::channel(4096);
        let lp_id = config.lp_id.clone();

        let mut initial_book = HashMap::new();
        initial_book.insert(
            "EURUSD".to_string(),
            SimBookPrice {
                mid: dec!(1.08450),
                half_spread: dec!(0.00004),
                pip_step: dec!(0.00003),
                digits: 5,
            },
        );
        initial_book.insert(
            "GBPUSD".to_string(),
            SimBookPrice {
                mid: dec!(1.26820),
                half_spread: dec!(0.00006),
                pip_step: dec!(0.00004),
                digits: 5,
            },
        );
        initial_book.insert(
            "USDJPY".to_string(),
            SimBookPrice {
                mid: dec!(152.420),
                half_spread: dec!(0.005),
                pip_step: dec!(0.008),
                digits: 3,
            },
        );
        initial_book.insert(
            "XAUUSD".to_string(),
            SimBookPrice {
                mid: dec!(2648.50),
                half_spread: dec!(0.18),
                pip_step: dec!(0.25),
                digits: 2,
            },
        );
        initial_book.insert(
            "EURGBP".to_string(),
            SimBookPrice {
                mid: dec!(0.85510),
                half_spread: dec!(0.00005),
                pip_step: dec!(0.00003),
                digits: 5,
            },
        );
        initial_book.insert(
            "AUDUSD".to_string(),
            SimBookPrice {
                mid: dec!(0.65420),
                half_spread: dec!(0.00005),
                pip_step: dec!(0.00003),
                digits: 5,
            },
        );
        for (sym, mid, hs, ps, dg) in [
            ("USDCHF", dec!(0.88420), dec!(0.00005), dec!(0.00003), 5),
            ("USDCAD", dec!(1.41250), dec!(0.00006), dec!(0.00003), 5),
            ("NZDUSD", dec!(0.59180), dec!(0.00006), dec!(0.00003), 5),
            ("EURJPY", dec!(165.300), dec!(0.008), dec!(0.010), 3),
            ("GBPJPY", dec!(193.290), dec!(0.010), dec!(0.012), 3),
            ("XAGUSD", dec!(30.450), dec!(0.015), dec!(0.020), 3),
            ("USDINR", dec!(84.920), dec!(0.008), dec!(0.005), 3),
            ("EURINR", dec!(92.100), dec!(0.012), dec!(0.007), 3),
        ] {
            initial_book.insert(
                sym.to_string(),
                SimBookPrice {
                    mid,
                    half_spread: hs,
                    pip_step: ps,
                    digits: dg,
                },
            );
        }

        Self {
            config: Arc::new(RwLock::new(config)),
            lp_id,
            connected: Arc::new(AtomicBool::new(false)),
            feed_started: Arc::new(AtomicBool::new(false)),
            tx,
            subscribed: Arc::new(RwLock::new(Vec::new())),
            book: Arc::new(RwLock::new(initial_book)),
            orders: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn set_reject_next(&self, reject: bool) {
        self.config.write().await.reject_next_order = reject;
    }

    pub async fn set_partial_fill_ratio(&self, ratio: Option<Decimal>) {
        self.config.write().await.partial_fill_ratio = ratio;
    }

    pub async fn disconnect_simulated(&self, reason: &str) {
        self.connected.store(false, Ordering::SeqCst);
        let _ = self.tx.send(LpEvent::Disconnected {
            lp_id: self.lp_id.clone(),
            reason: reason.to_string(),
            timestamp: Utc::now(),
        });
    }

    fn spawn_market_data_loop(&self) {
        if self.feed_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let lp_id = self.lp_id.clone();
        let connected = Arc::clone(&self.connected);
        let tx = self.tx.clone();
        let subscribed = Arc::clone(&self.subscribed);
        let book = Arc::clone(&self.book);
        let config = Arc::clone(&self.config);

        tokio::spawn(async move {
            loop {
                let interval_ms = config.read().await.tick_interval_ms.max(25);
                tokio::time::sleep(std::time::Duration::from_millis(interval_ms)).await;

                if !connected.load(Ordering::SeqCst) {
                    continue;
                }

                let symbols = subscribed.read().await.clone();
                if symbols.is_empty() {
                    continue;
                }

                let mut book_guard = book.write().await;
                let mut rng = rand::thread_rng();
                for sym in symbols {
                    if let Some(entry) = book_guard.get_mut(sym.as_str()) {
                        let delta_units: i32 = rng.gen_range(-2..=2);
                        let delta = entry.pip_step * Decimal::from(delta_units);
                        entry.mid = (entry.mid + delta)
                            .max(entry.pip_step)
                            .round_dp(entry.digits);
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
impl LiquidityProvider for SimulatorLp {
    fn id(&self) -> &str {
        &self.lp_id
    }

    async fn connect(&self) -> Result<(), LpError> {
        self.connected.store(true, Ordering::SeqCst);
        self.spawn_market_data_loop();
        let _ = self.tx.send(LpEvent::Connected {
            lp_id: self.lp_id.clone(),
            timestamp: Utc::now(),
        });
        tracing::info!(lp_id = %self.lp_id, "Simulator LP connected");
        Ok(())
    }

    async fn subscribe(&self, symbols: &[Symbol]) -> Result<(), LpError> {
        if !self.connected.load(Ordering::SeqCst) {
            return Err(LpError::Disconnected {
                lp_id: self.lp_id.clone(),
            });
        }
        let mut sub = self.subscribed.write().await;
        *sub = symbols.to_vec();

        let book_guard = self.book.read().await;
        for sym in symbols {
            if let Some(entry) = book_guard.get(sym.as_str()) {
                let bid = (entry.mid - entry.half_spread).round_dp(entry.digits);
                let ask = (entry.mid + entry.half_spread).round_dp(entry.digits);
                let _ = self.tx.send(LpEvent::Quote(LpQuote {
                    lp_id: self.lp_id.clone(),
                    symbol: sym.clone(),
                    bid,
                    ask,
                    timestamp: Utc::now(),
                }));
            }
        }
        Ok(())
    }

    async fn send_order(&self, order: &LpOrder) -> Result<(), LpError> {
        if !self.connected.load(Ordering::SeqCst) {
            return Err(LpError::Disconnected {
                lp_id: self.lp_id.clone(),
            });
        }

        let (delay_ms, reject_next, simulate_timeout, partial_ratio) = {
            let mut cfg = self.config.write().await;
            let reject = cfg.reject_next_order;
            let timeout = cfg.simulate_timeout_next;
            cfg.reject_next_order = false;
            cfg.simulate_timeout_next = false;
            (cfg.fill_delay_ms, reject, timeout, cfg.partial_fill_ratio)
        };

        if simulate_timeout {
            // Simulate order reaching LP while ACK/response times out on transport.
            let book_guard = self.book.read().await;
            let fill_price = book_guard
                .get(order.symbol.as_str())
                .map(|b| match order.side {
                    Side::Buy => b.mid + b.half_spread,
                    Side::Sell => b.mid - b.half_spread,
                })
                .unwrap_or(dec!(1.00000));
            let lp_order_id = format!("sim_{}", Uuid::new_v4().simple());
            self.orders.write().await.insert(
                order.cl_ord_id.0.clone(),
                SimOrderRecord {
                    order: order.clone(),
                    lp_order_id,
                    filled_volume: order.volume,
                    avg_price: fill_price,
                    status_resolved: true,
                },
            );
            return Err(LpError::Timeout {
                lp_id: self.lp_id.clone(),
                cl_ord_id: order.cl_ord_id.0.clone(),
            });
        }

        if reject_next {
            let reason = "LP simulated liquidity reject".to_string();
            let _ = self.tx.send(LpEvent::OrderRejected {
                lp_id: self.lp_id.clone(),
                cl_ord_id: order.cl_ord_id.clone(),
                reason: reason.clone(),
                timestamp: Utc::now(),
            });
            return Err(LpError::Rejected {
                lp_id: self.lp_id.clone(),
                reason,
            });
        }

        let exec_price = {
            let book_guard = self.book.read().await;
            let Some(entry) = book_guard.get(order.symbol.as_str()) else {
                return Err(LpError::Rejected {
                    lp_id: self.lp_id.clone(),
                    reason: format!("unsupported symbol {}", order.symbol),
                });
            };
            match order.order_type {
                OrderType::Market => match order.side {
                    Side::Buy => (entry.mid + entry.half_spread).round_dp(entry.digits),
                    Side::Sell => (entry.mid - entry.half_spread).round_dp(entry.digits),
                },
                OrderType::Limit | OrderType::Stop | OrderType::StopLimit => {
                    order.limit_price.or(order.stop_price).unwrap_or(entry.mid)
                }
            }
        };

        let lp_order_id = format!("sim_{}", Uuid::new_v4().simple());
        let record = SimOrderRecord {
            order: order.clone(),
            lp_order_id: lp_order_id.clone(),
            filled_volume: Decimal::ZERO,
            avg_price: exec_price,
            status_resolved: false,
        };
        self.orders
            .write()
            .await
            .insert(order.cl_ord_id.0.clone(), record);

        let lp_id = self.lp_id.clone();
        let cl_ord_id = order.cl_ord_id.clone();
        let volume = order.volume;
        let order_type = order.order_type;
        let tx = self.tx.clone();
        let orders_map = Arc::clone(&self.orders);

        tokio::spawn(async move {
            if delay_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
            let _ = tx.send(LpEvent::OrderAccepted {
                lp_id: lp_id.clone(),
                cl_ord_id: cl_ord_id.clone(),
                lp_order_id: lp_order_id.clone(),
                timestamp: Utc::now(),
            });

            // Pending Limit/Stop orders stay Accepted until triggered or cancelled.
            if !matches!(order_type, OrderType::Market) {
                return;
            }

            if let Some(ratio) = partial_ratio {
                if ratio > Decimal::ZERO && ratio < Decimal::ONE {
                    let first_fill = (volume * ratio).round_dp(2).max(dec!(0.01));
                    let remaining = (volume - first_fill).max(Decimal::ZERO);
                    if let Some(rec) = orders_map.write().await.get_mut(&cl_ord_id.0) {
                        rec.filled_volume = first_fill;
                    }
                    let _ = tx.send(LpEvent::OrderFill {
                        lp_id: lp_id.clone(),
                        cl_ord_id: cl_ord_id.clone(),
                        lp_order_id: lp_order_id.clone(),
                        exec_id: format!("exec_{}", Uuid::new_v4().simple()),
                        fill_volume: first_fill,
                        fill_price: exec_price,
                        leaves_qty: remaining,
                        timestamp: Utc::now(),
                    });
                    if remaining > Decimal::ZERO {
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms.max(10)))
                            .await;
                        if let Some(rec) = orders_map.write().await.get_mut(&cl_ord_id.0) {
                            rec.filled_volume = volume;
                            rec.status_resolved = true;
                        }
                        let _ = tx.send(LpEvent::OrderFill {
                            lp_id,
                            cl_ord_id,
                            lp_order_id,
                            exec_id: format!("exec_{}", Uuid::new_v4().simple()),
                            fill_volume: remaining,
                            fill_price: exec_price,
                            leaves_qty: Decimal::ZERO,
                            timestamp: Utc::now(),
                        });
                    }
                    return;
                }
            }

            if let Some(rec) = orders_map.write().await.get_mut(&cl_ord_id.0) {
                rec.filled_volume = volume;
                rec.status_resolved = true;
            }
            let _ = tx.send(LpEvent::OrderFill {
                lp_id,
                cl_ord_id,
                lp_order_id,
                exec_id: format!("exec_{}", Uuid::new_v4().simple()),
                fill_volume: volume,
                fill_price: exec_price,
                leaves_qty: Decimal::ZERO,
                timestamp: Utc::now(),
            });
        });

        Ok(())
    }

    async fn cancel_order(&self, id: &ClOrdId) -> Result<(), LpError> {
        if !self.connected.load(Ordering::SeqCst) {
            return Err(LpError::Disconnected {
                lp_id: self.lp_id.clone(),
            });
        }
        let removed = self.orders.write().await.remove(&id.0);
        if removed.is_none() {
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
        if !self.connected.load(Ordering::SeqCst) {
            return Err(LpError::Disconnected {
                lp_id: self.lp_id.clone(),
            });
        }
        let record = self.orders.read().await.get(&id.0).cloned();
        let Some(rec) = record else {
            return Err(LpError::UnknownOrder {
                lp_id: self.lp_id.clone(),
                cl_ord_id: id.0.clone(),
            });
        };
        if rec.status_resolved && rec.filled_volume > Decimal::ZERO {
            let _ = self.tx.send(LpEvent::OrderFill {
                lp_id: self.lp_id.clone(),
                cl_ord_id: id.clone(),
                lp_order_id: rec.lp_order_id,
                exec_id: format!("exec_res_{}", Uuid::new_v4().simple()),
                fill_volume: rec.filled_volume,
                fill_price: rec.avg_price,
                leaves_qty: (rec.order.volume - rec.filled_volume).max(Decimal::ZERO),
                timestamp: Utc::now(),
            });
        } else {
            let _ = self.tx.send(LpEvent::OrderAccepted {
                lp_id: self.lp_id.clone(),
                cl_ord_id: id.clone(),
                lp_order_id: rec.lp_order_id,
                timestamp: Utc::now(),
            });
        }
        Ok(())
    }

    fn events(&self) -> broadcast::Receiver<LpEvent> {
        self.tx.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forex_domain::TimeInForce;

    #[tokio::test]
    async fn simulator_handles_partial_fills_and_status_query() -> Result<(), LpError> {
        let lp = SimulatorLp::new(SimulatorConfig {
            fill_delay_ms: 5,
            partial_fill_ratio: Some(dec!(0.5)),
            ..Default::default()
        });
        let mut rx = lp.events();
        lp.connect().await?;
        let eurusd = Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!());
        lp.subscribe(std::slice::from_ref(&eurusd)).await?;

        let order = LpOrder {
            cl_ord_id: ClOrdId("cli_test_1".into()),
            symbol: eurusd,
            side: Side::Buy,
            order_type: OrderType::Market,
            time_in_force: TimeInForce::Gtc,
            volume: dec!(1.00),
            limit_price: None,
            stop_price: None,
            max_slippage_points: Some(10),
        };
        lp.send_order(&order).await?;

        let mut fill_count = 0;
        let mut total_filled = Decimal::ZERO;
        for _ in 0..20 {
            if let Ok(Ok(LpEvent::OrderFill { fill_volume, .. })) =
                tokio::time::timeout(std::time::Duration::from_millis(100), rx.recv()).await
            {
                fill_count += 1;
                total_filled += fill_volume;
                if total_filled >= dec!(1.00) {
                    break;
                }
            }
        }
        assert_eq!(fill_count, 2);
        assert_eq!(total_filled, dec!(1.00));
        Ok(())
    }
}
