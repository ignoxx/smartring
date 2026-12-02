# smartring — research & plan

Replacement for the SmartHealth app for my "Smart Ring XXXX" (sold as Nova Ring). **v1 built 2026-10-31** (see "v1 build status" below); live at https://your-host.example.ts.net:9443.

## The ring

- BLE name `Smart Ring XXXX`, MAC `AA:BB:CC:DD:EE:FF` (macOS hides MACs; find it by name).
- JieLi chip, firmware 1.10, device ID 163. Vendor protocol: **Yucheng YCBT** (SmartHealth = `com.zhuoting.healthyucheng`). Not Colmi.
- Only one connection at a time: the phone app must be disconnected before anything else can connect.
- When idle, it advertises slowly (about every 10 s, weak signal), so scan for at least 60 s.

## Protocol

- Service `be940000-7333-be46-b7ae-689e71722bd5`. Write/indicate `be940001-…`, extra indicate `be940003-…` (history data frames arrive here). The Nordic UART service carries the same frames as a fallback.
- Frame: `[group, key, len_lo, len_hi, payload…, crc_lo, crc_hi]`, `len = payload + 6`, CRC16 over everything except the CRC itself. See `research/ble-probe/yc.py`.
- Ring timestamps are seconds since 2000-01-01, in local wall-clock time.
- Response codes: `fc` = unsupported, `fe` = wrong payload.

| Command | dataType | Payload | Notes |
|---|---|---|---|
| Device info | `0x0200` | `"GC"` | id, version, battery state, battery % |
| Feature bitmap | `0x0201` | `"GF"` | decode with `DataUnpack.saveDeviceSupportFunctionData` |
| Start/stop measurement | `0x032F` | `[start, type]` | type 0 = HR, 1 = BP, 2 = SpO2; 4 is accepted but produced no data |
| History | `0x0502` sport, `0x0504` sleep, `0x0506` HR, `0x0508` BP, `0x0509` all, `0x051A` SpO2 (+ the other `Health_History*` types, see `crates/ring/src/command.rs`) | empty | header `[records u16, packets u16, 0000, bytes u32]` (or `0000`/`fc` when empty), data frames (key + 0x0F), end marker `0x0580`. `0x051A` never answers on this firmware |
| Current steps | `0x020C` | empty | |
| Set clock | `0x0100` | year u16, month, day, h, m, s, weekday (Mon = 0) | local time |
| HR auto-monitor | `0x010C` | `[on, interval_min]` | ✅ accepted. The app offers 10–60 min |
| SpO2 auto-monitor | `0x0126` | `[on, interval_min]` | ✅ accepted |
| BP auto-monitor | `0x011C` | `[on, interval_min]` | ❌ `fc` |
| History block trailer | `0x0580` | ring → `[packets, bytes, crc16]` over the data payloads; app acks `[0]` ok / `[4]` CRC fail | |

Other settings supported by the feature bitmap and useful to us (not tried yet): user info `0x0103` (height, weight, sex, age: feeds distance/kcal), step goal `0x0102`, skin colour `0x0115` (PPG tuning), BP calibration from a cuff reading (`AppBloodCalibration`), sport sessions (run, ride, walk, yoga, …), factory reset `0x010E`. The bitmap also claims weather, WeChat steps and photo trigger, which are leftovers from the vendor template. No alarms, notifications, HR alerts or find-device.

No getter for monitor settings (`0x0207` user config is `fc`), so prep sets them blind.

**Never send** `Health_Delete*`: in the SDK that's 1344–1362 (`0x0540`–`0x0552`) and 1384 (`0x0568`), wider than first assumed. `crates/ring` has no variant for them and a test guards the sync plan.

History records seen so far (u32 timestamps, ring epoch):
- heart `0x0515`: 6 bytes `[ts, 0, bpm]`
- sport `0x0511`: `[start ts, end ts, steps u16, distance u16, kcal u16]`
- blood `0x0517`: 8 bytes `[ts, inflated, sys, dia, hr]` (byte 7 matches the HR record at the same time)
- all `0x0518`: 20 bytes `[ts, steps u16, hr, sbp, dbp, spo2, resp, hrv, cvrr, temp int, temp frac, fat int, fat frac, sugar, ?, ?]`
- sleep `0x0513`: one 20-byte session header `[af fa, len u16 (whole session incl. header), start ts, end ts, ffff, rem s u16, deep s u16, light s u16]`, then 8-byte stages `[stage, ts u32, secs u24]`, stage `f1` deep, `f2` light, `f3` REM, `f4` awake (SDK `DataUnpack.unpackHealthData` case 4). Without the `ffff` marker the totals are `[light count, deep min, light min]`. A session can span several data frames; stages tile the session to ±1 s and their per-stage sums equal the header totals
- SpO₂ `0x0529`: 6 bytes `[ts, type, value]` (SDK; not seen yet)
- device info `0x0200`: `[id u16, fw minor, fw major, battery state, battery %, …]`; steps `0x020C`: `[steps u24, kcal u16, distance m u16]`

## Measurements (verified 2026-10-29, worn)

| Metric | Status |
|---|---|
| Heart rate | ✅ live `0x0601` + standard GATT `2a37`, about 20 s to settle |
| Blood pressure | ✅ estimate from the optical sensor, `0x0603`, saved to BP history |
| SpO2 | ✅ `0x0602`, about 50 s, needs stillness, not saved to history |
| Background HR | ✅ hourly by default (17:00/18:00/19:00 records appeared on 2026-10-29). Set to 10 min for the overnight test |
| Steps | ✅ a sport record was stored (85 steps) |
| Sleep | ✅ stages (deep/light/REM/awake) with start times, first night 02:11–08:17 |
| History depth | ⏳ unknown. The ring has held ≥ 21 h so far (80 HR records at 10 min) and the `0x0580` ack does not clear it |

**The ring's SpO2, BP, breathing rate and HRV values in the 10-minute records are computed from heart rate, not measured.** SpO2 is effectively a lookup on HR (48 bpm → 88 %, 50 → 90 %, 65+ → 97–98 %), breathing rate ≈ HR / 5, BP rises linearly with HR, and HRV is noise in 37–46. Only heart rate and sleep stages are worth building insights on. Spot SpO2/BP measurements (`0x032F`) may be real, but they're still unverified.
| Temperature, HRV, ECG, breathing rate | ❌ not supported (the GATT thermometer service is a leftover from the chip vendor's template) |

## Plan (agreed 2026-10-31)

```
home:    ring ──BLE──▶ Pi 5 (`nas`), automatic
travel:  ring ──BLE──▶ browser sync page (Chrome on Mac / Bluefy on iPhone) ──Tailscale HTTPS──▶ Pi

Pi: Rust backend ── SQLite ── insights / bio-age ── web dashboard (iPhone home-screen web app)
```

- Pi 5 = the `nas` host on Tailscale. **Rust** backend (no Python) that syncs the ring over BLE itself (`btleplug`) whenever it's in range. You're home most evenings, so this covers almost everything.
- **Fallback for trips:** a sync page in the dashboard using Web Bluetooth: Chrome/Edge/Brave on the Mac, or **Bluefy** on the iPhone (Safari has no Web Bluetooth). Manual: open it, tap Sync, pick the ring. Needs HTTPS, so the Pi serves the dashboard with `tailscale serve`.
- **No iPhone app in v1** (decided 2026-10-31): free SideStore signing expires every 7 days and its refresh needs LocalDevVPN, which can't run alongside Tailscale. Refreshing from Linux over Wi-Fi breaks whenever Apple changes its sign-in. The probe app stays in `research/bg-ble/` in case it's ever needed.
- **The ring requires pairing (corrected 2026-10-31).** It connects unencrypted, but subscribing to `be940001` returns ATT *Insufficient Authentication* and the ring starts SMP pairing (Just Works). macOS and iOS pair silently, which hid this. The Pi is bonded via `bluetoothctl` (`agent NoInputNoOutput` → `pair` → `trust AA:BB:CC:DD:EE:FF`); the bond lives in the host's `/var/lib/bluetooth` and survives restarts. If syncs start failing with `subscribe be940001: Timeout waiting for reply`, the bond was lost: pair again. Browser sync on Mac/iPhone triggers the OS pairing prompt itself.
- **While the ring is connected to anything (e.g. the iPhone with Bluetooth only half off via Control Center), it doesn't advertise** and the Pi can't see it. Being paired is fine: the Mac is paired and the ring still advertises normally. Only the active connection matters.
- **Range is short:** the ring's signal is weak and the Pi's on-board antenna hears it at about -56 dBm when it lies on the Pi; from across the room it's below the noise. Syncing works when the ring is near the Pi (e.g. on its charger next to it).
- **Weak link = slow GATT:** at ~-70 dBm (30 cm) each ATT round trip takes ~1 s, so BlueZ's service discovery outlasts bluez-async's fixed 5 s timeout. `ble.rs` keeps the link and waits up to 60 s for the services; with that, a sync from 30 cm works (2026-10-31 17:15, 119 frames). Re-pairing the ring on the iPhone doesn't block the Pi; an active iPhone/Mac *connection* does.
- **One connection at a time:** whoever connects first holds the ring, and the other side just doesn't see it advertising and retries. Each sync takes ~15 s and disconnects. Records are deduplicated by (type, timestamp), so overlapping syncs from the Pi and browser are harmless.

### Stack

- **Backend:** one Rust binary on the Pi: `axum` + SQLite. It serves the API and the embedded frontend.
- **Frontend:** React SPA (Vite + TanStack Router/Query), built into the binary (e.g. `rust-embed`). No Node runtime on the Pi.
- **Types:** TypeScript types generated from Rust (`ts-rs` or `specta`).

### Sync

- Every sync (Pi or browser) is **dumb**: set the ring clock (`0x0100`), send a fixed set of history-query frames, ack block trailers, and store or upload the raw notification bytes. All decoding happens in Rust, so the browser page never needs parser logic.
- The ring's history is **cleared only after the Pi confirms the data is stored** (`Health_Delete*` commands, `0x0540`–`0x0549`), within the same connection. Not enabled until we know how the ring behaves when its storage fills up.
- **Three data layers, each rebuildable from the one below:**
  1. **Raw:** every frame exactly as the ring sent it (bytes + receive time). Append-only, never edited. **Record everything the ring collects, even if we don't use it yet:** every sync queries all history types (including ones that are empty or unsupported today) plus device info/battery and steps, and every frame is kept, including types we can't decode.
  2. **Ring:** decoded records as the ring reports them, including its own calculated SpO₂/BP/HRV, tagged as ring values. Re-run the decoder when a parser improves.
  3. **Ours:** corrections and insights (e.g. HR spikes during "light" sleep → awake, resting HR, scores). Pure functions over layer 2, recomputed whenever the logic changes.
- v1 scope: background history and insights. Starting spot measurements from the dashboard waits for v2.

### Design

- **Dark mode only**, mobile-first, home-screen web app following Apple's Human Interface Guidelines: system font, large titles, bottom tab bar, grouped cards, correct safe-area/notch spacing.
- **Inspired by the WHOOP app:** a few big scores up front with drill-down detail behind them.
- No looping or continuously repainting animations (pulse, shimmer, spinners), no backdrop blur.
- **Look: "setting sun"** (picked 2026-10-31 from a round of explorations; the orbs are inspired by [noop](https://github.com/ryanbr/noop)). Every page opens with a golden-hour sky (olive → amber → copper) that ends at a glowing gold/lime **horizon line**; content sits on the warm dark ground below. On Today the two scores are **liquid-filled orbs** (fill level = score, tinted by zone) on the horizon with a half sun setting between them. Below the horizon: flat sections split by 1 px hairlines, no cards.
- **Same family as GymClaw** (`~/Projects/gymclaw/web/styles.css`): it should feel made by the same people, not copied. GymClaw is light, so this is its dark sibling:
  - **Type:** Barlow Condensed SemiBold for chart and tile figures, DM Sans for everything else (both bundled in the binary); heavy DM Sans for page titles, orb numbers and KPI values; spaced-out uppercase section labels. HIG still covers layout (large titles, bottom tab bar, safe areas).
  - **Wordmark:** `smartring.`: lowercase, heavy, tight letter-spacing, olive full stop (as in `gymclaw.`)
  - **Palette:** warm brown-tinted darks under a golden-hour sky; **lime `#d7f580`** as the one accent (current value, "now" states, selected tab), gold `#f0c060` only in the horizon and sun, olive `#5e7140`/`#7d9753` for secondary marks.
  - **Surfaces:** hairline sections, 14 px filled tiles, a floating pill tab bar, pill-shaped segmented controls and outlined tags.
  - **Charts:** a 2 px line in a darker olive with a light lime area fill, the **30-day baseline as a dashed line** (GymClaw's "typical"), dotted crosshair, a contrasting tooltip (light card on dark, the inverse of GymClaw), tiny 9–11 px muted labels, and heatmaps through `color-mix` from dark to lime. Long-press tooltips on touch.
  - **KPIs:** spaced uppercase label, big number (the first one in lime), tiny muted caption.

### Profile

- Collected during **onboarding** and editable in settings: age, sex, optionally waist size and activity level. These feed the bio-age estimate.

### Insights (v1)

WHOOP-style scores, adapted to what this ring can measure (no HRV or temperature, so "recovery" relies on heart rate and sleep):

| Score / insight | Based on |
|---|---|
| **Recovery** | Resting heart rate against a 30-day baseline, plus last night's sleep |
| **Sleep** | Duration, deep/light split, and bedtime/wake-time regularity |
| **Strain / activity** | Steps, active minutes, heart-rate load where history allows |
| Resting HR trend | Lowest heart rate during sleep; a sustained rise is an early warning for illness or stress |
| BP / SpO2 trends | Clearly labelled as estimates |
| **Bio age = fitness age** | Estimated VO₂max (Uth: 15.3 × HRmax/HRrest, Tanaka HRmax = 208 − 0.7 × age), converted to fitness age with the HUNT study tables. An established method, but still an estimate |

## v1 spec (agreed 2026-10-31)

| Area | Decision |
|---|---|
| Access | Single user over Tailscale HTTPS: `tailscale serve --bg --https=9443 http://127.0.0.1:8787` |
| Runtime | Docker on `nas`, compose in `/srv/…/stacks/smartring/`. Bluetooth through the host's `bluetoothd` by mounting `/run/dbus/system_bus_socket`, root in the container, no host networking or privileged mode (maybe `apparmor:unconfined`). **First a scan-only smoke container**; plain binary + systemd if it fails. ~~Built on the Mac~~ Built on the nas itself: `deploy.sh` = web build → cargo build → runtime image → `docker compose up -d`. User `ignoxx` joins the `docker` group. Nightly SQLite backup to `/var/backups/smartring/` on the SD card (moved off the RAID0 on 2026-11-02), keep 30 days |
| Repo | Rust workspace: `crates/ring` (protocol + decoders, no I/O), `crates/server` (axum, SQLite, BLE via `btleplug`, embeds the frontend). `web/`: Vite + React + TanStack Router/Query, TS types from Rust via `ts-rs` |
| Sync | The Pi listens passively and syncs when it sees the ring and the last sync is over 30 min old (~15 s, then disconnects). Each sync: set the clock (local time, record the setter's time zone), re-apply fixed settings (HR every 10 min, SpO₂ auto-measuring on, temperature off), read every history type plus device info and steps, ack blocks. **Never clears the ring in v1.** The browser sync page (Settings tab) uploads raw frames to the same ingest endpoint |
| Data | Raw frames stored forever. Decoded tables carry a decoder version and are rebuilt from raw on startup when it changes. Times stored as UTC (converted using the time zone in effect when each record was taken); day boundaries at local midnight of that time zone. Records deduplicated by (type, timestamp) |
| Definitions | **Night** = the longest sleep session ending that morning, filed under the wake-up date; other sessions are naps (shown, not scored). **Resting HR** = the lowest average of 3 consecutive readings (30 min) while asleep. **Correction (v1's only one):** HR more than 25 bpm above that night's resting HR during sleep = probably awake; shown as an overlay, the ring's stages stay visible, and it counts against the Sleep score |
| Scores | Simple, visible formulas with a breakdown on tap. **Sleep:** 50 % duration (full marks at the 8 h target, changeable in Settings, minus probably-awake time), 30 % deep + REM share (full marks at 40 % or more), 20 % bedtime/wake-time regularity over 7 nights. **Recovery:** 70 % resting HR vs a 30-day baseline, 30 % Sleep score; green ≥ 67, yellow 34–66, red ≤ 33; shows "Calibrating · n/7 nights" until 7 nights exist. **Fitness age:** Uth VO₂max with Tanaka HRmax, mapped through the HUNT tables; age and sex entered in Settings. Steps shown without a score |
| UI | Dark, GymClaw family (see Design). Home-screen web app (manifest + `smartring.` icon, no offline mode). Bottom tabs: **Today** (Recovery, Sleep, last night, resting HR vs baseline, steps), **Sleep** (night picker, stages with HR below), **Trends** (30/90 days), **Settings** (profile, sleep target, ring battery, last sync, browser Sync). Warnings on Today when battery is below 20 % or no sync for 24 h; no push notifications. English, 24-hour time, metric. Charts are hand-drawn React SVG components, using whichever chart type reads clearest |
| Tests | Decoders against real captures (starting with the overnight log), score and correction functions with known inputs and outputs, one re-decode consistency test. No UI or end-to-end tests |

**Build order:** 1) `crates/ring` + tests → 2) BLE smoke container on `nas` → 3) SQLite storage + ingest + re-decode → 4) Pi BLE sync → 5) dashboard → 6) browser sync page → 7) scores and correction.

## v1 build status (2026-10-31)

All seven build steps are in. Code map: `crates/ring` (framing, command allowlist, decoders), `crates/server` (`db.rs` storage + re-decode, `ble.rs` Pi sync, `insights.rs` scores, `api.rs`, `backup.rs`), `web/` (React SPA), `deploy/` + `deploy.sh`.

| Step | Status |
|---|---|
| 1. `crates/ring` + tests | ✅ decodes the overnight log (80 HR, 81 BP, 80 vitals, 1 sleep session) |
| 2. BLE smoke container | ✅ btleplug scans from a plain container with only `/run/dbus/system_bus_socket` mounted: no privileged mode, no host network, no AppArmor change |
| 3. SQLite + ingest + re-decode | ✅ raw frames forever, decoded tables rebuilt when `DECODER_VERSION` changes, rebuild-is-identical test |
| 4. Pi BLE sync | ✅ **verified 2026-10-31 13:50**: 105 frames, the night of 31 Oct (02:06–10:55) decoded, battery 83 %. Needed pairing (see Protocol notes) and the ring close to the Pi |
| 5. Dashboard | ✅ Today / Sleep / Trends / Settings, onboarding, home-screen manifest + icon |
| 6. Browser sync page | ✅ **verified 2026-11-02**: four browser syncs, 125–130 frames each |
| 7. Scores + awake correction | ✅ formulas per the spec, tested with known inputs |

Decisions made during the build (not in the spec):
- **Nightly backup** runs inside the app (`VACUUM INTO` at 04:00 local, keep 30) instead of a host cron.
- **Browser sync acks every block `[0]`** without checking the CRC; the server verifies blocks when decoding, and nothing is deleted from the ring in v1, so a bad block simply arrives again.
- **Records dedupe by the ring's own timestamp and the latest sync wins** (records can grow, e.g. the current hour's steps). The UTC offset comes from the time zone of the sync that stored the record last.
- **Recovery's resting-HR part:** at baseline = 70/100, ±6 points per bpm below/above, clamped 0–100. Baseline = mean resting HR of the previous 30 days' nights.
- **Sleep regularity:** σ of bed and wake times over up to 7 nights; 0 min → 20 pts, ≥ 60 min → 0. One night only → full marks.
- **Fitness age** uses the median of the last 7 nightly resting HRs. Sleeping resting HR is lower than the seated morning value Uth assumed, so the estimate runs optimistic (first night: VO₂max ≈ 56, fitness age ≈ 22 for a 35-year-old male, an illustration only). HUNT reference means are approximate decade midpoints (Loe et al. 2013).
- The 2026-10-29/30 overnight capture was imported into the live DB as source `import` (`scripts/import-log.py`) so the dashboard had a real night from day one.
- ts-rs maps `i64` to `bigint`; `scripts/gen-types.sh` regenerates `web/src/api/types` and maps it to `number`.


## Open items

1. ~~Overnight test~~ done 2026-10-30, see measurements above. Raw data in `research/ble-probe/overnight-2026-10-29.log`.
2. ~~How many days the ring keeps~~ seen 2026-11-02: it **overwrites its oldest records** (no stop-when-full). Heart rate reaches back only **~2 days** (records before Sat 31 Oct 08:00 dropped between Sun 23:48 and Mon 01:26); all 5 sleep sessions (30 Oct →) were still there. So ~2 days without a sync loses HR.
3. ~~Background BLE under SideStore~~ shelved, see Plan. Probe app and install guide stay in `research/bg-ble/`.
4. ~~Build v1 per the spec above.~~ Built, see status. Pi and browser sync both verified.
5. **Junk frames:** the ring sometimes sends a frame of junk inside a CRC-valid history block (seen in `0x0518`, `0x0511`). Decoded records dated outside 90 days before → 1 day after the sync are skipped (decoder v2). This also drops 147 hourly BP estimates from Mar–May 2026 that predate the owner wearing the ring; their raw frames stay.

## After v1 (ideas, agreed 2026-10-31)

- **Security:** the ring requires pairing for notifications, but connections and some reads are open (feature bitmap: encryption bit off), so it can't be fully locked down. Mitigation: clear the ring after each confirmed sync so it only ever holds a few hours of data.
- **Apple Health import** (decided 2026-11-02): **ring data only**. The Apple Watch is being given away, so no watch import, no watch-based corrections, no Shortcuts feed. Built: `scripts/import-health.py <export.zip>` streams the export and posts SmartHealth's records to `POST /api/import/health`, stored in `imported_*` tables (not touched by decoder rebuilds; re-running replaces the import; anything at or after the ring's oldest own record is dropped). First import: 1715 hourly HR, 77 nights (split records < 30 min apart merged), 717 half-hour step buckets, SpO₂ and BP estimates, 3 Jan → 15 Aug 2026. Imported nights have no stages: resting HR = lowest hourly reading, sleep score = duration + regularity scaled from 70 to 100, no awake correction. Trends gained a 1-year range (weekly averages). The export stays outside the repo (`~/health-export/` on nas).
- **Ring vs Apple Watch, measured once on that export** (SmartHealth's processing, 57 overlapping nights, Jan–Aug 2026): lowest night HR −1.5 bpm (±2.8) vs the watch, so resting HR needs no correction; HR during sleep unbiased (typical error 7 bpm); **HR above 90 reads ~20 bpm low**; **time asleep ~20 min longer** on nights where both agree on bed/wake (within 30 min on only 29 of 57 nights); **steps ≈ 80 % of the watch**; SpO₂ −1 point. Not applied as corrections (ring stays its own thing); possible later: −20 min asleep.

## References

- Decompiled SmartHealth app (SDK source): https://github.com/trasbd/SmartHealthRing
- Protocol notes: https://github.com/yucheng-watch-s26/yucheng-watch-s26.github.io
- Android app for the same protocol: https://github.com/narey83/vitals-smart-ring-app
- Gadgetbridge pull request for the Yucheng ring family: https://codeberg.org/Freeyourgadget/Gadgetbridge/pulls/6239
