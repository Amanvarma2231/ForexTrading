use forex_domain::Instrument;
use forex_oms::{OmsSnapshot, OrderManagementSystem};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::sync::RwLock;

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
        if let Ok(Some(row)) = sqlx::query(
            "SELECT payload::text AS payload_text FROM oms_durable_state WHERE state_id = 'primary'",
        )
        .fetch_optional(pool)
        .await
        {
            if let Ok(raw) = row.try_get::<String, _>("payload_text") {
                if let Ok(snap) = serde_json::from_str::<OmsSnapshot>(&raw) {
                    let order_count = snap.orders.len();
                    oms.restore_snapshot(snap).await;
                    tracing::info!(
                        orders = order_count,
                        "Restored permanent OMS state from PostgreSQL"
                    );
                    return true;
                }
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

    // Always persist atomic local snapshot when running without Postgres (or as local cache)
    let path = snapshot_path();
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let tmp_path = path.with_extension("json.tmp");
    if tokio::fs::write(&tmp_path, &json).await.is_ok() {
        let _ = tokio::fs::rename(&tmp_path, &path).await;
    }

    let Some(pool) = pg_pool else {
        return;
    };

    if let Err(err) = sync_snapshot_to_postgres(pool, &snap, &json, users, instruments).await {
        tracing::warn!(error = %err, "PostgreSQL sync failed; local snapshot preserved");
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
    for u in users_snapshot {
        sqlx::query(
            "INSERT INTO users (user_id, email, full_name, password_hash, role, user_group, totp_secret, two_fa_enabled, status)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (user_id) DO UPDATE SET
                role = EXCLUDED.role,
                user_group = EXCLUDED.user_group,
                totp_secret = EXCLUDED.totp_secret,
                two_fa_enabled = EXCLUDED.two_fa_enabled,
                status = EXCLUDED.status",
        )
        .bind(&u.user_id)
        .bind(&u.email)
        .bind(&u.full_name)
        .bind(&u.password_hash)
        .bind(&u.role)
        .bind(&u.group)
        .bind(&u.totp_secret_base32)
        .bind(u.two_fa_enabled)
        .bind(&u.status)
        .execute(&mut *tx)
        .await?;
    }

    for inst in instruments {
        sqlx::query(
            "INSERT INTO instruments (symbol, description, base_currency, quote_currency, digits, pip_size, contract_size, min_lot, max_lot, lot_step, margin_rate, markup_pips, swap_long, swap_short, trading_hours, enabled)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
             ON CONFLICT (symbol) DO UPDATE SET
                min_lot = EXCLUDED.min_lot,
                max_lot = EXCLUDED.max_lot,
                markup_pips = EXCLUDED.markup_pips,
                swap_long = EXCLUDED.swap_long,
                swap_short = EXCLUDED.swap_short,
                trading_hours = EXCLUDED.trading_hours,
                enabled = EXCLUDED.enabled",
        )
        .bind(inst.symbol.as_str())
        .bind(&inst.description)
        .bind(&inst.base_currency)
        .bind(&inst.quote_currency)
        .bind(i32::try_from(inst.digits).unwrap_or(5))
        .bind(inst.pip_size)
        .bind(inst.contract_size)
        .bind(inst.min_lot)
        .bind(inst.max_lot)
        .bind(inst.lot_step)
        .bind(inst.margin_rate)
        .bind(inst.markup_pips)
        .bind(inst.swap_long)
        .bind(inst.swap_short)
        .bind(&inst.trading_hours)
        .bind(inst.enabled)
        .execute(&mut *tx)
        .await?;
    }

    for acc in snap.accounts.values() {
        sqlx::query(
            "INSERT INTO accounts (account_id, user_id, mode, status, currency, balance, leverage, margin_call_level_pct, stop_out_level_pct, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
             ON CONFLICT (account_id) DO UPDATE SET
                status = EXCLUDED.status,
                balance = EXCLUDED.balance,
                margin_call_level_pct = EXCLUDED.margin_call_level_pct,
                stop_out_level_pct = EXCLUDED.stop_out_level_pct,
                updated_at = EXCLUDED.updated_at",
        )
        .bind(&acc.account_id)
        .bind(&acc.user_id)
        .bind(format!("{:?}", acc.mode).to_ascii_lowercase())
        .bind(format!("{:?}", acc.status).to_ascii_lowercase())
        .bind(&acc.currency)
        .bind(acc.balance)
        .bind(i32::try_from(acc.leverage).unwrap_or(30))
        .bind(acc.margin_call_level_pct)
        .bind(acc.stop_out_level_pct)
        .bind(acc.updated_at)
        .execute(&mut *tx)
        .await?;
    }

    for ord in snap.orders.values() {
        sqlx::query(
            "INSERT INTO orders (order_id, account_id, user_id, client_order_id, idempotency_key, symbol, side, order_type, time_in_force, volume, filled_volume, limit_price, stop_price, max_slippage_points, stop_loss, take_profit, avg_fill_price, status, lp_id, reject_reason, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22)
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
        .bind(&ord.order_id)
        .bind(&ord.account_id)
        .bind(&ord.user_id)
        .bind(&ord.client_order_id)
        .bind(&ord.idempotency_key)
        .bind(ord.symbol.as_str())
        .bind(ord.side.to_string())
        .bind(ord.order_type.to_string())
        .bind(ord.time_in_force.to_string())
        .bind(ord.volume)
        .bind(ord.filled_volume)
        .bind(ord.limit_price)
        .bind(ord.stop_price)
        .bind(ord.max_slippage_points.and_then(|v| i32::try_from(v).ok()))
        .bind(ord.stop_loss)
        .bind(ord.take_profit)
        .bind(ord.avg_fill_price)
        .bind(ord.status.to_string())
        .bind(&ord.lp_id)
        .bind(&ord.reject_reason)
        .bind(ord.created_at)
        .bind(ord.updated_at)
        .execute(&mut *tx)
        .await?;
    }

    for ex in &snap.executions {
        sqlx::query(
            "INSERT INTO executions (execution_id, order_id, account_id, lp_order_id, lp_id, symbol, side, volume, price, commission, executed_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             ON CONFLICT (execution_id) DO NOTHING",
        )
        .bind(&ex.execution_id)
        .bind(&ex.order_id)
        .bind(&ex.account_id)
        .bind(&ex.lp_order_id)
        .bind(&ex.lp_id)
        .bind(ex.symbol.as_str())
        .bind(ex.side.to_string())
        .bind(ex.volume)
        .bind(ex.price)
        .bind(ex.commission)
        .bind(ex.executed_at)
        .execute(&mut *tx)
        .await?;
    }

    // Replace open positions cleanly to reflect closures and partial closes
    sqlx::query("DELETE FROM positions")
        .execute(&mut *tx)
        .await?;
    for pos in snap.positions.values() {
        sqlx::query(
            "INSERT INTO positions (position_id, account_id, symbol, side, volume, open_price, stop_loss, take_profit, swap, commission, lp_id, opened_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(&pos.position_id)
        .bind(&pos.account_id)
        .bind(pos.symbol.as_str())
        .bind(pos.side.to_string())
        .bind(pos.volume)
        .bind(pos.open_price)
        .bind(pos.stop_loss)
        .bind(pos.take_profit)
        .bind(pos.swap)
        .bind(pos.commission)
        .bind(&pos.lp_id)
        .bind(pos.opened_at)
        .bind(pos.updated_at)
        .execute(&mut *tx)
        .await?;
    }

    for l in &snap.ledger {
        sqlx::query(
            "INSERT INTO ledger (entry_id, account_id, entry_type, amount, balance_after, reference_id, description, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (entry_id) DO NOTHING",
        )
        .bind(&l.entry_id)
        .bind(&l.account_id)
        .bind(format!("{:?}", l.entry_type).to_ascii_lowercase())
        .bind(l.amount)
        .bind(l.balance_after)
        .bind(&l.reference_id)
        .bind(&l.description)
        .bind(l.created_at)
        .execute(&mut *tx)
        .await?;
    }

    for aud in &snap.audit_log {
        let details_val = serde_json::from_str::<serde_json::Value>(&aud.details_json)
            .unwrap_or_else(|_| serde_json::json!({ "raw": aud.details_json }));
        sqlx::query(
            "INSERT INTO audit_log (audit_id, actor_id, actor_role, action, target_type, target_id, details_json, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (audit_id) DO NOTHING",
        )
        .bind(&aud.audit_id)
        .bind(&aud.actor_id)
        .bind(&aud.actor_role)
        .bind(&aud.action)
        .bind(&aud.target_type)
        .bind(&aud.target_id)
        .bind(details_val)
        .bind(aud.created_at)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}
