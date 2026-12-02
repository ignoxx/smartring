//! Decoders for what the ring sends back, ported from the SDK's `DataUnpack`
//! (`unpackHealthData`, `unpackDeviceInfoData`, `unpackGetNowSport`).
//!
//! Input is the ordered list of frames received during one sync. History data arrives as
//! header → data frames → `0x0580` trailer; records can span frames (sleep sessions do), so
//! data payloads are concatenated per block and decoded only when the trailer's packet count,
//! byte count and CRC all match.

use chrono::{Duration, NaiveDate, NaiveDateTime};

use crate::command::{header_is_empty, History, BLOCK};
use crate::frame::{crc16, Frame};

/// Bump whenever decoding or what gets stored changes: the server rebuilds decoded tables from raw frames.
pub const DECODER_VERSION: u32 = 2;

/// Ring timestamps are seconds since 2000-01-01 in the ring's local wall-clock time.
pub fn ring_local(ts: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2000, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap() + Duration::seconds(ts as i64)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub device_id: u16,
    /// e.g. "1.10"
    pub firmware: String,
    pub battery_state: u8,
    pub battery_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowSteps {
    pub steps: u32,
    pub kcal: u16,
    pub distance_m: u16,
}

/// `0x0515`: `[ts, mode, bpm]`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heart {
    pub ts: u32,
    pub mode: u8,
    pub bpm: u8,
}

/// `0x0511`: `[start, end, steps u16, distance u16, kcal u16]`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sport {
    pub start: u32,
    pub end: u32,
    pub steps: u16,
    pub distance_m: u16,
    pub kcal: u16,
}

/// `0x0517`: `[ts, inflated, sbp, dbp, hr]`. Estimated from HR, not measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blood {
    pub ts: u32,
    pub inflated: u8,
    pub sbp: u8,
    pub dbp: u8,
    pub hr: u8,
}

/// `0x0518` "all": the ring's 10-minute composite. Everything except HR and steps is derived
/// from HR by the ring (see NOTES.md → Measurements).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vitals {
    pub ts: u32,
    pub steps: u16,
    pub hr: u8,
    pub sbp: u8,
    pub dbp: u8,
    pub spo2: u8,
    pub resp: u8,
    pub hrv: u8,
    pub cvrr: u8,
    pub temp_int: u8,
    pub temp_frac: u8,
    pub fat_int: u8,
    pub fat_frac: u8,
    pub sugar: u8,
    /// Bytes 18–19, unknown.
    pub extra: u16,
}

/// `0x0529` (SpO₂ history data): `[ts, type, value]`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spo2 {
    pub ts: u32,
    pub kind: u8,
    pub value: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Deep,
    Light,
    Rem,
    Awake,
    Unknown(u8),
}

impl Stage {
    fn from_byte(b: u8) -> Stage {
        match b {
            0xf1 => Stage::Deep,
            0xf2 => Stage::Light,
            0xf3 => Stage::Rem,
            0xf4 => Stage::Awake,
            b => Stage::Unknown(b),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Deep => "deep",
            Stage::Light => "light",
            Stage::Rem => "rem",
            Stage::Awake => "awake",
            Stage::Unknown(_) => "unknown",
        }
    }

    pub fn parse(s: &str) -> Stage {
        match s {
            "deep" => Stage::Deep,
            "light" => Stage::Light,
            "rem" => Stage::Rem,
            "awake" => Stage::Awake,
            _ => Stage::Unknown(0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SleepStage {
    pub stage: Stage,
    pub ts: u32,
    pub secs: u32,
}

/// `0x0513`: 20-byte header `[af fa, len u16, start, end, marker u16, …]` then 8-byte stages
/// `[stage, ts u32, secs u24]`. With marker `ffff` the totals are `[rem s, deep s, light s]`;
/// otherwise (older firmware) `[light count, deep min, light min]` and REM is unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SleepSession {
    pub start: u32,
    pub end: u32,
    pub rem_secs: u32,
    pub deep_secs: u32,
    pub light_secs: u32,
    pub stages: Vec<SleepStage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Device(DeviceInfo),
    Steps(NowSteps),
    Heart(Heart),
    Sport(Sport),
    Blood(Blood),
    Vitals(Vitals),
    Spo2(Spo2),
    Sleep(SleepSession),
    /// A verified block of a history type we don't decode yet (kept raw upstream anyway).
    Unknown { history: History, bytes: Vec<u8> },
    /// A block whose trailer didn't match: skipped, the ring will send it again next sync.
    BadBlock { history: History },
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Checks a `0x0580` trailer `[packets u16, bytes u16, crc16 u16]` against the received data.
pub fn trailer_ok(trailer: &[u8], packets: u16, data: &[u8]) -> bool {
    trailer.len() >= 6 && u16_at(trailer, 0) == packets && u16_at(trailer, 2) as usize == data.len() && u16_at(trailer, 4) == crc16(data)
}

/// Decodes the frames of one sync, in the order they were received.
pub fn decode<'a>(frames: impl IntoIterator<Item = &'a Frame>) -> Vec<Item> {
    let mut out = Vec::new();
    let mut block: Option<(History, Vec<u8>, u16)> = None;
    for f in frames {
        if let Some((history, data, packets)) = &mut block {
            if f.data_type != BLOCK {
                data.extend_from_slice(&f.payload);
                *packets += 1;
                continue;
            }
            if trailer_ok(&f.payload, *packets, data) {
                out.extend(decode_block(*history, data));
            } else {
                out.push(Item::BadBlock { history: *history });
            }
            block = None;
            continue;
        }
        match f.data_type {
            0x0200 => out.extend(device_info(&f.payload).map(Item::Device)),
            0x020C => out.extend(now_steps(&f.payload).map(Item::Steps)),
            dt => {
                if let Some(h) = History::from_query(dt) {
                    if !header_is_empty(&f.payload) {
                        block = Some((h, Vec::new(), 0));
                    }
                }
            }
        }
    }
    out
}

fn device_info(p: &[u8]) -> Option<DeviceInfo> {
    (p.len() >= 6).then(|| DeviceInfo {
        device_id: u16_at(p, 0),
        firmware: format!("{}.{:02}", p[3], p[2]),
        battery_state: p[4],
        battery_pct: p[5],
    })
}

fn now_steps(p: &[u8]) -> Option<NowSteps> {
    (p.len() > 6).then(|| NowSteps {
        steps: p[0] as u32 | (p[1] as u32) << 8 | (p[2] as u32) << 16,
        kcal: u16_at(p, 3),
        distance_m: u16_at(p, 5),
    })
}

fn decode_block(history: History, d: &[u8]) -> Vec<Item> {
    match history {
        History::Sport => d
            .chunks_exact(14)
            .map(|r| Item::Sport(Sport { start: u32_at(r, 0), end: u32_at(r, 4), steps: u16_at(r, 8), distance_m: u16_at(r, 10), kcal: u16_at(r, 12) }))
            .collect(),
        History::Heart => d.chunks_exact(6).map(|r| Item::Heart(Heart { ts: u32_at(r, 0), mode: r[4], bpm: r[5] })).collect(),
        History::Blood => d
            .chunks_exact(8)
            .map(|r| Item::Blood(Blood { ts: u32_at(r, 0), inflated: r[4], sbp: r[5], dbp: r[6], hr: r[7] }))
            .collect(),
        History::All => d
            .chunks_exact(20)
            .map(|r| {
                Item::Vitals(Vitals {
                    ts: u32_at(r, 0),
                    steps: u16_at(r, 4),
                    hr: r[6],
                    sbp: r[7],
                    dbp: r[8],
                    spo2: r[9],
                    resp: r[10],
                    hrv: r[11],
                    cvrr: r[12],
                    temp_int: r[13],
                    temp_frac: r[14],
                    fat_int: r[15],
                    fat_frac: r[16],
                    sugar: r[17],
                    extra: u16_at(r, 18),
                })
            })
            .collect(),
        History::Spo2 => d.chunks_exact(6).map(|r| Item::Spo2(Spo2 { ts: u32_at(r, 0), kind: r[4], value: r[5] })).collect(),
        History::Sleep => sleep_sessions(d).into_iter().map(Item::Sleep).collect(),
        h => vec![Item::Unknown { history: h, bytes: d.to_vec() }],
    }
}

fn sleep_sessions(d: &[u8]) -> Vec<SleepSession> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 20 <= d.len() {
        let len = (u16_at(d, i + 2) as usize).max(20);
        let marker = u16_at(d, i + 12);
        let (rem_secs, deep_secs, light_secs) = if marker == 0xFFFF {
            (u16_at(d, i + 14) as u32, u16_at(d, i + 16) as u32, u16_at(d, i + 18) as u32)
        } else {
            (0, u16_at(d, i + 16) as u32 * 60, u16_at(d, i + 18) as u32 * 60)
        };
        let mut stages = Vec::new();
        let end = (i + len).min(d.len());
        let mut j = i + 20;
        while j + 8 <= end {
            stages.push(SleepStage {
                stage: Stage::from_byte(d[j]),
                ts: u32_at(d, j + 1),
                secs: d[j + 5] as u32 | (d[j + 6] as u32) << 8 | (d[j + 7] as u32) << 16,
            });
            j += 8;
        }
        // The SDK drops stages with a repeated start time.
        let mut seen = std::collections::HashSet::new();
        stages.retain(|s| seen.insert(s.ts));
        out.push(SleepSession { start: u32_at(d, i + 4), end: u32_at(d, i + 8), rem_secs, deep_secs, light_secs, stages });
        i = j.max(i + 20);
    }
    out
}
