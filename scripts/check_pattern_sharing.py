#!/usr/bin/env python3
"""検索のワイルドカードと正規表現が、path-rules のパターンだけを使うことの照合（要件 search/2.9、path-rules/9.1）。

目的: search が、独自の構文（正規表現のエンジン、ワイルドカードの照合）を持たないことを、コードで確認する。
使い方: python3 scripts/check_pattern_sharing.py   終了コード 0 = 問題なし、1 = 違反あり
依存: Python 3.9 以降の標準ライブラリだけ。 読み取りだけで、何も書き込まない。
"""

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from rust_strip import production_code  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
SEARCH_DIR = ROOT / "crates/furler-core/src/search"

# search が直接使ってはいけないもの（独自のエンジンの取り込み、path-rules の内部の直接利用）。
FORBIDDEN = [
    (r"\bregex_lite\b", "正規表現のエンジンを直接使っている（path-rules の Pattern を使う）"),
    (r"\bregex::", "正規表現のエンジンを直接使っている"),
    (r"rules::wildcard", "ワイルドカードの照合器を直接使っている（Pattern を経由する）"),
    (r"\bWildcard::new\b", "ワイルドカードの照合器を直接作っている（Pattern::compile を使う）"),
]
# matcher が Pattern で組み立てていること。
REQUIRED_IN_MATCHER = [r"Pattern::compile", r"rules::pattern::"]


def production_text(path: Path) -> str:
    """コメントと、試験の節（コード中の最初の #[cfg(test)] 以降）を除いた本文。"""
    return production_code(path.read_text(encoding="utf-8"))


def main() -> int:
    problems = []
    for p in sorted(SEARCH_DIR.glob("*.rs")):
        if p.name.endswith("_tests.rs"):
            continue
        body = production_text(p)
        for pat, why in FORBIDDEN:
            if re.search(pat, body):
                problems.append(f"{p.relative_to(ROOT)}: {why}")
    matcher = production_text(SEARCH_DIR / "matcher.rs")
    for pat in REQUIRED_IN_MATCHER:
        if not re.search(pat, matcher):
            problems.append(f"matcher.rs に {pat} がない（Pattern を使っていない）")
    for line in problems:
        print("NG", line)
    if not problems:
        print("OK: search は、ワイルドカードと正規表現に、path-rules の Pattern だけを使う")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
