mod auth;
mod config;
mod db;
mod error;
mod openapi;
mod rate_limit;
mod routes;
mod state;
mod ws;

use axum::http::Method;
use axum::middleware;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use forex_aggregator::{AggregatorConfig, QuoteAggregator};
use forex_lp_core::{LiquidityProvider, LpEvent};
use forex_lp_fix::FixBridgeLp;
use forex_lp_sim::{SimulatorConfig, SimulatorLp};
use forex_oms::{OmsEvent, OrderManagementSystem};
use forex_risk::RiskPolicy;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;

use crate::config::ServerConfig;
use crate::openapi::ApiDoc;
use crate::state::{
    default_instruments, map_account, map_order, map_position, map_quote, AppState, Metrics,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "forex_server=info,forex_oms=info,tower_http=info".into()),
        )
        .init();

    let cfg = ServerConfig::from_env();
    tracing::info!(
        host = %cfg.host,
        port = cfg.port,
        demo_mode_enforced = cfg.demo_mode_enforced,
        "Starting Diin Forex Trading Server"
    );

    let pg_pool = db::init_postgres_if_configured(cfg.database_url.as_deref()).await;

    let instruments = default_instruments();
    let symbols: Vec<_> = instruments.iter().map(|i| i.symbol.clone()).collect();
    let aggregator = Arc::new(QuoteAggregator::new(
        instruments,
        AggregatorConfig {
            stale_quote_ms: cfg.stale_quote_ms,
            ..Default::default()
        },
    ));

    // Dual LP Setup: Primary Simulator LP + Secondary FIX 4.4 Bridge LP
    let lp_sim = Arc::new(SimulatorLp::new(SimulatorConfig {
        lp_id: "LP-SIM-A".into(),
        tick_interval_ms: 250,
        fill_delay_ms: 15,
        ..Default::default()
    }));
    let lp_fix = Arc::new(FixBridgeLp::new("LP-FIX-B", "DIIN_OMS", "LP_FIX_B"));

    lp_sim.connect().await?;
    lp_fix.connect().await?;
    lp_sim.subscribe(&symbols).await?;
    lp_fix.subscribe(&symbols).await?;

    aggregator
        .register_lp(lp_sim.clone(), "SIM_NATIVE", 8, 1)
        .await;
    aggregator
        .register_lp(lp_fix.clone(), "FIX_4_4", 14, 2)
        .await;

    let risk_policy = RiskPolicy {
        demo_mode_enforced: cfg.demo_mode_enforced,
        stale_quote_ms: cfg.stale_quote_ms,
        ..Default::default()
    };
    let oms = Arc::new(OrderManagementSystem::new(
        Arc::clone(&aggregator),
        risk_policy,
    ));

    let (ws_tx, _) = broadcast::channel(4096);
    let state = Arc::new(AppState {
        config: cfg.clone(),
        oms: Arc::clone(&oms),
        users: Arc::new(RwLock::new(std::collections::HashMap::new())),
        sessions: Arc::new(RwLock::new(std::collections::HashMap::new())),
        two_fa_challenges: Arc::new(RwLock::new(std::collections::HashMap::new())),
        ws_seq: Arc::new(AtomicU64::new(1)),
        ws_history: Arc::new(RwLock::new(VecDeque::with_capacity(2000))),
        ws_tx,
        metrics: Arc::new(Metrics::new()),
    });

    state.seed_demo_data().await;
    let _ = db::load_durable_state(&oms, pg_pool.as_ref()).await;

    // Periodic durable checkpoint to PostgreSQL (if configured) + local atomic snapshot
    {
        let oms_ckpt = Arc::clone(&oms);
        let state_ckpt = Arc::clone(&state);
        let agg_ckpt = Arc::clone(&aggregator);
        let pg_pool_ckpt = pg_pool.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let instruments = agg_ckpt.list_instruments().await;
                db::save_durable_state(
                    &oms_ckpt,
                    &state_ckpt.users,
                    &instruments,
                    pg_pool_ckpt.as_ref(),
                )
                .await;
            }
        });
    }

    // Forward LP events into OMS and publish aggregated ticks to WebSocket
    for lp in [
        lp_sim.clone() as Arc<dyn LiquidityProvider>,
        lp_fix.clone() as Arc<dyn LiquidityProvider>,
    ] {
        let mut rx = lp.events();
        let oms_ref = Arc::clone(&oms);
        let state_ref = Arc::clone(&state);
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(evt) => {
                        let maybe_symbol = match &evt {
                            LpEvent::Quote(q) => Some(q.symbol.as_str().to_string()),
                            _ => None,
                        };
                        oms_ref.handle_lp_event(evt).await;
                        if let Some(sym) = maybe_symbol {
                            if let Some((agg_q, stale)) = oms_ref.aggregator.get_quote(&sym).await {
                                let dto = map_quote(&agg_q, stale);
                                if let Ok(val) = serde_json::to_value(dto) {
                                    state_ref.metrics.quotes_broadcast.inc();
                                    state_ref
                                        .publish_ws_event("quote.tick", None, Some(sym), val)
                                        .await;
                                }
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!(skipped = n, "LP event receiver lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    // Forward OMS domain events (orders, positions, accounts, alerts) to WebSocket
    {
        let mut oms_rx = oms.subscribe_events();
        let state_ref = Arc::clone(&state);
        tokio::spawn(async move {
            loop {
                match oms_rx.recv().await {
                    Ok(OmsEvent::OrderUpdated(ord)) => {
                        let acc = ord.account_id.clone();
                        if let Ok(val) = serde_json::to_value(map_order(&ord)) {
                            state_ref
                                .publish_ws_event("order.updated", Some(acc), None, val)
                                .await;
                        }
                    }
                    Ok(OmsEvent::PositionUpdated {
                        account_id,
                        position,
                        closed,
                    }) => {
                        if let Ok(mut val) = serde_json::to_value(map_position(&position)) {
                            if let Some(obj) = val.as_object_mut() {
                                obj.insert("closed".into(), serde_json::Value::Bool(closed));
                            }
                            state_ref
                                .publish_ws_event("position.updated", Some(account_id), None, val)
                                .await;
                        }
                    }
                    Ok(OmsEvent::AccountUpdated(acc)) => {
                        let acc_id = acc.account_id.clone();
                        let kill = state_ref.oms.risk_policy.read().await.kill_switch_active;
                        if let Ok(val) = serde_json::to_value(map_account(&acc, kill)) {
                            state_ref
                                .publish_ws_event("account.updated", Some(acc_id), None, val)
                                .await;
                        }
                    }
                    Ok(OmsEvent::Alert {
                        account_id,
                        severity,
                        code,
                        message,
                    }) => {
                        state_ref
                            .publish_ws_event(
                                "alert.created",
                                Some(account_id),
                                None,
                                serde_json::json!({
                                    "severity": severity,
                                    "code": code,
                                    "message": message,
                                }),
                            )
                            .await;
                    }
                    Ok(OmsEvent::RawFix(_)) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers(Any);

    let api_v1 = Router::new()
        // Auth & Profile & Sessions
        .route("/auth/login", post(routes::auth_routes::login))
        .route("/auth/2fa", post(routes::auth_routes::verify_2fa))
        .route("/auth/2fa/enroll", post(routes::auth_routes::enroll_2fa))
        .route("/auth/2fa/confirm", post(routes::auth_routes::confirm_2fa))
        .route("/auth/refresh", post(routes::auth_routes::refresh_token))
        .route("/auth/logout", post(routes::auth_routes::logout))
        .route("/me", get(routes::auth_routes::get_me))
        .route("/sessions", get(routes::auth_routes::list_sessions))
        .route("/sessions/:id", delete(routes::auth_routes::revoke_session))
        .route(
            "/devices/push-token",
            post(routes::auth_routes::register_push_token),
        )
        // Market Data
        .route(
            "/instruments",
            get(routes::trading_routes::list_instruments),
        )
        .route("/quotes", get(routes::trading_routes::list_quotes))
        .route("/candles", get(routes::trading_routes::list_candles))
        // Orders & Positions & Account
        .route(
            "/orders/preview",
            post(routes::trading_routes::preview_order),
        )
        .route(
            "/orders",
            post(routes::trading_routes::place_order).get(routes::trading_routes::list_orders),
        )
        .route(
            "/orders/:id",
            get(routes::trading_routes::get_order)
                .patch(routes::trading_routes::modify_order)
                .delete(routes::trading_routes::cancel_order),
        )
        .route("/positions", get(routes::trading_routes::list_positions))
        .route(
            "/positions/close-all",
            post(routes::trading_routes::close_all_positions),
        )
        .route(
            "/positions/:id",
            patch(routes::trading_routes::modify_position),
        )
        .route(
            "/positions/:id/close",
            post(routes::trading_routes::close_position),
        )
        .route("/account", get(routes::trading_routes::get_account))
        .route("/history", get(routes::trading_routes::get_history))
        .route("/statements", get(routes::trading_routes::get_statements))
        // WebSocket & OpenAPI
        .route("/ws", get(ws::ws_handler))
        .route("/openapi.json", get(|| async { Json(ApiDoc::openapi()) }))
        // Admin panel routes
        .route("/admin/users", get(routes::admin_routes::list_users))
        .route("/admin/users/:id", patch(routes::admin_routes::update_user))
        .route(
            "/admin/instruments/:symbol",
            patch(routes::admin_routes::update_instrument),
        )
        .route(
            "/admin/risk",
            get(routes::admin_routes::get_risk_limits)
                .patch(routes::admin_routes::update_risk_limits),
        )
        .route(
            "/admin/kill-switch",
            post(routes::admin_routes::toggle_kill_switch),
        )
        .route("/admin/lps", get(routes::admin_routes::list_lps))
        .route(
            "/admin/lps/:id/toggle",
            post(routes::admin_routes::toggle_lp),
        )
        .route("/admin/exposure", get(routes::admin_routes::get_exposure))
        .route(
            "/admin/audit-log",
            get(routes::admin_routes::list_audit_log),
        )
        .route(
            "/admin/reconciliation",
            get(routes::admin_routes::get_reconciliation),
        )
        .route(
            "/admin/fix-messages",
            get(routes::admin_routes::list_fix_messages),
        )
        .route(
            "/admin/routing",
            get(routes::admin_routes::get_routing_matrix),
        );

    let limiter = rate_limit::RateLimiter::new(30, 15);

    let oms_shutdown = Arc::clone(&oms);
    let state_shutdown = Arc::clone(&state);
    let agg_shutdown = Arc::clone(&aggregator);
    let pg_pool_shutdown = pg_pool.clone();

    let app = Router::new()
        .nest("/api/v1", api_v1)
        .route(
            "/healthz",
            get(|| async { Json(serde_json::json!({ "status": "ok", "mode": "demo" })) }),
        )
        .route(
            "/metrics",
            get(
                |axum::extract::State(st): axum::extract::State<Arc<AppState>>| async move {
                    st.metrics.render()
                },
            ),
        )
        .layer(middleware::from_fn_with_state(
            limiter,
            rate_limit::rate_limit_middleware,
        ))
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .with_state(state);

    let addr: SocketAddr = format!("{}:{}", cfg.host, cfg.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "Axum API server listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("Shutdown signal received; flushing durable database state");
        })
        .await?;

    let instruments = agg_shutdown.list_instruments().await;
    db::save_durable_state(
        &oms_shutdown,
        &state_shutdown.users,
        &instruments,
        pg_pool_shutdown.as_ref(),
    )
    .await;
    Ok(())
}
