# Morning read-only dump for the overnight test: battery, steps, then every history type.
# Appends to the same overnight-<date>.log as prep.py. Usage: uv run dump.py [log date YYYY-MM-DD]
import asyncio, datetime, sys
from bleak import BleakClient, BleakScanner
from history import Link

async def main(day: str):
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=60)
    if not dev: raise SystemExit("ring not found (is the phone app disconnected?)")
    async with BleakClient(dev) as c:
        link = Link(c, f"overnight-{day}.log"); await link.start()
        link.log("===== dump", datetime.datetime.now().isoformat())
        await link.send(0x0200, b"GC")  # battery %
        await link.send(0x020C)         # current steps
        await link.history()

if __name__ == "__main__":
    asyncio.run(main(sys.argv[1] if len(sys.argv) > 1 else str(datetime.date.today() - datetime.timedelta(days=1))))
