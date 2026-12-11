#!/usr/bin/env python3
"""Furler のアイコン（crates/furler/res/furler.ico）を、幾何図形から生成する。

目的: 独自のアイコンを作る（要件 ui/6.1）。 既存のアイコンのファイルは、読まない。
図案: 濃い青の角丸の正方形に、白い 3 本の横棒で作った「F」と、右下の明るい青の丸（呼び出しの印）。
使い方: python3 scripts/generate_icon.py [出力先]   既定は crates/furler/res/furler.ico
依存: Python 3 の標準ライブラリのみ。 PNG 圧縮の ICO（Windows Vista 以降）。 同じ入力から、同じバイト列を作る。
"""
import pathlib
import struct
import sys
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
SIZES = [16, 24, 32, 48, 64, 256]
BG = (0x1B, 0x3A, 0x63)
FG = (0xFF, 0xFF, 0xFF)
ACCENT = (0x4F, 0xC1, 0xFF)


def in_round_rect(x: float, y: float, r: float) -> bool:
    """単位正方形（0〜1）の角丸の正方形の内側か。"""
    if x < 0 or x > 1 or y < 0 or y > 1:
        return False
    cx = min(max(x, r), 1 - r)
    cy = min(max(y, r), 1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def in_box(x: float, y: float, x0: float, y0: float, x1: float, y1: float) -> bool:
    return x0 <= x <= x1 and y0 <= y <= y1


def shade(x: float, y: float):
    """単位正方形の 1 点の色。 外側は None。"""
    if not in_round_rect(x, y, 0.22):
        return None
    # 「F」: 縦棒と、上と中の横棒。
    if in_box(x, y, 0.24, 0.20, 0.38, 0.80) or in_box(x, y, 0.24, 0.20, 0.72, 0.34) or in_box(x, y, 0.24, 0.46, 0.60, 0.58):
        return FG
    if (x - 0.72) ** 2 + (y - 0.72) ** 2 <= 0.12 ** 2:
        return ACCENT
    return BG


def render(size: int) -> bytes:
    """RGBA の生データ（4x4 の副画素の平均）。"""
    sub = 4
    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            acc = [0, 0, 0, 0]
            for sy in range(sub):
                for sx in range(sub):
                    c = shade((px + (sx + 0.5) / sub) / size, (py + (sy + 0.5) / sub) / size)
                    if c is not None:
                        acc[0] += c[0]
                        acc[1] += c[1]
                        acc[2] += c[2]
                        acc[3] += 1
            n = sub * sub
            if acc[3] == 0:
                row += bytes((0, 0, 0, 0))
            else:
                row += bytes((acc[0] // acc[3], acc[1] // acc[3], acc[2] // acc[3], acc[3] * 255 // n))
        rows.append(bytes(row))
    return b"".join(b"\x00" + r for r in rows)


def png(size: int) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(render(size), 9)) + chunk(b"IEND", b"")


def build_ico() -> bytes:
    images = [(s, png(s)) for s in SIZES]
    out = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    body = b""
    for size, data in images:
        dim = 0 if size >= 256 else size
        out += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset + len(body))
        body += data
    return out + body


def main() -> int:
    dest = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "crates" / "furler" / "res" / "furler.ico"
    dest.parent.mkdir(parents=True, exist_ok=True)
    data = build_ico()
    dest.write_bytes(data)
    print(f"生成した: {dest}（{len(data)} バイト、{len(SIZES)} サイズ）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
