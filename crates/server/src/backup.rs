//! Nightly SQLite backup (`VACUUM INTO`) at 04:00 local time, keeping the newest 30 files.
//! Enabled when `SMARTRING_BACKUP_DIR` is set.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use chrono::{Duration, NaiveTime, Utc};

use crate::AppState;

const KEEP: usize = 30;

pub async fn run(state: Arc<AppState>, dir: PathBuf) {
    loop {
        let now = Utc::now().with_timezone(&state.config.tz);
        let mut next = now.date_naive().and_time(NaiveTime::from_hms_opt(4, 0, 0).unwrap());
        if next <= now.naive_local() {
            next += Duration::days(1);
        }
        let wait = (next - now.naive_local()).to_std().unwrap_or_default();
        tokio::time::sleep(wait).await;
        match backup(&state, &dir) {
            Ok(p) => tracing::info!("backup written to {}", p.display()),
            Err(e) => tracing::warn!("backup failed: {e:#}"),
        }
    }
}

pub fn backup(state: &AppState, dir: &std::path::Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = format!("smartring-{}.db", Utc::now().with_timezone(&state.config.tz).format("%Y-%m-%d"));
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path); // VACUUM INTO refuses to overwrite
    state.db.lock().unwrap().conn.execute("VACUUM INTO ?", [path.to_string_lossy()])?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("smartring-")))
        .collect();
    files.sort();
    for old in files.iter().rev().skip(KEEP) {
        std::fs::remove_file(old)?;
    }
    Ok(path)
}
