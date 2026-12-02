# Trigger a single on-demand measurement (0x032F [start, type]) and log the stream.
import asyncio, sys
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, YC_EXTRA, frame, parse

def cb(tag):
    def f(_, d):
        dt, pl, ok = parse(bytes(d)); print(f"<- {tag} {dt:04x} {ok} {pl.hex()}", flush=True)
    return f

async def main(kind: int):
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=20)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, cb("01")); await c.start_notify(YC_EXTRA, cb("03"))
        await c.start_notify("00002a37-0000-1000-8000-00805f9b34fb", lambda _, d: print("<- HR", d.hex(), flush=True))
        await c.write_gatt_char(YC_WRITE, frame(0x032F, bytes([1, kind])), response=True)
        await asyncio.sleep(45)
        await c.write_gatt_char(YC_WRITE, frame(0x032F, bytes([0, kind])), response=True)
        await asyncio.sleep(2)
asyncio.run(main(int(sys.argv[1])))
