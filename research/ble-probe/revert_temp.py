# Undo the temperature-monitor setting (0x0120) the temp test switched on.
import asyncio
from bleak import BleakClient, BleakScanner
from yc import YC_WRITE, frame, parse
async def main():
    dev = await BleakScanner.find_device_by_name("Smart Ring XXXX", timeout=60)
    async with BleakClient(dev) as c:
        await c.start_notify(YC_WRITE, lambda _, d: print("<-", *[x.hex() if isinstance(x, bytes) else x for x in parse(bytes(d))[:2]], flush=True))
        await c.write_gatt_char(YC_WRITE, frame(0x0120, b"\x00\x01"), response=True); await asyncio.sleep(2)
asyncio.run(main())
