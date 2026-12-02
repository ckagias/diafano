"""Draws Diafano's icon (a translucent rounded bar holding three dots, like a taskbar) and
writes assets/diafano.ico with PNG images at the usual sizes. Pure Python, no packages.

Run from the repository root:  python3 tools/make_icon.py
"""

import math
import struct
import zlib

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
COLOR = (0x5A, 0xB4, 0xFF)


def coverage(distance):
    return min(1.0, max(0.0, 0.5 - distance))


def round_rect(x, y, x0, y0, x1, y1, r):
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    hx, hy = (x1 - x0) / 2 - r, (y1 - y0) / 2 - r
    qx, qy = abs(x - cx) - hx, abs(y - cy) - hy
    outside = math.hypot(max(qx, 0), max(qy, 0))
    return outside + min(max(qx, qy), 0) - r


def draw(n):
    s = float(n)
    stroke = max(1.0, s / 16)
    rows = []
    for y in range(n):
        row = bytearray([0])  # PNG filter: none
        for x in range(n):
            px, py = x + 0.5, y + 0.5
            d = round_rect(px, py, 0.5, s * 0.28, s - 0.5, s * 0.72, s * 0.22)
            outer, inner = coverage(d), coverage(d + stroke)
            dots = max(coverage(math.hypot(px - cx, py - s * 0.5) - s * 0.09) for cx in (s * 0.3, s * 0.5, s * 0.7))
            alpha = min(1.0, max((outer - inner) + inner * 0.4, dots))
            row += bytes([*COLOR, round(alpha * 255)])
        rows.append(bytes(row))
    return png(n, b"".join(rows))


def png(n, raw):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def main():
    images = [(n, draw(n)) for n in SIZES]
    out = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    for n, data in images:
        side = 0 if n >= 256 else n
        out += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    out += b"".join(data for _, data in images)
    with open("assets/diafano.ico", "wb") as f:
        f.write(out)


main()
