"""実機の撮影を、縮小して並べた PNG、または一部を拡大した PNG にする。

目的: 実機の確認のスクリプト（tests/gui/verify_ui_style.ps1、PoC-16）が撮った
画像（PNG、BMP）を、Claude が少ない枚数で見比べる。
使い方:
    python3 -I scripts/image_sheet.py sheet OUT.png SCALE COLS IMAGE...
        1/SCALE に縮小し、COLS 列に並べる
    python3 -I scripts/image_sheet.py crop OUT.png X Y W H ZOOM IMAGE...
        左上 (X, Y) から W×H を ZOOM 倍にし、横に並べる
対応する形式: PNG（8 ビット、RGB か RGBA、インターレースなし）、
BMP（32 ビット、非圧縮）。 隙間はマゼンタで塗る。
依存: Python 3 の標準ライブラリのみ。 出力先のファイルだけを書く。
"""

import struct
import sys
import zlib

# 幅、高さ、1 画素のバイト数、行（先頭の 3 バイトが RGB）。
type Image = tuple[int, int, int, list[bytes]]


def read_png(data: bytes) -> Image:
    """PNG を読む。 対応しない形式は、ValueError を送出する。"""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    pos, idat = 8, b""
    width = height = bpp = 0
    while pos + 8 <= len(data):
        n, kind = struct.unpack(">I4s", data[pos : pos + 8])
        body = data[pos + 8 : pos + 8 + n]
        if len(body) != n:
            raise ValueError("truncated PNG chunk")
        pos += 12 + n
        if kind == b"IHDR":
            fields = struct.unpack(">IIBBBBB", body)
            width, height, depth, ctype, _, _, interlace = fields
            if depth != 8 or ctype not in (2, 6) or interlace != 0:
                raise ValueError(
                    f"unsupported PNG: depth={depth} color={ctype}"
                    f" interlace={interlace}"
                )
            bpp = 3 if ctype == 2 else 4
        elif kind == b"IDAT":
            idat += body
    if bpp == 0:
        raise ValueError("PNG without IHDR")
    try:
        raw = zlib.decompress(idat)
    except zlib.error as e:
        raise ValueError(f"PNG pixel data is broken: {e}") from e
    stride = width * bpp
    if len(raw) < height * (stride + 1):
        raise ValueError("PNG pixel data is shorter than the header says")
    rows: list[bytes] = []
    prev = bytearray(stride)
    i = 0
    for _ in range(height):
        filt = raw[i]
        if filt > 4:
            raise ValueError(f"unknown PNG filter type: {filt}")
        line = bytearray(raw[i + 1 : i + 1 + stride])
        i += 1 + stride
        for x in range(stride):
            left = line[x - bpp] if x >= bpp else 0
            up = prev[x]
            up_left = prev[x - bpp] if x >= bpp else 0
            if filt == 1:
                line[x] = (line[x] + left) & 255
            elif filt == 2:
                line[x] = (line[x] + up) & 255
            elif filt == 3:
                line[x] = (line[x] + (left + up) // 2) & 255
            elif filt == 4:
                p = left + up - up_left
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - up_left)
                if pa <= pb and pa <= pc:
                    pred = left
                elif pb <= pc:
                    pred = up
                else:
                    pred = up_left
                line[x] = (line[x] + pred) & 255
        rows.append(bytes(line))
        prev = line
    return width, height, bpp, rows


def read_bmp(data: bytes) -> Image:
    """32 ビットの BMP を読み、行を RGB の順にする。"""
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    if struct.unpack_from("<H", data, 28)[0] != 32:
        raise ValueError("unsupported BMP: not 32 bits per pixel")
    top_down = height < 0
    height = abs(height)
    rows = []
    for y in range(height):
        src_y = y if top_down else height - 1 - y
        start = offset + src_y * width * 4
        bgra = data[start : start + width * 4]
        rgb = bytearray()
        for k in range(0, len(bgra), 4):
            rgb += bytes((bgra[k + 2], bgra[k + 1], bgra[k]))
        rows.append(bytes(rgb))
    return width, height, 3, rows


def read_image(path: str) -> Image:
    """PNG か BMP を、先頭のバイトで見分けて読む。

    Raises:
        ValueError: PNG でも BMP でもない、または対応しない形式の場合。
    """
    with open(path, "rb") as f:
        data = f.read()
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        return read_png(data)
    if data[:2] == b"BM":
        return read_bmp(data)
    raise ValueError(f"not a PNG or BMP: {path}")


def write_png(path: str, width: int, height: int, rows: list[bytes]) -> None:
    """RGB の行を、PNG（8 ビット、RGB）として書く。"""
    raw = b"".join(b"\x00" + r for r in rows)

    def chunk(kind: bytes, body: bytes) -> bytes:
        """PNG のチャンク（長さ、種類、本体、CRC）を作る。"""
        crc = zlib.crc32(kind + body) & 0xFFFFFFFF
        length = struct.pack(">I", len(body))
        return length + kind + body + struct.pack(">I", crc)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", header))
        f.write(chunk(b"IDAT", zlib.compress(raw, 6)))
        f.write(chunk(b"IEND", b""))


GAP = 6
MAGENTA = b"\xff\x00\xff"


def sheet(out: str, scale: int, cols: int, paths: list[str]) -> None:
    """画像を 1/scale に縮小し、cols 列に並べて out に書く。"""
    images = [read_image(p) for p in paths]
    cell_w = max(i[0] for i in images) // scale
    cell_h = max(i[1] for i in images) // scale
    n_rows = (len(images) + cols - 1) // cols
    width = cols * cell_w + (cols + 1) * GAP
    height = n_rows * cell_h + (n_rows + 1) * GAP
    canvas = [bytearray(MAGENTA * width) for _ in range(height)]
    for k, (w, h, bpp, rows) in enumerate(images):
        ox = GAP + (k % cols) * (cell_w + GAP)
        oy = GAP + (k // cols) * (cell_h + GAP)
        for y in range(h // scale):
            src, line = rows[y * scale], canvas[oy + y]
            for x in range(w // scale):
                i = x * scale * bpp
                line[(ox + x) * 3 : (ox + x) * 3 + 3] = src[i : i + 3]
    write_png(out, width, height, [bytes(r) for r in canvas])


def crop(
    out: str, left: int, top: int, w: int, h: int, zoom: int, paths: list[str]
) -> None:
    """各画像の (left, top) から w×h を zoom 倍にし、横に並べて out に書く。

    画像の外にはみ出した部分は、マゼンタのまま残す。
    """
    images = [read_image(p) for p in paths]
    width = len(images) * (w * zoom + GAP) + GAP
    height = h * zoom + 2 * GAP
    canvas = [bytearray(MAGENTA * width) for _ in range(height)]
    for k, (iw, ih, bpp, rows) in enumerate(images):
        ox = GAP + k * (w * zoom + GAP)
        for y in range(h * zoom):
            sy = top + y // zoom
            if not 0 <= sy < ih:
                continue
            src, line = rows[sy], canvas[GAP + y]
            for x in range(w * zoom):
                sx = left + x // zoom
                if 0 <= sx < iw:
                    dst = (ox + x) * 3
                    line[dst : dst + 3] = src[sx * bpp : sx * bpp + 3]
    write_png(out, width, height, [bytes(r) for r in canvas])


def main(argv: list[str]) -> int:
    """引数を解釈して実行する。 引数の誤りは、使い方を表示して 2 を返す。"""
    if len(argv) >= 5 and argv[1] == "sheet":
        sheet(argv[2], int(argv[3]), int(argv[4]), argv[5:])
    elif len(argv) >= 9 and argv[1] == "crop":
        crop(argv[2], *(int(v) for v in argv[3:8]), argv[8:])
    else:
        print(__doc__, file=sys.stderr)
        return 2
    print(argv[2])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
