# Subscribe to every notify/indicate char, then send candidate commands and log what comes back.
import asyncio, sys
from bleak import BleakClient, BleakScanner

NAME = "Smart Ring XXXX"
NUS_RX = "6e400002-b5a3-f393-e0a9-e50e24dcca9e"

def colmi(cmd: int, payload: bytes = b"") -> bytes:
    p = bytearray(16); p[0] = cmd; p[1:1 + len(payload)] = payload
    p[15] = sum(p[:15]) & 0xFF
    return bytes(p)

async def main():
    dev = await BleakScanner.find_device_by_name(NAME, timeout=20)
    async with BleakClient(dev) as c:
        for s in c.services:
            for ch in s.characteristics:
                if {"notify", "indicate"} & set(ch.properties):
                    try:
                        await c.start_notify(ch, lambda h, d, u=ch.uuid[4:8]: print(f"<- {u} {d.hex()}", flush=True))
                    except Exception as e:
                        print("sub fail", ch.uuid, e)
        await asyncio.sleep(2)
        for name, pkt in [("battery", colmi(0x03)), ("hr-log", colmi(0x15)), ("steps", colmi(0x43)), ("realtime-hr", colmi(0x69, b"\x01\x01"))]:
            print(f"-> {name} {pkt.hex()}", flush=True)
            await c.write_gatt_char(NUS_RX, pkt, response=False)
            await asyncio.sleep(3)
        await c.write_gatt_char(NUS_RX, colmi(0x6a, b"\x01"), response=False)
        await asyncio.sleep(2)
asyncio.run(main())
