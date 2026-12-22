use chrono::Utc;
use forex_aggregator::QuoteAggregator;
use forex_domain::{
    calculate_pnl, calculate_required_margin, quote_to_usd_rate, validate_sl_tp, Account,
    AccountStatus, AuditEvent, Execution, LedgerEntry, LedgerEntryType, Order, OrderStatus,
    OrderType, Position, Quote, Side, Symbol, TimeInForce,
};
use forex_lp_core::{ClOrdId, LpError, LpEvent, LpOrder, LpRawFixLog};
use forex_risk::{check_pre_trade, PreTradeCheckInput, RiskPolicy, RiskRejection};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OmsSnapshot {
    pub accounts: HashMap<String, Account>,
    pub orders: HashMap<String, Order>,
    pub idempotency_index: HashMap<String, String>,
    pub client_ord_index: HashMap<String, String>,
    pub executions: Vec<Execution>,
    pub positions: HashMap<String, Position>,
    pub ledger: Vec<LedgerEntry>,
    pub audit_log: Vec<AuditEvent>,
    pub fix_messages: Vec<LpRawFixLog>,
    pub next_ledger_seq: u64,
}

#[derive(Debug, Error)]
pub enum OmsError {
    #[error("{0}")]
    Risk(#[from] RiskRejection),

    #[error("VALIDATION_ERROR: {0}")]
    Validation(String),

    #[error("NOT_FOUND: {0}")]
    NotFound(String),

    #[error("LP_UNAVAILABLE: {0}")]
    LpUnavailable(String),

    #[error("CONFLICT: {0}")]
    Conflict(String),
}

impl OmsError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Risk(r) => r.error_code(),
            Self::Validation(_) => "VALIDATION_ERROR",
            Self::NotFound(_) => "NOT_FOUND",
            Self::LpUnavailable(_) => "LP_UNAVAILABLE",
            Self::Conflict(_) => "CONFLICT",
        }
    }
}

#[derive(Debug, Clone)]
pub enum OmsEvent {
    OrderUpdated(Order),
    PositionUpdated {
        account_id: String,
        position: Position,
        closed: bool,
    },
    AccountUpdated(Account),
    Alert {
        account_id: String,
        severity: String,
        code: String,
        message: String,
    },
    RawFix(LpRawFixLog),
}

#[derive(Debug, Clone)]
pub struct SubmitOrderCmd {
    pub account_id: String,
    pub user_id: String,
    pub idempotency_key: String,
    pub symbol: Symbol,
    pub side: Side,
    pub order_type: OrderType,
    pub time_in_force: TimeInForce,
    pub volume: Decimal,
    pub limit_price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
    pub max_slippage_points: Option<u32>,
    pub stop_loss: Option<Decimal>,
    pub take_profit: Option<Decimal>,
}

#[derive(Debug, Clone)]
pub struct OrderPreviewCmd<'a> {
    pub account_id: &'a str,
    pub symbol: &'a Symbol,
    pub side: Side,
    pub order_type: OrderType,
    pub volume: Decimal,
    pub limit_price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
}

#[derive(Debug, Clone)]
pub struct OrderPreviewResult {
    pub estimated_price: Decimal,
    pub required_margin: Decimal,
    pub free_margin_after: Decimal,
    pub pip_value: Decimal,
    pub estimated_commission: Decimal,
    pub sufficient_margin: bool,
}

pub struct OrderManagementSystem {
    pub aggregator: Arc<QuoteAggregator>,
    pub risk_policy: Arc<RwLock<RiskPolicy>>,
    pub accounts: Arc<RwLock<HashMap<String, Account>>>,
    pub orders: Arc<RwLock<HashMap<String, Order>>>,
    pub idempotency_index: Arc<RwLock<HashMap<String, String>>>,
    pub client_ord_index: Arc<RwLock<HashMap<String, String>>>,
    pub attempted_lps: Arc<RwLock<HashMap<String, HashSet<String>>>>,
    pub executions: Arc<RwLock<Vec<Execution>>>,
    pub positions: Arc<RwLock<HashMap<String, Position>>>,
    pub ledger: Arc<RwLock<Vec<LedgerEntry>>>,
    pub audit_log: Arc<RwLock<Vec<AuditEvent>>>,
    pub fix_messages: Arc<RwLock<Vec<LpRawFixLog>>>,
    ledger_seq: Arc<AtomicU64>,
    event_tx: broadcast::Sender<OmsEvent>,
}

impl OrderManagementSystem {
    pub fn new(aggregator: Arc<QuoteAggregator>, risk_policy: RiskPolicy) -> Self {
        let (event_tx, _) = broadcast::channel(4096);
        Self {
            aggregator,
            risk_policy: Arc::new(RwLock::new(risk_policy)),
            accounts: Arc::new(RwLock::new(HashMap::new())),
            orders: Arc::new(RwLock::new(HashMap::new())),
            idempotency_index: Arc::new(RwLock::new(HashMap::new())),
            client_ord_index: Arc::new(RwLock::new(HashMap::new())),
            attempted_lps: Arc::new(RwLock::new(HashMap::new())),
            executions: Arc::new(RwLock::new(Vec::new())),
            positions: Arc::new(RwLock::new(HashMap::new())),
            ledger: Arc::new(RwLock::new(Vec::new())),
            audit_log: Arc::new(RwLock::new(Vec::new())),
            fix_messages: Arc::new(RwLock::new(Vec::new())),
            ledger_seq: Arc::new(AtomicU64::new(1)),
            event_tx,
        }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<OmsEvent> {
        self.event_tx.subscribe()
    }

    pub async fn export_snapshot(&self) -> OmsSnapshot {
        OmsSnapshot {
            accounts: self.accounts.read().await.clone(),
            orders: self.orders.read().await.clone(),
            idempotency_index: self.idempotency_index.read().await.clone(),
            client_ord_index: self.client_ord_index.read().await.clone(),
            executions: self.executions.read().await.clone(),
            positions: self.positions.read().await.clone(),
            ledger: self.ledger.read().await.clone(),
            audit_log: self.audit_log.read().await.clone(),
            fix_messages: self.fix_messages.read().await.clone(),
            next_ledger_seq: self.ledger_seq.load(Ordering::SeqCst),
        }
    }

    pub async fn restore_snapshot(&self, snap: OmsSnapshot) {
        *self.accounts.write().await = snap.accounts;
        *self.orders.write().await = snap.orders;
        *self.idempotency_index.write().await = snap.idempotency_index;
        *self.client_ord_index.write().await = snap.client_ord_index;
        *self.executions.write().await = snap.executions;
        *self.positions.write().await = snap.positions;
        *self.ledger.write().await = snap.ledger;
        *self.audit_log.write().await = snap.audit_log;
        *self.fix_messages.write().await = snap.fix_messages;
        self.ledger_seq
            .store(snap.next_ledger_seq.max(1), Ordering::SeqCst);
    }

    pub async fn seed_account(&self, account: Account) {
        let acc_id = account.account_id.clone();
        let initial_bal = account.balance;
        self.accounts.write().await.insert(acc_id.clone(), account);
        let seq = self.ledger_seq.fetch_add(1, Ordering::SeqCst);
        self.ledger.write().await.push(LedgerEntry {
            seq,
            entry_id: format!("ldg_{}", Uuid::new_v4().simple()),
            account_id: acc_id,
            entry_type: LedgerEntryType::InitialDeposit,
            amount: initial_bal,
            balance_after: initial_bal,
            reference_id: "seed".to_string(),
            description: "Initial demo account funding".to_string(),
            created_at: Utc::now(),
        });
    }

    pub async fn append_audit(
        &self,
        actor_id: &str,
        actor_role: &str,
        action: &str,
        target_type: &str,
        target_id: &str,
        details_json: String,
    ) {
        self.audit_log.write().await.push(AuditEvent {
            audit_id: format!("aud_{}", Uuid::new_v4().simple()),
            actor_id: actor_id.to_string(),
            actor_role: actor_role.to_string(),
            action: action.to_string(),
            target_type: target_type.to_string(),
            target_id: target_id.to_string(),
            details_json,
            created_at: Utc::now(),
        });
    }

    pub async fn preview_order(
        &self,
        cmd: OrderPreviewCmd<'_>,
    ) -> Result<OrderPreviewResult, OmsError> {
        let account = self
            .accounts
            .read()
            .await
            .get(cmd.account_id)
            .cloned()
            .ok_or_else(|| OmsError::NotFound(format!("account {}", cmd.account_id)))?;
        let inst = self
            .aggregator
            .get_instrument(cmd.symbol.as_str())
            .await
            .ok_or_else(|| OmsError::NotFound(format!("instrument {}", cmd.symbol)))?;
        let (quote, _) = self
            .aggregator
            .get_quote(cmd.symbol.as_str())
            .await
            .ok_or_else(|| OmsError::NotFound(format!("quote for {}", cmd.symbol)))?;

        let est_price = match cmd.order_type {
            OrderType::Market => match cmd.side {
                Side::Buy => quote.ask,
                Side::Sell => quote.bid,
            },
            OrderType::Limit => cmd.limit_price.unwrap_or(quote.ask),
            OrderType::Stop => cmd.stop_price.unwrap_or(quote.ask),
            OrderType::StopLimit => cmd.limit_price.or(cmd.stop_price).unwrap_or(quote.ask),
        };

        let mid = (quote.bid + quote.ask) / dec!(2);
        let q2usd = quote_to_usd_rate(cmd.symbol.as_str(), mid);
        let required_margin = calculate_required_margin(
            cmd.volume,
            est_price,
            inst.contract_size,
            inst.margin_rate,
            q2usd,
        )
        .map_err(|e| OmsError::Validation(e.to_string()))?;

        let pip_value = forex_domain::calculate_pnl(
            Side::Buy,
            cmd.volume,
            est_price,
            est_price + inst.pip_size,
            inst.contract_size,
            q2usd,
        )
        .unwrap_or(Decimal::ZERO);

        let commission =
            (cmd.volume * self.risk_policy.read().await.commission_per_lot_usd).round_dp(2);
        let free_margin_after = (account.free_margin - required_margin).round_dp(2);

        Ok(OrderPreviewResult {
            estimated_price: est_price,
            required_margin,
            free_margin_after,
            pip_value,
            estimated_commission: commission,
            sufficient_margin: free_margin_after >= Decimal::ZERO,
        })
    }

    pub async fn submit_order(&self, cmd: SubmitOrderCmd) -> Result<Order, OmsError> {
        let idem_composite = format!("{}:{}", cmd.account_id, cmd.idempotency_key);
        if let Some(existing_id) = self
            .idempotency_index
            .read()
            .await
            .get(&idem_composite)
            .cloned()
        {
            if let Some(existing) = self.orders.read().await.get(&existing_id).cloned() {
                tracing::info!(order_id = %existing.order_id, "Idempotent retry returned existing order");
                return Ok(existing);
            }
        }

        let account = self
            .accounts
            .read()
            .await
            .get(&cmd.account_id)
            .cloned()
            .ok_or_else(|| OmsError::NotFound(format!("account {}", cmd.account_id)))?;
        let inst = self
            .aggregator
            .get_instrument(cmd.symbol.as_str())
            .await
            .ok_or_else(|| OmsError::NotFound(format!("instrument {}", cmd.symbol)))?;
        let (quote, is_stale) = self
            .aggregator
            .get_quote(cmd.symbol.as_str())
            .await
            .ok_or_else(|| OmsError::LpUnavailable(format!("no quote for {}", cmd.symbol)))?;

        if matches!(cmd.order_type, OrderType::Limit | OrderType::StopLimit)
            && cmd.limit_price.is_none()
        {
            return Err(OmsError::Validation(
                "limit_price is required for limit/stop_limit orders".into(),
            ));
        }
        if matches!(cmd.order_type, OrderType::Stop | OrderType::StopLimit)
            && cmd.stop_price.is_none()
        {
            return Err(OmsError::Validation(
                "stop_price is required for stop/stop_limit orders".into(),
            ));
        }

        let open_positions = self.list_positions(&cmd.account_id).await;
        let policy = self.risk_policy.read().await.clone();

        check_pre_trade(PreTradeCheckInput {
            policy: &policy,
            account: &account,
            instrument: &inst,
            quote: &quote,
            quote_is_stale: is_stale,
            open_positions: &open_positions,
            side: cmd.side,
            order_type: cmd.order_type,
            volume: cmd.volume,
            limit_price: cmd.limit_price,
            stop_price: cmd.stop_price,
            stop_loss: cmd.stop_loss,
            take_profit: cmd.take_profit,
        })?;

        let now = Utc::now();
        let order_id = format!("ord_{}", Uuid::new_v4().simple());
        let client_order_id = format!("cli_{}", Uuid::new_v4().simple());

        let mut order = Order {
            order_id: order_id.clone(),
            account_id: cmd.account_id.clone(),
            user_id: cmd.user_id.clone(),
            client_order_id: client_order_id.clone(),
            idempotency_key: cmd.idempotency_key.clone(),
            symbol: cmd.symbol.clone(),
            side: cmd.side,
            order_type: cmd.order_type,
            time_in_force: cmd.time_in_force,
            volume: cmd.volume,
            filled_volume: Decimal::ZERO,
            remaining_volume: cmd.volume,
            limit_price: cmd.limit_price,
            stop_price: cmd.stop_price,
            max_slippage_points: cmd.max_slippage_points,
            stop_loss: cmd.stop_loss,
            take_profit: cmd.take_profit,
            avg_fill_price: None,
            status: OrderStatus::Created,
            lp_id: None,
            reject_reason: None,
            created_at: now,
            updated_at: now,
        };

        self.idempotency_index
            .write()
            .await
            .insert(idem_composite, order_id.clone());
        self.client_ord_index
            .write()
            .await
            .insert(client_order_id.clone(), order_id.clone());
        self.orders
            .write()
            .await
            .insert(order_id.clone(), order.clone());

        // Route via Smart Order Router
        let candidates = self
            .aggregator
            .select_routing_candidates(cmd.symbol.as_str(), cmd.side)
            .await;

        let Some(selected_lp_id) = candidates.first().cloned() else {
            let _ = order.transition_to(OrderStatus::Rejected);
            order.reject_reason = Some("No connected liquidity provider".to_string());
            self.orders
                .write()
                .await
                .insert(order_id.clone(), order.clone());
            let _ = self.event_tx.send(OmsEvent::OrderUpdated(order.clone()));
            return Err(OmsError::LpUnavailable("No connected LP".into()));
        };

        self.dispatch_to_lp(&mut order, &selected_lp_id).await?;
        Ok(order)
    }

    async fn dispatch_to_lp(&self, order: &mut Order, lp_id: &str) -> Result<(), OmsError> {
        let lp = self
            .aggregator
            .get_lp(lp_id)
            .await
            .ok_or_else(|| OmsError::LpUnavailable(format!("LP {lp_id} missing")))?;

        self.attempted_lps
            .write()
            .await
            .entry(order.order_id.clone())
            .or_default()
            .insert(lp_id.to_string());

        order.lp_id = Some(lp_id.to_string());
        if order.status == OrderStatus::Created {
            let _ = order.transition_to(OrderStatus::Sent);
        }
        self.orders
            .write()
            .await
            .insert(order.order_id.clone(), order.clone());
        let _ = self.event_tx.send(OmsEvent::OrderUpdated(order.clone()));

        let lp_order = LpOrder {
            cl_ord_id: ClOrdId(order.client_order_id.clone()),
            symbol: order.symbol.clone(),
            side: order.side,
            order_type: order.order_type,
            time_in_force: order.time_in_force,
            volume: order.remaining_volume,
            limit_price: order.limit_price,
            stop_price: order.stop_price,
            max_slippage_points: order.max_slippage_points,
        };

        tracing::info!(order_id = %order.order_id, lp_id = %lp_id, symbol = %order.symbol, "Dispatching order to LP");

        match lp.send_order(&lp_order).await {
            Ok(()) => Ok(()),
            Err(LpError::Timeout { .. }) => {
                // Rule: timed-out order becomes Unknown until status query resolves it. Never resend blindly!
                let _ = order.transition_to(OrderStatus::Unknown);
                self.orders
                    .write()
                    .await
                    .insert(order.order_id.clone(), order.clone());
                let _ = self.event_tx.send(OmsEvent::OrderUpdated(order.clone()));
                let _ = lp.order_status(&lp_order.cl_ord_id).await;
                Ok(())
            }
            Err(LpError::Rejected { reason, .. }) => {
                self.aggregator.record_lp_order_result(lp_id, true).await;
                Box::pin(self.handle_confirmed_reject(&order.order_id, lp_id, &reason)).await;
                Ok(())
            }
            Err(e) => {
                let _ = order.transition_to(OrderStatus::Unknown);
                order.reject_reason = Some(e.to_string());
                self.orders
                    .write()
                    .await
                    .insert(order.order_id.clone(), order.clone());
                let _ = self.event_tx.send(OmsEvent::OrderUpdated(order.clone()));
                Ok(())
            }
        }
    }

    async fn handle_confirmed_reject(&self, order_id: &str, rejected_lp: &str, reason: &str) {
        let maybe_order = self.orders.read().await.get(order_id).cloned();
        let Some(mut order) = maybe_order else {
            return;
        };

        // Fail over ONLY after confirmed reject, trying next eligible LP not yet attempted
        let candidates = self
            .aggregator
            .select_routing_candidates(order.symbol.as_str(), order.side)
            .await;
        let attempted = self
            .attempted_lps
            .read()
            .await
            .get(order_id)
            .cloned()
            .unwrap_or_default();

        if let Some(next_lp) = candidates.into_iter().find(|c| !attempted.contains(c)) {
            tracing::warn!(
                order_id = %order_id,
                failed_lp = %rejected_lp,
                next_lp = %next_lp,
                "Failing over order after confirmed LP reject"
            );
            if self.dispatch_to_lp(&mut order, &next_lp).await.is_ok() {
                return;
            }
        }

        let _ = order.transition_to(OrderStatus::Rejected);
        order.reject_reason = Some(reason.to_string());
        self.orders
            .write()
            .await
            .insert(order.order_id.clone(), order.clone());
        let _ = self.event_tx.send(OmsEvent::OrderUpdated(order.clone()));
        let _ = self.event_tx.send(OmsEvent::Alert {
            account_id: order.account_id,
            severity: "warning".into(),
            code: "ORDER_REJECTED".into(),
            message: format!("Order {} rejected: {}", order.order_id, reason),
        });
    }

    pub async fn handle_lp_event(&self, evt: LpEvent) {
        match evt {
            LpEvent::Connected { lp_id, .. } => {
                self.aggregator.set_lp_connected(&lp_id, true).await;
            }
            LpEvent::Disconnected { lp_id, reason, .. } => {
                self.aggregator.set_lp_connected(&lp_id, false).await;
                let _ = self.event_tx.send(OmsEvent::Alert {
                    account_id: "*".into(),
                    severity: "error".into(),
                    code: "LP_DISCONNECTED".into(),
                    message: format!("Liquidity provider {lp_id} disconnected: {reason}"),
                });
            }
            LpEvent::Quote(tick) => {
                if let Some(agg) = self.aggregator.ingest_lp_quote(tick).await {
                    self.mark_to_market_and_triggers(&agg).await;
                }
            }
            LpEvent::RawFixMessage(raw) => {
                let mut guard = self.fix_messages.write().await;
                guard.push(raw.clone());
                if guard.len() > 2000 {
                    let drop_n = guard.len() - 2000;
                    guard.drain(0..drop_n);
                }
                let _ = self.event_tx.send(OmsEvent::RawFix(raw));
            }
            LpEvent::OrderAccepted {
                lp_id, cl_ord_id, ..
            } => {
                let order_id = self
                    .client_ord_index
                    .read()
                    .await
                    .get(&cl_ord_id.0)
                    .cloned();
                if let Some(order_id) = order_id {
                    let maybe_ord = self.orders.read().await.get(&order_id).cloned();
                    if let Some(mut ord) = maybe_ord {
                        ord.lp_id = Some(lp_id);
                        if ord.transition_to(OrderStatus::Accepted).is_ok() {
                            self.orders.write().await.insert(order_id, ord.clone());
                            let _ = self.event_tx.send(OmsEvent::OrderUpdated(ord));
                        }
                    }
                }
            }
            LpEvent::OrderFill {
                lp_id,
                cl_ord_id,
                lp_order_id,
                exec_id,
                fill_volume,
                fill_price,
                ..
            } => {
                self.process_fill(
                    lp_id,
                    cl_ord_id,
                    lp_order_id,
                    exec_id,
                    fill_volume,
                    fill_price,
                )
                .await;
            }
            LpEvent::OrderRejected {
                lp_id,
                cl_ord_id,
                reason,
                ..
            } => {
                self.aggregator.record_lp_order_result(&lp_id, true).await;
                let order_id = self
                    .client_ord_index
                    .read()
                    .await
                    .get(&cl_ord_id.0)
                    .cloned();
                if let Some(order_id) = order_id {
                    self.handle_confirmed_reject(&order_id, &lp_id, &reason)
                        .await;
                }
            }
            LpEvent::OrderCancelled { cl_ord_id, .. } => {
                let order_id = self
                    .client_ord_index
                    .read()
                    .await
                    .get(&cl_ord_id.0)
                    .cloned();
                if let Some(order_id) = order_id {
                    let maybe_ord = self.orders.read().await.get(&order_id).cloned();
                    if let Some(mut ord) = maybe_ord {
                        if ord.transition_to(OrderStatus::Cancelled).is_ok() {
                            self.orders.write().await.insert(order_id, ord.clone());
                            let _ = self.event_tx.send(OmsEvent::OrderUpdated(ord));
                        }
                    }
                }
            }
        }
    }

    async fn process_fill(
        &self,
        lp_id: String,
        cl_ord_id: ClOrdId,
        lp_order_id: String,
        exec_id: String,
        fill_volume: Decimal,
        fill_price: Decimal,
    ) {
        let Some(order_id) = self
            .client_ord_index
            .read()
            .await
            .get(&cl_ord_id.0)
            .cloned()
        else {
            return;
        };
        let Some(mut order) = self.orders.read().await.get(&order_id).cloned() else {
            return;
        };

        if order.apply_fill(fill_volume, fill_price).is_err() {
            return;
        }
        order.lp_id = Some(lp_id.clone());
        self.orders
            .write()
            .await
            .insert(order_id.clone(), order.clone());

        self.aggregator.record_lp_order_result(&lp_id, false).await;

        let comm_rate = self.risk_policy.read().await.commission_per_lot_usd;
        let commission = (fill_volume * comm_rate).round_dp(2);

        let execution = Execution {
            execution_id: exec_id,
            order_id: order_id.clone(),
            account_id: order.account_id.clone(),
            lp_order_id,
            lp_id: lp_id.clone(),
            symbol: order.symbol.clone(),
            side: order.side,
            volume: fill_volume,
            price: fill_price,
            commission,
            executed_at: Utc::now(),
        };
        self.executions.write().await.push(execution);

        // Open/update position
        let pos_id = format!("pos_{}", Uuid::new_v4().simple());
        let now = Utc::now();
        let position = Position {
            position_id: pos_id.clone(),
            account_id: order.account_id.clone(),
            symbol: order.symbol.clone(),
            side: order.side,
            volume: fill_volume,
            open_price: fill_price,
            current_price: fill_price,
            stop_loss: order.stop_loss,
            take_profit: order.take_profit,
            swap: Decimal::ZERO,
            commission,
            unrealized_pnl: -commission,
            lp_id,
            opened_at: now,
            updated_at: now,
        };
        self.positions
            .write()
            .await
            .insert(pos_id, position.clone());

        // Debit commission in append-only ledger
        if commission > Decimal::ZERO {
            self.record_ledger_entry(
                &order.account_id,
                LedgerEntryType::Commission,
                -commission,
                &order.order_id,
                format!(
                    "Commission for {} {} {}",
                    order.side, fill_volume, order.symbol
                ),
            )
            .await;
        }

        self.recalculate_account(&order.account_id).await;

        let _ = self.event_tx.send(OmsEvent::OrderUpdated(order.clone()));
        let _ = self.event_tx.send(OmsEvent::PositionUpdated {
            account_id: order.account_id.clone(),
            position,
            closed: false,
        });
        let _ = self.event_tx.send(OmsEvent::Alert {
            account_id: order.account_id.clone(),
            severity: "success".into(),
            code: "ORDER_FILLED".into(),
            message: format!(
                "{} {} {} filled @ {}",
                order.side.to_string().to_uppercase(),
                fill_volume,
                order.symbol,
                fill_price
            ),
        });
    }

    async fn record_ledger_entry(
        &self,
        account_id: &str,
        entry_type: LedgerEntryType,
        amount: Decimal,
        reference_id: &str,
        description: String,
    ) {
        let mut accs = self.accounts.write().await;
        let Some(acc) = accs.get_mut(account_id) else {
            return;
        };
        acc.balance = (acc.balance + amount).round_dp(2);
        if matches!(
            entry_type,
            LedgerEntryType::RealizedPnl | LedgerEntryType::Commission | LedgerEntryType::Swap
        ) {
            acc.realized_pnl_today = (acc.realized_pnl_today + amount).round_dp(2);
        }
        let balance_after = acc.balance;
        drop(accs);

        let seq = self.ledger_seq.fetch_add(1, Ordering::SeqCst);
        self.ledger.write().await.push(LedgerEntry {
            seq,
            entry_id: format!("ldg_{}", Uuid::new_v4().simple()),
            account_id: account_id.to_string(),
            entry_type,
            amount: amount.round_dp(2),
            balance_after,
            reference_id: reference_id.to_string(),
            description,
            created_at: Utc::now(),
        });
    }

    pub async fn recalculate_account(&self, account_id: &str) {
        let positions: Vec<Position> = self
            .positions
            .read()
            .await
            .values()
            .filter(|p| p.account_id == account_id)
            .cloned()
            .collect();

        let mut total_unrealized = Decimal::ZERO;
        let mut total_margin = Decimal::ZERO;

        for p in &positions {
            total_unrealized += p.unrealized_pnl;
            if let Some(inst) = self.aggregator.get_instrument(p.symbol.as_str()).await {
                let q2usd = quote_to_usd_rate(p.symbol.as_str(), p.current_price);
                if let Ok(m) = calculate_required_margin(
                    p.volume,
                    p.open_price,
                    inst.contract_size,
                    inst.margin_rate,
                    q2usd,
                ) {
                    total_margin += m;
                }
            }
        }

        let (entered_margin_call, triggered_stop_out, updated) = {
            let mut accs = self.accounts.write().await;
            let Some(acc) = accs.get_mut(account_id) else {
                return;
            };
            let policy = self.risk_policy.read().await;
            acc.margin_call_level_pct = policy.margin_call_level_pct;
            acc.stop_out_level_pct = policy.stop_out_level_pct;
            drop(policy);

            acc.unrealized_pnl = total_unrealized.round_dp(2);
            acc.equity = (acc.balance + acc.unrealized_pnl).round_dp(2);
            acc.margin_used = total_margin.round_dp(2);
            acc.free_margin = (acc.equity - acc.margin_used).round_dp(2);
            acc.margin_level_pct = if acc.margin_used > Decimal::ZERO {
                Some(((acc.equity / acc.margin_used) * dec!(100)).round_dp(2))
            } else {
                None
            };
            let mut entered_mc = false;
            let mut stop_out = false;
            if let Some(ml) = acc.margin_level_pct {
                if ml <= acc.stop_out_level_pct && !positions.is_empty() {
                    stop_out = true;
                }
                if ml <= acc.margin_call_level_pct && acc.status == AccountStatus::Active {
                    acc.status = AccountStatus::MarginCall;
                    entered_mc = true;
                } else if ml > acc.margin_call_level_pct && acc.status == AccountStatus::MarginCall
                {
                    acc.status = AccountStatus::Active;
                }
            } else if acc.status == AccountStatus::MarginCall {
                acc.status = AccountStatus::Active;
            }
            acc.updated_at = Utc::now();
            (entered_mc, stop_out, acc.clone())
        };

        let _ = self
            .event_tx
            .send(OmsEvent::AccountUpdated(updated.clone()));

        if entered_margin_call {
            let _ = self.event_tx.send(OmsEvent::Alert {
                account_id: account_id.to_string(),
                severity: "warning".into(),
                code: "MARGIN_CALL".into(),
                message: format!(
                    "Margin call warning: level {}% <= {}%",
                    updated.margin_level_pct.unwrap_or(Decimal::ZERO),
                    updated.margin_call_level_pct
                ),
            });
        }

        if triggered_stop_out {
            if let Some(worst_pos) = positions
                .into_iter()
                .min_by(|a, b| a.unrealized_pnl.cmp(&b.unrealized_pnl))
            {
                let _ = self.event_tx.send(OmsEvent::Alert {
                    account_id: account_id.to_string(),
                    severity: "error".into(),
                    code: "STOP_OUT".into(),
                    message: format!(
                        "Stop-out triggered: auto-closing {} ({} {})",
                        worst_pos.position_id, worst_pos.volume, worst_pos.symbol
                    ),
                });
                let _ = Box::pin(self.close_position(
                    account_id,
                    &worst_pos.position_id,
                    None,
                    "margin stop-out",
                ))
                .await;
            }
        }
    }

    async fn mark_to_market_and_triggers(&self, quote: &Quote) {
        let sym = quote.symbol.as_str();
        let Some(inst) = self.aggregator.get_instrument(sym).await else {
            return;
        };

        let matching_positions: Vec<Position> = self
            .positions
            .read()
            .await
            .values()
            .filter(|p| p.symbol == quote.symbol)
            .cloned()
            .collect();

        let mut affected_accounts = HashSet::new();
        let mut to_close: Vec<(String, String, Decimal, &'static str)> = Vec::new();

        for mut pos in matching_positions {
            let mark_price = match pos.side {
                Side::Buy => quote.bid,
                Side::Sell => quote.ask,
            };
            let q2usd = quote_to_usd_rate(sym, mark_price);
            if let Ok(raw_pnl) = calculate_pnl(
                pos.side,
                pos.volume,
                pos.open_price,
                mark_price,
                inst.contract_size,
                q2usd,
            ) {
                pos.current_price = mark_price;
                pos.unrealized_pnl = (raw_pnl + pos.swap - pos.commission).round_dp(2);
                pos.updated_at = quote.timestamp;
                affected_accounts.insert(pos.account_id.clone());

                // Check SL / TP trigger
                if let Some(sl) = pos.stop_loss {
                    let hit = match pos.side {
                        Side::Buy => mark_price <= sl,
                        Side::Sell => mark_price >= sl,
                    };
                    if hit {
                        to_close.push((
                            pos.account_id.clone(),
                            pos.position_id.clone(),
                            pos.volume,
                            "SL triggered",
                        ));
                    }
                }
                if let Some(tp) = pos.take_profit {
                    let hit = match pos.side {
                        Side::Buy => mark_price >= tp,
                        Side::Sell => mark_price <= tp,
                    };
                    if hit {
                        to_close.push((
                            pos.account_id.clone(),
                            pos.position_id.clone(),
                            pos.volume,
                            "TP triggered",
                        ));
                    }
                }

                self.positions
                    .write()
                    .await
                    .insert(pos.position_id.clone(), pos.clone());
                let _ = self.event_tx.send(OmsEvent::PositionUpdated {
                    account_id: pos.account_id.clone(),
                    position: pos,
                    closed: false,
                });
            }
        }

        for acc_id in affected_accounts {
            self.recalculate_account(&acc_id).await;
        }

        for (acc_id, pos_id, vol, reason) in to_close {
            let _ = self
                .close_position(&acc_id, &pos_id, Some(vol), reason)
                .await;
        }

        // Check pending Limit / Stop orders
        let pending: Vec<Order> = self
            .orders
            .read()
            .await
            .values()
            .filter(|o| {
                o.symbol == quote.symbol
                    && matches!(o.status, OrderStatus::Accepted | OrderStatus::Sent)
                    && !matches!(o.order_type, OrderType::Market)
            })
            .cloned()
            .collect();

        for ord in pending {
            let exec_px = match ord.side {
                Side::Buy => quote.ask,
                Side::Sell => quote.bid,
            };
            let triggered = match (ord.order_type, ord.side) {
                (OrderType::Limit, Side::Buy) => {
                    ord.limit_price.map(|p| exec_px <= p).unwrap_or(false)
                }
                (OrderType::Limit, Side::Sell) => {
                    ord.limit_price.map(|p| exec_px >= p).unwrap_or(false)
                }
                (OrderType::Stop | OrderType::StopLimit, Side::Buy) => {
                    ord.stop_price.map(|p| exec_px >= p).unwrap_or(false)
                }
                (OrderType::Stop | OrderType::StopLimit, Side::Sell) => {
                    ord.stop_price.map(|p| exec_px <= p).unwrap_or(false)
                }
                _ => false,
            };
            if triggered {
                let lp_id = ord.lp_id.clone().unwrap_or_else(|| "LP-SIM-A".into());
                self.process_fill(
                    lp_id,
                    ClOrdId(ord.client_order_id.clone()),
                    format!("trig_{}", Uuid::new_v4().simple()),
                    format!("exec_{}", Uuid::new_v4().simple()),
                    ord.remaining_volume,
                    exec_px,
                )
                .await;
            }
        }
    }

    pub async fn modify_order(
        &self,
        account_id: &str,
        order_id: &str,
        limit_price: Option<Decimal>,
        stop_price: Option<Decimal>,
        stop_loss: Option<Decimal>,
        take_profit: Option<Decimal>,
    ) -> Result<Order, OmsError> {
        let mut guard = self.orders.write().await;
        let ord = guard
            .get_mut(order_id)
            .ok_or_else(|| OmsError::NotFound(format!("order {order_id}")))?;
        if ord.account_id != account_id {
            return Err(OmsError::NotFound(format!("order {order_id}")));
        }
        if ord.status.is_terminal() {
            return Err(OmsError::Conflict("cannot modify terminal order".into()));
        }
        if let Some(lp) = limit_price {
            ord.limit_price = Some(lp);
        }
        if let Some(sp) = stop_price {
            ord.stop_price = Some(sp);
        }
        if let Some(sl) = stop_loss {
            ord.stop_loss = Some(sl);
        }
        if let Some(tp) = take_profit {
            ord.take_profit = Some(tp);
        }
        ord.updated_at = Utc::now();
        let cloned = ord.clone();
        drop(guard);
        let _ = self.event_tx.send(OmsEvent::OrderUpdated(cloned.clone()));
        Ok(cloned)
    }

    pub async fn cancel_order(&self, account_id: &str, order_id: &str) -> Result<Order, OmsError> {
        let ord = self
            .orders
            .read()
            .await
            .get(order_id)
            .cloned()
            .ok_or_else(|| OmsError::NotFound(format!("order {order_id}")))?;
        if ord.account_id != account_id {
            return Err(OmsError::NotFound(format!("order {order_id}")));
        }
        if ord.status.is_terminal() {
            return Err(OmsError::Conflict("order already terminal".into()));
        }
        if let Some(lp_id) = &ord.lp_id {
            if let Some(lp) = self.aggregator.get_lp(lp_id).await {
                let _ = lp.cancel_order(&ClOrdId(ord.client_order_id.clone())).await;
            }
        }
        let mut updated = ord;
        updated
            .transition_to(OrderStatus::Cancelled)
            .map_err(|e| OmsError::Conflict(e.to_string()))?;
        self.orders
            .write()
            .await
            .insert(order_id.to_string(), updated.clone());
        let _ = self.event_tx.send(OmsEvent::OrderUpdated(updated.clone()));
        Ok(updated)
    }

    pub async fn modify_position(
        &self,
        account_id: &str,
        position_id: &str,
        stop_loss: Option<Decimal>,
        take_profit: Option<Decimal>,
    ) -> Result<Position, OmsError> {
        let pos = self
            .positions
            .read()
            .await
            .get(position_id)
            .cloned()
            .ok_or_else(|| OmsError::NotFound(format!("position {position_id}")))?;
        if pos.account_id != account_id {
            return Err(OmsError::NotFound(format!("position {position_id}")));
        }
        validate_sl_tp(pos.side, pos.current_price, stop_loss, take_profit)
            .map_err(|e| OmsError::Validation(e.to_string()))?;

        let mut updated = pos;
        updated.stop_loss = stop_loss;
        updated.take_profit = take_profit;
        updated.updated_at = Utc::now();
        self.positions
            .write()
            .await
            .insert(position_id.to_string(), updated.clone());
        let _ = self.event_tx.send(OmsEvent::PositionUpdated {
            account_id: account_id.to_string(),
            position: updated.clone(),
            closed: false,
        });
        Ok(updated)
    }

    pub async fn close_position(
        &self,
        account_id: &str,
        position_id: &str,
        close_volume: Option<Decimal>,
        reason: &str,
    ) -> Result<Decimal, OmsError> {
        let pos = self
            .positions
            .read()
            .await
            .get(position_id)
            .cloned()
            .ok_or_else(|| OmsError::NotFound(format!("position {position_id}")))?;
        if pos.account_id != account_id {
            return Err(OmsError::NotFound(format!("position {position_id}")));
        }

        let vol_to_close = close_volume.unwrap_or(pos.volume);
        if vol_to_close <= Decimal::ZERO || vol_to_close > pos.volume {
            return Err(OmsError::Validation(format!(
                "close volume {vol_to_close} invalid for position volume {}",
                pos.volume
            )));
        }

        let inst = self
            .aggregator
            .get_instrument(pos.symbol.as_str())
            .await
            .ok_or_else(|| OmsError::NotFound(format!("instrument {}", pos.symbol)))?;
        let close_price = if let Some((q, _)) = self.aggregator.get_quote(pos.symbol.as_str()).await
        {
            match pos.side {
                Side::Buy => q.bid,
                Side::Sell => q.ask,
            }
        } else {
            pos.current_price
        };

        let q2usd = quote_to_usd_rate(pos.symbol.as_str(), close_price);
        let realized = calculate_pnl(
            pos.side,
            vol_to_close,
            pos.open_price,
            close_price,
            inst.contract_size,
            q2usd,
        )
        .map_err(|e| OmsError::Validation(e.to_string()))?;

        let is_full_close = vol_to_close == pos.volume;
        if is_full_close {
            self.positions.write().await.remove(position_id);
            let mut closed_pos = pos.clone();
            closed_pos.volume = Decimal::ZERO;
            closed_pos.current_price = close_price;
            let _ = self.event_tx.send(OmsEvent::PositionUpdated {
                account_id: account_id.to_string(),
                position: closed_pos,
                closed: true,
            });
        } else {
            let mut remaining = pos.clone();
            remaining.volume = (pos.volume - vol_to_close).round_dp(2);
            remaining.updated_at = Utc::now();
            self.positions
                .write()
                .await
                .insert(position_id.to_string(), remaining.clone());
            let _ = self.event_tx.send(OmsEvent::PositionUpdated {
                account_id: account_id.to_string(),
                position: remaining,
                closed: false,
            });
        }

        self.executions.write().await.push(Execution {
            execution_id: format!("exec_cls_{}", Uuid::new_v4().simple()),
            order_id: format!("close_{position_id}"),
            account_id: account_id.to_string(),
            lp_order_id: format!("lp_cls_{}", Uuid::new_v4().simple()),
            lp_id: pos.lp_id.clone(),
            symbol: pos.symbol.clone(),
            side: pos.side.opposite(),
            volume: vol_to_close,
            price: close_price,
            commission: Decimal::ZERO,
            executed_at: Utc::now(),
        });

        self.record_ledger_entry(
            account_id,
            LedgerEntryType::RealizedPnl,
            realized,
            position_id,
            format!(
                "Closed {vol_to_close} {} @ {close_price} ({reason})",
                pos.symbol
            ),
        )
        .await;

        self.recalculate_account(account_id).await;
        let _ = self.event_tx.send(OmsEvent::Alert {
            account_id: account_id.to_string(),
            severity: "info".into(),
            code: "POSITION_CLOSED".into(),
            message: format!(
                "Closed {} {} @ {} (P&L: {} USD)",
                vol_to_close, pos.symbol, close_price, realized
            ),
        });

        Ok(realized)
    }

    pub async fn close_all_positions(&self, account_id: &str) -> Result<usize, OmsError> {
        let ids: Vec<String> = self
            .list_positions(account_id)
            .await
            .into_iter()
            .map(|p| p.position_id)
            .collect();
        let count = ids.len();
        for id in ids {
            let _ = self
                .close_position(account_id, &id, None, "close all")
                .await;
        }
        Ok(count)
    }

    pub async fn list_orders(&self, account_id: &str) -> Vec<Order> {
        let mut list: Vec<Order> = self
            .orders
            .read()
            .await
            .values()
            .filter(|o| o.account_id == account_id)
            .cloned()
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        list
    }

    pub async fn list_positions(&self, account_id: &str) -> Vec<Position> {
        let mut list: Vec<Position> = self
            .positions
            .read()
            .await
            .values()
            .filter(|p| p.account_id == account_id)
            .cloned()
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.opened_at));
        list
    }

    pub async fn list_executions(&self, account_id: &str) -> Vec<Execution> {
        let mut list: Vec<Execution> = self
            .executions
            .read()
            .await
            .iter()
            .filter(|e| e.account_id == account_id)
            .cloned()
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.executed_at));
        list
    }

    pub async fn list_ledger(&self, account_id: &str) -> Vec<LedgerEntry> {
        let mut list: Vec<LedgerEntry> = self
            .ledger
            .read()
            .await
            .iter()
            .filter(|l| l.account_id == account_id)
            .cloned()
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.seq));
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forex_aggregator::AggregatorConfig;
    use forex_domain::{AccountMode, Instrument};
    use forex_lp_core::{LiquidityProvider, LpQuote};
    use forex_lp_sim::{SimulatorConfig, SimulatorLp};

    async fn setup_oms() -> Arc<OrderManagementSystem> {
        let inst = Instrument {
            symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
            description: "Euro vs US Dollar".into(),
            base_currency: "EUR".into(),
            quote_currency: "USD".into(),
            digits: 5,
            pip_size: dec!(0.0001),
            contract_size: dec!(100000),
            min_lot: dec!(0.01),
            max_lot: dec!(50.00),
            lot_step: dec!(0.01),
            margin_rate: dec!(0.0333),
            markup_pips: dec!(0.0),
            swap_long: dec!(-4.5),
            swap_short: dec!(1.8),
            trading_hours: "24/5".into(),
            enabled: true,
        };
        let agg = Arc::new(QuoteAggregator::new(
            vec![inst],
            AggregatorConfig::default(),
        ));
        let lp = Arc::new(SimulatorLp::new(SimulatorConfig {
            fill_delay_ms: 1,
            tick_interval_ms: 50,
            ..Default::default()
        }));
        let _ = lp.connect().await;
        agg.register_lp(lp.clone(), "SIM", 5, 1).await;
        let _ = agg
            .ingest_lp_quote(LpQuote {
                lp_id: "LP-SIM-A".into(),
                symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
                bid: dec!(1.08450),
                ask: dec!(1.08458),
                timestamp: Utc::now(),
            })
            .await;

        let oms = Arc::new(OrderManagementSystem::new(agg, RiskPolicy::default()));
        oms.seed_account(Account {
            account_id: "acc_demo_1".into(),
            user_id: "usr_1".into(),
            mode: AccountMode::Demo,
            status: AccountStatus::Active,
            currency: "USD".into(),
            balance: dec!(10000.00),
            equity: dec!(10000.00),
            margin_used: Decimal::ZERO,
            free_margin: dec!(10000.00),
            margin_level_pct: None,
            unrealized_pnl: Decimal::ZERO,
            realized_pnl_today: Decimal::ZERO,
            leverage: 30,
            margin_call_level_pct: dec!(100),
            stop_out_level_pct: dec!(50),
            updated_at: Utc::now(),
        })
        .await;

        let mut rx = lp.events();
        let oms_clone = Arc::clone(&oms);
        tokio::spawn(async move {
            while let Ok(evt) = rx.recv().await {
                oms_clone.handle_lp_event(evt).await;
            }
        });
        oms
    }

    #[tokio::test]
    async fn idempotency_prevents_duplicate_orders() -> Result<(), OmsError> {
        let oms = setup_oms().await;
        let cmd = SubmitOrderCmd {
            account_id: "acc_demo_1".into(),
            user_id: "usr_1".into(),
            idempotency_key: "idem-unique-123".into(),
            symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
            side: Side::Buy,
            order_type: OrderType::Market,
            time_in_force: TimeInForce::Gtc,
            volume: dec!(0.10),
            limit_price: None,
            stop_price: None,
            max_slippage_points: Some(10),
            stop_loss: None,
            take_profit: None,
        };
        let o1 = oms.submit_order(cmd.clone()).await?;
        let o2 = oms.submit_order(cmd).await?;
        assert_eq!(o1.order_id, o2.order_id);
        assert_eq!(oms.list_orders("acc_demo_1").await.len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn fill_creates_position_and_partial_close_updates_ledger() -> Result<(), OmsError> {
        let oms = setup_oms().await;
        let cmd = SubmitOrderCmd {
            account_id: "acc_demo_1".into(),
            user_id: "usr_1".into(),
            idempotency_key: "idem-close-test".into(),
            symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
            side: Side::Buy,
            order_type: OrderType::Market,
            time_in_force: TimeInForce::Gtc,
            volume: dec!(0.20),
            limit_price: None,
            stop_price: None,
            max_slippage_points: Some(10),
            stop_loss: None,
            take_profit: None,
        };
        oms.submit_order(cmd).await?;
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;

        let positions = oms.list_positions("acc_demo_1").await;
        assert_eq!(positions.len(), 1);
        let pos_id = positions[0].position_id.clone();

        // Partial close 0.10
        oms.close_position("acc_demo_1", &pos_id, Some(dec!(0.10)), "partial test")
            .await?;
        let after_partial = oms.list_positions("acc_demo_1").await;
        assert_eq!(after_partial.len(), 1);
        assert_eq!(after_partial[0].volume, dec!(0.10));

        // Full close remaining
        oms.close_position("acc_demo_1", &pos_id, None, "full test")
            .await?;
        assert!(oms.list_positions("acc_demo_1").await.is_empty());
        assert!(oms.list_ledger("acc_demo_1").await.len() >= 3);
        Ok(())
    }

    #[tokio::test]
    async fn snapshot_restore_prevents_duplicate_or_lost_orders_on_restart() -> Result<(), OmsError>
    {
        let oms1 = setup_oms().await;
        let cmd = SubmitOrderCmd {
            account_id: "acc_demo_1".into(),
            user_id: "usr_1".into(),
            idempotency_key: "idem-restart-persist".into(),
            symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
            side: Side::Buy,
            order_type: OrderType::Market,
            time_in_force: TimeInForce::Gtc,
            volume: dec!(0.10),
            limit_price: None,
            stop_price: None,
            max_slippage_points: Some(10),
            stop_loss: None,
            take_profit: None,
        };
        let first = oms1.submit_order(cmd.clone()).await?;
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        let snap = oms1.export_snapshot().await;

        let oms2 = setup_oms().await;
        oms2.restore_snapshot(snap).await;

        // Retrying the same idempotency key after restart returns the original order
        let retry = oms2.submit_order(cmd).await?;
        assert_eq!(retry.order_id, first.order_id);
        assert_eq!(oms2.list_orders("acc_demo_1").await.len(), 1);
        assert_eq!(oms2.list_positions("acc_demo_1").await.len(), 1);
        Ok(())
    }
}
