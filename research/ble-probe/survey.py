# Sensor survey: device info/feature queries, then each on-demand measurement type in turn.
# Logs every frame from all channels with a timestamp so results can be attributed per type.
import asyncio, time
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, YC_EXTRA, frame, parse

T0 = time.monotonic()
def log(*a): print(f"{time.monotonic()-T0:6.1f}", *a, flush=True)

def cb(tag):
    def f(_, d):
        try:
            dt, pl, ok = parse(bytes(d)); log(f"<- {tag} {dt:04x} {'' if ok else 'BADCRC '}{pl.hex()}")
        except Exception:
            log(f"<- {tag} raw {bytes(d).hex()}")
    return f

async def send(c, dt, pl=b"", wait=1.5):
    log(f"-> {dt:04x} {pl.hex()}")
    await c.write_gatt_char(YC_WRITE, frame(dt, pl), response=True)
    await asyncio.sleep(wait)

async def main():
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=20)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, cb("01")); await c.start_notify(YC_EXTRA, cb("03"))
        for u, t in [("2a37", "HR"), ("2a1c", "TEMP"), ("2a1e", "ITEMP"), ("2a19", "BATT"), ("fea1", "WXSTEP"), ("ae02", "JL")]:
            try: await c.start_notify(f"0000{u}-0000-1000-8000-00805f9b34fb", lambda _, d, t=t: log(f"<- {t} {bytes(d).hex()}"))
            except Exception as e: log("sub fail", u, e)
        log("battery read", (await c.read_gatt_char("00002a19-0000-1000-8000-00805f9b34fb")).hex())
        # feature / info queries with candidate payloads
        for dt in (0x0200, 0x0201, 0x0202, 0x0203, 0x0204, 0x0205, 0x0207, 0x0208, 0x020a, 0x0210, 0x0211, 0x0212, 0x0220):
            for pl in (b"GC", b"GF", b"", b"\x01"):
                await send(c, dt, pl, 0.8)
        # each measurement type for 35s
        for kind in range(0, 10):
            log(f"===== measurement type {kind}")
            await send(c, 0x032F, bytes([1, kind]), 35)
            await send(c, 0x032F, bytes([0, kind]), 2)
        log("===== realtime stream 0309")
        await send(c, 0x0309, b"\x01", 25)
        await send(c, 0x0309, b"\x00", 1)
        for dt in (0x0502, 0x0504, 0x0506, 0x0508, 0x0509, 0x051A, 0x052F):
            await send(c, dt, b"", 2)
asyncio.run(main())
