#!/usr/bin/env python3
"""行と状態の書式の、要素の種類とキーが、設計書とコードで一致することを照合する（要件 ui/8.2）。

目的: docs/specs/ui/design.md が定める要素の種類（候補の行、状態の行、共通）と共通のキーを、
crates/furler-core/src/ui/rowfmt.rs の実装（from_name と allowed_keys）と突き合わせる。
使い方: python3 scripts/check_ui_format_doc.py [--write 出力先.md]
依存: Python 3 の標準ライブラリのみ。 書き換えは、--write で指定した出力先だけ。
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DESIGN = (ROOT / "docs/specs/ui/design.md").read_text(encoding="utf-8")
CODE = (ROOT / "crates/furler-core/src/ui/rowfmt.rs").read_text(encoding="utf-8")


def ticks(text: str) -> list[str]:
    return re.findall(r"`([a-z_]+)`", text)


def line_with(prefix: str) -> str:
    for ln in DESIGN.splitlines():
        if ln.lstrip("- ").startswith(prefix):
            return ln
    raise SystemExit(f"設計書に見つからない: {prefix}")


def main() -> int:
    row_line = line_with("候補の行の要素の種類:")
    status_line = line_with("状態の行の要素の種類:")
    common_line = line_with("共通のキー:")
    row_kinds = [k for k in ticks(row_line.split("の要素の種類:")[1]) if k in {"mark", "icon", "name", "dir", "kind", "text", "space", "fill"}]
    # 説明文の中の `*` などを除き、各要素の名前だけを、先頭の名前として拾う。
    row_kinds = list(dict.fromkeys(row_kinds))
    status_kinds = list(dict.fromkeys(k for k in ticks(status_line.split("の要素の種類:")[1]) if k in {"mode", "index", "count", "state", "selection", "notice", "filter", "text", "space", "fill"}))
    common_keys = list(dict.fromkeys(k for k in ticks(common_line) if k in {"color", "bold", "prefix", "suffix", "max_width", "ellipsis", "truncate"}))
    code_kinds = set(re.findall(r'"([a-z]+)" => Self::', CODE))
    code_keys = set()
    m = re.search(r"fn allowed_keys.*?\n    \}\n", CODE, re.S)
    if m:
        code_keys = set(re.findall(r'"([a-z_]+)"', m.group(0)))
    doc_kinds = set(row_kinds) | set(status_kinds)
    problems = []
    if doc_kinds != code_kinds:
        problems.append(f"要素の種類が一致しない: 設計書のみ {sorted(doc_kinds - code_kinds)}、コードのみ {sorted(code_kinds - doc_kinds)}")
    for key in common_keys:
        if key not in code_keys:
            problems.append(f"共通のキーがコードにない: {key}")
    # `underline`、`italic`、`strike` は、装飾のキーとして使える（ui/14）。 安全な表示（制御文字の可視化、拡張子）を変えるキーだけを禁じる。
    for key in ("ext_style", "safe"):
        if key in code_keys:
            problems.append(f"安全な表示を変えるキーが、コードに存在する: {key}")
    lines = [
        "# 行と状態の書式の表記の照合（ui/8.2）",
        "",
        f"- 候補の行の要素: {', '.join(row_kinds)}",
        f"- 状態の行の要素: {', '.join(status_kinds)}",
        f"- 共通のキー: {', '.join(common_keys)}",
        f"- コードの要素の種類: {', '.join(sorted(code_kinds))}",
        f"- コードのキー: {', '.join(sorted(code_keys))}",
        f"- 結果: {'一致' if not problems else '不一致'}",
    ] + [f"- 問題: {p}" for p in problems]
    out = "\n".join(lines) + "\n"
    print(out)
    if "--write" in sys.argv:
        dest = pathlib.Path(sys.argv[sys.argv.index("--write") + 1])
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(out, encoding="utf-8")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
