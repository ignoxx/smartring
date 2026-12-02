# Temperature check: standard GATT thermometer (2a1c/2a1e, interval 2a21) + YC temperature commands with payload variants.
import asyncio, time
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, YC_EXTRA, frame, parse
T0 = time.monotonic()
def log(*a): print(f"{time.monotonic()-T0:6.1f}", *a, flush=True)
def cb(tag):
    def f(_, d):
        dt, pl, ok = parse(bytes(d)); log(f"<- {tag} {dt:04x} {pl.hex()}")
    return f
G = lambda u: f"0000{u}-0000-1000-8000-00805f9b34fb"
async def main():
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=60)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, cb("01")); await c.start_notify(YC_EXTRA, cb("03"))
        for u in ("2a1c", "2a1e"):
            await c.start_notify(G(u), lambda _, d, u=u: log(f"<- GATT {u} {bytes(d).hex()}"))
        for u in ("2a1d", "2a21"):
            try: log("read", u, (await c.read_gatt_char(G(u))).hex())
            except Exception as e: log("read", u, "err", e)
        try:
            await c.write_gatt_char(G("2a21"), b"\x01\x00", response=True); log("wrote 2a21 interval=1s")
        except Exception as e: log("write 2a21 err", e)
        for dt, pl in [(0x0318, b""), (0x0318, b"\x01\x00"), (0x0318, b"\x01\x01"), (0x031F, b"\x01"), (0x020E, b"GC"), (0x0120, b"\x01\x01"), (0x051E, b"")]:
            log(f"-> {dt:04x} {pl.hex()}"); await c.write_gatt_char(YC_WRITE, frame(dt, pl), response=True); await asyncio.sleep(2)
        log("listening 30s"); await asyncio.sleep(30)
asyncio.run(main())
