# smartring

A self-hosted, local-first replacement for the SmartHealth app for **Yucheng YCBT** BLE smart rings (JieLi chip / Nova Ring / `Smart Ring XXXX`).

Built with a single-binary **Rust** (`axum` + `sqlx`/SQLite + `btleplug`) backend and a mobile-first **React + Vite** PWA dashboard. No cloud account, no subscription, and full ownership of your raw BLE frames and health history.

<p align="center">
  <img src="docs/screenshots/today.png" alt="Today view" width="31%" />
  &nbsp;
  <img src="docs/screenshots/sleep.png" alt="Sleep stages and overnight heart rate" width="31%" />
  &nbsp;
  <img src="docs/screenshots/trends.png" alt="30-day recovery and sleep trends" width="31%" />
</p>

## Highlights

- **Automatic home sync (BLE):** Runs on a Linux host / Raspberry Pi using `btleplug` over D-Bus (`bluetoothd`), syncing whenever the ring is in range.
- **Browser fallback for travel:** Built-in Web Bluetooth sync page (Chrome/Edge/Brave on desktop, Bluefy on iOS) over HTTPS (e.g. `tailscale serve`).
- **Mobile-first dashboard:** Sleep score (duration, composition, regularity), recovery score against a 30-day resting HR baseline, sleep stages + overnight HR chart, fitness age estimate, and 30/90/365-day trends.
- **Lossless raw frame storage:** Stores raw YCBT frames in SQLite so you can re-decode historical syncs as decoders improve.
- **Apple Health backfill:** Import older SmartHealth sleep & HR history from an Apple Health export (`scripts/import-health.py` or `/api/import/health`).
- **Protocol research included:** Reverse-engineering notes, GATT/frame documentation, and Python BLE probe scripts live in [`NOTES.md`](NOTES.md) and [`research/`](research/).

## Quick Start

### Local development

```sh
# 1. Build the embedded frontend
cd web && npm ci && npm run build && cd ..

# 2. Run the server (set SMARTRING_BLE=0 to run without a BLE adapter)
SMARTRING_RING_NAME="Smart Ring XXXX" \
SMARTRING_TZ="Europe/Berlin" \
cargo run -p server
```

Open `http://127.0.0.1:8787`.

### Docker (Linux / Raspberry Pi)

Pair and trust your ring once on the host so the container can talk to `bluetoothd` over D-Bus without privileged mode:

```sh
bluetoothctl
> agent NoInputNoOutput
> default-agent
> pair AA:BB:CC:DD:EE:FF
> trust AA:BB:CC:DD:EE:FF
```

Then build and deploy with [`deploy.sh`](deploy.sh) / [`deploy/compose.yaml`](deploy/compose.yaml).

### Environment variables

| Variable | Default | Description |
| --- | --- | --- |
| `SMARTRING_RING_NAME` | `Smart Ring XXXX` | Advertised BLE device name to scan for |
| `SMARTRING_DB` | `smartring.db` | SQLite database path |
| `SMARTRING_ADDR` | `127.0.0.1:8787` | HTTP listen address |
| `SMARTRING_TZ` | `Europe/Berlin` | Timezone used when setting the ring clock |
| `SMARTRING_BLE` | `1` | Set to `0` to disable background BLE scanning |
| `SMARTRING_BACKUP_DIR` | *(unset)* | Optional directory for nightly SQLite backups |

## Architecture

- `crates/ring` — YCBT framing, CRC-16, command allowlist, and sleep/HR/sport history decoders
- `crates/server` — Axum HTTP API, SQLite storage, insights/scoring engine, and `btleplug` BLE sync loop
- `web/` — Mobile-first React + TypeScript + TanStack Router/Query PWA (embedded into the Rust binary)
- `research/` — Protocol probe scripts and early background BLE experiments
