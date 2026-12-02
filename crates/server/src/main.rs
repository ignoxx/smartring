mod api;
mod backup;
mod ble;
mod db;
mod insights;
mod web;

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use chrono_tz::Tz;
use tokio::sync::Notify;

pub struct Config {
    pub db_path: String,
    pub addr: String,
    /// Zone the Pi sets the ring clock to (the browser sync page sends its own).
    pub tz: Tz,
    pub ring_name: String,
    pub ble: bool,
}

impl Config {
    fn from_env() -> Result<Config> {
        let var = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
        Ok(Config {
            db_path: var("SMARTRING_DB", "smartring.db"),
            addr: var("SMARTRING_ADDR", "127.0.0.1:8787"),
            tz: var("SMARTRING_TZ", "Europe/Berlin").parse().map_err(|e| anyhow::anyhow!("SMARTRING_TZ: {e}"))?,
            ring_name: var("SMARTRING_RING_NAME", "Smart Ring XXXX"),
            ble: var("SMARTRING_BLE", "1") == "1",
        })
    }
}

pub struct AppState {
    pub db: Mutex<db::Db>,
    pub config: Config,
    pub ring_seen_at: Mutex<Option<i64>>,
    /// Pinged by `POST /api/sync/pi` to skip the 30-minute wait.
    pub sync_now: Notify,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let config = Config::from_env()?;
    let db = db::Db::open(&config.db_path)?;
    let state = Arc::new(AppState { db: Mutex::new(db), ring_seen_at: Mutex::new(None), sync_now: Notify::new(), config });
    if state.config.ble {
        tokio::spawn(ble::run(state.clone()));
    }
    if let Ok(dir) = std::env::var("SMARTRING_BACKUP_DIR") {
        tokio::spawn(backup::run(state.clone(), dir.into()));
    }
    let listener = tokio::net::TcpListener::bind(&state.config.addr).await.with_context(|| format!("bind {}", state.config.addr))?;
    tracing::info!("listening on {}", state.config.addr);
    axum::serve(listener, api::router(state).fallback(web::serve))
        .with_graceful_shutdown(async {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM handler");
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
        })
        .await?;
    Ok(())
}
