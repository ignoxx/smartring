# Try get-commands with candidate payloads, then briefly enable the real-time stream.
import asyncio
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, YC_EXTRA, frame, parse

def cb(tag):
    def f(_, d):
        dt, pl, ok = parse(bytes(d)); print(f"<- {tag} {dt:04x} {ok} {pl.hex()}", flush=True)
    return f

async def main():
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=20)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, cb("01")); await c.start_notify(YC_EXTRA, cb("03"))
        await c.start_notify("00002a37-0000-1000-8000-00805f9b34fb", lambda _, d: print("<- HR", d.hex(), flush=True))
        for dt, pl in [(0x0200, b"GC"), (0x0201, b"GC"), (0x0202, b"GC"), (0x0220, b"GC"), (0x0211, b""), (0x0309, b"\x01"), (0x0301, b"\x01")]:
            print(f"-> {dt:04x} {pl.hex()}", flush=True)
            await c.write_gatt_char(YC_WRITE, frame(dt, pl), response=True)
            await asyncio.sleep(2)
        await asyncio.sleep(25)
        for dt in (0x0301, 0x0309):
            await c.write_gatt_char(YC_WRITE, frame(dt, b"\x00"), response=True); await asyncio.sleep(1)
asyncio.run(main())
