#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use forex_protocol::{QuoteDto, WsEnvelope};
use futures_util::StreamExt;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::ipc::Channel;
use tokio::sync::Mutex;
use tokio_tungstenite::connect_async;

const KEYRING_SERVICE: &str = "dev.diin.forex.terminal";

#[derive(Clone, Serialize)]
#[serde(tag = "kind", content = "payload")]
pub enum StreamBatchEvent {
    QuotesBatch(Vec<QuoteDto>),
    WsMessage(serde_json::Value),
    Status { connected: bool, message: String },
}

struct CoreBridgeState {
    stream_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

#[tauri::command]
async fn store_refresh_token(account_key: String, refresh_token: String) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &account_key)
        .map_err(|e| format!("keyring init error: {e}"))?;
    entry
        .set_password(&refresh_token)
        .map_err(|e| format!("keyring store error: {e}"))
}

#[tauri::command]
async fn load_refresh_token(account_key: String) -> Result<Option<String>, String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &account_key)
        .map_err(|e| format!("keyring init error: {e}"))?;
    match entry.get_password() {
        Ok(tok) => Ok(Some(tok)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("keyring read error: {e}")),
    }
}

#[tauri::command]
async fn clear_refresh_token(account_key: String) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &account_key)
        .map_err(|e| format!("keyring init error: {e}"))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("keyring delete error: {e}")),
    }
}

/// Connects to the public `/api/v1/ws` WebSocket using the bearer access token,
/// buffers incoming quotes, and flushes batched ticks over the Tauri Channel every 50 ms.
#[tauri::command]
async fn start_market_stream(
    state: tauri::State<'_, Arc<CoreBridgeState>>,
    ws_base_url: String,
    access_token: String,
    symbols: Vec<String>,
    on_event: Channel<StreamBatchEvent>,
) -> Result<(), String> {
    let mut task_guard = state.stream_task.lock().await;
    if let Some(prev) = task_guard.take() {
        prev.abort();
    }

    let symbols_param = symbols.join(",");
    let url = format!(
        "{}/api/v1/ws?token={}&symbols={}&rate_ms=50",
        ws_base_url.trim_end_matches('/'),
        access_token,
        symbols_param
    );

    let handle = tokio::spawn(async move {
        let Ok((ws_stream, _)) = connect_async(&url).await else {
            let _ = on_event.send(StreamBatchEvent::Status {
                connected: false,
                message: "WebSocket connection failed".into(),
            });
            return;
        };

        let _ = on_event.send(StreamBatchEvent::Status {
            connected: true,
            message: "Connected via Tauri core channel (50ms batch)".into(),
        });

        let (_, mut read) = ws_stream.split();
        let mut quote_batch: HashMap<String, QuoteDto> = HashMap::new();
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(50));

        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if !quote_batch.is_empty() {
                        let batch: Vec<QuoteDto> = quote_batch.drain().map(|(_, v)| v).collect();
                        let _ = on_event.send(StreamBatchEvent::QuotesBatch(batch));
                    }
                }
                msg = read.next() => {
                    let Some(Ok(frame)) = msg else {
                        let _ = on_event.send(StreamBatchEvent::Status {
                            connected: false,
                            message: "WebSocket disconnected".into(),
                        });
                        break;
                    };
                    if let tokio_tungstenite::tungstenite::Message::Text(txt) = frame {
                        if let Ok(env) = serde_json::from_str::<WsEnvelope<serde_json::Value>>(&txt) {
                            if env.msg_type == "quote.tick" {
                                if let Ok(q) = serde_json::from_value::<QuoteDto>(env.data) {
                                    quote_batch.insert(q.symbol.clone(), q);
                                    continue;
                                }
                            }
                            let _ = on_event.send(StreamBatchEvent::WsMessage(serde_json::json!({
                                "type": env.msg_type,
                                "seq": env.seq,
                                "ts": env.ts,
                                "data": env.data,
                            })));
                        }
                    }
                }
            }
        }
    });

    *task_guard = Some(handle);
    Ok(())
}

#[tauri::command]
async fn stop_market_stream(state: tauri::State<'_, Arc<CoreBridgeState>>) -> Result<(), String> {
    if let Some(prev) = state.stream_task.lock().await.take() {
        prev.abort();
    }
    Ok(())
}

fn main() {
    let bridge = Arc::new(CoreBridgeState {
        stream_task: Mutex::new(None),
    });

    let _ = tauri::Builder::default()
        .manage(bridge)
        .invoke_handler(tauri::generate_handler![
            store_refresh_token,
            load_refresh_token,
            clear_refresh_token,
            start_market_stream,
            stop_market_stream,
        ])
        .run(tauri::generate_context!());
}
