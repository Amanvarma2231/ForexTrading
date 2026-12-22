use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::response::IntoResponse;
use chrono::Utc;
use forex_protocol::WsClientCommand;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

use crate::auth::verify_access_token;
use crate::error::AppError;
use crate::state::{map_account, map_order, map_position, map_quote, AppState};

#[derive(Debug, Deserialize)]
pub struct WsQuery {
    pub token: String,
    pub last_seq: Option<u64>,
    pub symbols: Option<String>,
    pub rate_ms: Option<u64>,
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(query): Query<WsQuery>,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let claims = verify_access_token(&query.token, &state.config.jwt_secret)
        .map_err(|_| AppError::unauthorized("invalid or expired WebSocket access token"))?;

    let is_revoked = state
        .sessions
        .read()
        .await
        .get(&claims.sid)
        .map(|s| s.revoked)
        .unwrap_or(true);
    if is_revoked {
        return Err(AppError::unauthorized("session revoked"));
    }

    state.metrics.ws_connections.inc();
    Ok(ws.on_upgrade(move |socket| handle_socket(socket, state, claims.account_id, query)))
}

async fn handle_socket(
    socket: WebSocket,
    state: Arc<AppState>,
    account_id: String,
    query: WsQuery,
) {
    let (mut sender, mut receiver) = socket.split();

    let initial_symbols: HashSet<String> = query
        .symbols
        .as_deref()
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_ascii_uppercase())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let sub_symbols = Arc::new(RwLock::new(initial_symbols));
    let max_rate_ms = Arc::new(RwLock::new(query.rate_ms.unwrap_or(100).max(25)));
    let mut rx = state.ws_tx.subscribe();

    // Replay missed events if last_seq is still inside history window; otherwise send fresh snapshot
    let mut replayed = false;
    if let Some(last_seq) = query.last_seq {
        let hist = state.ws_history.read().await;
        if let Some(oldest) = hist.front() {
            if last_seq >= oldest.seq.saturating_sub(1) {
                for item in hist.iter() {
                    if item.seq > last_seq
                        && item
                            .account_id
                            .as_deref()
                            .map(|a| a == account_id || a == "*")
                            .unwrap_or(true)
                        && sender
                            .send(Message::Text(item.json_payload.clone()))
                            .await
                            .is_err()
                    {
                        return;
                    }
                }
                replayed = true;
            }
        }
    }

    if !replayed {
        let snapshot_msg = build_snapshot_json(&state, &account_id).await;
        if sender.send(Message::Text(snapshot_msg)).await.is_err() {
            return;
        }
    }

    let sub_clone = Arc::clone(&sub_symbols);
    let rate_clone = Arc::clone(&max_rate_ms);
    let (pong_tx, mut pong_rx) = tokio::sync::mpsc::channel::<String>(32);

    // Reader task: process subscribe & ping commands from client
    let read_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if let Message::Text(txt) = msg {
                if let Ok(cmd) = serde_json::from_str::<WsClientCommand>(&txt) {
                    match cmd {
                        WsClientCommand::Subscribe {
                            symbols,
                            max_rate_ms,
                            ..
                        } => {
                            let set: HashSet<String> = symbols
                                .into_iter()
                                .map(|s| s.trim().to_ascii_uppercase())
                                .filter(|s| !s.is_empty())
                                .collect();
                            *sub_clone.write().await = set;
                            if let Some(r) = max_rate_ms {
                                *rate_clone.write().await = r.max(25);
                            }
                        }
                        WsClientCommand::Ping { .. } => {
                            let pong = serde_json::json!({
                                "type": "pong",
                                "seq": 0,
                                "ts": Utc::now(),
                                "data": { "server_ts": Utc::now() }
                            })
                            .to_string();
                            let _ = pong_tx.send(pong).await;
                        }
                    }
                }
            } else if matches!(msg, Message::Close(_)) {
                break;
            }
        }
    });

    let mut last_quote_sent: HashMap<String, Instant> = HashMap::new();

    loop {
        tokio::select! {
            Some(pong) = pong_rx.recv() => {
                if sender.send(Message::Text(pong)).await.is_err() {
                    break;
                }
            }
            res = rx.recv() => {
                let Ok(evt) = res else {
                    break;
                };
                if let Some(target_acc) = &evt.account_id {
                    if target_acc != &account_id && target_acc != "*" {
                        continue;
                    }
                }
                if evt.msg_type == "quote.tick" {
                    if let Some(sym) = &evt.symbol {
                        let subs = sub_symbols.read().await;
                        if !subs.is_empty() && !subs.contains(sym) {
                            continue;
                        }
                        drop(subs);

                        let rate = *max_rate_ms.read().await;
                        if let Some(prev) = last_quote_sent.get(sym) {
                            if prev.elapsed().as_millis() < u128::from(rate) {
                                continue;
                            }
                        }
                        last_quote_sent.insert(sym.clone(), Instant::now());
                    }
                }
                if sender.send(Message::Text(evt.json_payload)).await.is_err() {
                    break;
                }
            }
        }
    }

    read_task.abort();
}

async fn build_snapshot_json(state: &AppState, account_id: &str) -> String {
    let seq = state.ws_seq.fetch_add(1, Ordering::SeqCst);
    let quotes: Vec<_> = state
        .oms
        .aggregator
        .list_quotes()
        .await
        .into_iter()
        .map(|(q, stale)| map_quote(&q, stale))
        .collect();
    let orders: Vec<_> = state
        .oms
        .list_orders(account_id)
        .await
        .iter()
        .map(map_order)
        .collect();
    let positions: Vec<_> = state
        .oms
        .list_positions(account_id)
        .await
        .iter()
        .map(map_position)
        .collect();
    let kill_switch = state.oms.risk_policy.read().await.kill_switch_active;
    let account = state
        .oms
        .accounts
        .read()
        .await
        .get(account_id)
        .map(|a| map_account(a, kill_switch));

    serde_json::json!({
        "type": "snapshot",
        "seq": seq,
        "ts": Utc::now(),
        "data": {
            "quotes": quotes,
            "orders": orders,
            "positions": positions,
            "account": account,
        }
    })
    .to_string()
}
