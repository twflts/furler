"""scripts/image_sheet.py の PNG の読み込みの検査（不正な入力）と、png_diff.py の読み込みの共通化。"""

import struct
import sys
import tempfile
import unittest
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import image_sheet  # noqa: E402
import png_diff  # noqa: E402

SIGNATURE = b"\x89PNG\r\n\x1a\n"


def chunk(kind: bytes, body: bytes) -> bytes:
    crc = zlib.crc32(kind + body) & 0xFFFFFFFF
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", crc)


def png(rows: list[bytes], filters: list[int] | None = None, width: int = 2) -> bytes:
    ihdr = struct.pack(">IIBBBBB", width, len(rows), 8, 2, 0, 0, 0)
    filters = filters or [0] * len(rows)
    raw = b"".join(bytes([f]) + r for f, r in zip(filters, rows))
    return SIGNATURE + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


class ReadPngTest(unittest.TestCase):
    def test_a_valid_png_is_read(self):
        w, h, bpp, rows = image_sheet.read_png(png([bytes(range(6))]))
        self.assertEqual((w, h, bpp, rows), (2, 1, 3, [bytes(range(6))]))

    def test_a_non_png_is_rejected(self):
        with self.assertRaises(ValueError):
            image_sheet.read_png(b"GIF89a" + bytes(40))

    def test_a_png_without_ihdr_is_rejected(self):
        data = SIGNATURE + chunk(b"IDAT", zlib.compress(b"x")) + chunk(b"IEND", b"")
        with self.assertRaises(ValueError):
            image_sheet.read_png(data)

    def test_a_truncated_chunk_is_rejected(self):
        with self.assertRaises(ValueError):
            image_sheet.read_png(png([bytes(6)])[:-30])

    def test_short_pixel_data_is_rejected(self):
        ihdr = struct.pack(">IIBBBBB", 2, 3, 8, 2, 0, 0, 0)
        data = SIGNATURE + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(7))) + chunk(b"IEND", b"")
        with self.assertRaises(ValueError):
            image_sheet.read_png(data)

    def test_an_unknown_filter_type_is_rejected(self):
        with self.assertRaises(ValueError):
            image_sheet.read_png(png([bytes(6)], filters=[5]))


class PngDiffLoadTest(unittest.TestCase):
    def test_png_diff_uses_the_shared_reader(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "a.png"
            path.write_bytes(png([bytes(range(6))]))
            self.assertEqual(png_diff.load(str(path)), (2, 1, 3, [bytes(range(6))]))
            path.write_bytes(b"not a png at all")
            with self.assertRaises(ValueError):
                png_diff.load(str(path))


if __name__ == "__main__":
    unittest.main()
