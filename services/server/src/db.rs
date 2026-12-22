use forex_oms::{OmsSnapshot, OrderManagementSystem};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::path::Path;

const SNAPSHOT_PATH: &str = "data/oms_snapshot.json";

pub async fn init_postgres_if_configured(database_url: Option<&str>) -> Option<PgPool> {
    let url = database_url?;
    if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
        tracing::info!(
            "DATABASE_URL is not PostgreSQL; using durable local OMS snapshot store ({SNAPSHOT_PATH})"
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
            tracing::warn!(
                error = %err,
                "Could not connect to PostgreSQL; using durable local OMS snapshot store ({SNAPSHOT_PATH})"
            );
            None
        }
    }
}

pub async fn load_local_snapshot_if_present(oms: &OrderManagementSystem) -> bool {
    let path = Path::new(SNAPSHOT_PATH);
    if !path.exists() {
        return false;
    }
    match tokio::fs::read_to_string(path).await {
        Ok(raw) => match serde_json::from_str::<OmsSnapshot>(&raw) {
            Ok(snap) => {
                let order_count = snap.orders.len();
                oms.restore_snapshot(snap).await;
                tracing::info!(
                    orders = order_count,
                    "Restored OMS state from durable snapshot"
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

pub async fn save_local_snapshot(oms: &OrderManagementSystem) {
    let snap = oms.export_snapshot().await;
    let Ok(json) = serde_json::to_string_pretty(&snap) else {
        return;
    };
    if let Some(parent) = Path::new(SNAPSHOT_PATH).parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let tmp_path = format!("{SNAPSHOT_PATH}.tmp");
    if tokio::fs::write(&tmp_path, json).await.is_ok() {
        let _ = tokio::fs::rename(&tmp_path, SNAPSHOT_PATH).await;
    }
}
