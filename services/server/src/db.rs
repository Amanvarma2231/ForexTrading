use forex_domain::Instrument;
use forex_oms::{OmsSnapshot, OrderManagementSystem};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::RwLock;

static LAST_DISK_HASH: AtomicU64 = AtomicU64::new(0);
static LAST_PG_HASH: AtomicU64 = AtomicU64::new(0);

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash.max(1)
}

use crate::auth::UserRecord;

fn snapshot_path() -> PathBuf {
    std::env::var("OMS_SNAPSHOT_PATH")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data/oms_snapshot.json"))
}

pub async fn init_postgres_if_configured(database_url: Option<&str>) -> Option<PgPool> {
    let url = database_url?;
    if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
        let p = snapshot_path();
        tracing::info!(
            path = %p.display(),
            "DATABASE_URL is not PostgreSQL; using durable local OMS snapshot store"
        );
        return None;
    }

    match PgPoolOptions::new().max_connections(16).connect(url).await {
        Ok(pool) => {
            if let Err(err) = sqlx::migrate!("./migrations").run(&pool).await {
                tracing::error!(error = %err, "Failed to run PostgreSQL migrations");
            } else {
                tracing::info!("PostgreSQL connected and migrations applied");
            }
            Some(pool)
        }
        Err(err) => {
            let p = snapshot_path();
            tracing::warn!(
                error = %err,
                fallback_path = %p.display(),
                "Could not connect to PostgreSQL; falling back to local OMS snapshot store"
            );
            None
        }
    }
}

pub async fn load_durable_state(oms: &OrderManagementSystem, pg_pool: Option<&PgPool>) -> bool {
    if let Some(pool) = pg_pool {
        match sqlx::query(
            "SELECT payload::text AS payload_text FROM oms_durable_state WHERE state_id = 'primary'",
        )
        .fetch_optional(pool)
        .await
        {
            Ok(Some(row)) => match row.try_get::<String, _>("payload_text") {
                Ok(raw) => match serde_json::from_str::<OmsSnapshot>(&raw) {
                    Ok(snap) => {
                        let order_count = snap.orders.len();
                        oms.restore_snapshot(snap).await;
                        tracing::info!(
                            orders = order_count,
                            "Restored permanent OMS state from PostgreSQL"
                        );
                        return true;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed to parse PostgreSQL OMS snapshot");
                    }
                },
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to decode PostgreSQL OMS payload column");
                }
            },
            Ok(None) => {
                tracing::info!("No existing primary OMS state in PostgreSQL yet; checking local seed");
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to query PostgreSQL oms_durable_state");
            }
        }
    }

    let path = snapshot_path();
    if !path.exists() {
        return false;
    }
    match tokio::fs::read_to_string(&path).await {
        Ok(raw) => match serde_json::from_str::<OmsSnapshot>(&raw) {
            Ok(snap) => {
                let order_count = snap.orders.len();
                oms.restore_snapshot(snap).await;
                tracing::info!(
                    orders = order_count,
                    path = %path.display(),
                    "Restored OMS state from durable local snapshot"
                );
                true
            }
            Err(err) => {
                tracing::warn!(error = %err, "Ignoring corrupted local OMS snapshot");
                false
            }
        },
        Err(err) => {
            tracing::warn!(error = %err, "Failed to read local OMS snapshot");
            false
        }
    }
}

pub async fn save_durable_state(
    oms: &OrderManagementSystem,
    users: &RwLock<HashMap<String, UserRecord>>,
    instruments: &[Instrument],
    pg_pool: Option<&PgPool>,
) {
    let snap = oms.export_snapshot().await;
    let Ok(json) = serde_json::to_string_pretty(&snap) else {
        return;
    };
    let hash = fnv1a_64(json.as_bytes());

    if LAST_DISK_HASH.load(Ordering::Relaxed) != hash {
        let path = snapshot_path();
        if let Some(parent) = path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let tmp_path = path.with_extension("json.tmp");
        if tokio::fs::write(&tmp_path, &json).await.is_ok()
            && tokio::fs::rename(&tmp_path, &path).await.is_ok()
        {
            LAST_DISK_HASH.store(hash, Ordering::Relaxed);
        }
    }

    let Some(pool) = pg_pool else {
        return;
    };
    if LAST_PG_HASH.load(Ordering::Relaxed) == hash {
        return;
    }

    match sync_snapshot_to_postgres(pool, &snap, &json, users, instruments).await {
        Ok(()) => {
            LAST_PG_HASH.store(hash, Ordering::Relaxed);
            tracing::info!(orders = snap.orders.len(), "Synced OMS state to PostgreSQL");
        }
        Err(err) => {
            tracing::warn!(error = %err, "PostgreSQL sync failed; local snapshot preserved");
        }
    }
}

async fn sync_snapshot_to_postgres(
    pool: &PgPool,
    snap: &OmsSnapshot,
    json: &str,
    users: &RwLock<HashMap<String, UserRecord>>,
    instruments: &[Instrument],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO oms_durable_state (state_id, payload, updated_at)
         VALUES ('primary', $1::jsonb, NOW())
         ON CONFLICT (state_id) DO UPDATE SET payload = EXCLUDED.payload, updated_at = NOW()",
    )
    .bind(json)
    .execute(&mut *tx)
    .await?;

    let users_snapshot: Vec<UserRecord> = users.read().await.values().cloned().collect();
    if !users_snapshot.is_empty() {
        let user_ids: Vec<&str> = users_snapshot.iter().map(|u| u.user_id.as_str()).collect();
        let emails: Vec<&str> = users_snapshot.iter().map(|u| u.email.as_str()).collect();
        let full_names: Vec<&str> = users_snapshot
            .iter()
            .map(|u| u.full_name.as_str())
            .collect();
        let pw_hashes: Vec<&str> = users_snapshot
            .iter()
            .map(|u| u.password_hash.as_str())
            .collect();
        let roles: Vec<&str> = users_snapshot.iter().map(|u| u.role.as_str()).collect();
        let groups: Vec<&str> = users_snapshot.iter().map(|u| u.group.as_str()).collect();
        let secrets: Vec<Option<&str>> = users_snapshot
            .iter()
            .map(|u| u.totp_secret_base32.as_deref())
            .collect();
        let two_fa: Vec<bool> = users_snapshot.iter().map(|u| u.two_fa_enabled).collect();
        let statuses: Vec<&str> = users_snapshot.iter().map(|u| u.status.as_str()).collect();

        sqlx::query(
            "INSERT INTO users (user_id, email, full_name, password_hash, role, user_group, totp_secret, two_fa_enabled, status)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::bool[], $9::text[])
             ON CONFLICT (user_id) DO UPDATE SET
                role = EXCLUDED.role,
                user_group = EXCLUDED.user_group,
                totp_secret = EXCLUDED.totp_secret,
                two_fa_enabled = EXCLUDED.two_fa_enabled,
                status = EXCLUDED.status",
        )
        .bind(&user_ids)
        .bind(&emails)
        .bind(&full_names)
        .bind(&pw_hashes)
        .bind(&roles)
        .bind(&groups)
        .bind(&secrets)
        .bind(&two_fa)
        .bind(&statuses)
        .execute(&mut *tx)
        .await?;
    }

    if !instruments.is_empty() {
        let symbols: Vec<&str> = instruments.iter().map(|i| i.symbol.as_str()).collect();
        let descs: Vec<&str> = instruments.iter().map(|i| i.description.as_str()).collect();
        let bases: Vec<&str> = instruments
            .iter()
            .map(|i| i.base_currency.as_str())
            .collect();
        let quotes: Vec<&str> = instruments
            .iter()
            .map(|i| i.quote_currency.as_str())
            .collect();
        let digits: Vec<i32> = instruments
            .iter()
            .map(|i| i32::try_from(i.digits).unwrap_or(5))
            .collect();
        let pips: Vec<_> = instruments.iter().map(|i| i.pip_size).collect();
        let contracts: Vec<_> = instruments.iter().map(|i| i.contract_size).collect();
        let min_lots: Vec<_> = instruments.iter().map(|i| i.min_lot).collect();
        let max_lots: Vec<_> = instruments.iter().map(|i| i.max_lot).collect();
        let lot_steps: Vec<_> = instruments.iter().map(|i| i.lot_step).collect();
        let margin_rates: Vec<_> = instruments.iter().map(|i| i.margin_rate).collect();
        let markups: Vec<_> = instruments.iter().map(|i| i.markup_pips).collect();
        let swap_l: Vec<_> = instruments.iter().map(|i| i.swap_long).collect();
        let swap_s: Vec<_> = instruments.iter().map(|i| i.swap_short).collect();
        let hours: Vec<&str> = instruments
            .iter()
            .map(|i| i.trading_hours.as_str())
            .collect();
        let enabled: Vec<bool> = instruments.iter().map(|i| i.enabled).collect();

        sqlx::query(
            "INSERT INTO instruments (symbol, description, base_currency, quote_currency, digits, pip_size, contract_size, min_lot, max_lot, lot_step, margin_rate, markup_pips, swap_long, swap_short, trading_hours, enabled)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::int4[], $6::numeric[], $7::numeric[], $8::numeric[], $9::numeric[], $10::numeric[], $11::numeric[], $12::numeric[], $13::numeric[], $14::numeric[], $15::text[], $16::bool[])
             ON CONFLICT (symbol) DO UPDATE SET
                min_lot = EXCLUDED.min_lot,
                max_lot = EXCLUDED.max_lot,
                markup_pips = EXCLUDED.markup_pips,
                swap_long = EXCLUDED.swap_long,
                swap_short = EXCLUDED.swap_short,
                trading_hours = EXCLUDED.trading_hours,
                enabled = EXCLUDED.enabled",
        )
        .bind(&symbols)
        .bind(&descs)
        .bind(&bases)
        .bind(&quotes)
        .bind(&digits)
        .bind(&pips)
        .bind(&contracts)
        .bind(&min_lots)
        .bind(&max_lots)
        .bind(&lot_steps)
        .bind(&margin_rates)
        .bind(&markups)
        .bind(&swap_l)
        .bind(&swap_s)
        .bind(&hours)
        .bind(&enabled)
        .execute(&mut *tx)
        .await?;
    }

    if !snap.accounts.is_empty() {
        let accounts: Vec<_> = snap.accounts.values().collect();
        let acc_ids: Vec<&str> = accounts.iter().map(|a| a.account_id.as_str()).collect();
        let user_ids: Vec<&str> = accounts.iter().map(|a| a.user_id.as_str()).collect();
        let modes: Vec<String> = accounts
            .iter()
            .map(|a| format!("{:?}", a.mode).to_ascii_lowercase())
            .collect();
        let statuses: Vec<String> = accounts
            .iter()
            .map(|a| format!("{:?}", a.status).to_ascii_lowercase())
            .collect();
        let currencies: Vec<&str> = accounts.iter().map(|a| a.currency.as_str()).collect();
        let balances: Vec<_> = accounts.iter().map(|a| a.balance).collect();
        let leverages: Vec<i32> = accounts
            .iter()
            .map(|a| i32::try_from(a.leverage).unwrap_or(30))
            .collect();
        let mc_pcts: Vec<_> = accounts.iter().map(|a| a.margin_call_level_pct).collect();
        let so_pcts: Vec<_> = accounts.iter().map(|a| a.stop_out_level_pct).collect();
        let updated: Vec<_> = accounts.iter().map(|a| a.updated_at).collect();

        sqlx::query(
            "INSERT INTO accounts (account_id, user_id, mode, status, currency, balance, leverage, margin_call_level_pct, stop_out_level_pct, updated_at)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::numeric[], $7::int4[], $8::numeric[], $9::numeric[], $10::timestamptz[])
             ON CONFLICT (account_id) DO UPDATE SET
                status = EXCLUDED.status,
                balance = EXCLUDED.balance,
                margin_call_level_pct = EXCLUDED.margin_call_level_pct,
                stop_out_level_pct = EXCLUDED.stop_out_level_pct,
                updated_at = EXCLUDED.updated_at",
        )
        .bind(&acc_ids)
        .bind(&user_ids)
        .bind(&modes)
        .bind(&statuses)
        .bind(&currencies)
        .bind(&balances)
        .bind(&leverages)
        .bind(&mc_pcts)
        .bind(&so_pcts)
        .bind(&updated)
        .execute(&mut *tx)
        .await?;
    }

    if !snap.orders.is_empty() {
        let orders: Vec<_> = snap.orders.values().collect();
        let ord_ids: Vec<&str> = orders.iter().map(|o| o.order_id.as_str()).collect();
        let acc_ids: Vec<&str> = orders.iter().map(|o| o.account_id.as_str()).collect();
        let user_ids: Vec<&str> = orders.iter().map(|o| o.user_id.as_str()).collect();
        let client_ids: Vec<&str> = orders.iter().map(|o| o.client_order_id.as_str()).collect();
        let idem_keys: Vec<&str> = orders.iter().map(|o| o.idempotency_key.as_str()).collect();
        let symbols: Vec<&str> = orders.iter().map(|o| o.symbol.as_str()).collect();
        let sides: Vec<String> = orders.iter().map(|o| o.side.to_string()).collect();
        let types: Vec<String> = orders.iter().map(|o| o.order_type.to_string()).collect();
        let tifs: Vec<String> = orders.iter().map(|o| o.time_in_force.to_string()).collect();
        let volumes: Vec<_> = orders.iter().map(|o| o.volume).collect();
        let filled_vols: Vec<_> = orders.iter().map(|o| o.filled_volume).collect();
        let limit_prices: Vec<_> = orders.iter().map(|o| o.limit_price).collect();
        let stop_prices: Vec<_> = orders.iter().map(|o| o.stop_price).collect();
        let slippages: Vec<Option<i32>> = orders
            .iter()
            .map(|o| o.max_slippage_points.and_then(|v| i32::try_from(v).ok()))
            .collect();
        let sls: Vec<_> = orders.iter().map(|o| o.stop_loss).collect();
        let tps: Vec<_> = orders.iter().map(|o| o.take_profit).collect();
        let avg_fills: Vec<_> = orders.iter().map(|o| o.avg_fill_price).collect();
        let statuses: Vec<String> = orders.iter().map(|o| o.status.to_string()).collect();
        let lp_ids: Vec<Option<&str>> = orders.iter().map(|o| o.lp_id.as_deref()).collect();
        let rejects: Vec<Option<&str>> =
            orders.iter().map(|o| o.reject_reason.as_deref()).collect();
        let created: Vec<_> = orders.iter().map(|o| o.created_at).collect();
        let updated: Vec<_> = orders.iter().map(|o| o.updated_at).collect();

        sqlx::query(
            "INSERT INTO orders (order_id, account_id, user_id, client_order_id, idempotency_key, symbol, side, order_type, time_in_force, volume, filled_volume, limit_price, stop_price, max_slippage_points, stop_loss, take_profit, avg_fill_price, status, lp_id, reject_reason, created_at, updated_at)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[], $9::text[], $10::numeric[], $11::numeric[], $12::numeric[], $13::numeric[], $14::int4[], $15::numeric[], $16::numeric[], $17::numeric[], $18::text[], $19::text[], $20::text[], $21::timestamptz[], $22::timestamptz[])
             ON CONFLICT (order_id) DO UPDATE SET
                filled_volume = EXCLUDED.filled_volume,
                limit_price = EXCLUDED.limit_price,
                stop_price = EXCLUDED.stop_price,
                stop_loss = EXCLUDED.stop_loss,
                take_profit = EXCLUDED.take_profit,
                avg_fill_price = EXCLUDED.avg_fill_price,
                status = EXCLUDED.status,
                lp_id = EXCLUDED.lp_id,
                reject_reason = EXCLUDED.reject_reason,
                updated_at = EXCLUDED.updated_at",
        )
        .bind(&ord_ids)
        .bind(&acc_ids)
        .bind(&user_ids)
        .bind(&client_ids)
        .bind(&idem_keys)
        .bind(&symbols)
        .bind(&sides)
        .bind(&types)
        .bind(&tifs)
        .bind(&volumes)
        .bind(&filled_vols)
        .bind(&limit_prices)
        .bind(&stop_prices)
        .bind(&slippages)
        .bind(&sls)
        .bind(&tps)
        .bind(&avg_fills)
        .bind(&statuses)
        .bind(&lp_ids)
        .bind(&rejects)
        .bind(&created)
        .bind(&updated)
        .execute(&mut *tx)
        .await?;
    }

    if !snap.executions.is_empty() {
        let ex_ids: Vec<&str> = snap
            .executions
            .iter()
            .map(|e| e.execution_id.as_str())
            .collect();
        let ord_ids: Vec<&str> = snap
            .executions
            .iter()
            .map(|e| e.order_id.as_str())
            .collect();
        let acc_ids: Vec<&str> = snap
            .executions
            .iter()
            .map(|e| e.account_id.as_str())
            .collect();
        let lp_ord_ids: Vec<&str> = snap
            .executions
            .iter()
            .map(|e| e.lp_order_id.as_str())
            .collect();
        let lp_ids: Vec<&str> = snap.executions.iter().map(|e| e.lp_id.as_str()).collect();
        let symbols: Vec<&str> = snap.executions.iter().map(|e| e.symbol.as_str()).collect();
        let sides: Vec<String> = snap.executions.iter().map(|e| e.side.to_string()).collect();
        let volumes: Vec<_> = snap.executions.iter().map(|e| e.volume).collect();
        let prices: Vec<_> = snap.executions.iter().map(|e| e.price).collect();
        let comms: Vec<_> = snap.executions.iter().map(|e| e.commission).collect();
        let executed: Vec<_> = snap.executions.iter().map(|e| e.executed_at).collect();

        sqlx::query(
            "INSERT INTO executions (execution_id, order_id, account_id, lp_order_id, lp_id, symbol, side, volume, price, commission, executed_at)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::numeric[], $9::numeric[], $10::numeric[], $11::timestamptz[])
             ON CONFLICT (execution_id) DO NOTHING",
        )
        .bind(&ex_ids)
        .bind(&ord_ids)
        .bind(&acc_ids)
        .bind(&lp_ord_ids)
        .bind(&lp_ids)
        .bind(&symbols)
        .bind(&sides)
        .bind(&volumes)
        .bind(&prices)
        .bind(&comms)
        .bind(&executed)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query("DELETE FROM positions")
        .execute(&mut *tx)
        .await?;
    if !snap.positions.is_empty() {
        let positions: Vec<_> = snap.positions.values().collect();
        let pos_ids: Vec<&str> = positions.iter().map(|p| p.position_id.as_str()).collect();
        let acc_ids: Vec<&str> = positions.iter().map(|p| p.account_id.as_str()).collect();
        let symbols: Vec<&str> = positions.iter().map(|p| p.symbol.as_str()).collect();
        let sides: Vec<String> = positions.iter().map(|p| p.side.to_string()).collect();
        let volumes: Vec<_> = positions.iter().map(|p| p.volume).collect();
        let open_prices: Vec<_> = positions.iter().map(|p| p.open_price).collect();
        let sls: Vec<_> = positions.iter().map(|p| p.stop_loss).collect();
        let tps: Vec<_> = positions.iter().map(|p| p.take_profit).collect();
        let swaps: Vec<_> = positions.iter().map(|p| p.swap).collect();
        let comms: Vec<_> = positions.iter().map(|p| p.commission).collect();
        let lp_ids: Vec<&str> = positions.iter().map(|p| p.lp_id.as_str()).collect();
        let opened: Vec<_> = positions.iter().map(|p| p.opened_at).collect();
        let updated: Vec<_> = positions.iter().map(|p| p.updated_at).collect();

        sqlx::query(
            "INSERT INTO positions (position_id, account_id, symbol, side, volume, open_price, stop_loss, take_profit, swap, commission, lp_id, opened_at, updated_at)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::numeric[], $6::numeric[], $7::numeric[], $8::numeric[], $9::numeric[], $10::numeric[], $11::text[], $12::timestamptz[], $13::timestamptz[])",
        )
        .bind(&pos_ids)
        .bind(&acc_ids)
        .bind(&symbols)
        .bind(&sides)
        .bind(&volumes)
        .bind(&open_prices)
        .bind(&sls)
        .bind(&tps)
        .bind(&swaps)
        .bind(&comms)
        .bind(&lp_ids)
        .bind(&opened)
        .bind(&updated)
        .execute(&mut *tx)
        .await?;
    }

    if !snap.ledger.is_empty() {
        let entry_ids: Vec<&str> = snap.ledger.iter().map(|l| l.entry_id.as_str()).collect();
        let acc_ids: Vec<&str> = snap.ledger.iter().map(|l| l.account_id.as_str()).collect();
        let types: Vec<String> = snap
            .ledger
            .iter()
            .map(|l| format!("{:?}", l.entry_type).to_ascii_lowercase())
            .collect();
        let amounts: Vec<_> = snap.ledger.iter().map(|l| l.amount).collect();
        let bal_after: Vec<_> = snap.ledger.iter().map(|l| l.balance_after).collect();
        let ref_ids: Vec<&str> = snap
            .ledger
            .iter()
            .map(|l| l.reference_id.as_str())
            .collect();
        let descs: Vec<&str> = snap.ledger.iter().map(|l| l.description.as_str()).collect();
        let created: Vec<_> = snap.ledger.iter().map(|l| l.created_at).collect();

        sqlx::query(
            "INSERT INTO ledger (entry_id, account_id, entry_type, amount, balance_after, reference_id, description, created_at)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::numeric[], $5::numeric[], $6::text[], $7::text[], $8::timestamptz[])
             ON CONFLICT (entry_id) DO NOTHING",
        )
        .bind(&entry_ids)
        .bind(&acc_ids)
        .bind(&types)
        .bind(&amounts)
        .bind(&bal_after)
        .bind(&ref_ids)
        .bind(&descs)
        .bind(&created)
        .execute(&mut *tx)
        .await?;
    }

    if !snap.audit_log.is_empty() {
        let aud_ids: Vec<&str> = snap.audit_log.iter().map(|a| a.audit_id.as_str()).collect();
        let actor_ids: Vec<&str> = snap.audit_log.iter().map(|a| a.actor_id.as_str()).collect();
        let actor_roles: Vec<&str> = snap
            .audit_log
            .iter()
            .map(|a| a.actor_role.as_str())
            .collect();
        let actions: Vec<&str> = snap.audit_log.iter().map(|a| a.action.as_str()).collect();
        let target_types: Vec<&str> = snap
            .audit_log
            .iter()
            .map(|a| a.target_type.as_str())
            .collect();
        let target_ids: Vec<&str> = snap
            .audit_log
            .iter()
            .map(|a| a.target_id.as_str())
            .collect();
        let details: Vec<serde_json::Value> = snap
            .audit_log
            .iter()
            .map(|a| {
                serde_json::from_str::<serde_json::Value>(&a.details_json)
                    .unwrap_or_else(|_| serde_json::json!({ "raw": a.details_json }))
            })
            .collect();
        let created: Vec<_> = snap.audit_log.iter().map(|a| a.created_at).collect();

        sqlx::query(
            "INSERT INTO audit_log (audit_id, actor_id, actor_role, action, target_type, target_id, details_json, created_at)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::jsonb[], $8::timestamptz[])
             ON CONFLICT (audit_id) DO NOTHING",
        )
        .bind(&aud_ids)
        .bind(&actor_ids)
        .bind(&actor_roles)
        .bind(&actions)
        .bind(&target_types)
        .bind(&target_ids)
        .bind(&details)
        .bind(&created)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}
