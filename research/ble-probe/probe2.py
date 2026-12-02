# Send read-only YC queries and log every frame the ring returns.
import asyncio, sys
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, YC_EXTRA, frame, parse

QUERIES = [int(x, 16) for x in sys.argv[1:]]

def on(tag):
    def cb(_, d: bytearray):
        try:
            dt, pl, ok = parse(bytes(d))
            print(f"<- {tag} {dt:04x} crc={'ok' if ok else 'BAD'} len={len(pl)} {pl.hex()}", flush=True)
        except Exception:
            print(f"<- {tag} raw {d.hex()}", flush=True)
    return cb

async def main():
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=20)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, on("01"))
        await c.start_notify(YC_EXTRA, on("03"))
        for q in QUERIES:
            print(f"-> {q:04x} {frame(q).hex()}", flush=True)
            await c.write_gatt_char(YC_WRITE, frame(q), response=True)
            await asyncio.sleep(2.5)
asyncio.run(main())
