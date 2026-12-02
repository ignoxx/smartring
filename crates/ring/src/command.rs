//! Everything the host is allowed to send to the ring. This is the only place frames for the
//! ring are built, so the allowlist is enforced by the type system: there is deliberately no
//! variant for `Health_Delete*` (0x0540–0x0552, 0x0568), factory reset (0x010E), OTA, or on-demand
//! measurements (0x032F, which light the LED).

use chrono::{Datelike, NaiveDateTime, Timelike};
use serde::Serialize;

use crate::frame::encode;

/// History queries, from `Constants.DATATYPE.Health_History*` in the SDK. The ring answers with
/// a header (record count), data frames (dataType + 0x0F), and a `0x0580` block trailer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum History {
    Sport,
    Sleep,
    Heart,
    Blood,
    All,
    Spo2,
    TempHumidity,
    Temp,
    AmbientLight,
    Fall,
    Monitoring,
    SportMode,
    Comprehensive,
    BodyData,
    Sedentary,
    Warning,
    Wearing,
}

impl History {
    /// Every history type, queried on each sync (even unsupported ones: we record everything).
    pub const ALL: [History; 17] = [
        History::Sport,
        History::Sleep,
        History::Heart,
        History::Blood,
        History::All,
        History::Spo2,
        History::TempHumidity,
        History::Temp,
        History::AmbientLight,
        History::Fall,
        History::Monitoring,
        History::SportMode,
        History::Comprehensive,
        History::BodyData,
        History::Sedentary,
        History::Warning,
        History::Wearing,
    ];

    pub fn query(self) -> u16 {
        match self {
            History::Sport => 0x0502,
            History::Sleep => 0x0504,
            History::Heart => 0x0506,
            History::Blood => 0x0508,
            History::All => 0x0509,
            History::Spo2 => 0x051A,
            History::TempHumidity => 0x051C,
            History::Temp => 0x051E,
            History::AmbientLight => 0x0520,
            History::Fall => 0x0529,
            History::Monitoring => 0x052B,
            History::SportMode => 0x052D,
            History::Comprehensive => 0x052F,
            History::BodyData => 0x0533,
            History::Sedentary => 0x0538,
            History::Warning => 0x053B,
            History::Wearing => 0x0566,
        }
    }

    pub fn from_query(data_type: u16) -> Option<History> {
        History::ALL.into_iter().find(|h| h.query() == data_type)
    }
}

/// Block trailer: ring → `[packets u16, bytes u16, crc16 u16]`, host acks `[0]` ok / `[4]` CRC fail.
pub const BLOCK: u16 = 0x0580;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `0x0200 "GC"`: id, firmware, battery.
    DeviceInfo,
    /// `0x0201 "GF"`: feature bitmap.
    Features,
    /// `0x020C`: today's steps, kcal, distance.
    Steps,
    /// `0x0100`: ring clock, local wall-clock time.
    SetClock(NaiveDateTime),
    /// `0x010C [1, 10]`: background HR every 10 min.
    HeartMonitor,
    /// `0x0126 [1, 10]`: background SpO₂ every 10 min.
    Spo2Monitor,
    /// `0x0120 [0, 1]`: temperature monitor off.
    TemperatureOff,
    History(History),
    BlockAck { crc_ok: bool },
}

impl Command {
    pub fn data_type(&self) -> u16 {
        match self {
            Command::DeviceInfo => 0x0200,
            Command::Features => 0x0201,
            Command::Steps => 0x020C,
            Command::SetClock(_) => 0x0100,
            Command::HeartMonitor => 0x010C,
            Command::Spo2Monitor => 0x0126,
            Command::TemperatureOff => 0x0120,
            Command::History(h) => h.query(),
            Command::BlockAck { .. } => BLOCK,
        }
    }

    pub fn payload(&self) -> Vec<u8> {
        match self {
            Command::DeviceInfo => b"GC".to_vec(),
            Command::Features => b"GF".to_vec(),
            Command::Steps | Command::History(_) => vec![],
            // TimeUtil.makeBleTime: year u16 LE, month, day, h, m, s, weekday (Mon = 0)
            Command::SetClock(t) => {
                let mut p = (t.year() as u16).to_le_bytes().to_vec();
                p.extend([
                    t.month() as u8,
                    t.day() as u8,
                    t.hour() as u8,
                    t.minute() as u8,
                    t.second() as u8,
                    t.weekday().num_days_from_monday() as u8,
                ]);
                p
            }
            Command::HeartMonitor | Command::Spo2Monitor => vec![1, 10],
            Command::TemperatureOff => vec![0, 1],
            Command::BlockAck { crc_ok } => vec![if *crc_ok { 0 } else { 4 }],
        }
    }

    pub fn frame(&self) -> Vec<u8> {
        encode(self.data_type(), &self.payload())
    }
}

/// One step of a sync, shared by the Pi and the browser sync page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Write and wait for a reply with the same dataType.
    Request(Command),
    /// Write a history query; if the header isn't empty, collect data frames until the
    /// `0x0580` trailer, then ack it.
    History(History),
}

/// The fixed sequence every sync runs. `now` is the syncing device's local wall-clock time.
pub fn sync_plan(now: NaiveDateTime) -> Vec<Step> {
    let mut steps = vec![
        Step::Request(Command::DeviceInfo),
        Step::Request(Command::Features),
        Step::Request(Command::Steps),
        Step::Request(Command::SetClock(now)),
        Step::Request(Command::HeartMonitor),
        Step::Request(Command::Spo2Monitor),
        Step::Request(Command::TemperatureOff),
    ];
    steps.extend(History::ALL.into_iter().map(Step::History));
    steps
}

/// A history header means "nothing to send" when it's `fc` (unsupported), `fe` (bad payload)
/// or a zero record count.
pub fn header_is_empty(payload: &[u8]) -> bool {
    payload.len() < 2 || payload[..2] == [0, 0] || payload == [0xfc] || payload == [0xfe]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    /// Guard rail: no command may ever hit delete, reset, OTA or measurement data types.
    #[test]
    fn plan_never_sends_destructive_commands() {
        let now = NaiveDate::from_ymd_opt(2026, 10, 29).unwrap().and_hms_opt(23, 39, 25).unwrap();
        let mut cmds: Vec<Command> = sync_plan(now)
            .into_iter()
            .map(|s| match s {
                Step::Request(c) => c,
                Step::History(h) => Command::History(h),
            })
            .collect();
        cmds.push(Command::BlockAck { crc_ok: true });
        for c in cmds {
            let dt = c.data_type();
            // Health_Delete* in the SDK: 1344–1362 (0x0540–0x0552) and 1384 (0x0568).
            assert!(!(0x0540..=0x0552).contains(&dt) && dt != 0x0568, "delete: {dt:04x}");
            assert!(dt != 0x010E && dt != 0x032F, "forbidden: {dt:04x}");
        }
    }

    #[test]
    fn set_clock_matches_prep_log() {
        // prep.py at 2026-10-29T23:39:25 (Thursday) sent `0100 ea070a1d17271903`
        let t = NaiveDate::from_ymd_opt(2026, 10, 29).unwrap().and_hms_opt(23, 39, 25).unwrap();
        assert_eq!(Command::SetClock(t).payload(), [0xea, 0x07, 0x0a, 0x1d, 0x17, 0x27, 0x19, 0x03]);
    }

    #[test]
    fn empty_headers() {
        assert!(header_is_empty(&[0xfc]));
        assert!(header_is_empty(&[0, 0]));
        assert!(!header_is_empty(&[0x50, 0, 3, 0, 0, 0, 0xe0, 1, 0, 0]));
    }
}
