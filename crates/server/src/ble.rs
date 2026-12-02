//! Pi-side BLE sync. Scans passively; when the ring advertises and the last successful sync is
//! over 30 minutes old, connects, runs `ring::sync_plan`, disconnects and ingests the raw frames.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use btleplug::api::{Central, CentralEvent, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager, Peripheral, PeripheralId};
use chrono::Utc;
use futures::StreamExt;
use ring::decode::trailer_ok;
use ring::{sync_plan, Command, Frame, Step, BLOCK};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::db::{Dir, RawFrame};
use crate::AppState;

const WRITE: Uuid = Uuid::from_u128(0xbe940001_7333_be46_b7ae_689e71722bd5);
const EXTRA: Uuid = Uuid::from_u128(0xbe940003_7333_be46_b7ae_689e71722bd5);
const SYNC_EVERY: Duration = Duration::from_secs(30 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(2 * 60);

/// Runs forever. Errors are logged and retried; the server keeps working without Bluetooth.
pub async fn run(state: Arc<AppState>) {
    loop {
        if let Err(e) = scan_loop(&state).await {
            tracing::warn!("ble: {e:#}, restarting in 60 s");
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

async fn scan_loop(state: &AppState) -> Result<()> {
    let manager = Manager::new().await?;
    let adapter = manager.adapters().await?.into_iter().next().ok_or_else(|| anyhow!("no Bluetooth adapter"))?;
    let mut events = adapter.events().await?;
    adapter.start_scan(ScanFilter::default()).await?;
    tracing::info!("ble: scanning for {}", state.config.ring_name);
    let mut ring: Option<PeripheralId> = None;
    let mut last_attempt: Option<Instant> = None;
    // Set by `POST /api/sync/pi`: sync at the next sighting even if the last sync is recent.
    let mut forced = false;
    let mut last_done: Option<Instant> = None;
    loop {
        let seen = tokio::select! {
            ev = events.next() => match ev.ok_or_else(|| anyhow!("event stream ended"))? {
                CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id) => {
                    if ring.as_ref() == Some(&id) || is_ring(&adapter, &id, &state.config.ring_name).await {
                        let now = Utc::now().timestamp();
                        let prev = state.ring_seen_at.lock().unwrap().replace(now);
                        if prev.is_none_or(|t| now - t > 60) {
                            let rssi = match adapter.peripheral(&id).await { Ok(p) => p.properties().await.ok().flatten().and_then(|x| x.rssi), Err(_) => None };
                            tracing::info!("ble: ring seen, rssi {rssi:?}");
                        }
                        ring = Some(id);
                        true
                    } else { false }
                }
                _ => false,
            },
            _ = state.sync_now.notified() => {
                // A request that arrived while a sync ran was already answered by that sync.
                if last_done.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                    false
                } else {
                    forced = true;
                    last_attempt = None;
                    // Only act right away if the ring advertised in the last minute.
                    state.ring_seen_at.lock().unwrap().is_some_and(|t| Utc::now().timestamp() - t < 60)
                }
            }
        };
        let Some(id) = ring.clone().filter(|_| seen) else { continue };
        if last_attempt.is_some_and(|t| t.elapsed() < RETRY_AFTER) || !(forced || sync_due(state)?) {
            continue;
        }
        forced = false;
        last_attempt = Some(Instant::now());
        adapter.stop_scan().await.ok();
        let p = adapter.peripheral(&id).await?;
        let started_at = Utc::now().timestamp();
        let mut frames = Vec::new();
        let result = tokio::time::timeout(Duration::from_secs(300), sync(&p, state, &mut frames)).await.unwrap_or_else(|_| Err(anyhow!("sync timed out")));
        p.disconnect().await.ok();
        last_done = Some(Instant::now());
        let error = result.as_ref().err().map(|e| format!("{e:#}"));
        match &error {
            None => tracing::info!("ble: sync ok, {} frames", frames.len()),
            Some(e) => tracing::warn!("ble: sync failed after {} frames: {e}", frames.len()),
        }
        // Store every attempt, even partial or empty ones: raw frames are never thrown away and
        // failed attempts show up in Settings → Recent syncs.
        state.db.lock().unwrap().ingest("pi", started_at, state.config.tz, &frames, error.as_deref())?;
        adapter.start_scan(ScanFilter::default()).await?;
    }
}

async fn is_ring(adapter: &Adapter, id: &PeripheralId, name: &str) -> bool {
    let Ok(p) = adapter.peripheral(id).await else { return false };
    matches!(p.properties().await, Ok(Some(props)) if props.local_name.as_deref() == Some(name))
}

fn sync_due(state: &AppState) -> Result<bool> {
    let last: Option<i64> = state.db.lock().unwrap().conn.query_row("SELECT max(started_at) FROM syncs WHERE ok = 1", [], |r| r.get(0))?;
    Ok(last.is_none_or(|t| Utc::now().timestamp() - t >= SYNC_EVERY.as_secs() as i64))
}

/// Where commands go: the ring's write characteristic, or a fake ring in tests.
trait Writer {
    async fn write(&mut self, bytes: &[u8]) -> Result<()>;
}

struct Gatt<'a> {
    p: &'a Peripheral,
    c: Characteristic,
}

impl Writer for Gatt<'_> {
    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        Ok(self.p.write(&self.c, bytes, WriteType::WithResponse).await?)
    }
}

/// A writer plus the channel of notifications, recording every frame both ways.
struct Link<'a, W: Writer> {
    writer: W,
    rx: mpsc::UnboundedReceiver<(Vec<u8>, i64)>,
    frames: &'a mut Vec<RawFrame>,
}

impl<W: Writer> Link<'_, W> {
    async fn send(&mut self, bytes: Vec<u8>) -> Result<()> {
        self.writer.write(&bytes).await.with_context(|| format!("write {:02x}{:02x}", bytes[0], bytes[1]))?;
        self.frames.push(RawFrame { received_at_ms: Utc::now().timestamp_millis(), dir: Dir::Tx, bytes });
        Ok(())
    }

    /// Next parsed frame within `timeout`, or None. Every notification is recorded raw.
    async fn recv(&mut self, timeout: Duration) -> Result<Option<Frame>> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            match tokio::time::timeout_at(deadline, self.rx.recv()).await {
                Err(_) => return Ok(None),
                Ok(None) => bail!("notification stream closed (ring disconnected?)"),
                Ok(Some((bytes, at))) => {
                    let parsed = Frame::parse(&bytes).ok();
                    self.frames.push(RawFrame { received_at_ms: at, dir: Dir::Rx, bytes });
                    if parsed.is_some() {
                        return Ok(parsed);
                    }
                }
            }
        }
    }

    /// Waits for a frame of `data_type`, skipping others.
    async fn expect(&mut self, data_type: u16, timeout: Duration) -> Result<Option<Frame>> {
        let deadline = tokio::time::Instant::now() + timeout;
        while let Some(left) = deadline.checked_duration_since(tokio::time::Instant::now()) {
            match self.recv(left).await? {
                Some(f) if f.data_type == data_type => return Ok(Some(f)),
                Some(_) => {}
                None => return Ok(None),
            }
        }
        Ok(None)
    }
}

/// Polls BlueZ until the ring's sync characteristics are exported (up to 60 s), or the link drops.
async fn services_ready(p: &Peripheral) -> bool {
    for _ in 0..60 {
        if !p.is_connected().await.unwrap_or(false) {
            return false;
        }
        if p.discover_services().await.is_ok() {
            let chars = p.characteristics();
            if [WRITE, EXTRA].iter().all(|u| chars.iter().any(|c| c.uuid == *u)) {
                return true;
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    false
}

async fn sync(p: &Peripheral, state: &AppState, frames: &mut Vec<RawFrame>) -> Result<()> {
    // The ring advertises slowly and weakly; BlueZ often aborts the first LE connect attempt
    // (`le-connection-abort-by-local`), so retry a few times within the same sighting.
    for attempt in 1..=3 {
        tracing::info!("ble: connecting (attempt {attempt})");
        match p.connect().await {
            Ok(()) => break,
            // bluez-async gives up after 5 s of service discovery, but at the ring's weak signal
            // each ATT round trip takes ~1 s, so BlueZ needs longer. Keep the link and wait.
            Err(e) if p.is_connected().await.unwrap_or(false) => {
                tracing::info!("ble: {e}, link is up, waiting for services");
                if services_ready(p).await {
                    break;
                }
                p.disconnect().await.ok();
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) if attempt < 3 => {
                tracing::warn!("ble: connect failed: {e}");
                // A timed-out attempt can still be pending in BlueZ ("Operation already in progress").
                p.disconnect().await.ok();
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) => return Err(anyhow::Error::from(e).context("connect")),
        }
    }
    p.discover_services().await.context("discover services")?;
    let chars = p.characteristics();
    let find = |u: Uuid| chars.iter().find(|c| c.uuid == u).cloned().ok_or_else(|| anyhow!("characteristic {u} missing"));
    let (write, extra) = (find(WRITE)?, find(EXTRA)?);
    tracing::info!("ble: connected, {} characteristics", chars.len());
    p.subscribe(&write).await.context("subscribe be940001")?;
    p.subscribe(&extra).await.context("subscribe be940003")?;
    tracing::info!("ble: subscribed");
    let (tx, rx) = mpsc::unbounded_channel();
    let mut stream = p.notifications().await?;
    let pump = tokio::spawn(async move {
        while let Some(n) = stream.next().await {
            if tx.send((n.value, Utc::now().timestamp_millis())).is_err() {
                break;
            }
        }
    });
    let mut link = Link { writer: Gatt { p, c: write }, rx, frames };
    let now = Utc::now().with_timezone(&state.config.tz).naive_local();
    let result = run_plan(&mut link, sync_plan(now)).await;
    pump.abort();
    result
}

async fn run_plan<W: Writer>(link: &mut Link<'_, W>, plan: Vec<Step>) -> Result<()> {
    for step in plan {
        match step {
            Step::Request(cmd) => {
                link.send(cmd.frame()).await?;
                if link.expect(cmd.data_type(), Duration::from_secs(3)).await?.is_none() {
                    tracing::debug!("ble: no reply to {:04x}", cmd.data_type());
                }
            }
            Step::History(h) => {
                link.send(Command::History(h).frame()).await?;
                let Some(header) = link.expect(h.query(), Duration::from_secs(4)).await? else { continue };
                if ring::command::header_is_empty(&header.payload) {
                    continue;
                }
                // Collect data frames until the trailer, then verify and ack like the app does.
                let mut data = Vec::new();
                let mut packets = 0u16;
                let trailer = loop {
                    match link.recv(Duration::from_secs(30)).await? {
                        None => bail!("no block trailer for {h:?}"),
                        Some(f) if f.data_type == BLOCK => break f,
                        Some(f) => {
                            data.extend_from_slice(&f.payload);
                            packets += 1;
                        }
                    }
                };
                let ok = trailer_ok(&trailer.payload, packets, &data);
                if !ok {
                    tracing::warn!("ble: {h:?} block failed verification");
                }
                link.send(Command::BlockAck { crc_ok: ok }.frame()).await?;
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::overnight_syncs;
    use std::collections::HashMap;

    /// Replays the ring's answers from the overnight log: each command we write gets the frames
    /// the real ring sent after the same command (header, data, trailer). Unanswered commands
    /// (like `0x051A`) just time out, as on the real ring.
    struct FakeRing {
        tx: mpsc::UnboundedSender<(Vec<u8>, i64)>,
        replies: HashMap<u16, Vec<Vec<u8>>>,
        acks: Vec<u8>,
    }

    impl Writer for FakeRing {
        async fn write(&mut self, bytes: &[u8]) -> Result<()> {
            let f = Frame::parse(bytes).unwrap();
            if f.data_type == BLOCK {
                self.acks.push(f.payload[0]);
            }
            for r in self.replies.get(&f.data_type).into_iter().flatten() {
                self.tx.send((r.clone(), 0)).unwrap();
            }
            Ok(())
        }
    }

    /// Groups the morning dump's received frames by the command that triggered them: a reply or a
    /// history header starts a group, unless we're inside a block (data frames up to `0x0580`).
    fn replies() -> HashMap<u16, Vec<Vec<u8>>> {
        let mut out: HashMap<u16, Vec<Vec<u8>>> = HashMap::new();
        let (mut current, mut in_block) = (0, false);
        for f in &overnight_syncs()[1] {
            let parsed = Frame::parse(&f.bytes).unwrap();
            if !in_block {
                current = parsed.data_type;
                in_block = ring::History::from_query(current).is_some() && !ring::command::header_is_empty(&parsed.payload);
            } else if parsed.data_type == BLOCK {
                in_block = false;
            }
            out.entry(current).or_default().push(f.bytes.clone());
        }
        out
    }

    #[tokio::test(start_paused = true)]
    async fn plan_against_replayed_ring() {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut frames = Vec::new();
        let now = chrono::NaiveDate::from_ymd_opt(2026, 10, 30).unwrap().and_hms_opt(14, 17, 47).unwrap();
        let mut link = Link { writer: FakeRing { tx, replies: replies(), acks: vec![] }, rx, frames: &mut frames };
        run_plan(&mut link, sync_plan(now)).await.unwrap();
        // Sport, sleep, heart, blood and all each sent a block; every one verified.
        assert_eq!(link.writer.acks, [0, 0, 0, 0, 0]);
        drop(link);

        // What the Pi stores decodes to the same night as the original capture.
        let db = crate::db::Db::open(":memory:").unwrap();
        db.ingest("pi", now.and_utc().timestamp(), "Europe/Berlin".parse().unwrap(), &frames, None).unwrap();
        let count = |t: &str| db.conn.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((count("heart"), count("sleep"), count("sleep_stage"), count("device"), count("steps_now")), (80, 1, 32, 1, 1));
    }
}
