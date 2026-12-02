//! JSON API under `/api`. Response types are exported to `web/src/api/types/` by ts-rs
//! (`cargo test` regenerates them).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Duration, Utc};
use chrono_tz::Tz;
use ring::{sync_plan, Command, Step};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::db::{Dir, RawFrame};
use crate::insights::{self, local_date, FitnessAge, Hr, NightAnalysis, Profile, Session, StageSpan};
use crate::AppState;

type AppResult<T> = Result<Json<T>, ApiError>;

pub struct ApiError(StatusCode, String);

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(e: E) -> Self {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("{:#}", e.into()))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        tracing::warn!("api: {}", self.1);
        (self.0, self.1).into_response()
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/today", get(today))
        .route("/api/nights", get(nights))
        .route("/api/nights/{date}", get(night))
        .route("/api/trends", get(trends))
        .route("/api/profile", get(get_profile).put(put_profile))
        .route("/api/status", get(status))
        .route("/api/sync/plan", get(plan))
        .route("/api/sync/pi", post(sync_pi))
        .route("/api/ingest", post(ingest))
        .route("/api/import/health", post(import_health))
        .with_state(state)
}

// ---------- loading layer 2 ----------

fn load_sessions(c: &Connection) -> anyhow::Result<Vec<Session>> {
    let mut stages: BTreeMap<i64, Vec<StageSpan>> = BTreeMap::new();
    let mut st = c.prepare("SELECT session, ts, secs, stage FROM sleep_stage ORDER BY ts")?;
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?)))? {
        let (session, ts, secs, stage) = r?;
        stages.entry(session).or_default().push(StageSpan { ts, secs, stage: ring::decode::Stage::parse(&stage) });
    }
    let mut st = c.prepare("SELECT ring_ts, ts, end_ts, utc_offset, rem_s, deep_s, light_s FROM sleep ORDER BY ts")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            Session { imported: false, start: r.get(1)?, end: r.get(2)?, utc_offset: r.get(3)?, rem_s: r.get(4)?, deep_s: r.get(5)?, light_s: r.get(6)?, stages: vec![] },
        ))
    })?;
    let mut out: Vec<Session> = rows
        .map(|r| {
            let (key, mut s) = r?;
            s.stages = stages.remove(&key).unwrap_or_default();
            Ok(s)
        })
        .collect::<anyhow::Result<_>>()?;
    let mut st = c.prepare("SELECT ts, end_ts, utc_offset FROM imported_sleep")?;
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get(2)?)))? {
        let (start, end, utc_offset) = r?;
        out.push(Session { imported: true, start, end, utc_offset, rem_s: 0, deep_s: 0, light_s: end - start, stages: vec![] });
    }
    out.sort_by_key(|s| s.start);
    Ok(out)
}

fn load_hr(c: &Connection) -> anyhow::Result<Vec<Hr>> {
    let mut st = c.prepare("SELECT ts, bpm FROM heart UNION ALL SELECT ts, bpm FROM imported_heart ORDER BY ts")?;
    let rows = st.query_map([], |r| Ok(Hr { ts: r.get(0)?, bpm: r.get(1)? }))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn load_profile(c: &Connection) -> anyhow::Result<Profile> {
    let json: Option<String> = c.query_row("SELECT value FROM settings WHERE key = 'profile'", [], |r| r.get(0)).optional()?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

struct Analysis {
    nights: Vec<NightAnalysis>,
    naps: Vec<Session>,
    sessions: Vec<Session>,
    hr: Vec<Hr>,
    profile: Profile,
}

fn analysis(c: &Connection) -> anyhow::Result<Analysis> {
    let sessions = load_sessions(c)?;
    let hr = load_hr(c)?;
    let profile = load_profile(c)?;
    let (night_sessions, naps) = insights::split_nights(sessions.clone());
    let nights = insights::analyze(&night_sessions, &hr, &profile);
    Ok(Analysis { nights, naps, sessions, hr, profile })
}

/// Median of the last 7 nightly resting HRs: steadier input for the fitness-age estimate.
fn recent_resting_hr(nights: &[NightAnalysis]) -> Option<f64> {
    let mut r: Vec<f64> = nights.iter().rev().filter_map(|n| n.resting_hr).take(7).collect();
    r.sort_by(f64::total_cmp);
    r.get(r.len() / 2).copied()
}

/// Steps per local date: the larger of the summed sport records (plus imported ones) and the
/// ring's own day total (`0x020C`, read at each sync).
fn steps_by_day(c: &Connection, tz: Tz) -> anyhow::Result<BTreeMap<String, i64>> {
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    let mut st = c.prepare("SELECT ts, utc_offset, steps FROM sport UNION ALL SELECT ts, utc_offset, steps FROM imported_steps")?;
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i32>(1)?, r.get::<_, i64>(2)?)))? {
        let (ts, off, steps) = r?;
        *out.entry(local_date(ts, off).to_string()).or_default() += steps;
    }
    let mut st = c.prepare("SELECT at, steps FROM steps_now ORDER BY at")?;
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (at, steps) = r?;
        let date = chrono::DateTime::from_timestamp(at, 0).unwrap().with_timezone(&tz).date_naive().to_string();
        let e = out.entry(date).or_default();
        *e = (*e).max(steps);
    }
    Ok(out)
}

// ---------- endpoints ----------

#[derive(Serialize, TS)]
#[ts(export)]
pub struct SyncInfo {
    pub id: i64,
    pub source: String,
    pub started_at: i64,
    pub ok: bool,
    pub error: Option<String>,
    pub frames: i64,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct Status {
    pub battery_pct: Option<i64>,
    pub firmware: Option<String>,
    pub battery_at: Option<i64>,
    pub last_sync: Option<SyncInfo>,
    pub recent_syncs: Vec<SyncInfo>,
    pub ring_seen_at: Option<i64>,
    pub ble_enabled: bool,
    pub decoder_version: u32,
}

fn load_status(state: &AppState, c: &Connection) -> anyhow::Result<Status> {
    let battery: Option<(i64, String, i64)> =
        c.query_row("SELECT battery_pct, firmware, at FROM device ORDER BY at DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    let mut st = c.prepare(
        "SELECT s.id, s.source, s.started_at, s.ok, s.error, (SELECT count(*) FROM frames f WHERE f.sync_id = s.id) FROM syncs s ORDER BY s.id DESC LIMIT 10",
    )?;
    let recent: Vec<SyncInfo> = st
        .query_map([], |r| Ok(SyncInfo { id: r.get(0)?, source: r.get(1)?, started_at: r.get(2)?, ok: r.get(3)?, error: r.get(4)?, frames: r.get(5)? }))?
        .collect::<Result<_, _>>()?;
    let last_ok: Option<i64> = c.query_row("SELECT id FROM syncs WHERE ok = 1 ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).optional()?;
    let last_sync = match last_ok {
        Some(id) => c
            .query_row(
                "SELECT s.id, s.source, s.started_at, s.ok, s.error, (SELECT count(*) FROM frames f WHERE f.sync_id = s.id) FROM syncs s WHERE id = ?",
                [id],
                |r| Ok(SyncInfo { id: r.get(0)?, source: r.get(1)?, started_at: r.get(2)?, ok: r.get(3)?, error: r.get(4)?, frames: r.get(5)? }),
            )
            .optional()?,
        None => None,
    };
    Ok(Status {
        battery_pct: battery.as_ref().map(|b| b.0),
        firmware: battery.as_ref().map(|b| b.1.clone()),
        battery_at: battery.as_ref().map(|b| b.2),
        last_sync,
        recent_syncs: recent,
        ring_seen_at: *state.ring_seen_at.lock().unwrap(),
        ble_enabled: state.config.ble,
        decoder_version: ring::DECODER_VERSION,
    })
}

async fn status(State(state): State<Arc<AppState>>) -> AppResult<Status> {
    let db = state.db.lock().unwrap();
    Ok(Json(load_status(&state, &db.conn)?))
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct Today {
    pub night: Option<NightAnalysis>,
    /// Last 14 nights' resting HR for the sparkline, oldest first.
    pub resting_hr_recent: Vec<Option<f64>>,
    pub fitness: Option<FitnessAge>,
    pub steps_today: Option<i64>,
    pub steps_week_avg: Option<f64>,
    pub warnings: Vec<String>,
    pub status: Status,
    pub profile: Profile,
}

async fn today(State(state): State<Arc<AppState>>) -> AppResult<Today> {
    let db = state.db.lock().unwrap();
    let c = &db.conn;
    let a = analysis(c)?;
    let status = load_status(&state, c)?;
    let now = Utc::now();
    let mut warnings = Vec::new();
    if let Some(b) = status.battery_pct.filter(|b| *b < 20) {
        warnings.push(format!("Ring battery at {b} %: charge it soon"));
    }
    match &status.last_sync {
        Some(s) if now.timestamp() - s.started_at > 24 * 3600 => warnings.push("No sync for over 24 hours".into()),
        None => warnings.push("No sync yet: wear the ring near the Pi, or use Sync in Settings".into()),
        _ => {}
    }
    let fitness = match (a.profile.age, a.profile.sex, recent_resting_hr(&a.nights)) {
        (Some(age), Some(sex), Some(rhr)) => Some(insights::fitness_age(age, sex, rhr)),
        _ => None,
    };
    let steps = steps_by_day(c, state.config.tz)?;
    let today_date = now.with_timezone(&state.config.tz).date_naive();
    let week: Vec<i64> = (1..=7).filter_map(|d| steps.get(&(today_date - Duration::days(d)).to_string()).copied()).collect();
    Ok(Json(Today {
        resting_hr_recent: a.nights.iter().rev().take(14).rev().map(|n| n.resting_hr).collect(),
        night: a.nights.last().cloned(),
        fitness,
        steps_today: steps.get(&today_date.to_string()).copied(),
        steps_week_avg: (!week.is_empty()).then(|| week.iter().sum::<i64>() as f64 / week.len() as f64),
        warnings,
        status,
        profile: a.profile,
    }))
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct NightListItem {
    pub date: String,
    pub sleep_score: u32,
    pub asleep_s: i64,
}

async fn nights(State(state): State<Arc<AppState>>) -> AppResult<Vec<NightListItem>> {
    let db = state.db.lock().unwrap();
    let a = analysis(&db.conn)?;
    Ok(Json(a.nights.iter().rev().map(|n| NightListItem { date: n.date.clone(), sleep_score: n.sleep.total, asleep_s: n.asleep_s }).collect()))
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct Nap {
    pub start: i64,
    pub end: i64,
    pub asleep_s: i64,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct NightDetail {
    pub night: NightAnalysis,
    pub stages: Vec<StageSpan>,
    /// HR from 30 min before sleep to 30 min after waking.
    pub hr: Vec<Hr>,
    pub naps: Vec<Nap>,
}

async fn night(State(state): State<Arc<AppState>>, Path(date): Path<String>) -> AppResult<NightDetail> {
    let db = state.db.lock().unwrap();
    let a = analysis(&db.conn)?;
    let n = a.nights.iter().find(|n| n.date == date).ok_or(ApiError(StatusCode::NOT_FOUND, format!("no night on {date}")))?;
    let session = a.sessions.iter().find(|s| s.start == n.start).expect("night comes from sessions");
    Ok(Json(NightDetail {
        night: n.clone(),
        stages: session.stages.clone(),
        hr: a.hr.iter().filter(|h| h.ts >= n.start - 1800 && h.ts <= n.end + 1800).copied().collect(),
        naps: a
            .naps
            .iter()
            .filter(|s| local_date(s.end, s.utc_offset).to_string() == date)
            .map(|s| Nap { start: s.start, end: s.end, asleep_s: s.rem_s + s.deep_s + s.light_s })
            .collect(),
    }))
}

#[derive(Deserialize)]
struct TrendsQuery {
    days: Option<i64>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct TrendDay {
    pub date: String,
    /// The night comes from the SmartHealth backfill (no stages, hourly HR).
    pub imported: bool,
    pub resting_hr: Option<f64>,
    /// 30-day baseline the recovery score compared against.
    pub baseline: Option<f64>,
    pub sleep_score: Option<u32>,
    pub recovery: Option<u32>,
    pub asleep_s: Option<i64>,
    pub deep_rem_s: Option<i64>,
    pub steps: Option<i64>,
    /// Ring estimates derived from HR (not measured): daily means.
    pub spo2_est: Option<f64>,
    pub sbp_est: Option<f64>,
    pub dbp_est: Option<f64>,
}

async fn trends(State(state): State<Arc<AppState>>, Query(q): Query<TrendsQuery>) -> AppResult<Vec<TrendDay>> {
    let days = q.days.unwrap_or(30).clamp(7, 366);
    let db = state.db.lock().unwrap();
    let c = &db.conn;
    let a = analysis(c)?;
    let steps = steps_by_day(c, state.config.tz)?;
    let daily_mean = |sql: &str| -> anyhow::Result<BTreeMap<String, Vec<f64>>> {
        let mut out: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let mut st = c.prepare(sql)?;
        for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i32>(1)?, r.get::<_, f64>(2)?, r.get::<_, Option<f64>>(3)?)))? {
            let (ts, off, a, b) = r?;
            let v = out.entry(local_date(ts, off).to_string()).or_insert_with(|| vec![0.0, 0.0, 0.0]);
            v[0] += a;
            v[1] += b.unwrap_or(0.0);
            v[2] += 1.0;
        }
        Ok(out)
    };
    let spo2 = daily_mean("SELECT ts, utc_offset, spo2, NULL FROM vitals WHERE spo2 > 0 UNION ALL SELECT ts, utc_offset, pct * 100, NULL FROM imported_spo2")?;
    let bp = daily_mean("SELECT ts, utc_offset, sbp, dbp FROM blood WHERE sbp > 0 UNION ALL SELECT ts, utc_offset, sbp, dbp FROM imported_blood")?;
    let today = Utc::now().with_timezone(&state.config.tz).date_naive();
    let out = (0..days)
        .rev()
        .map(|d| {
            let date = (today - Duration::days(d)).to_string();
            let n = a.nights.iter().find(|n| n.date == date);
            TrendDay {
                imported: n.is_some_and(|n| n.imported),
                resting_hr: n.and_then(|n| n.resting_hr),
                baseline: n.and_then(|n| n.recovery.baseline),
                sleep_score: n.map(|n| n.sleep.total),
                recovery: n.and_then(|n| n.recovery.score),
                asleep_s: n.map(|n| n.asleep_s),
                deep_rem_s: n.map(|n| n.deep_s + n.rem_s),
                steps: steps.get(&date).copied(),
                spo2_est: spo2.get(&date).map(|v| v[0] / v[2]),
                sbp_est: bp.get(&date).map(|v| v[0] / v[2]),
                dbp_est: bp.get(&date).map(|v| v[1] / v[2]),
                date,
            }
        })
        .collect();
    Ok(Json(out))
}

async fn get_profile(State(state): State<Arc<AppState>>) -> AppResult<Profile> {
    let db = state.db.lock().unwrap();
    Ok(Json(load_profile(&db.conn)?))
}

async fn put_profile(State(state): State<Arc<AppState>>, Json(p): Json<Profile>) -> AppResult<Profile> {
    if !(4.0..=12.0).contains(&p.sleep_target_h) || p.age.is_some_and(|a| !(10..=100).contains(&a)) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "age 10–100, sleep target 4–12 h".into()));
    }
    let db = state.db.lock().unwrap();
    db.conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('profile', ?)", params![serde_json::to_string(&p)?])?;
    Ok(Json(p))
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct PlanStep {
    /// `request`: write, wait ≤3 s for a reply of the same dataType. `history`: write, wait ≤4 s
    /// for the header; unless it's empty (`fc`, `fe`, zero count), collect until a `0x0580`
    /// trailer arrives and write `ack`.
    pub kind: String,
    pub data_type: u16,
    pub hex: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct SyncPlan {
    pub steps: Vec<PlanStep>,
    pub block: u16,
    pub ack: String,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Deserialize)]
struct PlanQuery {
    tz: String,
}

/// The browser sync page asks for the frames to write, so it never builds or parses frames.
async fn plan(Query(q): Query<PlanQuery>) -> AppResult<SyncPlan> {
    let tz: Tz = q.tz.parse().map_err(|_| ApiError(StatusCode::BAD_REQUEST, format!("unknown time zone {}", q.tz)))?;
    let steps = sync_plan(Utc::now().with_timezone(&tz).naive_local())
        .into_iter()
        .map(|s| {
            let (kind, cmd) = match s {
                Step::Request(c) => ("request", c),
                Step::History(h) => ("history", Command::History(h)),
            };
            PlanStep { kind: kind.into(), data_type: cmd.data_type(), hex: hex(&cmd.frame()) }
        })
        .collect();
    // The browser acks every trailer as ok; the server verifies blocks when decoding, and in v1
    // nothing is deleted from the ring, so a bad block just arrives again next sync.
    Ok(Json(SyncPlan { steps, block: ring::BLOCK, ack: hex(&Command::BlockAck { crc_ok: true }.frame()) }))
}

async fn sync_pi(State(state): State<Arc<AppState>>) -> StatusCode {
    state.sync_now.notify_one();
    StatusCode::ACCEPTED
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct IngestFrame {
    /// Unix ms.
    pub t: i64,
    /// `rx` ring → host, `tx` host → ring.
    pub dir: String,
    pub hex: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct IngestRequest {
    pub source: String,
    /// Unix s.
    pub started_at: i64,
    /// IANA zone the ring clock was set to.
    pub tz: String,
    pub frames: Vec<IngestFrame>,
    pub error: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct IngestResult {
    pub sync_id: i64,
    pub frames: usize,
}

async fn ingest(State(state): State<Arc<AppState>>, Json(req): Json<IngestRequest>) -> AppResult<IngestResult> {
    let bad = |m: String| ApiError(StatusCode::BAD_REQUEST, m);
    let tz: Tz = req.tz.parse().map_err(|_| bad(format!("unknown time zone {}", req.tz)))?;
    let frames = req
        .frames
        .iter()
        .map(|f| {
            let bytes = (0..f.hex.len())
                .step_by(2)
                .map(|i| f.hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
                .collect::<Option<Vec<u8>>>()
                .ok_or_else(|| bad(format!("bad hex {}", f.hex)))?;
            Ok(RawFrame { received_at_ms: f.t, dir: if f.dir == "tx" { Dir::Tx } else { Dir::Rx }, bytes })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    // `import` = frames recovered from research logs (scripts/import-log.py).
    let source = match req.source.as_str() {
        "pi" | "import" => req.source.as_str(),
        _ => "browser",
    };
    let sync_id = state.db.lock().unwrap().ingest(source, req.started_at, tz, &frames, req.error.as_deref())?;
    Ok(Json(IngestResult { sync_id, frames: frames.len() }))
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct HealthImportResult {
    pub heart: usize,
    pub sleep: usize,
    pub steps: usize,
    pub spo2: usize,
    pub blood: usize,
}

/// SmartHealth backfill from an Apple Health export (`scripts/import-health.py`). Replaces the
/// previous import, so re-running it is harmless.
async fn import_health(State(state): State<Arc<AppState>>, Json(data): Json<crate::db::HealthImport>) -> AppResult<HealthImportResult> {
    let [heart, sleep, steps, spo2, blood] = state.db.lock().unwrap().import_health(&data)?;
    Ok(Json(HealthImportResult { heart, sleep, steps, spo2, blood }))
}
