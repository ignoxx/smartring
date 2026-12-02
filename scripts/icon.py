# Renders the app icon PNGs (same shapes as web/public/icon.svg) without any image libraries.
# Usage: python3 scripts/icon.py
import struct, zlib

BG, LIME, OLIVE = (0x12, 0x14, 0x10), (0xd7, 0xf5, 0x80), (0x7d, 0x97, 0x53)

def color(x, y):  # coordinates in the 512 × 512 SVG space
    d = ((x - 256) ** 2 + (y - 256) ** 2) ** 0.5
    if ((x - 372) ** 2 + (y - 372) ** 2) ** 0.5 <= 30: return OLIVE
    if 114 <= d <= 158: return LIME
    return BG

def png(size, path, ss=3):
    rows = []
    for py in range(size):
        row = bytearray([0])
        for px in range(size):
            acc = [0, 0, 0]
            for sy in range(ss):
                for sx in range(ss):
                    c = color((px + (sx + .5) / ss) * 512 / size, (py + (sy + .5) / ss) * 512 / size)
                    for i in range(3): acc[i] += c[i]
            row += bytes(v // (ss * ss) for v in acc)
        rows.append(bytes(row))
    def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)) \
        + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
    open(path, "wb").write(data)

png(180, "web/public/icon-180.png")
png(512, "web/public/icon-512.png", ss=2)
