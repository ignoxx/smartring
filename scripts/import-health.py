# Backfills the ring's older data from an Apple Health export ("Export All Health Data" zip):
# only records written by SmartHealth (the ring's own app). Posts them to /api/import/health,
# which replaces the previous import and keeps only what predates the ring's own records.
# Streams the 1+ GB export.xml straight from the zip (~1 min on the Pi).
# Usage: python3 -I scripts/import-health.py <export.zip> [base_url=http://127.0.0.1:8787]
import json, sys, urllib.request, zipfile
import xml.etree.ElementTree as ET
from datetime import datetime

path, base = sys.argv[1], (sys.argv[2] if len(sys.argv) > 2 else "http://127.0.0.1:8787")
SOURCE = "SmartHealth"


def when(s):
    """Health dates look like '2026-01-05 00:33:04 +0100' → (unix s, utc offset s)."""
    d = datetime.strptime(s, "%Y-%m-%d %H:%M:%S %z")
    return int(d.timestamp()), int(d.utcoffset().total_seconds())


data = {"heart": [], "sleep": [], "steps": [], "spo2": [], "blood": []}
sbp, dbp = {}, {}
with zipfile.ZipFile(path) as z:
    for _, el in ET.iterparse(z.open("apple_health_export/export.xml"), events=("end",)):
        if el.tag == "Record" and el.get("sourceName") == SOURCE:
            kind, value = el.get("type").removeprefix("HKQuantityTypeIdentifier").removeprefix("HKCategoryTypeIdentifier"), el.get("value")
            ts, off = when(el.get("startDate"))
            if kind == "HeartRate":
                data["heart"].append((ts, off, round(float(value))))
            elif kind == "SleepAnalysis" and "Asleep" in value:
                data["sleep"].append((ts, when(el.get("endDate"))[0], off))
            elif kind == "StepCount":
                data["steps"].append((ts, off, round(float(value))))
            elif kind == "OxygenSaturation":
                data["spo2"].append((ts, off, float(value)))
            elif kind == "BloodPressureSystolic":
                sbp[(ts, off)] = round(float(value))
            elif kind == "BloodPressureDiastolic":
                dbp[(ts, off)] = round(float(value))
        if el.tag in ("Record", "Workout", "ActivitySummary", "Correlation"):
            el.clear()
# SmartHealth sometimes splits one night into records minutes apart: merge gaps under 30 min.
merged = []
for start, end, off in sorted(data["sleep"]):
    if merged and start - merged[-1][1] < 1800:
        merged[-1][1] = max(merged[-1][1], end)
    else:
        merged.append([start, end, off])
data["sleep"] = [tuple(m) for m in merged]
data["blood"] = [(ts, off, s, dbp[(ts, off)]) for (ts, off), s in sbp.items() if (ts, off) in dbp]

print("read:", {k: len(v) for k, v in data.items()})
req = urllib.request.Request(f"{base}/api/import/health", json.dumps(data).encode(), {"content-type": "application/json"})
print("kept:", urllib.request.urlopen(req).read().decode())
