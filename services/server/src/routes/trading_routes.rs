use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use forex_domain::{OrderType, Side, Symbol, TimeInForce, Timeframe};
use forex_oms::{OrderPreviewCmd, SubmitOrderCmd};
use forex_protocol::{
    AccountDto, CandleDto, ClosePositionRequest, ExecutionDto, GenericOkResponse, InstrumentDto,
    ModifyOrderRequest, ModifyPositionRequest, OrderDto, OrderPreviewRequest, OrderPreviewResponse,
    PlaceOrderAcceptedResponse, PlaceOrderRequest, PositionDto, QuoteDto, StatementResponse,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use std::str::FromStr;
use std::sync::Arc;

use crate::error::AppError;
use crate::routes::AuthUser;
use crate::state::{
    map_account, map_execution, map_instrument, map_ledger, map_order, map_position, map_quote,
    AppState,
};

fn parse_decimal(field: &str, raw: &str) -> Result<Decimal, AppError> {
    Decimal::from_str(raw.trim()).map_err(|_| {
        AppError::bad_request(
            "INVALID_DECIMAL",
            format!("invalid decimal for {field}: {raw}"),
        )
    })
}

fn parse_opt_decimal(field: &str, raw: Option<&str>) -> Result<Option<Decimal>, AppError> {
    match raw {
        Some(s) if !s.trim().is_empty() => Ok(Some(parse_decimal(field, s)?)),
        _ => Ok(None),
    }
}

fn parse_side(raw: &str) -> Result<Side, AppError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "buy" => Ok(Side::Buy),
        "sell" => Ok(Side::Sell),
        _ => Err(AppError::bad_request(
            "INVALID_SIDE",
            format!("unsupported side: {raw}"),
        )),
    }
}

fn parse_order_type(raw: &str) -> Result<OrderType, AppError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "market" => Ok(OrderType::Market),
        "limit" => Ok(OrderType::Limit),
        "stop" => Ok(OrderType::Stop),
        "stop_limit" => Ok(OrderType::StopLimit),
        _ => Err(AppError::bad_request(
            "INVALID_ORDER_TYPE",
            format!("unsupported order type: {raw}"),
        )),
    }
}

fn parse_tif(raw: Option<&str>) -> Result<TimeInForce, AppError> {
    match raw.unwrap_or("GTC").trim().to_ascii_uppercase().as_str() {
        "GTC" => Ok(TimeInForce::Gtc),
        "IOC" => Ok(TimeInForce::Ioc),
        "FOK" => Ok(TimeInForce::Fok),
        "DAY" => Ok(TimeInForce::Day),
        other => Err(AppError::bad_request(
            "INVALID_TIF",
            format!("unsupported time_in_force: {other}"),
        )),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/instruments",
    responses((status = 200, body = Vec<InstrumentDto>))
)]
pub async fn list_instruments(
    State(state): State<Arc<AppState>>,
    _auth: AuthUser,
) -> Json<Vec<InstrumentDto>> {
    let list = state
        .oms
        .aggregator
        .list_instruments()
        .await
        .iter()
        .map(map_instrument)
        .collect();
    Json(list)
}

#[utoipa::path(
    get,
    path = "/api/v1/quotes",
    responses((status = 200, body = Vec<QuoteDto>))
)]
pub async fn list_quotes(
    State(state): State<Arc<AppState>>,
    _auth: AuthUser,
) -> Json<Vec<QuoteDto>> {
    let list = state
        .oms
        .aggregator
        .list_quotes()
        .await
        .iter()
        .map(|(q, stale)| map_quote(q, *stale))
        .collect();
    Json(list)
}

#[derive(Debug, Deserialize)]
pub struct CandlesQuery {
    pub symbol: String,
    pub timeframe: Option<String>,
    pub limit: Option<usize>,
}

#[utoipa::path(
    get,
    path = "/api/v1/candles",
    params(
        ("symbol" = String, Query, description = "Instrument symbol e.g. EURUSD"),
        ("timeframe" = Option<String>, Query, description = "M1, M5, M15, M30, H1, H4, D1"),
        ("limit" = Option<usize>, Query, description = "Max candles (default 200)")
    ),
    responses((status = 200, body = Vec<CandleDto>))
)]
pub async fn list_candles(
    State(state): State<Arc<AppState>>,
    _auth: AuthUser,
    Query(q): Query<CandlesQuery>,
) -> Result<Json<Vec<CandleDto>>, AppError> {
    let symbol = Symbol::new(&q.symbol)
        .map_err(|e| AppError::bad_request("INVALID_SYMBOL", e.to_string()))?;
    let tf = Timeframe::from_str_code(q.timeframe.as_deref().unwrap_or("M5"))
        .ok_or_else(|| AppError::bad_request("INVALID_TIMEFRAME", "supported: M1..D1"))?;
    let limit = q.limit.unwrap_or(200).clamp(10, 1000);

    let candles = state
        .oms
        .aggregator
        .get_candles(symbol.as_str(), tf, limit)
        .await
        .into_iter()
        .map(|c| CandleDto {
            time: c.open_time.timestamp(),
            open_time: c.open_time,
            open: c.open.to_string(),
            high: c.high.to_string(),
            low: c.low.to_string(),
            close: c.close.to_string(),
            volume: c.volume.to_string(),
        })
        .collect();
    Ok(Json(candles))
}

#[utoipa::path(
    post,
    path = "/api/v1/orders/preview",
    request_body = OrderPreviewRequest,
    responses((status = 200, body = OrderPreviewResponse))
)]
pub async fn preview_order(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Json(req): Json<OrderPreviewRequest>,
) -> Result<Json<OrderPreviewResponse>, AppError> {
    let symbol = Symbol::new(&req.symbol)
        .map_err(|e| AppError::bad_request("INVALID_SYMBOL", e.to_string()))?;
    let side = parse_side(&req.side)?;
    let order_type = parse_order_type(&req.order_type)?;
    let volume = parse_decimal("volume", &req.volume)?;
    let limit_price = parse_opt_decimal("limit_price", req.limit_price.as_deref())?;
    let stop_price = parse_opt_decimal("stop_price", req.stop_price.as_deref())?;

    let prev = state
        .oms
        .preview_order(OrderPreviewCmd {
            account_id: &claims.account_id,
            symbol: &symbol,
            side,
            order_type,
            volume,
            limit_price,
            stop_price,
        })
        .await?;

    Ok(Json(OrderPreviewResponse {
        symbol: symbol.to_string(),
        estimated_price: prev.estimated_price.to_string(),
        required_margin: prev.required_margin.to_string(),
        free_margin_after: prev.free_margin_after.to_string(),
        pip_value: prev.pip_value.to_string(),
        estimated_commission: prev.estimated_commission.to_string(),
        sufficient_margin: prev.sufficient_margin,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/orders",
    request_body = PlaceOrderRequest,
    responses((status = 202, body = PlaceOrderAcceptedResponse))
)]
pub async fn place_order(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    headers: HeaderMap,
    Json(req): Json<PlaceOrderRequest>,
) -> Result<(StatusCode, Json<PlaceOrderAcceptedResponse>), AppError> {
    let idempotency_key = headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::bad_request(
                "MISSING_IDEMPOTENCY_KEY",
                "Idempotency-Key header is mandatory for order placement",
            )
        })?
        .to_string();

    let symbol = Symbol::new(&req.symbol)
        .map_err(|e| AppError::bad_request("INVALID_SYMBOL", e.to_string()))?;
    let side = parse_side(&req.side)?;
    let order_type = parse_order_type(&req.order_type)?;
    let time_in_force = parse_tif(req.time_in_force.as_deref())?;
    let volume = parse_decimal("volume", &req.volume)?;
    let limit_price = parse_opt_decimal("limit_price", req.limit_price.as_deref())?;
    let stop_price = parse_opt_decimal("stop_price", req.stop_price.as_deref())?;
    let stop_loss = parse_opt_decimal("stop_loss", req.stop_loss.as_deref())?;
    let take_profit = parse_opt_decimal("take_profit", req.take_profit.as_deref())?;

    let order = state
        .oms
        .submit_order(SubmitOrderCmd {
            account_id: claims.account_id.clone(),
            user_id: claims.sub.clone(),
            idempotency_key,
            symbol,
            side,
            order_type,
            time_in_force,
            volume,
            limit_price,
            stop_price,
            max_slippage_points: req.max_slippage_points,
            stop_loss,
            take_profit,
        })
        .await?;

    state.metrics.orders_submitted.inc();
    state
        .oms
        .append_audit(
            &claims.sub,
            &claims.role,
            "ORDER_SUBMIT",
            "order",
            &order.order_id,
            format!(
                "{{\"symbol\":\"{}\",\"side\":\"{}\"}}",
                order.symbol, order.side
            ),
        )
        .await;

    Ok((
        StatusCode::ACCEPTED,
        Json(PlaceOrderAcceptedResponse {
            order_id: order.order_id,
            status: order.status.to_string(),
        }),
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/orders",
    responses((status = 200, body = Vec<OrderDto>))
)]
pub async fn list_orders(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Json<Vec<OrderDto>> {
    let orders = state
        .oms
        .list_orders(&claims.account_id)
        .await
        .iter()
        .map(map_order)
        .collect();
    Json(orders)
}

#[utoipa::path(
    get,
    path = "/api/v1/orders/{id}",
    params(("id" = String, Path, description = "Order ID")),
    responses((status = 200, body = OrderDto))
)]
pub async fn get_order(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(id): Path<String>,
) -> Result<Json<OrderDto>, AppError> {
    let ord = state
        .oms
        .orders
        .read()
        .await
        .get(&id)
        .cloned()
        .ok_or_else(|| AppError::not_found(format!("order {id} not found")))?;
    if ord.account_id != claims.account_id && claims.role != "admin" {
        return Err(AppError::not_found(format!("order {id} not found")));
    }
    Ok(Json(map_order(&ord)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/orders/{id}",
    params(("id" = String, Path, description = "Order ID")),
    request_body = ModifyOrderRequest,
    responses((status = 200, body = OrderDto))
)]
pub async fn modify_order(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ModifyOrderRequest>,
) -> Result<Json<OrderDto>, AppError> {
    let limit_price = parse_opt_decimal("limit_price", req.limit_price.as_deref())?;
    let stop_price = parse_opt_decimal("stop_price", req.stop_price.as_deref())?;
    let stop_loss = parse_opt_decimal("stop_loss", req.stop_loss.as_deref())?;
    let take_profit = parse_opt_decimal("take_profit", req.take_profit.as_deref())?;

    let updated = state
        .oms
        .modify_order(
            &claims.account_id,
            &id,
            limit_price,
            stop_price,
            stop_loss,
            take_profit,
        )
        .await?;
    Ok(Json(map_order(&updated)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/orders/{id}",
    params(("id" = String, Path, description = "Order ID")),
    responses((status = 200, body = OrderDto))
)]
pub async fn cancel_order(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(id): Path<String>,
) -> Result<Json<OrderDto>, AppError> {
    let cancelled = state.oms.cancel_order(&claims.account_id, &id).await?;
    Ok(Json(map_order(&cancelled)))
}

#[utoipa::path(
    get,
    path = "/api/v1/positions",
    responses((status = 200, body = Vec<PositionDto>))
)]
pub async fn list_positions(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Json<Vec<PositionDto>> {
    let pos = state
        .oms
        .list_positions(&claims.account_id)
        .await
        .iter()
        .map(map_position)
        .collect();
    Json(pos)
}

#[utoipa::path(
    patch,
    path = "/api/v1/positions/{id}",
    params(("id" = String, Path, description = "Position ID")),
    request_body = ModifyPositionRequest,
    responses((status = 200, body = PositionDto))
)]
pub async fn modify_position(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ModifyPositionRequest>,
) -> Result<Json<PositionDto>, AppError> {
    let sl = parse_opt_decimal("stop_loss", req.stop_loss.as_deref())?;
    let tp = parse_opt_decimal("take_profit", req.take_profit.as_deref())?;
    let updated = state
        .oms
        .modify_position(&claims.account_id, &id, sl, tp)
        .await?;
    Ok(Json(map_position(&updated)))
}

#[utoipa::path(
    post,
    path = "/api/v1/positions/{id}/close",
    params(("id" = String, Path, description = "Position ID")),
    request_body = ClosePositionRequest,
    responses((status = 200, body = GenericOkResponse))
)]
pub async fn close_position(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ClosePositionRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    let vol = parse_opt_decimal("volume", req.volume.as_deref())?;
    let realized = state
        .oms
        .close_position(&claims.account_id, &id, vol, "manual close")
        .await?;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some(format!("closed with realized PnL {realized} USD")),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/positions/close-all",
    responses((status = 200, body = GenericOkResponse))
)]
pub async fn close_all_positions(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<GenericOkResponse>, AppError> {
    let closed_count = state.oms.close_all_positions(&claims.account_id).await?;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some(format!("closed {closed_count} position(s)")),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/account",
    responses((status = 200, body = AccountDto))
)]
pub async fn get_account(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<AccountDto>, AppError> {
    let acc = state
        .oms
        .accounts
        .read()
        .await
        .get(&claims.account_id)
        .cloned()
        .ok_or_else(|| AppError::not_found("account not found"))?;
    let kill_switch = state.oms.risk_policy.read().await.kill_switch_active;
    Ok(Json(map_account(&acc, kill_switch)))
}

#[utoipa::path(
    get,
    path = "/api/v1/history",
    responses((status = 200, body = Vec<ExecutionDto>))
)]
pub async fn get_history(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Json<Vec<ExecutionDto>> {
    let execs = state
        .oms
        .list_executions(&claims.account_id)
        .await
        .iter()
        .map(map_execution)
        .collect();
    Json(execs)
}

#[derive(Debug, Deserialize)]
pub struct StatementQuery {
    pub format: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/statements",
    params(("format" = Option<String>, Query, description = "json (default) or csv")),
    responses((status = 200, body = StatementResponse))
)]
pub async fn get_statements(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Query(q): Query<StatementQuery>,
) -> Result<Response, AppError> {
    let acc = state
        .oms
        .accounts
        .read()
        .await
        .get(&claims.account_id)
        .cloned()
        .ok_or_else(|| AppError::not_found("account not found"))?;
    let kill_switch = state.oms.risk_policy.read().await.kill_switch_active;
    let executions: Vec<ExecutionDto> = state
        .oms
        .list_executions(&claims.account_id)
        .await
        .iter()
        .map(map_execution)
        .collect();
    let ledger: Vec<_> = state
        .oms
        .list_ledger(&claims.account_id)
        .await
        .iter()
        .map(map_ledger)
        .collect();

    if q.format.as_deref() == Some("csv") {
        let mut csv = String::from(
            "seq,entry_id,type,amount_usd,balance_after_usd,reference_id,description,created_at\n",
        );
        for l in &ledger {
            csv.push_str(&format!(
                "{},{},{},{},{},{},\"{}\",{}\n",
                l.seq,
                l.entry_id,
                l.entry_type,
                l.amount,
                l.balance_after,
                l.reference_id,
                l.description.replace('"', "\"\""),
                l.created_at.to_rfc3339()
            ));
        }
        return Ok((
            StatusCode::OK,
            [
                (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"forex-statement.csv\"",
                ),
            ],
            csv,
        )
            .into_response());
    }

    Ok(Json(StatementResponse {
        account: map_account(&acc, kill_switch),
        generated_at: Utc::now(),
        executions,
        ledger,
    })
    .into_response())
}
