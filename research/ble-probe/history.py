# Read-only history dump shared by prep.py and dump.py. Never sends Health_Delete* commands.
# A history query answers with a header (record count) on 01, data frames on 03, then a block
# trailer 0x0580 [packets u16, bytes u16, crc16 u16] over the concatenated data payloads.
# Like the app (YCBTClientImpl.packetHealthHandle), we ack the trailer: [0] = ok, [4] = CRC mismatch.
import asyncio, struct, time
from yc import YC_WRITE, YC_EXTRA, crc16, frame, parse

# dataType -> name, from Constants.DATATYPE.Health_History* in the decompiled SDK
HISTORY = {
    0x0502: "sport", 0x0504: "sleep", 0x0506: "heart", 0x0508: "blood",
    0x0509: "all", 0x051A: "spo2", 0x052B: "monitoring", 0x052D: "sport-mode", 0x0566: "wearing",
}
BLOCK = 0x0580

class Link:
    """Logs every frame to stdout and a file, and lets callers wait for a specific dataType."""

    def __init__(self, client, logfile):
        self.c, self.f, self.t0 = client, open(logfile, "a"), time.monotonic()
        self.waiting: dict[int, asyncio.Future] = {}
        self.block: list[bytes] = []  # data payloads received on 03 since the last query

    def log(self, *a):
        line = f"{time.monotonic() - self.t0:7.1f} " + " ".join(map(str, a))
        print(line, flush=True); self.f.write(line + "\n"); self.f.flush()

    def _on(self, tag):
        def cb(_, d):
            dt, pl, ok = parse(bytes(d))
            self.log(f"<- {tag} {dt:04x} {'' if ok else 'BADCRC '}{pl.hex()}")
            if tag == "03": self.block.append(pl)
            fut = self.waiting.pop(dt, None)
            if fut and not fut.done(): fut.set_result(pl)
        return cb

    async def start(self):
        await self.c.start_notify(YC_WRITE, self._on("01"))
        await self.c.start_notify(YC_EXTRA, self._on("03"))

    def expect(self, dt) -> asyncio.Future:
        fut = asyncio.get_running_loop().create_future(); self.waiting[dt] = fut
        return fut

    async def send(self, dt, pl=b"", timeout=3.0):
        """Send a frame and return the ring's reply payload for the same dataType (None on timeout)."""
        fut = self.expect(dt)
        self.log(f"-> {dt:04x} {pl.hex()}")
        await self.c.write_gatt_char(YC_WRITE, frame(dt, pl), response=True)
        try: return await asyncio.wait_for(fut, timeout)
        except asyncio.TimeoutError: return None

    async def history(self, timeout=60.0):
        """Query every history type and verify + ack each block trailer."""
        for dt, name in HISTORY.items():
            self.log(f"===== {name}")
            self.block = []
            trailer = self.expect(BLOCK)  # registered before the query: the trailer can follow the header within ms
            header = await self.send(dt)
            if header is None or header in (b"\xfc", b"\xfe") or header == b"\x00\x00":
                self.waiting.pop(BLOCK, None); continue
            try: pl = await asyncio.wait_for(trailer, timeout)
            except asyncio.TimeoutError:
                self.log(f"!! no block trailer for {name} after {timeout}s"); continue
            packets, size, crc = struct.unpack_from("<HHH", pl)
            data = b"".join(self.block)
            ok = len(self.block) == packets and len(data) == size and crc16(data) == crc
            self.log(f"== {name}: {packets} packets, {size} bytes, {'ok' if ok else f'MISMATCH (got {len(self.block)} packets, {len(data)} bytes, crc {crc16(data):04x})'}")
            await self.c.write_gatt_char(YC_WRITE, frame(BLOCK, b"\x00" if ok else b"\x04"), response=True)
            await asyncio.sleep(0.5)
