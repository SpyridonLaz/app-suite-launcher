"""Tests for make_icon.py. Run from the repo root:  python -I -m unittest discover -s assets/icon -p "test_*.py" """

import struct
import sys
import tempfile
import unittest
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import make_icon as mi  # noqa: E402

PNG_SIG = b"\x89PNG\r\n\x1a\n"


def decode_png(data):
    """Minimal decoder for the 8-bit RGBA, filter-0 PNGs the generator writes. Returns (w, h, rows)."""
    assert data[:8] == PNG_SIG
    pos, chunks = 8, []
    while pos < len(data):
        (n,) = struct.unpack(">I", data[pos:pos + 4])
        tag, body = data[pos + 4:pos + 8], data[pos + 8:pos + 8 + n]
        (crc,) = struct.unpack(">I", data[pos + 8 + n:pos + 12 + n])
        assert crc == zlib.crc32(tag + body) & 0xFFFFFFFF, f"bad CRC in {tag}"
        chunks.append((tag, body))
        pos += 12 + n
    assert pos == len(data)
    assert chunks[0][0] == b"IHDR" and chunks[-1] == (b"IEND", b"")
    w, h, depth, ctype, comp, filt, interlace = struct.unpack(">IIBBBBB", chunks[0][1])
    assert (depth, ctype, comp, filt, interlace) == (8, 6, 0, 0, 0)
    raw = zlib.decompress(b"".join(b for t, b in chunks if t == b"IDAT"))
    stride = w * 4 + 1
    assert len(raw) == stride * h
    rows = []
    for y in range(h):
        assert raw[y * stride] == 0
        rows.append(raw[y * stride + 1:(y + 1) * stride])
    return w, h, rows


def px(rows, x, y):
    return tuple(rows[y][x * 4:x * 4 + 4])


class IcoTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = (HERE / "launcher.ico").read_bytes()

    def test_header(self):
        self.assertEqual(struct.unpack("<HHH", self.data[:6]), (0, 1, len(mi.SIZES)))

    def test_entries_sizes_offsets_and_pngs(self):
        n = len(mi.SIZES)
        expected_offset = 6 + 16 * n
        for i, size in enumerate(mi.SIZES):
            w, h, colors, res, planes, bpp, length, offset = struct.unpack("<BBBBHHII", self.data[6 + 16 * i:22 + 16 * i])
            with self.subTest(size=size):
                want = 0 if size == 256 else size
                self.assertEqual((w, h), (want, want))
                self.assertEqual((colors, res, planes, bpp), (0, 0, 1, 32))
                self.assertEqual(offset, expected_offset)
                blob = self.data[offset:offset + length]
                self.assertEqual(len(blob), length)
                pw, ph, rows = decode_png(blob)
                self.assertEqual((pw, ph, len(rows)), (size, size, size))
                expected_offset += length
        self.assertEqual(expected_offset, len(self.data))

    def test_sizes_cover_windows_set(self):
        self.assertEqual(mi.SIZES, [16, 20, 24, 32, 40, 48, 64, 128, 256])


class OutputFilesTests(unittest.TestCase):
    def test_rgba_length(self):
        self.assertEqual(len((HERE / "icon-64.rgba").read_bytes()), 64 * 64 * 4)

    def test_preview_png_is_256(self):
        w, h, _ = decode_png((HERE / "icon-256.png").read_bytes())
        self.assertEqual((w, h), (256, 256))

    def test_generator_is_deterministic_and_matches_committed_files(self):
        names = ["launcher.ico", "icon-256.png", "icon-64.rgba"]
        with tempfile.TemporaryDirectory() as tmp:
            old = mi.OUT
            mi.OUT = Path(tmp)
            try:
                mi.main()
                first = {n: (Path(tmp) / n).read_bytes() for n in names}
                mi.main()
                second = {n: (Path(tmp) / n).read_bytes() for n in names}
            finally:
                mi.OUT = old
        self.assertEqual(first, second)
        for n in names:
            with self.subTest(file=n):
                self.assertEqual(first[n], (HERE / n).read_bytes(), "committed file is stale; rerun make_icon.py")


class Glyph16Tests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = mi.render(16)

    def is_light(self, p):
        return p[:3] == mi.INK and p[3] == 255

    def test_stem_is_light(self):
        for y in range(4, 12):
            for x in (5, 6):
                if (x, y) in {(5, 7), (6, 7)} or 7 <= y < 9:
                    continue  # middle arm rows are blue
                self.assertEqual(px(self.rows, x, y), (*mi.INK, 255), (x, y))

    def test_top_arm_is_light(self):
        for y in (4, 5):
            for x in range(5, 12):
                self.assertEqual(px(self.rows, x, y), (*mi.INK, 255), (x, y))

    def test_middle_arm_is_blue(self):
        for y in (7, 8):
            for x in range(5, 10):
                self.assertEqual(px(self.rows, x, y), (*mi.ACCENT, 255), (x, y))

    def test_gap_between_top_and_middle_arm(self):
        for x in range(8, 12):
            self.assertEqual(px(self.rows, x, 6), (*mi.TILE, 255), x)
        # stem continues through the gap
        self.assertEqual(px(self.rows, 5, 6), (*mi.INK, 255))

    def test_no_blue_outside_middle_arm(self):
        for y, row in enumerate(self.rows):
            for x in range(16):
                if px(self.rows, x, y)[:3] == mi.ACCENT:
                    self.assertTrue(5 <= x < 10 and 7 <= y < 9, (x, y))

    def test_corners_not_opaque_and_centre_opaque(self):
        for x, y in ((0, 0), (15, 0), (0, 15), (15, 15)):
            self.assertLess(px(self.rows, x, y)[3], 255, (x, y))
        self.assertEqual(px(self.rows, 8, 12)[3], 255)

    def test_corners_fully_transparent_at_large_sizes(self):
        rows = mi.render(256)
        for x, y in ((0, 0), (255, 0), (0, 255), (255, 255)):
            self.assertEqual(px(rows, x, y), (0, 0, 0, 0))

    def test_16_and_24_have_no_border_colour(self):
        for size in (16, 24):
            rows = mi.render(size)
            for y in range(size):
                for x in range(size):
                    self.assertNotEqual(px(rows, x, y)[:3], mi.BORDER, (size, x, y))


if __name__ == "__main__":
    unittest.main()
