#!/usr/bin/env python3
"""tasks.md の機械的な検査（cc-sdd の Task Plan Review Gate の補助）。

目的: requirements.md の受け入れ基準の ID が、すべて tasks.md の `_Requirements:_` に現れること、
      大項目の番号が連続すること、小項目に `_Requirements:_` と完了条件の項目があること、
      (P) の小項目に `_Boundary:_` があることを検査する。
使い方: python3 scripts/check_tasks.py <仕様名>...   （全仕様: python3 scripts/check_tasks.py --all）
依存: Python 3 の標準ライブラリのみ。ファイルは読み取りだけで、書き換えない。
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent / "docs" / "specs"


def req_ids(text: str) -> list[str]:
    """requirements.md の受け入れ基準の ID（`N.M`）を集める。

    `#### Acceptance Criteria` の下の番号つきの行だけを数える（`check_requirements.py` と同じ判定。 全体レビュー D24）。

    Args:
        text: requirements.md の本文。

    Returns:
        ID の一覧（出現順）。
    """
    ids, n, in_criteria = [], 0, False
    for line in text.split("\n"):
        m = re.match(r"### Requirement (\d+):", line)
        if m:
            n = int(m.group(1))
            in_criteria = False
            continue
        if line.startswith("## 設計で定める"):
            n = 0
        if line.startswith("#### Acceptance Criteria"):
            in_criteria = True
            continue
        if line.startswith("#") and not line.startswith("####"):
            in_criteria = False
        m = re.match(r"(\d+)\. ", line)
        if m and n and in_criteria:
            ids.append(f"{n}.{m.group(1)}")
    return ids


def check(spec: str) -> list[str]:
    errs: list[str] = []
    req = (ROOT / spec / "requirements.md").read_text(encoding="utf-8")
    p = ROOT / spec / "tasks.md"
    if not p.exists():
        return [f"{spec}: tasks.md がない"]
    text = p.read_text(encoding="utf-8")
    want = req_ids(req)
    got: set[str] = set()
    for m in re.finditer(r"_Requirements: ([0-9., ]+)_", text):
        got.update(x.strip() for x in m.group(1).split(","))
    miss = [i for i in want if i not in got]
    extra = sorted(got - set(want))
    if miss:
        errs.append(f"{spec}: 未対応の受け入れ基準 {miss}")
    if extra:
        errs.append(f"{spec}: 存在しない ID {extra}")
    majors = [int(m.group(1)) for m in re.finditer(r"^- \[[ x]\]\*? (\d+)\. ", text, flags=re.M)]
    if majors != list(range(1, len(majors) + 1)):
        errs.append(f"{spec}: 大項目の番号が連続しない {majors}")
    blocks = re.split(r"(?m)^(?=- \[[ x]\]\*? \d+\.\d+ )", text)
    subs = [b for b in blocks if re.match(r"- \[[ x]\]\*? \d+\.\d+ ", b)]
    for b in subs:
        head = b.split("\n", 1)[0]
        if "_Requirements:" not in b:
            errs.append(f"{spec}: {head[:40]}: _Requirements がない")
        if b.count("\n  - ") < 3:
            errs.append(f"{spec}: {head[:40]}: 詳細の項目が 3 つ未満")
        if re.match(r"- \[[ x]\]\*? \d+\.\d+ \(P\)", head) and "_Boundary:" not in b:
            errs.append(f"{spec}: {head[:40]}: (P) に _Boundary がない")
    print(f"{spec}: 大項目 {len(majors)}、小項目 {len(subs)}、受け入れ基準 {len(want)} 件、未対応 {len(miss)} 件")
    return errs


def main() -> int:
    specs = [d.name for d in sorted(ROOT.iterdir()) if d.is_dir()] if sys.argv[1:] == ["--all"] else sys.argv[1:]
    errs: list[str] = []
    for s in specs:
        errs += check(s)
    for e in errs:
        print("ERROR", e)
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
