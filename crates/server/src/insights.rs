//! Layer 3: corrections and scores, pure functions over decoded records (NOTES.md → v1 spec).
//! Everything here is recomputed on request, so changing a formula needs no migration.

use chrono::{DateTime, NaiveDate, Timelike};
use ring::decode::Stage;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A ring sleep session with UTC times (`utc_offset` = zone offset in seconds when it started).
/// `imported` sessions come from the SmartHealth backfill: start/end only (all time counted as
/// `light_s`, no stages) and hourly HR.
#[derive(Debug, Clone)]
pub struct Session {
    pub imported: bool,
    pub start: i64,
    pub end: i64,
    pub utc_offset: i32,
    pub rem_s: i64,
    pub deep_s: i64,
    pub light_s: i64,
    pub stages: Vec<StageSpan>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct StageSpan {
    pub ts: i64,
    pub secs: i64,
    #[ts(type = "\"deep\" | \"light\" | \"rem\" | \"awake\" | \"unknown\"")]
    #[serde(serialize_with = "stage_str")]
    pub stage: Stage,
}

fn stage_str<S: serde::Serializer>(s: &Stage, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(s.as_str())
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct Hr {
    pub ts: i64,
    pub bpm: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Sex {
    Male,
    Female,
}

/// User settings, stored as JSON in the `settings` table.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Profile {
    pub age: Option<u32>,
    pub sex: Option<Sex>,
    pub waist_cm: Option<u32>,
    pub activity: Option<String>,
    /// Sleep score's full-marks duration.
    pub sleep_target_h: f64,
    /// Set once the onboarding screen was completed or skipped.
    pub onboarded: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Profile { age: None, sex: None, waist_cm: None, activity: None, sleep_target_h: 8.0, onboarded: false }
    }
}

/// HR this far above the night's resting HR while the ring says asleep = probably awake.
pub const AWAKE_MARGIN_BPM: f64 = 25.0;
/// Background HR is sampled every 10 minutes; a reading covers at most this long.
const READING_SPAN_S: i64 = 600;

pub fn local_date(ts: i64, utc_offset: i32) -> NaiveDate {
    DateTime::from_timestamp(ts + utc_offset as i64, 0).unwrap().date_naive()
}

/// Splits sessions into nights (longest session per wake-up date) and naps.
pub fn split_nights(mut sessions: Vec<Session>) -> (Vec<Session>, Vec<Session>) {
    sessions.sort_by_key(|s| (local_date(s.end, s.utc_offset), std::cmp::Reverse(s.end - s.start)));
    let (mut nights, mut naps) = (Vec::new(), Vec::new());
    for s in sessions {
        let date = local_date(s.end, s.utc_offset);
        if nights.last().is_some_and(|n: &Session| local_date(n.end, n.utc_offset) == date) {
            naps.push(s);
        } else {
            nights.push(s);
        }
    }
    (nights, naps)
}

/// Lowest average of 3 consecutive readings (≈30 min) during the session. Imported nights only
/// have hourly HR, so there it's the lowest single reading (matched the Apple Watch's lowest
/// sleeping HR within 1.5 bpm over 57 nights, see NOTES.md).
pub fn resting_hr(s: &Session, hr: &[Hr]) -> Option<f64> {
    let inside: Vec<&Hr> = hr.iter().filter(|h| h.ts >= s.start && h.ts <= s.end && h.bpm > 0).collect();
    if s.imported {
        return inside.iter().map(|h| h.bpm as f64).min_by(f64::total_cmp);
    }
    inside
        .windows(3)
        .filter(|w| w[2].ts - w[0].ts <= 3 * READING_SPAN_S)
        .map(|w| w.iter().map(|h| h.bpm as f64).sum::<f64>() / 3.0)
        .min_by(f64::total_cmp)
}

fn stage_at(s: &Session, ts: i64) -> Option<Stage> {
    s.stages.iter().find(|st| ts >= st.ts && ts < st.ts + st.secs).map(|st| st.stage)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Span {
    pub start: i64,
    pub end: i64,
}

/// The v1 correction: readings > resting + 25 bpm while the ring reports sleep. Each reading
/// covers until the next one, at most 10 minutes, clipped to the session.
pub fn probably_awake(s: &Session, hr: &[Hr], rhr: f64) -> Vec<Span> {
    let inside: Vec<&Hr> = hr.iter().filter(|h| h.ts >= s.start && h.ts < s.end).collect();
    let mut out: Vec<Span> = Vec::new();
    for (i, h) in inside.iter().enumerate() {
        let asleep = !matches!(stage_at(s, h.ts), Some(Stage::Awake) | None);
        if h.bpm as f64 <= rhr + AWAKE_MARGIN_BPM || !asleep {
            continue;
        }
        let next = inside.get(i + 1).map_or(s.end, |n| n.ts);
        let span = Span { start: h.ts, end: next.min(h.ts + READING_SPAN_S).min(s.end) };
        match out.last_mut() {
            Some(last) if last.end >= span.start => last.end = span.end,
            _ => out.push(span),
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Part {
    pub points: f64,
    pub max: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SleepScore {
    pub total: u32,
    pub duration: Part,
    pub composition: Part,
    pub regularity: Part,
}

/// Minutes of the clock with a 12:00 → 12:00 day, so bedtimes around midnight don't wrap.
fn clock_minutes_from_noon(ts: i64, utc_offset: i32) -> f64 {
    let t = DateTime::from_timestamp(ts + utc_offset as i64, 0).unwrap();
    ((t.hour() as f64 * 60.0 + t.minute() as f64) + 12.0 * 60.0) % (24.0 * 60.0)
}

fn std_dev(xs: &[f64]) -> f64 {
    let mean = xs.iter().sum::<f64>() / xs.len() as f64;
    (xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / xs.len() as f64).sqrt()
}

/// Sleep = 50 duration + 30 deep/REM share + 20 regularity. `week` = this night plus up to six
/// earlier ones (bed and wake times only). Imported nights have no stages: their composition part
/// is out of 0 and duration + regularity are scaled from 70 to 100.
pub fn sleep_score(s: &Session, probably_awake_s: i64, target_h: f64, week: &[&Session]) -> SleepScore {
    let asleep = (s.rem_s + s.deep_s + s.light_s) as f64;
    let effective = (asleep - probably_awake_s as f64).max(0.0);
    let target = target_h * 3600.0;
    let duration = 50.0 * (effective / target).min(1.0);
    let share = if asleep > 0.0 { (s.deep_s + s.rem_s) as f64 / asleep } else { 0.0 };
    let composition = if s.imported { 0.0 } else { 30.0 * (share / 0.4).min(1.0) };
    let (regularity, reg_detail) = if week.len() < 2 {
        (20.0, "Needs 2+ nights; full marks until then".to_string())
    } else {
        let bed: Vec<f64> = week.iter().map(|n| clock_minutes_from_noon(n.start, n.utc_offset)).collect();
        let wake: Vec<f64> = week.iter().map(|n| clock_minutes_from_noon(n.end, n.utc_offset)).collect();
        let sd = (std_dev(&bed) + std_dev(&wake)) / 2.0;
        (20.0 * (1.0 - sd / 60.0).clamp(0.0, 1.0), format!("Bed/wake times vary ±{sd:.0} min over {} nights", week.len()))
    };
    let h = |secs: f64| {
        let m = (secs / 60.0).round() as i64;
        if m >= 60 { format!("{}h {:02}m", m / 60, m % 60) } else { format!("{m}m") }
    };
    let scale = if s.imported { 100.0 / 70.0 } else { 1.0 };
    SleepScore {
        total: ((duration + composition + regularity) * scale).round() as u32,
        duration: Part {
            points: duration,
            max: 50.0,
            detail: format!("{} of {target_h}h target{}", h(effective), if probably_awake_s > 0 { format!(" (−{} probably awake)", h(probably_awake_s as f64)) } else { String::new() }),
        },
        composition: if s.imported {
            Part { points: 0.0, max: 0.0, detail: "No stages in imported nights".into() }
        } else {
            Part { points: composition, max: 30.0, detail: format!("Deep + REM {:.0} % (full marks at 40 %)", share * 100.0) }
        },
        regularity: Part { points: regularity, max: 20.0, detail: reg_detail },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Zone {
    Green,
    Yellow,
    Red,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Recovery {
    /// None while calibrating.
    pub score: Option<u32>,
    pub zone: Option<Zone>,
    /// Nights with a resting HR so far, while fewer than 7.
    pub calibrating: Option<u32>,
    pub resting_hr: Option<f64>,
    pub baseline: Option<f64>,
    pub rhr: Part,
    pub sleep: Part,
}

pub const CALIBRATION_NIGHTS: usize = 7;

/// Recovery = 70 % resting HR vs baseline + 30 % sleep score. Resting HR at baseline gives 70/100,
/// each bpm below adds 6, each bpm above takes 6.
pub fn recovery(rhr: Option<f64>, history: &[f64], sleep: u32) -> Recovery {
    let baseline = (!history.is_empty()).then(|| history.iter().sum::<f64>() / history.len() as f64);
    let nights = history.len() + rhr.is_some() as usize;
    let rhr_points = match (rhr, baseline) {
        (Some(r), Some(b)) => (70.0 + (b - r) * 6.0).clamp(0.0, 100.0),
        _ => 0.0,
    };
    let sleep_part = Part { points: 0.3 * sleep as f64, max: 30.0, detail: format!("Sleep score {sleep}") };
    let rhr_part = Part {
        points: 0.7 * rhr_points,
        max: 70.0,
        detail: match (rhr, baseline) {
            (Some(r), Some(b)) => format!("Resting HR {r:.0} vs {b:.0} bpm baseline"),
            (Some(r), None) => format!("Resting HR {r:.0} bpm, no baseline yet"),
            _ => "No resting HR last night".into(),
        },
    };
    if nights < CALIBRATION_NIGHTS || rhr.is_none() {
        return Recovery { score: None, zone: None, calibrating: Some(nights as u32), resting_hr: rhr, baseline, rhr: rhr_part, sleep: sleep_part };
    }
    let score = (rhr_part.points + sleep_part.points).round() as u32;
    let zone = match score {
        67.. => Zone::Green,
        34..=66 => Zone::Yellow,
        _ => Zone::Red,
    };
    Recovery { score: Some(score), zone: Some(zone), calibrating: None, resting_hr: rhr, baseline, rhr: rhr_part, sleep: sleep_part }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FitnessAge {
    pub vo2max: f64,
    pub hr_max: f64,
    pub resting_hr: f64,
    pub fitness_age: f64,
}

/// Mean VO₂max by age from the HUNT fitness study (Loe et al. 2013), at decade midpoints,
/// approximate. Fitness age = the age whose mean equals your estimate.
const HUNT_MALE: [(f64, f64); 7] = [(25.0, 54.4), (35.0, 48.9), (45.0, 47.0), (55.0, 42.6), (65.0, 39.0), (75.0, 35.2), (85.0, 30.0)];
const HUNT_FEMALE: [(f64, f64); 7] = [(25.0, 43.0), (35.0, 40.0), (45.0, 38.4), (55.0, 34.4), (65.0, 31.1), (75.0, 28.3), (85.0, 24.0)];

/// Uth VO₂max (15.3 × HRmax / HRrest) with Tanaka HRmax (208 − 0.7 × age), mapped to an age
/// through the HUNT means (linear between points, extrapolated at the ends, clamped 18–95).
pub fn fitness_age(age: u32, sex: Sex, resting_hr: f64) -> FitnessAge {
    let hr_max = 208.0 - 0.7 * age as f64;
    let vo2max = 15.3 * hr_max / resting_hr;
    let table = if sex == Sex::Male { &HUNT_MALE } else { &HUNT_FEMALE };
    let seg = table.windows(2).find(|w| vo2max >= w[1].1).unwrap_or(&table[table.len() - 2..]);
    let ((a0, v0), (a1, v1)) = (seg[0], seg[1]);
    let fitness_age = (a0 + (vo2max - v0) * (a1 - a0) / (v1 - v0)).clamp(18.0, 95.0);
    FitnessAge { vo2max, hr_max, resting_hr, fitness_age }
}

/// Everything derived for one night.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct NightAnalysis {
    /// Wake-up date, `YYYY-MM-DD`.
    pub date: String,
    /// From the SmartHealth backfill: no stages, hourly HR.
    pub imported: bool,
    pub start: i64,
    pub end: i64,
    pub utc_offset: i32,
    pub asleep_s: i64,
    pub deep_s: i64,
    pub light_s: i64,
    pub rem_s: i64,
    pub awake_s: i64,
    pub probably_awake: Vec<Span>,
    pub probably_awake_s: i64,
    pub resting_hr: Option<f64>,
    pub sleep: SleepScore,
    pub recovery: Recovery,
}

/// Analyses every night in order; baselines only look backwards (previous 30 days).
pub fn analyze(nights: &[Session], hr: &[Hr], profile: &Profile) -> Vec<NightAnalysis> {
    let mut out: Vec<NightAnalysis> = Vec::new();
    for (i, s) in nights.iter().enumerate() {
        let rhr = resting_hr(s, hr);
        let awake = rhr.map(|r| probably_awake(s, hr, r)).unwrap_or_default();
        let awake_s: i64 = awake.iter().map(|a| a.end - a.start).sum();
        let date = local_date(s.end, s.utc_offset);
        let week: Vec<&Session> = nights[..=i].iter().rev().take_while(|n| (date - local_date(n.end, n.utc_offset)).num_days() < 7).collect();
        let sleep = sleep_score(s, awake_s, profile.sleep_target_h, &week);
        let history: Vec<f64> = out
            .iter()
            .filter(|n| (date - NaiveDate::parse_from_str(&n.date, "%Y-%m-%d").unwrap()).num_days() <= 30)
            .filter_map(|n| n.resting_hr)
            .collect();
        let recovery = recovery(rhr, &history, sleep.total);
        out.push(NightAnalysis {
            date: date.to_string(),
            imported: s.imported,
            start: s.start,
            end: s.end,
            utc_offset: s.utc_offset,
            asleep_s: s.rem_s + s.deep_s + s.light_s,
            deep_s: s.deep_s,
            light_s: s.light_s,
            rem_s: s.rem_s,
            awake_s: s.stages.iter().filter(|st| st.stage == Stage::Awake).map(|st| st.secs).sum(),
            probably_awake: awake,
            probably_awake_s: awake_s,
            resting_hr: rhr,
            sleep,
            recovery,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(start: i64, hours: f64, stages: Vec<(i64, i64, Stage)>) -> Session {
        let end = start + (hours * 3600.0) as i64;
        let secs = |st: Stage| stages.iter().filter(|s| s.2 == st).map(|s| s.1).sum();
        Session {
            imported: false,
            start,
            end,
            utc_offset: 3600,
            rem_s: secs(Stage::Rem),
            deep_s: secs(Stage::Deep),
            light_s: secs(Stage::Light),
            stages: stages.into_iter().map(|(ts, secs, stage)| StageSpan { ts, secs, stage }).collect(),
        }
    }

    fn hr_every_10min(start: i64, bpm: &[i64]) -> Vec<Hr> {
        bpm.iter().enumerate().map(|(i, &b)| Hr { ts: start + i as i64 * 600, bpm: b }).collect()
    }

    #[test]
    fn imported_night_uses_lowest_hourly_reading_and_scores_out_of_70() {
        let s = Session { imported: true, start: 0, end: 8 * 3600, utc_offset: 3600, rem_s: 0, deep_s: 0, light_s: 8 * 3600, stages: vec![] };
        let hr: Vec<Hr> = [62, 55, 51, 58].iter().enumerate().map(|(i, &b)| Hr { ts: i as i64 * 3600, bpm: b }).collect();
        assert_eq!(resting_hr(&s, &hr), Some(51.0));
        // Full duration, one night (regularity full marks): 50 + 20 of 70 → 100.
        let score = sleep_score(&s, 0, 8.0, &[&s]);
        assert_eq!((score.total, score.composition.max), (100, 0.0));
    }

    #[test]
    fn resting_hr_is_lowest_3_reading_average() {
        let s = session(0, 2.0, vec![(0, 7200, Stage::Light)]);
        let hr = hr_every_10min(0, &[60, 55, 50, 48, 52, 70, 65]);
        assert_eq!(resting_hr(&s, &hr), Some(50.0)); // 50, 48, 52
    }

    #[test]
    fn spike_during_light_sleep_is_probably_awake() {
        let s = session(0, 2.0, vec![(0, 3600, Stage::Light), (3600, 3600, Stage::Awake)]);
        // rhr = 50; 80 bpm at 20 min (light) → awake 20–30 min; 90 bpm during ring-awake is ignored.
        let hr = hr_every_10min(0, &[50, 50, 80, 50, 50, 50, 90, 50]);
        assert_eq!(probably_awake(&s, &hr, 50.0), vec![Span { start: 1200, end: 1800 }]);
        // Exactly +25 is not enough.
        assert!(probably_awake(&s, &[Hr { ts: 600, bpm: 75 }], 50.0).is_empty());
    }

    #[test]
    fn sleep_score_formula() {
        // 8 h asleep, 25 % deep + 15 % REM, single night → 50 + 30 + 20.
        let s = session(0, 8.0, vec![(0, 7200, Stage::Deep), (7200, 4320, Stage::Rem), (11520, 17280, Stage::Light)]);
        assert_eq!(sleep_score(&s, 0, 8.0, &[&s]).total, 100);
        // 1 h probably awake → 7/8 of 50 = 43.75; deep+REM share unchanged → 94.
        assert_eq!(sleep_score(&s, 3600, 8.0, &[&s]).total, 94);
        // Wake time 60 min apart → σ 30 min wake, 30 min bed → 10/20 regularity.
        let other = session(3600, 8.0, s.stages.iter().map(|st| (st.ts + 3600, st.secs, st.stage)).collect());
        assert_eq!(sleep_score(&s, 0, 8.0, &[&s, &other]).regularity.points, 10.0);
    }

    #[test]
    fn recovery_zones_and_calibration() {
        let six = [55.0; 6];
        assert_eq!(recovery(Some(55.0), &six[..5], 80).calibrating, Some(6));
        // At baseline: 0.7 × 70 + 0.3 × 80 = 73 → green.
        let r = recovery(Some(55.0), &six, 80);
        assert_eq!((r.score, r.zone), (Some(73), Some(Zone::Green)));
        // 5 bpm above baseline: 0.7 × 40 + 0.3 × 50 = 43 → yellow.
        assert_eq!(recovery(Some(60.0), &six, 50).zone, Some(Zone::Yellow));
    }

    #[test]
    fn fitness_age_via_uth_and_hunt() {
        // 35-year-old man, RHR 60: HRmax 183.5, VO₂max 46.8 → between 45 (47.0) and 55 (42.6).
        let f = fitness_age(35, Sex::Male, 60.0);
        assert!((f.vo2max - 46.79).abs() < 0.01);
        assert!((f.fitness_age - 45.5).abs() < 0.1, "{}", f.fitness_age);
        // Very fit extrapolates below 25 but is clamped at 18.
        assert_eq!(fitness_age(30, Sex::Female, 35.0).fitness_age, 18.0);
    }

    #[test]
    fn longest_session_per_wake_date_is_the_night() {
        let night = session(0, 7.0, vec![]); // 1970-01-01 01:00 → 08:00 local
        let nap = session(10 * 3600, 1.0, vec![]); // same day 11:00 → 12:00
        let (nights, naps) = split_nights(vec![nap.clone(), night.clone()]);
        assert_eq!((nights[0].start, naps[0].start), (night.start, nap.start));
    }
}
