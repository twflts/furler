#!/usr/bin/env python3
"""2 枚の PNG（8 ビット、RGB または RGBA、インターレースなし）を、画素で比べる。

目的: 画面の変更（4.5 以降）の前後の撮影を比べ、見た目が変わっていないことを確かめる。
使い方: python3 scripts/png_diff.py BEFORE.png AFTER.png [--tol N] [--ignore X0,Y0,X1,Y1]...
  --tol N: 各チャンネルの差が N 以下の画素は、同じとみなす（既定 0）。
  --ignore: 比べない矩形（両端を含む。 繰り返せる）。 警告の表示、キャレット、マウス ポインターを除くときに使う。
出力: 大きさ、違う画素の数、違う領域の外接する矩形。 同じなら終了コード 0、違えば 1、読めなければ 2。
依存: 標準ライブラリのみ。
"""

import sys
import zlib

from image_sheet import read_image


def load(path):
    """PNG を読み、幅、高さ、1 画素のバイト数、行を返す。 読めなければ ValueError。"""
    return read_image(path)


def main(argv):
    tol = 0
    ignore = []
    args = argv[1:]
    while "--ignore" in args:
        i = args.index("--ignore")
        ignore.append(tuple(int(v) for v in args[i + 1].split(",")))
        del args[i : i + 2]
    if "--tol" in args:
        i = args.index("--tol")
        tol = int(args[i + 1])
        del args[i : i + 2]
    if len(args) != 2:
        print(__doc__)
        return 2
    try:
        wa, ha, ba, ra = load(args[0])
        wb, hb, bb, rb = load(args[1])
    except (OSError, ValueError, zlib.error) as e:
        print(f"読めない: {e}")
        return 2
    print(f"before {wa}x{ha}  after {wb}x{hb}")
    if (wa, ha) != (wb, hb):
        print("大きさが違う")
        return 1
    count, x0, y0, x1, y1 = 0, wa, ha, -1, -1
    for y in range(ha):
        for x in range(wa):
            if any(a <= x <= c and b <= y <= d for a, b, c, d in ignore):
                continue
            pa = ra[y][x * ba : x * ba + 3]
            pb = rb[y][x * bb : x * bb + 3]
            if any(abs(p - q) > tol for p, q in zip(pa, pb)):
                count += 1
                x0, y0, x1, y1 = min(x0, x), min(y0, y), max(x1, x), max(y1, y)
    if count == 0:
        print("同じ（違う画素 0）")
        return 0
    print(f"違う画素 {count}  領域 x={x0}..{x1} y={y0}..{y1}")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
