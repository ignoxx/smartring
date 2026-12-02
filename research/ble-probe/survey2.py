# Second survey pass: long SpO2 run, ack check for types 3-9, temp/steps getters, history after measuring.
import asyncio, time
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, YC_EXTRA, frame, parse

T0 = time.monotonic()
def log(*a): print(f"{time.monotonic()-T0:6.1f}", *a, flush=True)

def cb(tag):
    def f(_, d):
        dt, pl, ok = parse(bytes(d)); log(f"<- {tag} {dt:04x} {'' if ok else 'BADCRC '}{pl.hex()}")
    return f

async def send(c, dt, pl=b"", wait=1.5):
    log(f"-> {dt:04x} {pl.hex()}")
    await c.write_gatt_char(YC_WRITE, frame(dt, pl), response=True)
    await asyncio.sleep(wait)

async def main():
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=20)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, cb("01")); await c.start_notify(YC_EXTRA, cb("03"))
        await c.start_notify("00002a1c-0000-1000-8000-00805f9b34fb", lambda _, d: log("<- TEMP", bytes(d).hex()))
        await send(c, 0x0200, b"GC")
        for dt in (0x020C, 0x020E, 0x020D, 0x0210, 0x0213, 0x0219):
            await send(c, dt, b"", 1.5)
        log("===== spo2 long")
        await send(c, 0x032F, bytes([1, 2]), 75)
        await send(c, 0x032F, bytes([0, 2]), 2)
        for kind in range(3, 10):
            log(f"===== type {kind}")
            await send(c, 0x032F, bytes([1, kind]), 12)
            await send(c, 0x032F, bytes([0, kind]), 2)
        log("===== temp measure 0x0318")
        await send(c, 0x0318, b"\x01", 30)
        log("===== history")
        for dt in (0x0502, 0x0504, 0x0506, 0x0508, 0x0509, 0x051A, 0x051E, 0x052F):
            await send(c, dt, b"", 3)
asyncio.run(main())
