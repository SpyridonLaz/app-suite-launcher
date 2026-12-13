"""Draws the launcher icon (monogram F in a square frame, blue middle arm) with the standard library only.

Run:  python assets/icon/make_icon.py
Writes, next to this file:
  launcher.ico      multi-size icon (16-256 px, PNG entries) for the exe, installer and shortcuts
  icon-256.png      preview
  icon-64.rgba      raw 64x64 RGBA, embedded as the window icon (apps/launcher/src/main.rs)

Small sizes get thicker strokes and a larger frame so the F stays readable at 16 px.
"""

import struct
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent

TILE = (0x0D, 0x0F, 0x12)
BORDER = (0x2A, 0x2F, 0x36)
INK = (0xE6, 0xE8, 0xEB)
ACCENT = (0x3B, 0x82, 0xF6)
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
SS = 4  # supersamples per axis


# Hand-placed on the pixel grid for the sizes Windows shows most (taskbar, title bar, Explorer):
# frame (a, b, w), stem (x1, x2, top, bottom), top arm right edge + its bottom, middle arm (top, bottom, right).
PIXEL = {
    16: dict(frame=(2, 14, 1), stem=(5, 7, 4, 12), top=(12, 6), mid=(7, 9, 10)),
    24: dict(frame=(3, 21, 1), stem=(8, 11, 7, 17), top=(16, 10), mid=(12, 15, 14)),
    32: dict(frame=(4, 28, 2), stem=(11, 14, 9, 23), top=(22, 12), mid=(15, 18, 20)),
}


def layout(size):
    """Shapes in a 0..100 square, painted in order: (kind, colour, rect or extra)."""
    if size in PIXEL:
        k = 100 / size
        g = PIXEL[size]
        a, b, w = (v * k for v in g["frame"])
        x1, x2, yt, yb = (v * k for v in g["stem"])
        tr, tb = (v * k for v in g["top"])
        mt, mb, mr = (v * k for v in g["mid"])
        return [
            ("tile", TILE, None),
            ("frame", INK, (a, a, b, b, w)),
            ("rect", INK, (x1, yt, x2, yb)),
            ("rect", INK, (x1, yt, tr, tb)),
            ("rect", ACCENT, (x1, mt, mr, mb)),
        ]
    if size <= 24:
        a, w, s = 10, 9, 13
    elif size <= 48:
        a, w, s = 16, 6, 10
    else:
        a, w, s = 22, 4, 8
    b = 100 - a
    p, q = a + w, b - w  # inner box of the frame
    n = q - p
    x0 = p + 0.26 * n
    yt, yb = p + 0.18 * n, p + 0.82 * n
    ym = p + 0.5 * n - s / 2
    return [
        ("tile", TILE, None),
        ("frame", INK, (a, a, b, b, w)),
        ("rect", INK, (x0, yt, x0 + s, yb)),            # stem
        ("rect", INK, (x0, yt, p + 0.76 * n, yt + s)),  # top arm
        ("rect", ACCENT, (x0, ym, p + 0.64 * n, ym + s)),  # middle arm (accent)
    ]


def inside(kind, data, x, y):
    if kind == "rect":
        x1, y1, x2, y2 = data
        return x1 <= x < x2 and y1 <= y < y2
    if kind == "frame":
        a, _, b, _, w = data
        outer = a <= x < b and a <= y < b
        inner = a + w <= x < b - w and a + w <= y < b - w
        return outer and not inner
    raise ValueError(kind)


def in_tile(x, y, r=6.0):
    if not (0 <= x < 100 and 0 <= y < 100):
        return False
    cx = min(max(x, r), 100 - r)
    cy = min(max(y, r), 100 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def render(size):
    shapes = layout(size)
    border = max(1.0, 100 / size)  # about one pixel wide at every size
    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            acc = [0.0, 0.0, 0.0]
            cover = 0
            for sy in range(SS):
                for sx in range(SS):
                    x = (px + (sx + 0.5) / SS) * 100 / size
                    y = (py + (sy + 0.5) / SS) * 100 / size
                    if not in_tile(x, y):
                        continue
                    cover += 1
                    edge = size >= 32 and (not in_tile(x - border, y) or not in_tile(x + border, y) or not in_tile(x, y - border) or not in_tile(x, y + border))
                    colour = BORDER if edge else TILE
                    for kind, c, data in shapes[1:]:
                        if inside(kind, data, x, y):
                            colour = c
                    for i in range(3):
                        acc[i] += colour[i]
            if cover:
                row += bytes(round(acc[i] / cover) for i in range(3)) + bytes([round(255 * cover / SS / SS)])
            else:
                row += b"\0\0\0\0"
        rows.append(bytes(row))
    return rows


def png(rows, size):
    raw = b"".join(b"\0" + r for r in rows)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def ico(images):
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, blobs = b"", b""
    for size, data in images:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
        blobs += data
    return header + entries + blobs


def main():
    images = []
    for size in SIZES:
        rows = render(size)
        data = png(rows, size)
        images.append((size, data))
        if size == 256:
            (OUT / "icon-256.png").write_bytes(data)
        if size == 64:
            (OUT / "icon-64.rgba").write_bytes(b"".join(rows))
    (OUT / "launcher.ico").write_bytes(ico(images))
    print("wrote", ", ".join(str(s) for s in SIZES))


if __name__ == "__main__":
    main()
