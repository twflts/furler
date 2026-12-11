#!/usr/bin/env python3
"""シンボルを残した実行ファイルの、クレートごと、モジュールごとの大きさを集計する（実行ファイルの大きさの調査用）。

目的: `furler.exe` の大きさの内訳（自作のコード、依存クレート、標準ライブラリ）を調べ、削れる部分を見つける。
使い方: python3 scripts/size_report.py dist/bin/size/furler-sym.exe [--top N]
    `dist/bin/size/furler-sym.exe` は、`bash build/podman_build.sh size` が作る（base と同じコードで、シンボルを残したもの）。
依存: Python 3 と、binutils の `nm`（`nm -S -C --size-sort` の出力を読む）。 実行ファイルは、読むだけで、書き換えない。
注意: シンボルのない領域（リソース、PE ヘッダー、パディング、インライン展開で別の関数に入ったコード）は、集計に出ない。
"""

import argparse
import re
import subprocess
import sys
from collections import Counter


def read_symbols(path: str) -> list[tuple[int, str]]:
    """`nm` の出力から、（大きさ、デマングルした名前）を返す。"""
    out = subprocess.run(
        ["nm", "-S", "-C", "--size-sort", path],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    symbols = []
    for line in out.splitlines():
        parts = line.split(None, 3)
        # 形式: <アドレス> <大きさ> <種別> <名前>
        if len(parts) < 4 or parts[2] not in "tTrRdDbB":
            continue
        try:
            symbols.append((int(parts[1], 16), parts[3]))
        except ValueError:
            continue
    return symbols


def crate_of(name: str) -> tuple[str, str]:
    """名前から、（クレート、モジュール）を求める。 求められなければ、（`other`、``）。"""
    # `<furler_core::x::Y as core::fmt::Debug>::fmt` や `core::ptr::drop_in_place<...>` の先頭の経路を取り出す。
    text = name.lstrip("<").lstrip("&").lstrip("*")
    match = re.match(r"([A-Za-z_][A-Za-z0-9_]*)(?:::([A-Za-z_][A-Za-z0-9_]*))?", text)
    if not match:
        return "other", ""
    return match.group(1), match.group(2) or ""


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("exe", help="シンボルを残した実行ファイル")
    parser.add_argument("--top", type=int, default=25, help="表示する上位の数（既定は 25）")
    args = parser.parse_args()

    symbols = read_symbols(args.exe)
    total = sum(size for size, _ in symbols)
    if total == 0:
        print("シンボルが読めません（strip されていないか確認してください）", file=sys.stderr)
        return 1
    by_crate: Counter[str] = Counter()
    by_module: Counter[str] = Counter()
    for size, name in symbols:
        crate, module = crate_of(name)
        by_crate[crate] += size
        if crate in ("furler_core", "furler_win", "furler"):
            by_module[f"{crate}::{module}"] += size

    print(f"集計したシンボルの合計: {total / 1024:.1f} KB（{len(symbols)} 個）")
    print("\n== クレートごと ==")
    for crate, size in by_crate.most_common(args.top):
        print(f"{size / 1024:9.1f} KB {100 * size / total:5.1f} %  {crate}")
    print("\n== 自作のクレートの、モジュールごと ==")
    for module, size in by_module.most_common(args.top):
        print(f"{size / 1024:9.1f} KB {100 * size / total:5.1f} %  {module}")
    print("\n== 大きいシンボル ==")
    for size, name in sorted(symbols, reverse=True)[: args.top]:
        print(f"{size / 1024:9.1f} KB  {name[:110]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
