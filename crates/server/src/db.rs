//! SQLite storage. Three layers (NOTES.md → Sync):
//! 1. `syncs` + `frames`: raw bytes exactly as exchanged with the ring, append-only.
//! 2. Decoded tables (`heart`, `sleep`, …): rebuilt from layer 1 whenever `DECODER_VERSION`
//!    changes. Keyed by the ring's own timestamp, so repeated syncs dedupe; later syncs win.
//! 3. Insights: computed on request from layer 2 (see `insights.rs`), never stored.

use anyhow::{Context, Result};
use chrono::{NaiveDateTime, Offset, TimeZone};
use chrono_tz::Tz;
use ring::decode::{Item, SleepSession};
use ring::{decode, ring_local, Frame, DECODER_VERSION};
use rusqlite::{params, Connection, OptionalExtension};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS syncs (
  id INTEGER PRIMARY KEY,
  source TEXT NOT NULL,          -- 'pi' | 'browser'
  started_at INTEGER NOT NULL,   -- unix s
  tz TEXT NOT NULL,              -- IANA zone the ring clock was set to
  ok INTEGER NOT NULL DEFAULT 0,
  error TEXT
);
CREATE TABLE IF NOT EXISTS frames (
  id INTEGER PRIMARY KEY,
  sync_id INTEGER NOT NULL REFERENCES syncs(id),
  seq INTEGER NOT NULL,
  received_at INTEGER NOT NULL,  -- unix ms
  dir TEXT NOT NULL,             -- 'rx' ring → host, 'tx' host → ring
  bytes BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS frames_sync ON frames(sync_id, seq);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

/// Layer 2. `ts` is unix seconds (UTC), `utc_offset` the zone offset in seconds at that moment.
const DECODED: &str = "
CREATE TABLE IF NOT EXISTS heart (ring_ts INTEGER PRIMARY KEY, ts INTEGER NOT NULL, utc_offset INTEGER NOT NULL, bpm INTEGER NOT NULL, mode INTEGER NOT NULL, sync_id INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sport (ring_ts INTEGER PRIMARY KEY, ts INTEGER NOT NULL, end_ts INTEGER NOT NULL, utc_offset INTEGER NOT NULL, steps INTEGER NOT NULL, distance_m INTEGER NOT NULL, kcal INTEGER NOT NULL, sync_id INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS blood (ring_ts INTEGER PRIMARY KEY, ts INTEGER NOT NULL, utc_offset INTEGER NOT NULL, sbp INTEGER NOT NULL, dbp INTEGER NOT NULL, hr INTEGER NOT NULL, inflated INTEGER NOT NULL, sync_id INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS vitals (ring_ts INTEGER PRIMARY KEY, ts INTEGER NOT NULL, utc_offset INTEGER NOT NULL, steps INTEGER NOT NULL, hr INTEGER NOT NULL, sbp INTEGER NOT NULL, dbp INTEGER NOT NULL, spo2 INTEGER NOT NULL, resp INTEGER NOT NULL, hrv INTEGER NOT NULL, cvrr INTEGER NOT NULL, temp REAL NOT NULL, extra INTEGER NOT NULL, sync_id INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS spo2 (ring_ts INTEGER PRIMARY KEY, ts INTEGER NOT NULL, utc_offset INTEGER NOT NULL, kind INTEGER NOT NULL, value INTEGER NOT NULL, sync_id INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sleep (ring_ts INTEGER PRIMARY KEY, ts INTEGER NOT NULL, end_ts INTEGER NOT NULL, utc_offset INTEGER NOT NULL, rem_s INTEGER NOT NULL, deep_s INTEGER NOT NULL, light_s INTEGER NOT NULL, sync_id INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sleep_stage (ring_ts INTEGER PRIMARY KEY, session INTEGER NOT NULL, ts INTEGER NOT NULL, secs INTEGER NOT NULL, stage TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS sleep_stage_session ON sleep_stage(session);
CREATE TABLE IF NOT EXISTS device (sync_id INTEGER PRIMARY KEY, at INTEGER NOT NULL, device_id INTEGER NOT NULL, firmware TEXT NOT NULL, battery_state INTEGER NOT NULL, battery_pct INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS steps_now (sync_id INTEGER PRIMARY KEY, at INTEGER NOT NULL, steps INTEGER NOT NULL, kcal INTEGER NOT NULL, distance_m INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS unknown_block (sync_id INTEGER NOT NULL, history TEXT NOT NULL, bytes BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS bad_block (sync_id INTEGER NOT NULL, history TEXT NOT NULL);
";

/// Records imported from an Apple Health export (SmartHealth, the ring's old app): their own
/// source of truth, untouched by `rebuild`. Hourly HR and start/end-only sleep (no stages).
/// `ts` is unix seconds (UTC), `utc_offset` the zone offset in seconds at that moment.
const IMPORTED: &str = "
CREATE TABLE IF NOT EXISTS imported_heart (ts INTEGER PRIMARY KEY, utc_offset INTEGER NOT NULL, bpm INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS imported_sleep (ts INTEGER PRIMARY KEY, end_ts INTEGER NOT NULL, utc_offset INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS imported_steps (ts INTEGER PRIMARY KEY, utc_offset INTEGER NOT NULL, steps INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS imported_spo2 (ts INTEGER PRIMARY KEY, utc_offset INTEGER NOT NULL, pct REAL NOT NULL);
CREATE TABLE IF NOT EXISTS imported_blood (ts INTEGER PRIMARY KEY, utc_offset INTEGER NOT NULL, sbp INTEGER NOT NULL, dbp INTEGER NOT NULL);
";

/// One SmartHealth import, as rows of `[ts, utc_offset, …]` (sleep: `[start, end, utc_offset]`).
#[derive(serde::Deserialize, Default)]
pub struct HealthImport {
    pub heart: Vec<(i64, i32, i64)>,
    pub sleep: Vec<(i64, i64, i32)>,
    pub steps: Vec<(i64, i32, i64)>,
    pub spo2: Vec<(i64, i32, f64)>,
    pub blood: Vec<(i64, i32, i64, i64)>,
}

const DECODED_TABLES: [&str; 11] =
    ["heart", "sport", "blood", "vitals", "spo2", "sleep", "sleep_stage", "device", "steps_now", "unknown_block", "bad_block"];

pub struct Db {
    pub conn: Connection,
}

/// One frame as uploaded by a sync (Pi or browser).
pub struct RawFrame {
    pub received_at_ms: i64,
    pub dir: Dir,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Rx,
    Tx,
}

impl Db {
    pub fn open(path: &str) -> Result<Db> {
        let conn = Connection::open(path).with_context(|| format!("open {path}"))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(DECODED)?;
        conn.execute_batch(IMPORTED)?;
        let db = Db { conn };
        if db.meta("decoder_version")?.as_deref() != Some(&DECODER_VERSION.to_string()) {
            tracing::info!("decoder version changed, rebuilding decoded tables from raw frames");
            db.rebuild()?;
        }
        Ok(db)
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?", [key], |r| r.get(0)).optional()?)
    }

    fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)", [key, value])?;
        Ok(())
    }

    /// Drops layer 2 and re-decodes every sync in order.
    pub fn rebuild(&self) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for t in DECODED_TABLES {
            tx.execute(&format!("DELETE FROM {t}"), [])?;
        }
        let ids: Vec<i64> = tx.prepare("SELECT id FROM syncs ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for id in ids {
            apply_sync(&tx, id)?;
        }
        tx.commit()?;
        self.set_meta("decoder_version", &DECODER_VERSION.to_string())
    }

    /// Replaces all imported records with `data`, keeping only what predates the ring's own oldest
    /// record (from then on the ring's records are the truth). Returns the rows kept per table.
    pub fn import_health(&self, data: &HealthImport) -> Result<[usize; 5]> {
        let tx = self.conn.unchecked_transaction()?;
        let cutoff: i64 = tx.query_row(
            "SELECT coalesce(min(t), 1 << 62) FROM (SELECT min(ts) t FROM heart UNION ALL SELECT min(ts) FROM sleep UNION ALL SELECT min(ts) FROM sport)",
            [],
            |r| r.get(0),
        )?;
        for t in ["imported_heart", "imported_sleep", "imported_steps", "imported_spo2", "imported_blood"] {
            tx.execute(&format!("DELETE FROM {t}"), [])?;
        }
        let mut kept = [0; 5];
        let mut put = |i: usize, sql: &str, ts: i64, p: &[&dyn rusqlite::ToSql]| -> Result<()> {
            if ts < cutoff {
                kept[i] += tx.prepare_cached(sql)?.execute(p)?;
            }
            Ok(())
        };
        for (ts, off, bpm) in &data.heart {
            put(0, "INSERT OR REPLACE INTO imported_heart VALUES (?, ?, ?)", *ts, &[ts, off, bpm])?;
        }
        for (start, end, off) in &data.sleep {
            put(1, "INSERT OR REPLACE INTO imported_sleep VALUES (?, ?, ?)", *end, &[start, end, off])?;
        }
        for (ts, off, steps) in &data.steps {
            put(2, "INSERT OR REPLACE INTO imported_steps VALUES (?, ?, ?)", *ts, &[ts, off, steps])?;
        }
        for (ts, off, pct) in &data.spo2 {
            put(3, "INSERT OR REPLACE INTO imported_spo2 VALUES (?, ?, ?)", *ts, &[ts, off, pct])?;
        }
        for (ts, off, sbp, dbp) in &data.blood {
            put(4, "INSERT OR REPLACE INTO imported_blood VALUES (?, ?, ?, ?)", *ts, &[ts, off, sbp, dbp])?;
        }
        tx.commit()?;
        Ok(kept)
    }

    /// Stores a sync's raw frames (layer 1) and decodes them into layer 2, atomically.
    pub fn ingest(&self, source: &str, started_at: i64, tz: Tz, frames: &[RawFrame], error: Option<&str>) -> Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO syncs (source, started_at, tz, ok, error) VALUES (?, ?, ?, ?, ?)",
            params![source, started_at, tz.name(), error.is_none(), error],
        )?;
        let sync_id = tx.last_insert_rowid();
        {
            let mut ins = tx.prepare("INSERT INTO frames (sync_id, seq, received_at, dir, bytes) VALUES (?, ?, ?, ?, ?)")?;
            for (seq, f) in frames.iter().enumerate() {
                ins.execute(params![sync_id, seq as i64, f.received_at_ms, if f.dir == Dir::Rx { "rx" } else { "tx" }, f.bytes])?;
            }
        }
        apply_sync(&tx, sync_id)?;
        tx.commit()?;
        Ok(sync_id)
    }
}

/// Oldest record kept, relative to the sync. The ring holds days of history, not months.
const MAX_RECORD_AGE: i64 = 90 * 86_400;

/// Ring-local time → (unix s, utc offset s) in the zone the ring clock was set to.
fn to_utc(tz: Tz, local: NaiveDateTime) -> (i64, i32) {
    let dt = tz.from_local_datetime(&local).earliest().unwrap_or_else(|| tz.from_utc_datetime(&local));
    (dt.timestamp(), dt.offset().fix().local_minus_utc())
}

fn apply_sync(c: &Connection, sync_id: i64) -> Result<()> {
    let (tz, started_at): (String, i64) = c.query_row("SELECT tz, started_at FROM syncs WHERE id = ?", [sync_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let tz: Tz = tz.parse().unwrap_or(Tz::UTC);
    let frames: Vec<Frame> = c
        .prepare("SELECT bytes FROM frames WHERE sync_id = ? AND dir = 'rx' ORDER BY seq")?
        .query_map([sync_id], |r| r.get::<_, Vec<u8>>(0))?
        .filter_map(|b| b.ok().and_then(|b| Frame::parse(&b).ok()))
        .collect();
    let utc = |ts: u32| to_utc(tz, ring_local(ts));
    // The ring sometimes sends a frame of junk inside a CRC-valid history block (seen in `0x0518`
    // and `0x0511`); its records decode to dates like 2000 or 2031. Records outside the window the
    // ring could plausibly hold at sync time are skipped.
    let plausible = |ts: i64| (started_at - MAX_RECORD_AGE..=started_at + 86_400).contains(&ts);
    let mut skipped = 0;
    for item in decode(&frames) {
        let dated = match &item {
            Item::Heart(h) => Some(vec![h.ts]),
            Item::Sport(s) => Some(vec![s.start, s.end]),
            Item::Blood(b) => Some(vec![b.ts]),
            Item::Vitals(v) => Some(vec![v.ts]),
            Item::Spo2(s) => Some(vec![s.ts]),
            Item::Sleep(s) => Some(vec![s.start, s.end]),
            _ => None,
        };
        if dated.is_some_and(|ts| !ts.into_iter().all(|t| plausible(utc(t).0))) {
            skipped += 1;
            continue;
        }
        match item {
            Item::Device(d) => {
                c.execute(
                    "INSERT OR REPLACE INTO device VALUES (?, ?, ?, ?, ?, ?)",
                    params![sync_id, started_at, d.device_id, d.firmware, d.battery_state, d.battery_pct],
                )?;
            }
            Item::Steps(s) => {
                c.execute("INSERT OR REPLACE INTO steps_now VALUES (?, ?, ?, ?, ?)", params![sync_id, started_at, s.steps, s.kcal, s.distance_m])?;
            }
            Item::Heart(h) => {
                let (ts, off) = utc(h.ts);
                c.execute("INSERT OR REPLACE INTO heart VALUES (?, ?, ?, ?, ?, ?)", params![h.ts, ts, off, h.bpm, h.mode, sync_id])?;
            }
            Item::Sport(s) => {
                let (ts, off) = utc(s.start);
                let (end, _) = utc(s.end);
                c.execute(
                    "INSERT OR REPLACE INTO sport VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                    params![s.start, ts, end, off, s.steps, s.distance_m, s.kcal, sync_id],
                )?;
            }
            Item::Blood(b) => {
                let (ts, off) = utc(b.ts);
                c.execute("INSERT OR REPLACE INTO blood VALUES (?, ?, ?, ?, ?, ?, ?, ?)", params![b.ts, ts, off, b.sbp, b.dbp, b.hr, b.inflated, sync_id])?;
            }
            Item::Vitals(v) => {
                let (ts, off) = utc(v.ts);
                let temp = v.temp_int as f64 + v.temp_frac as f64 / 10.0;
                c.execute(
                    "INSERT OR REPLACE INTO vitals VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    params![v.ts, ts, off, v.steps, v.hr, v.sbp, v.dbp, v.spo2, v.resp, v.hrv, v.cvrr, temp, v.extra, sync_id],
                )?;
            }
            Item::Spo2(s) => {
                let (ts, off) = utc(s.ts);
                c.execute("INSERT OR REPLACE INTO spo2 VALUES (?, ?, ?, ?, ?, ?)", params![s.ts, ts, off, s.kind, s.value, sync_id])?;
            }
            Item::Sleep(s) => insert_sleep(c, &s, sync_id, &utc)?,
            Item::Unknown { history, bytes } => {
                c.execute("INSERT INTO unknown_block VALUES (?, ?, ?)", params![sync_id, format!("{history:?}"), bytes])?;
            }
            Item::BadBlock { history } => {
                c.execute("INSERT INTO bad_block VALUES (?, ?)", params![sync_id, format!("{history:?}")])?;
            }
        }
    }
    if skipped > 0 {
        tracing::debug!(sync_id, skipped, "skipped records with implausible dates");
    }
    Ok(())
}

fn insert_sleep(c: &Connection, s: &SleepSession, sync_id: i64, utc: &dyn Fn(u32) -> (i64, i32)) -> Result<()> {
    let (ts, off) = utc(s.start);
    let (end, _) = utc(s.end);
    c.execute(
        "INSERT OR REPLACE INTO sleep VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![s.start, ts, end, off, s.rem_secs, s.deep_secs, s.light_secs, sync_id],
    )?;
    c.execute("DELETE FROM sleep_stage WHERE session = ?", [s.start])?;
    let mut ins = c.prepare("INSERT OR REPLACE INTO sleep_stage VALUES (?, ?, ?, ?, ?)")?;
    for st in &s.stages {
        ins.execute(params![st.ts, s.start, utc(st.ts).0, st.secs, st.stage.as_str()])?;
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The overnight capture as syncs of raw rx frames (evening prep, then the morning dump twice).
    pub fn overnight_syncs() -> Vec<Vec<RawFrame>> {
        let log = include_str!("../../../research/ble-probe/overnight-2026-10-29.log");
        let mut out: Vec<Vec<RawFrame>> = Vec::new();
        for line in log.lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            match p.as_slice() {
                [_, "=====", "prep" | "dump", date, ..] if date.starts_with("20") => out.push(Vec::new()),
                [_, "<-", _, dt, rest @ ..] => {
                    let dt = u16::from_str_radix(dt, 16).unwrap();
                    let hex = rest.first().copied().unwrap_or("");
                    let payload: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
                    out.last_mut().unwrap().push(RawFrame { received_at_ms: 0, dir: Dir::Rx, bytes: ring::encode(dt, &payload) });
                }
                _ => {}
            }
        }
        out
    }

    pub fn loaded_db() -> Db {
        let db = Db::open(":memory:").unwrap();
        let berlin: Tz = "Europe/Berlin".parse().unwrap();
        for (i, frames) in overnight_syncs().iter().enumerate() {
            db.ingest("pi", 1_793_400_000 + i as i64, berlin, frames, None).unwrap();
        }
        db
    }

    fn snapshot(db: &Db) -> Vec<String> {
        DECODED_TABLES
            .iter()
            .filter(|t| !matches!(**t, "unknown_block" | "bad_block"))
            .flat_map(|t| {
                let mut st = db.conn.prepare(&format!("SELECT * FROM {t} ORDER BY 1")).unwrap();
                let n = st.column_count();
                st.query_map([], |r| Ok((0..n).map(|i| format!("{:?}", r.get_ref(i).unwrap())).collect::<Vec<_>>().join(",")))
                    .unwrap()
                    .map(|r| format!("{t}:{}", r.unwrap()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn rebuild_from_raw_is_identical_and_dedupes() {
        let db = loaded_db();
        let before = snapshot(&db);
        db.rebuild().unwrap();
        assert_eq!(before, snapshot(&db));
        // Evening sync saw 3 HR records, the morning sync 80 including those 3.
        let n: i64 = db.conn.query_row("SELECT count(*) FROM heart", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 80);
    }

    #[test]
    fn junk_records_in_a_valid_block_are_skipped() {
        // A heart block with one real record (2026-10-30 12:00 ring time) and one junk record
        // dated a minute after 2000-01-01, as the ring sometimes sends.
        let real: u32 = 846_676_800;
        let mut data = Vec::new();
        for ts in [real, 60] {
            data.extend_from_slice(&ts.to_le_bytes());
            data.extend_from_slice(&[0, 60]);
        }
        let mut trailer = 1u16.to_le_bytes().to_vec();
        trailer.extend_from_slice(&(data.len() as u16).to_le_bytes());
        trailer.extend_from_slice(&ring::crc16(&data).to_le_bytes());
        let rx = |dt: u16, p: &[u8]| RawFrame { received_at_ms: 0, dir: Dir::Rx, bytes: ring::encode(dt, p) };
        let frames = [rx(0x0506, &[2, 0, 1, 0, 0, 0]), rx(0x0515, &data), rx(ring::BLOCK, &trailer)];
        let db = Db::open(":memory:").unwrap();
        db.ingest("pi", 1_793_400_000, "Europe/Berlin".parse().unwrap(), &frames, None).unwrap();
        let kept: Vec<u32> = db.conn.prepare("SELECT ring_ts FROM heart").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(kept, [real]);
    }

    #[test]
    fn health_import_stops_where_ring_data_starts_and_replaces_itself() {
        let db = loaded_db();
        let first: i64 = db.conn.query_row("SELECT min(ts) FROM heart", [], |r| r.get(0)).unwrap();
        let data = HealthImport { heart: vec![(first - 3600, 3600, 52), (first, 3600, 60)], ..Default::default() };
        assert_eq!(db.import_health(&data).unwrap(), [1, 0, 0, 0, 0]);
        assert_eq!(db.import_health(&data).unwrap(), [1, 0, 0, 0, 0]);
        let n: i64 = db.conn.query_row("SELECT count(*) FROM imported_heart", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn ring_local_time_becomes_utc() {
        let db = loaded_db();
        // Sleep started 2026-10-30 02:11:04 Berlin (CET, +1h) = 01:11:04 UTC.
        let (ts, off): (i64, i32) = db.conn.query_row("SELECT ts, utc_offset FROM sleep", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(chrono::DateTime::from_timestamp(ts, 0).unwrap().to_rfc3339(), "2026-10-30T01:11:04+00:00");
        assert_eq!(off, 3600);
    }
}
