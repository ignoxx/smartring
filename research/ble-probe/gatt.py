# Connect to the ring by name and dump its full GATT table (readable values included).
import asyncio
from bleak import BleakClient, BleakScanner

NAME = "Smart Ring XXXX"

async def main():
    dev = await BleakScanner.find_device_by_name(NAME, timeout=20)
    if not dev:
        raise SystemExit("ring not found")
    async with BleakClient(dev) as c:
        for s in c.services:
            print(f"[S] {s.uuid} {s.description}")
            for ch in s.characteristics:
                val = ""
                if "read" in ch.properties:
                    try:
                        v = await c.read_gatt_char(ch)
                        val = f" = {v.hex()} {v!r}"
                    except Exception as e:
                        val = f" read-err {e}"
                print(f"   [C] {ch.uuid} h={ch.handle} {ch.properties} {ch.description}{val}")
                for d in ch.descriptors:
                    print(f"      [D] {d.uuid}")
asyncio.run(main())
