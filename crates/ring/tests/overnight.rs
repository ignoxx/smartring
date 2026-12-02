//! Decoders against the real capture from the first overnight test (2026-10-29/30).
//! The log holds decoded payloads, so frames are rebuilt with `encode`.

use ring::decode::{Item, Stage};
use ring::{decode, encode, ring_local, Frame};

/// Splits the log into syncs (one per `=====  prep|dump` line) of received frames.
fn syncs() -> Vec<Vec<Frame>> {
    let log = include_str!("../../../research/ble-probe/overnight-2026-10-29.log");
    let mut out: Vec<Vec<Frame>> = Vec::new();
    for line in log.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            [_, "=====", "prep" | "dump", date, ..] if date.starts_with("20") => out.push(Vec::new()),
            [_, "<-", _chan, dt, rest @ ..] => {
                let dt = u16::from_str_radix(dt, 16).unwrap();
                let payload = rest.first().map(|h| hex(h)).unwrap_or_default();
                out.last_mut().unwrap().push(Frame::parse(&encode(dt, &payload)).unwrap());
            }
            _ => {}
        }
    }
    out
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn local(ts: u32) -> String {
    ring_local(ts).format("%Y-%m-%d %H:%M:%S").to_string()
}

#[test]
fn evening_prep_dump() {
    let items = decode(&syncs()[0]);
    let Some(Item::Device(d)) = items.first() else { panic!("no device info: {items:?}") };
    assert_eq!((d.device_id, d.firmware.as_str(), d.battery_pct), (163, "1.10", 100));

    let sport: Vec<_> = items.iter().filter_map(|i| if let Item::Sport(s) = i { Some(s) } else { None }).collect();
    assert_eq!(sport.len(), 1);
    assert_eq!((local(sport[0].start).as_str(), sport[0].steps, sport[0].distance_m, sport[0].kcal), ("2026-10-29 16:30:00", 85, 58, 5));

    let heart: Vec<_> = items.iter().filter_map(|i| if let Item::Heart(h) = i { Some(h) } else { None }).collect();
    assert_eq!(heart.iter().map(|h| h.bpm).collect::<Vec<_>>(), [92, 82, 70]);
    assert_eq!(local(heart[0].ts), "2026-10-29 17:00:28");
}

#[test]
fn morning_dump() {
    let items = decode(&syncs()[1]);
    assert!(!items.iter().any(|i| matches!(i, Item::BadBlock { .. })), "a block failed verification");

    let count = |f: fn(&Item) -> bool| items.iter().filter(|i| f(i)).count();
    assert_eq!(count(|i| matches!(i, Item::Heart(_))), 80);
    assert_eq!(count(|i| matches!(i, Item::Blood(_))), 81);
    assert_eq!(count(|i| matches!(i, Item::Vitals(_))), 80);

    let Some(Item::Steps(s)) = items.iter().find(|i| matches!(i, Item::Steps(_))) else { panic!() };
    assert_eq!((s.steps, s.kcal, s.distance_m), (250, 16, 171));

    let sleeps: Vec<_> = items.iter().filter_map(|i| if let Item::Sleep(s) = i { Some(s) } else { None }).collect();
    assert_eq!(sleeps.len(), 1);
    let night = sleeps[0];
    assert_eq!((local(night.start).as_str(), local(night.end).as_str()), ("2026-10-30 02:11:04", "2026-10-30 08:17:10"));
    assert_eq!((night.rem_secs, night.deep_secs, night.light_secs), (4495, 3719, 13730));
    assert_eq!(night.stages.len(), 32);
    assert_eq!((night.stages[0].stage, night.stages[0].secs), (Stage::Light, 1263));
    // Stages tile the session: each starts where the previous one ended (±1 s rounding).
    for w in night.stages.windows(2) {
        assert!((w[1].ts as i64 - (w[0].ts + w[0].secs) as i64).abs() <= 1, "{w:?}");
    }
    let per_stage = |st: Stage| night.stages.iter().filter(|s| s.stage == st).map(|s| s.secs).sum::<u32>();
    assert_eq!((per_stage(Stage::Rem), per_stage(Stage::Deep), per_stage(Stage::Light)), (night.rem_secs, night.deep_secs, night.light_secs));
}

#[test]
fn corrupted_block_is_skipped() {
    let mut frames = syncs()[1].clone();
    let i = frames.iter().position(|f| f.data_type == 0x0515).unwrap();
    frames[i].payload[5] ^= 0xff;
    let items = decode(&frames);
    assert!(items.iter().any(|i| matches!(i, Item::BadBlock { history: ring::History::Heart })));
    assert!(!items.iter().any(|i| matches!(i, Item::Heart(_))));
}
