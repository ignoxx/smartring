# Uploads syncs from a research probe log (e.g. research/ble-probe/overnight-2026-10-29.log) to the
# ingest endpoint as source "import". The logs hold decoded payloads, so frames are rebuilt with the
# same framing + CRC the ring uses; re-importing is harmless (records dedupe by ring timestamp).
# Usage: python3 scripts/import-log.py <log> [base_url=http://127.0.0.1:8787]
import datetime, json, sys, urllib.request, zoneinfo
sys.path.insert(0, "research/ble-probe")
from yc import frame

log, base = sys.argv[1], (sys.argv[2] if len(sys.argv) > 2 else "http://127.0.0.1:8787")
tz = "Europe/Berlin"
syncs = []
for line in open(log):
    p = line.split()
    if len(p) >= 4 and p[1] == "=====" and p[2] in ("prep", "dump") and p[3].startswith("20"):
        start = datetime.datetime.fromisoformat(p[3]).replace(tzinfo=zoneinfo.ZoneInfo(tz))
        syncs.append({"source": "import", "started_at": int(start.timestamp()), "tz": tz, "frames": [], "error": None})
    elif len(p) >= 3 and p[1] in ("<-", "->"):
        rest = p[3:] if p[1] == "<-" else p[2:]  # "<-" lines carry a channel tag first
        dt, payload = int(rest[0], 16), bytes.fromhex(rest[1] if len(rest) > 1 else "")
        t = syncs[-1]["started_at"] * 1000 + int(float(p[0]) * 1000)
        syncs[-1]["frames"].append({"t": t, "dir": "rx" if p[1] == "<-" else "tx", "hex": frame(dt, payload).hex()})
for s in syncs:
    req = urllib.request.Request(f"{base}/api/ingest", json.dumps(s).encode(), {"content-type": "application/json"})
    print(urllib.request.urlopen(req).read().decode())
