import asyncio
from bleak import BleakScanner
async def main():
    found = await BleakScanner.discover(timeout=12, return_adv=True)
    for addr,(d,adv) in sorted(found.items(), key=lambda x:-x[1][1].rssi):
        md = {k:v.hex() for k,v in adv.manufacturer_data.items()}
        print(addr, adv.rssi, repr(adv.local_name), md, adv.service_uuids)
asyncio.run(main())
