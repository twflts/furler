#!/usr/bin/env python3
"""actions の安全性の照合（要件 actions/2.8、actions/5.4）。

照合する内容:
  2.8  管理者としての実行の動詞（runas）を、コードが使わない
  5.4  コマンド ラインの組み立てが、cmd.exe を経由しない（cmd.exe、ComSpec、/c を使わない）
使い方: python3 scripts/check_actions_safety.py   終了コード 0 = 問題なし、1 = 違反あり
依存: Python 3.9 以降の標準ライブラリだけ。 読み取りだけ。 コメントと、試験の節（#[cfg(test)] 以降）は対象にしない。
例外: `eq_ignore_ascii_case("cmd.exe")` は、設定された実行ファイルが cmd.exe かを判定して、メタ文字を含む対象を拒否するための比較であり、
      cmd.exe を起動しないため、対象にしない（全体レビュー A3。 plan.rs の is_interpreted_by_cmd）。
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGETS = [ROOT / "crates/furler-core/src/actions", ROOT / "crates/furler-win/src/actions"]
FORBIDDEN = [
    (r"runas", "管理者としての実行の動詞（runas）"),
    (r"cmd\.exe", "cmd.exe の経由"),
    (r"ComSpec", "ComSpec（cmd.exe の場所）の参照"),
    (r'"/c"', "cmd.exe の /c の引数"),
    # NULL（`ptr::null()`、`std::ptr::null()`、`null_mut()`）以外の動詞の指定。
    (r"lpVerb\s*:\s*(?!(?:std::)?(?:ptr::)?null)\S", "動詞の指定（lpVerb は NULL のまま）"),
]


# cmd.exe の判定だけの比較（起動ではない）。
DETECTION_ONLY = re.compile(r'eq_ignore_ascii_case\("cmd(\.exe)?"\)')


def strip_trailing_comment(line: str) -> str:
    """行末の `//` コメントを除く。 文字列リテラルの中の `//` は、除かない。"""
    in_string = False
    i = 0
    while i < len(line):
        c = line[i]
        if in_string:
            if c == "\\":
                i += 1
            elif c == '"':
                in_string = False
        elif c == '"':
            in_string = True
        elif line.startswith("//", i):
            return line[:i]
        i += 1
    return line


def code_only(text: str) -> str:
    """試験の節、コメント（行頭と行末）、cmd.exe の判定だけの比較を除いた本文を返す。"""
    text = text.split("#[cfg(test)]", 1)[0]
    text = DETECTION_ONLY.sub("", text)
    lines = [strip_trailing_comment(line) for line in text.splitlines() if not line.lstrip().startswith("//")]
    return "\n".join(lines)


def main() -> int:
    problems = []
    checked = 0
    for d in TARGETS:
        for p in sorted(d.glob("*.rs")):
            checked += 1
            body = code_only(p.read_text(encoding="utf-8"))
            for pat, why in FORBIDDEN:
                if re.search(pat, body):
                    problems.append(f"{p.relative_to(ROOT)}: {why}")
    for line in problems:
        print("NG", line)
    if not problems:
        print(f"OK: {checked} ファイルに、runas、cmd.exe、ComSpec、/c、動詞の指定がない")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
