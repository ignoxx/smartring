# Pre-bed setup for the overnight test: set the ring clock, enable background monitoring,
# and log a baseline history dump. Usage: uv run prep.py [hr_interval_min=10]
# Ring settings changed here are the same ones SmartHealth's health-settings screen writes.
import asyncio, datetime, struct, sys
from bleak import BleakClient, BleakScanner
from history import Link

def ble_time(now: datetime.datetime) -> bytes:
    # TimeUtil.makeBleTime: year u16 LE, month, day, h, m, s, weekday (Mon = 0)
    return struct.pack("<H", now.year) + bytes([now.month, now.day, now.hour, now.minute, now.second, now.weekday()])

async def main(interval: int):
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=60)
    if not dev: raise SystemExit("ring not found (is the phone app disconnected?)")
    async with BleakClient(dev) as c:
        link = Link(c, f"overnight-{datetime.date.today()}.log"); await link.start()
        link.log("===== prep", datetime.datetime.now().isoformat())
        await link.send(0x0200, b"GC")                                       # battery %
        await link.send(0x0100, ble_time(datetime.datetime.now()))           # settingTime
        await link.send(0x010C, bytes([1, interval]))                        # settingHeartMonitor(on, min)
        await link.send(0x0126, bytes([1, interval]))                        # settingBloodOxygenModeMonitor
        await link.send(0x011C, bytes([1, interval]))                        # settingBloodPressureMonitor
        await link.send(0x0120, bytes([0, 1]))                               # temp monitor off (undo temp.py)
        await link.history()
        link.log("===== prep done: turn phone Bluetooth off now")

if __name__ == "__main__":
    asyncio.run(main(int(sys.argv[1]) if len(sys.argv) > 1 else 10))
