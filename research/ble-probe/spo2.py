# SpO2 retry: on-demand measurement (0x032F type 2), then the SpO2 switch (0x0303) as fallback, then history.
import asyncio, time
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, YC_EXTRA, frame, parse

T0 = time.monotonic()
def log(*a): print(f"{time.monotonic()-T0:6.1f}", *a, flush=True)
def cb(tag):
    def f(_, d):
        dt, pl, ok = parse(bytes(d)); log(f"<- {tag} {dt:04x} {pl.hex()}")
    return f
async def send(c, dt, pl=b"", wait=1.5):
    log(f"-> {dt:04x} {pl.hex()}"); await c.write_gatt_char(YC_WRITE, frame(dt, pl), response=True); await asyncio.sleep(wait)

async def main():
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=60)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, cb("01")); await c.start_notify(YC_EXTRA, cb("03"))
        log("== 032f type 2"); await send(c, 0x032F, b"\x01\x02", 60); await send(c, 0x032F, b"\x00\x02")
        log("== 0303 switch"); await send(c, 0x0303, b"\x01", 40); await send(c, 0x0303, b"\x00")
        await send(c, 0x0211, b"", 2)
        for dt in (0x051A, 0x0509): await send(c, dt, b"", 3)
asyncio.run(main())
