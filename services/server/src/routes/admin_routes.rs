use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use forex_domain::{quote_to_usd_rate, Side};
use forex_protocol::{
    AdminUserDto, AuditLogDto, ExposureRowDto, GenericOkResponse, KillSwitchRequest, LpHealthDto,
    LpToggleRequest, ReconciliationReportDto, RiskLimitsDto, RoutingSnapshotDto,
    UpdateInstrumentAdminRequest, UpdateRiskLimitsRequest, UpdateUserAdminRequest,
};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;

use crate::error::AppError;
use crate::routes::AuthUser;
use crate::state::AppState;

fn require_admin(claims: &crate::auth::AccessClaims) -> Result<(), AppError> {
    if !matches!(claims.role.as_str(), "admin" | "risk_manager") {
        return Err(AppError::forbidden("admin or risk_manager role required"));
    }
    Ok(())
}

fn parse_dec(raw: &str) -> Result<Decimal, AppError> {
    Decimal::from_str(raw.trim())
        .map_err(|_| AppError::bad_request("INVALID_DECIMAL", format!("invalid decimal: {raw}")))
}

pub async fn list_users(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Vec<AdminUserDto>>, AppError> {
    require_admin(&claims)?;
    let users = state.users.read().await;
    let accounts = state.oms.accounts.read().await;
    let mut out = Vec::new();
    for u in users.values() {
        let (bal, eq) = accounts
            .get(&u.account_id)
            .map(|a| (a.balance.to_string(), a.equity.to_string()))
            .unwrap_or_else(|| ("0.00".into(), "0.00".into()));
        out.push(AdminUserDto {
            user_id: u.user_id.clone(),
            email: u.email.clone(),
            full_name: u.full_name.clone(),
            role: u.role.clone(),
            group: u.group.clone(),
            two_fa_enabled: u.two_fa_enabled,
            status: u.status.clone(),
            account_id: u.account_id.clone(),
            balance: bal,
            equity: eq,
        });
    }
    out.sort_by(|a, b| a.email.cmp(&b.email));
    Ok(Json(out))
}

pub async fn update_user(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateUserAdminRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    require_admin(&claims)?;
    let mut users = state.users.write().await;
    let user = users
        .get_mut(&id)
        .ok_or_else(|| AppError::not_found("user not found"))?;
    if let Some(role) = req.role {
        user.role = role;
    }
    if let Some(group) = req.group {
        user.group = group;
    }
    if let Some(status) = req.status {
        user.status = status;
    }
    drop(users);

    state
        .oms
        .append_audit(
            &claims.sub,
            &claims.role,
            "ADMIN_UPDATE_USER",
            "user",
            &id,
            "{}".into(),
        )
        .await;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some("user updated".into()),
    }))
}

pub async fn update_instrument(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(symbol): Path<String>,
    Json(req): Json<UpdateInstrumentAdminRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    require_admin(&claims)?;
    let sym = symbol.trim().to_ascii_uppercase();
    let mut inst = state
        .oms
        .aggregator
        .get_instrument(&sym)
        .await
        .ok_or_else(|| AppError::not_found("instrument not found"))?;

    if let Some(v) = req.min_lot {
        inst.min_lot = parse_dec(&v)?;
    }
    if let Some(v) = req.max_lot {
        inst.max_lot = parse_dec(&v)?;
    }
    if let Some(v) = req.markup_pips {
        inst.markup_pips = parse_dec(&v)?;
    }
    if let Some(v) = req.swap_long {
        inst.swap_long = parse_dec(&v)?;
    }
    if let Some(v) = req.swap_short {
        inst.swap_short = parse_dec(&v)?;
    }
    if let Some(v) = req.trading_hours {
        inst.trading_hours = v;
    }
    if let Some(v) = req.enabled {
        inst.enabled = v;
    }

    state.oms.aggregator.upsert_instrument(inst).await;
    state
        .oms
        .append_audit(
            &claims.sub,
            &claims.role,
            "ADMIN_UPDATE_INSTRUMENT",
            "instrument",
            &sym,
            "{}".into(),
        )
        .await;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some(format!("instrument {sym} updated")),
    }))
}

pub async fn get_risk_limits(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<RiskLimitsDto>, AppError> {
    require_admin(&claims)?;
    let p = state.oms.risk_policy.read().await.clone();
    Ok(Json(RiskLimitsDto {
        kill_switch_active: p.kill_switch_active,
        max_order_lots: p.max_order_lots.to_string(),
        max_net_exposure_lots: p.max_net_exposure_lots.to_string(),
        max_price_deviation_pips: p.max_price_deviation_pips.to_string(),
        margin_call_level_pct: p.margin_call_level_pct.to_string(),
        stop_out_level_pct: p.stop_out_level_pct.to_string(),
        stale_quote_ms: p.stale_quote_ms,
        demo_mode_enforced: p.demo_mode_enforced,
    }))
}

pub async fn update_risk_limits(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Json(req): Json<UpdateRiskLimitsRequest>,
) -> Result<Json<RiskLimitsDto>, AppError> {
    require_admin(&claims)?;
    {
        let mut p = state.oms.risk_policy.write().await;
        if let Some(v) = req.max_order_lots {
            p.max_order_lots = parse_dec(&v)?;
        }
        if let Some(v) = req.max_net_exposure_lots {
            p.max_net_exposure_lots = parse_dec(&v)?;
        }
        if let Some(v) = req.max_price_deviation_pips {
            p.max_price_deviation_pips = parse_dec(&v)?;
        }
        if let Some(v) = req.margin_call_level_pct {
            p.margin_call_level_pct = parse_dec(&v)?;
        }
        if let Some(v) = req.stop_out_level_pct {
            p.stop_out_level_pct = parse_dec(&v)?;
        }
        if let Some(ms) = req.stale_quote_ms {
            p.stale_quote_ms = ms;
            state.oms.aggregator.update_stale_quote_ms(ms).await;
        }
    }
    state
        .oms
        .append_audit(
            &claims.sub,
            &claims.role,
            "ADMIN_UPDATE_RISK",
            "risk_policy",
            "global",
            "{}".into(),
        )
        .await;
    get_risk_limits(State(state), AuthUser(claims)).await
}

pub async fn toggle_kill_switch(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Json(req): Json<KillSwitchRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    require_admin(&claims)?;
    state.oms.risk_policy.write().await.kill_switch_active = req.active;
    state
        .oms
        .append_audit(
            &claims.sub,
            &claims.role,
            "KILL_SWITCH_TOGGLE",
            "risk_policy",
            "global",
            format!(
                "{{\"active\":{},\"reason\":\"{}\"}}",
                req.active,
                req.reason.replace('"', "")
            ),
        )
        .await;

    state
        .publish_ws_event(
            "alert.created",
            Some("*".into()),
            None,
            serde_json::json!({
                "severity": if req.active { "error" } else { "info" },
                "code": "KILL_SWITCH",
                "message": if req.active {
                    format!("GLOBAL KILL SWITCH ACTIVATED: {}", req.reason)
                } else {
                    "Global kill switch deactivated; normal trading resumed".to_string()
                }
            }),
        )
        .await;

    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some(format!("kill switch set to {}", req.active)),
    }))
}

pub async fn list_lps(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Vec<LpHealthDto>>, AppError> {
    require_admin(&claims)?;
    let stats = state
        .oms
        .aggregator
        .list_lp_stats()
        .await
        .into_iter()
        .map(|s| LpHealthDto {
            lp_id: s.lp_id,
            protocol: s.protocol,
            connected: s.connected,
            enabled: s.enabled,
            avg_latency_ms: s.avg_latency_ms,
            fill_ratio_pct: s.fill_ratio_pct.to_string(),
            quotes_per_sec: s.quotes_per_sec,
            orders_sent: s.orders_sent,
            orders_rejected: s.orders_rejected,
            priority_weight: s.priority_weight,
            last_heartbeat: s.last_heartbeat,
        })
        .collect();
    Ok(Json(stats))
}

pub async fn toggle_lp(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(lp_id): Path<String>,
    Json(req): Json<LpToggleRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    require_admin(&claims)?;
    let ok = state
        .oms
        .aggregator
        .set_lp_enabled(&lp_id, req.enabled)
        .await;
    if !ok {
        return Err(AppError::not_found(format!("LP {lp_id} not found")));
    }
    state
        .oms
        .append_audit(
            &claims.sub,
            &claims.role,
            "ADMIN_LP_TOGGLE",
            "lp",
            &lp_id,
            format!("{{\"enabled\":{}}}", req.enabled),
        )
        .await;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some(format!("LP {lp_id} enabled={}", req.enabled)),
    }))
}

pub async fn get_exposure(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Vec<ExposureRowDto>>, AppError> {
    require_admin(&claims)?;
    let positions: Vec<_> = state.oms.positions.read().await.values().cloned().collect();
    let mut map: HashMap<String, (Decimal, Decimal, Decimal, Decimal)> = HashMap::new();

    for p in positions {
        let entry = map.entry(p.symbol.to_string()).or_insert((
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
        ));
        match p.side {
            Side::Buy => entry.0 += p.volume,
            Side::Sell => entry.1 += p.volume,
        }
        if let Some(inst) = state.oms.aggregator.get_instrument(p.symbol.as_str()).await {
            let q2usd = quote_to_usd_rate(p.symbol.as_str(), p.current_price);
            let notional = p.volume * inst.contract_size * p.current_price * q2usd;
            match p.side {
                Side::Buy => entry.2 += notional,
                Side::Sell => entry.2 -= notional,
            }
        }
        entry.3 += p.unrealized_pnl;
    }

    let mut rows: Vec<ExposureRowDto> = map
        .into_iter()
        .map(
            |(symbol, (long_lots, short_lots, net_notional, pnl))| ExposureRowDto {
                symbol,
                long_lots: long_lots.round_dp(2).to_string(),
                short_lots: short_lots.round_dp(2).to_string(),
                net_lots: (long_lots - short_lots).round_dp(2).to_string(),
                net_notional_usd: net_notional.round_dp(2).to_string(),
                unrealized_pnl: pnl.round_dp(2).to_string(),
            },
        )
        .collect();
    rows.sort_by(|a, b| a.symbol.cmp(&b.symbol));
    Ok(Json(rows))
}

pub async fn list_audit_log(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Vec<AuditLogDto>>, AppError> {
    require_admin(&claims)?;
    let mut logs: Vec<AuditLogDto> = state
        .oms
        .audit_log
        .read()
        .await
        .iter()
        .map(|a| AuditLogDto {
            audit_id: a.audit_id.clone(),
            actor_id: a.actor_id.clone(),
            actor_role: a.actor_role.clone(),
            action: a.action.clone(),
            target_type: a.target_type.clone(),
            target_id: a.target_id.clone(),
            details_json: a.details_json.clone(),
            created_at: a.created_at,
        })
        .collect();
    logs.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    Ok(Json(logs))
}

pub async fn get_reconciliation(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<ReconciliationReportDto>, AppError> {
    require_admin(&claims)?;
    let orders = state.oms.orders.read().await;
    let executions = state.oms.executions.read().await;
    let accounts = state.oms.accounts.read().await;
    let positions = state.oms.positions.read().await;

    let total_balance: Decimal = accounts.values().map(|a| a.balance).sum();
    let total_equity: Decimal = accounts.values().map(|a| a.equity).sum();
    let mut total_exposure_usd = Decimal::ZERO;
    for p in positions.values() {
        if let Some(inst) = state.oms.aggregator.get_instrument(p.symbol.as_str()).await {
            let q2usd = quote_to_usd_rate(p.symbol.as_str(), p.current_price);
            total_exposure_usd += p.volume * inst.contract_size * p.current_price * q2usd;
        }
    }

    let unmatched_orders: Vec<String> = orders
        .values()
        .filter(|o| matches!(o.status, forex_domain::OrderStatus::Unknown))
        .map(|o| o.order_id.clone())
        .collect();

    let balanced = unmatched_orders.is_empty();

    Ok(Json(ReconciliationReportDto {
        generated_at: Utc::now(),
        internal_orders_count: orders.len(),
        internal_executions_count: executions.len(),
        total_client_balance: total_balance.round_dp(2).to_string(),
        total_client_equity: total_equity.round_dp(2).to_string(),
        total_net_exposure_usd: total_exposure_usd.round_dp(2).to_string(),
        unmatched_orders,
        ledger_balanced: balanced,
        status: if balanced {
            "RECONCILED".into()
        } else {
            "ATTENTION_REQUIRED".into()
        },
    }))
}

pub async fn list_fix_messages(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Vec<forex_lp_core::LpRawFixLog>>, AppError> {
    require_admin(&claims)?;
    let mut msgs = state.oms.fix_messages.read().await.clone();
    msgs.reverse();
    msgs.truncate(100);
    Ok(Json(msgs))
}

pub async fn get_routing_matrix(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Vec<RoutingSnapshotDto>>, AppError> {
    require_admin(&claims)?;
    let instruments = state.oms.aggregator.list_instruments().await;
    let mut out = Vec::with_capacity(instruments.len());
    for inst in instruments {
        let sym = inst.symbol.as_str();
        let buy_cands = state
            .oms
            .aggregator
            .select_routing_candidates(sym, Side::Buy)
            .await;
        let sell_cands = state
            .oms
            .aggregator
            .select_routing_candidates(sym, Side::Sell)
            .await;
        let q = state.oms.aggregator.get_quote(sym).await.map(|(q, _)| q);
        out.push(RoutingSnapshotDto {
            symbol: sym.to_string(),
            best_buy_lp: buy_cands.first().cloned(),
            best_sell_lp: sell_cands.first().cloned(),
            bid: q.as_ref().map(|x| x.bid.to_string()),
            ask: q.as_ref().map(|x| x.ask.to_string()),
            spread_pips: q.as_ref().map(|x| x.spread_pips.to_string()),
        });
    }
    Ok(Json(out))
}
