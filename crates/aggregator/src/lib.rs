use chrono::{DateTime, Duration, Utc};
use forex_domain::{
    apply_markup, calculate_spread_pips, Candle, Instrument, Quote, Side, Symbol, Timeframe,
};
use forex_lp_core::{LiquidityProvider, LpQuote, LpStats};
use rand::Rng;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone)]
struct RawLpTick {
    lp_id: String,
    bid: Decimal,
    ask: Decimal,
    timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone)]
struct SymbolSessionStats {
    high_24h: Decimal,
    low_24h: Decimal,
    last_mid: Decimal,
}

#[derive(Debug, Clone)]
pub struct AggregatorConfig {
    pub stale_quote_ms: u64,
    pub max_outlier_pct: Decimal,
}

impl Default for AggregatorConfig {
    fn default() -> Self {
        Self {
            stale_quote_ms: 2000,
            max_outlier_pct: dec!(0.05),
        }
    }
}

pub struct QuoteAggregator {
    config: Arc<RwLock<AggregatorConfig>>,
    instruments: Arc<RwLock<HashMap<String, Instrument>>>,
    lp_ticks: Arc<RwLock<HashMap<String, HashMap<String, RawLpTick>>>>,
    aggregated_quotes: Arc<RwLock<HashMap<String, Quote>>>,
    session_stats: Arc<RwLock<HashMap<String, SymbolSessionStats>>>,
    candles_m1: Arc<RwLock<HashMap<String, Vec<Candle>>>>,
    lp_registry: Arc<RwLock<HashMap<String, Arc<dyn LiquidityProvider>>>>,
    lp_stats: Arc<RwLock<HashMap<String, LpStats>>>,
}

impl QuoteAggregator {
    pub fn new(instruments: Vec<Instrument>, config: AggregatorConfig) -> Self {
        let mut inst_map = HashMap::new();
        let mut candles_map = HashMap::new();
        let mut stats_map = HashMap::new();

        for inst in instruments {
            let sym = inst.symbol.as_str().to_string();
            let seed_mid = match sym.as_str() {
                "EURUSD" => dec!(1.08450),
                "GBPUSD" => dec!(1.26820),
                "USDJPY" => dec!(152.420),
                "USDCHF" => dec!(0.88420),
                "USDCAD" => dec!(1.41250),
                "AUDUSD" => dec!(0.65420),
                "NZDUSD" => dec!(0.59180),
                "EURGBP" => dec!(0.85510),
                "EURJPY" => dec!(165.300),
                "GBPJPY" => dec!(193.290),
                "XAUUSD" => dec!(2648.50),
                "XAGUSD" => dec!(30.450),
                "USDINR" => dec!(84.920),
                "EURINR" => dec!(92.100),
                _ => dec!(1.00000),
            };
            let (candles, high_24h, low_24h) =
                generate_seed_candles(&inst.symbol, seed_mid, inst.pip_size, inst.digits);
            candles_map.insert(sym.clone(), candles);
            stats_map.insert(
                sym.clone(),
                SymbolSessionStats {
                    high_24h,
                    low_24h,
                    last_mid: seed_mid,
                },
            );
            inst_map.insert(sym, inst);
        }

        Self {
            config: Arc::new(RwLock::new(config)),
            instruments: Arc::new(RwLock::new(inst_map)),
            lp_ticks: Arc::new(RwLock::new(HashMap::new())),
            aggregated_quotes: Arc::new(RwLock::new(HashMap::new())),
            session_stats: Arc::new(RwLock::new(stats_map)),
            candles_m1: Arc::new(RwLock::new(candles_map)),
            lp_registry: Arc::new(RwLock::new(HashMap::new())),
            lp_stats: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn register_lp(
        &self,
        lp: Arc<dyn LiquidityProvider>,
        protocol: &str,
        avg_latency_ms: u64,
        priority_weight: u32,
    ) {
        let lp_id = lp.id().to_string();
        self.lp_registry.write().await.insert(lp_id.clone(), lp);
        self.lp_stats.write().await.insert(
            lp_id.clone(),
            LpStats {
                lp_id,
                protocol: protocol.to_string(),
                connected: true,
                enabled: true,
                avg_latency_ms,
                fill_ratio_pct: dec!(99.4),
                quotes_per_sec: 4,
                orders_sent: 0,
                orders_rejected: 0,
                priority_weight,
                last_heartbeat: Utc::now(),
            },
        );
    }

    pub async fn set_lp_connected(&self, lp_id: &str, connected: bool) {
        if let Some(st) = self.lp_stats.write().await.get_mut(lp_id) {
            st.connected = connected;
            st.last_heartbeat = Utc::now();
        }
    }

    pub async fn set_lp_enabled(&self, lp_id: &str, enabled: bool) -> bool {
        if let Some(st) = self.lp_stats.write().await.get_mut(lp_id) {
            st.enabled = enabled;
            return true;
        }
        false
    }

    pub async fn record_lp_order_result(&self, lp_id: &str, rejected: bool) {
        if let Some(st) = self.lp_stats.write().await.get_mut(lp_id) {
            st.orders_sent += 1;
            if rejected {
                st.orders_rejected += 1;
            }
            if st.orders_sent > 0 {
                let filled = st.orders_sent.saturating_sub(st.orders_rejected);
                st.fill_ratio_pct =
                    (Decimal::from(filled * 100) / Decimal::from(st.orders_sent)).round_dp(2);
            }
        }
    }

    pub async fn list_lp_stats(&self) -> Vec<LpStats> {
        let mut out: Vec<LpStats> = self.lp_stats.read().await.values().cloned().collect();
        out.sort_by_key(|a| a.priority_weight);
        out
    }

    pub async fn get_lp(&self, lp_id: &str) -> Option<Arc<dyn LiquidityProvider>> {
        self.lp_registry.read().await.get(lp_id).cloned()
    }

    pub async fn update_stale_quote_ms(&self, ms: u64) {
        self.config.write().await.stale_quote_ms = ms;
    }

    pub async fn list_instruments(&self) -> Vec<Instrument> {
        let mut list: Vec<Instrument> = self.instruments.read().await.values().cloned().collect();
        list.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        list
    }

    pub async fn get_instrument(&self, symbol: &str) -> Option<Instrument> {
        self.instruments.read().await.get(symbol).cloned()
    }

    pub async fn upsert_instrument(&self, inst: Instrument) {
        self.instruments
            .write()
            .await
            .insert(inst.symbol.as_str().to_string(), inst);
    }

    /// Smart Order Router: ranks eligible connected & enabled LPs by best executable price
    /// for the order side, then fill ratio, then latency.
    pub async fn select_routing_candidates(&self, symbol: &str, side: Side) -> Vec<String> {
        let stats = self.lp_stats.read().await;
        let ticks = self.lp_ticks.read().await;
        let now = Utc::now();
        let stale_ms = i64::try_from(self.config.read().await.stale_quote_ms).unwrap_or(2000);

        let sym_ticks = ticks.get(symbol);
        let mut candidates: Vec<(String, Decimal, Decimal, u64)> = Vec::new();

        for (lp_id, st) in stats.iter() {
            if !st.enabled || !st.connected {
                continue;
            }
            let price = sym_ticks
                .and_then(|m| m.get(lp_id))
                .filter(|t| (now - t.timestamp).num_milliseconds() <= stale_ms)
                .map(|t| match side {
                    Side::Buy => t.ask,
                    Side::Sell => t.bid,
                })
                .unwrap_or(Decimal::ZERO);

            candidates.push((lp_id.clone(), price, st.fill_ratio_pct, st.avg_latency_ms));
        }

        candidates.sort_by(|a, b| {
            let price_cmp = match (a.1 > Decimal::ZERO, b.1 > Decimal::ZERO) {
                (true, true) => match side {
                    Side::Buy => a.1.cmp(&b.1),  // Lowest ask wins for Buy
                    Side::Sell => b.1.cmp(&a.1), // Highest bid wins for Sell
                },
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                (false, false) => std::cmp::Ordering::Equal,
            };
            price_cmp
                .then_with(|| b.2.cmp(&a.2)) // Higher fill ratio wins
                .then_with(|| a.3.cmp(&b.3)) // Lower latency wins
        });

        candidates.into_iter().map(|c| c.0).collect()
    }

    /// Processes an incoming LP quote: drops crossed or outlier ticks, aggregates best bid/ask,
    /// applies instrument markup, updates 24h high/low and M1 candles.
    pub async fn ingest_lp_quote(&self, tick: LpQuote) -> Option<Quote> {
        // Drop crossed quotes immediately
        if tick.bid <= Decimal::ZERO || tick.ask <= tick.bid {
            tracing::warn!(lp_id = %tick.lp_id, symbol = %tick.symbol, "Dropped crossed/invalid quote");
            return None;
        }

        // Check if LP is enabled
        if let Some(st) = self.lp_stats.write().await.get_mut(&tick.lp_id) {
            if !st.enabled {
                return None;
            }
            st.last_heartbeat = tick.timestamp;
        }

        let sym_str = tick.symbol.as_str().to_string();
        let inst = self.instruments.read().await.get(&sym_str).cloned()?;
        let cfg = self.config.read().await.clone();

        // Outlier filter against rolling mid
        let mid = (tick.bid + tick.ask) / dec!(2);
        {
            let mut stats_guard = self.session_stats.write().await;
            if let Some(st) = stats_guard.get_mut(&sym_str) {
                if st.last_mid > Decimal::ZERO {
                    let pct_diff = ((mid - st.last_mid).abs()) / st.last_mid;
                    if pct_diff > cfg.max_outlier_pct {
                        tracing::warn!(
                            lp_id = %tick.lp_id,
                            symbol = %sym_str,
                            pct_diff = %pct_diff,
                            "Dropped outlier quote"
                        );
                        return None;
                    }
                }
                st.last_mid = mid;
                if tick.ask > st.high_24h {
                    st.high_24h = tick.ask;
                }
                if tick.bid < st.low_24h {
                    st.low_24h = tick.bid;
                }
            }
        }

        // Store per-LP tick
        {
            let mut ticks_guard = self.lp_ticks.write().await;
            let sym_map = ticks_guard.entry(sym_str.clone()).or_default();
            sym_map.insert(
                tick.lp_id.clone(),
                RawLpTick {
                    lp_id: tick.lp_id.clone(),
                    bid: tick.bid,
                    ask: tick.ask,
                    timestamp: tick.timestamp,
                },
            );
        }

        // Compute best non-stale bid/ask across all active LPs
        let now = Utc::now();
        let stale_ms = i64::try_from(cfg.stale_quote_ms).unwrap_or(2000);
        let lp_stats_guard = self.lp_stats.read().await;
        let ticks_guard = self.lp_ticks.read().await;
        let sym_map = ticks_guard.get(&sym_str)?;

        let mut best_bid: Option<(Decimal, String, DateTime<Utc>)> = None;
        let mut best_ask: Option<(Decimal, String, DateTime<Utc>)> = None;

        for raw in sym_map.values() {
            let enabled = lp_stats_guard
                .get(&raw.lp_id)
                .map(|s| s.enabled && s.connected)
                .unwrap_or(true);
            if !enabled {
                continue;
            }
            if (now - raw.timestamp).num_milliseconds() > stale_ms {
                continue;
            }
            if best_bid
                .as_ref()
                .map(|(b, _, _)| raw.bid > *b)
                .unwrap_or(true)
            {
                best_bid = Some((raw.bid, raw.lp_id.clone(), raw.timestamp));
            }
            if best_ask
                .as_ref()
                .map(|(a, _, _)| raw.ask < *a)
                .unwrap_or(true)
            {
                best_ask = Some((raw.ask, raw.lp_id.clone(), raw.timestamp));
            }
        }
        drop(ticks_guard);
        drop(lp_stats_guard);

        let (raw_bid, bid_lp, ts_b) = best_bid?;
        let (raw_ask, _ask_lp, ts_a) = best_ask?;

        // If two separate LPs momentarily cross (best_bid_A >= best_ask_B), fall back to
        // the tightest valid single-LP uncrossed top-of-book so quotes never stall.
        let (final_raw_bid, final_raw_ask, final_lp, final_ts) = if raw_ask <= raw_bid {
            let ticks_guard = self.lp_ticks.read().await;
            let lp_stats_guard = self.lp_stats.read().await;
            let mut best_single: Option<(Decimal, Decimal, String, DateTime<Utc>, Decimal)> = None;
            if let Some(sym_map) = ticks_guard.get(&sym_str) {
                for raw in sym_map.values() {
                    let active = lp_stats_guard
                        .get(&raw.lp_id)
                        .map(|s| s.enabled && s.connected)
                        .unwrap_or(true);
                    if !active
                        || (now - raw.timestamp).num_milliseconds() > stale_ms
                        || raw.ask <= raw.bid
                    {
                        continue;
                    }
                    let spd = raw.ask - raw.bid;
                    if best_single.as_ref().map(|b| spd < b.4).unwrap_or(true) {
                        best_single =
                            Some((raw.bid, raw.ask, raw.lp_id.clone(), raw.timestamp, spd));
                    }
                }
            }
            let (b, a, lp, t, _) = best_single?;
            (b, a, lp, t)
        } else {
            (raw_bid, raw_ask, bid_lp, ts_b.max(ts_a))
        };

        let (bid, ask) = apply_markup(
            final_raw_bid,
            final_raw_ask,
            inst.markup_pips,
            inst.pip_size,
            inst.digits,
        );
        let spread_pips = calculate_spread_pips(bid, ask, inst.pip_size);
        let stats = self.session_stats.read().await.get(&sym_str).cloned();
        let (high_24h, low_24h) = stats
            .map(|s| {
                (
                    s.high_24h.round_dp(inst.digits),
                    s.low_24h.round_dp(inst.digits),
                )
            })
            .unwrap_or((ask, bid));

        let quote = Quote {
            symbol: tick.symbol.clone(),
            bid,
            ask,
            spread_pips,
            high_24h,
            low_24h,
            lp_id: final_lp,
            timestamp: final_ts,
        };

        self.aggregated_quotes
            .write()
            .await
            .insert(sym_str.clone(), quote.clone());
        self.update_m1_candle(&sym_str, &quote).await;

        Some(quote)
    }

    async fn update_m1_candle(&self, symbol: &str, quote: &Quote) {
        let mid = ((quote.bid + quote.ask) / dec!(2)).round_dp(5);
        let minute_ts = (quote.timestamp.timestamp() / 60) * 60;
        let open_time = DateTime::from_timestamp(minute_ts, 0).unwrap_or(quote.timestamp);

        let mut map = self.candles_m1.write().await;
        let series = map.entry(symbol.to_string()).or_default();
        if let Some(last) = series.last_mut() {
            if last.open_time == open_time {
                if mid > last.high {
                    last.high = mid;
                }
                if mid < last.low {
                    last.low = mid;
                }
                last.close = mid;
                last.volume += Decimal::ONE;
                return;
            }
        }
        series.push(Candle {
            symbol: quote.symbol.clone(),
            timeframe: Timeframe::M1,
            open_time,
            open: mid,
            high: mid,
            low: mid,
            close: mid,
            volume: Decimal::ONE,
        });
        if series.len() > 2000 {
            let drain_count = series.len() - 2000;
            series.drain(0..drain_count);
        }
    }

    pub async fn get_quote(&self, symbol: &str) -> Option<(Quote, bool)> {
        let stale_ms = i64::try_from(self.config.read().await.stale_quote_ms).unwrap_or(2000);
        let now = Utc::now();
        self.aggregated_quotes.read().await.get(symbol).map(|q| {
            let is_stale = (now - q.timestamp).num_milliseconds() > stale_ms;
            (q.clone(), is_stale)
        })
    }

    pub async fn list_quotes(&self) -> Vec<(Quote, bool)> {
        let stale_ms = i64::try_from(self.config.read().await.stale_quote_ms).unwrap_or(2000);
        let now = Utc::now();
        let mut out: Vec<(Quote, bool)> = self
            .aggregated_quotes
            .read()
            .await
            .values()
            .map(|q| {
                let is_stale = (now - q.timestamp).num_milliseconds() > stale_ms;
                (q.clone(), is_stale)
            })
            .collect();
        out.sort_by(|a, b| a.0.symbol.cmp(&b.0.symbol));
        out
    }

    pub async fn get_candles(&self, symbol: &str, tf: Timeframe, limit: usize) -> Vec<Candle> {
        let base = self
            .candles_m1
            .read()
            .await
            .get(symbol)
            .cloned()
            .unwrap_or_default();
        if base.is_empty() {
            return Vec::new();
        }
        if tf == Timeframe::M1 {
            let start = base.len().saturating_sub(limit);
            return base[start..].to_vec();
        }

        let bucket_secs = tf.as_secs();
        let mut aggregated: Vec<Candle> = Vec::new();
        for c in base {
            let bucket_ts = (c.open_time.timestamp() / bucket_secs) * bucket_secs;
            let bucket_time = DateTime::from_timestamp(bucket_ts, 0).unwrap_or(c.open_time);
            if let Some(last) = aggregated.last_mut() {
                if last.open_time == bucket_time {
                    if c.high > last.high {
                        last.high = c.high;
                    }
                    if c.low < last.low {
                        last.low = c.low;
                    }
                    last.close = c.close;
                    last.volume += c.volume;
                    continue;
                }
            }
            aggregated.push(Candle {
                symbol: c.symbol,
                timeframe: tf,
                open_time: bucket_time,
                open: c.open,
                high: c.high,
                low: c.low,
                close: c.close,
                volume: c.volume,
            });
        }
        let start = aggregated.len().saturating_sub(limit);
        aggregated[start..].to_vec()
    }
}

fn generate_seed_candles(
    symbol: &Symbol,
    end_mid: Decimal,
    pip_size: Decimal,
    digits: u32,
) -> (Vec<Candle>, Decimal, Decimal) {
    let count = 360_i64;
    let now_ts = (Utc::now().timestamp() / 60) * 60;
    let start_time = DateTime::from_timestamp(now_ts - count * 60, 0).unwrap_or_else(Utc::now);

    let mut rng = rand::thread_rng();
    let mut candles = Vec::with_capacity(usize::try_from(count).unwrap_or(360));
    let mut price = end_mid - pip_size * dec!(12);
    let mut high_24h = price;
    let mut low_24h = price;

    for i in 0..count {
        let t = start_time + Duration::minutes(i);
        let drift = (end_mid - price) * dec!(0.03);
        let step = pip_size * Decimal::from(rng.gen_range(-4..=4)) * dec!(0.4) + drift;
        let open = price.round_dp(digits);
        let close = (open + step).max(pip_size).round_dp(digits);
        let wick_up = pip_size * Decimal::from(rng.gen_range(1..=4)) * dec!(0.3);
        let wick_dn = pip_size * Decimal::from(rng.gen_range(1..=4)) * dec!(0.3);
        let high = (open.max(close) + wick_up).round_dp(digits);
        let low = (open.min(close) - wick_dn).max(pip_size).round_dp(digits);
        if high > high_24h {
            high_24h = high;
        }
        if low < low_24h {
            low_24h = low;
        }
        candles.push(Candle {
            symbol: symbol.clone(),
            timeframe: Timeframe::M1,
            open_time: t,
            open,
            high,
            low,
            close,
            volume: Decimal::from(rng.gen_range(20..180)),
        });
        price = close;
    }

    (candles, high_24h, low_24h)
}
