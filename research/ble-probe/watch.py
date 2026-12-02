# Long scan that prints the ring the moment any advert from it is seen (name, MAC in mfr data, or fee7/be94 service).
import asyncio, time
from bleak import BleakScanner
T0 = time.monotonic()
def seen(d, adv):
    blob = "".join(v.hex() for v in adv.manufacturer_data.values())
    if "aabbccddeeff" in blob or (adv.local_name or "").startswith("Smart Ring") or any(u.startswith(("0000fee7", "be94")) for u in adv.service_uuids):
        print(f"{time.monotonic()-T0:5.1f}s FOUND {d.address} {adv.local_name} rssi={adv.rssi}", flush=True)
async def main():
    async with BleakScanner(seen):
        await asyncio.sleep(90)
asyncio.run(main())
