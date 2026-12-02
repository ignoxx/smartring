# Yucheng (SmartHealth app) BLE protocol helpers.
# Frame: [group, key, len_lo, len_hi, payload..., crc_lo, crc_hi], len = payload + 6.
import struct

YC_WRITE = "be940001-7333-be46-b7ae-689e71722bd5"
YC_EXTRA = "be940003-7333-be46-b7ae-689e71722bd5"
YC_EPOCH = 946684800  # ring timestamps are seconds since 2000-01-01

def crc16(data: bytes) -> int:
    s = 0xFFFF
    for b in data:
        s = (((s << 8) & 0xFF00) | ((s >> 8) & 0xFF)) ^ b
        s ^= (s & 0xFF) >> 4
        s ^= (s << 12) & 0xFFFF
        s ^= ((s & 0xFF) << 5) & 0xFFFF
    return s

def frame(dtype: int, payload: bytes = b"") -> bytes:
    body = bytes([dtype >> 8, dtype & 0xFF]) + struct.pack("<H", len(payload) + 6) + payload
    return body + struct.pack("<H", crc16(body))

def parse(pkt: bytes) -> tuple[int, bytes, bool]:
    """Returns (dataType, payload, crc_ok)."""
    n = struct.unpack_from("<H", pkt, 2)[0]
    ok = len(pkt) >= n and crc16(pkt[: n - 2]) == struct.unpack_from("<H", pkt, n - 2)[0]
    return (pkt[0] << 8) | pkt[1], pkt[4 : n - 2], ok
