#!/usr/bin/env python3
"""requirements.md の機械的な確認を行う。

cc-sdd の requirements-review-gate の Mechanical Checks に相当する。
要件の見出しの番号、受け入れ基準の検証区分、英語の EARS キーワードの
残り、設計に属する用語を検査し、受け入れ基準の ID を出力する。

使い方:
    python3 scripts/check_requirements.py FILE [--ids]
    --ids を付けると、ID の一覧（<仕様名>/<N.M>）を標準出力に出す。
依存: Python 3 の標準ライブラリのみ。FILE は読み取りだけで、書き換えない。
終了コード: 問題があれば 1、なければ 0、引数の誤りは 2。
"""
import re
import sys
from pathlib import Path

REQUIREMENT_HEADING = re.compile(r"^### Requirement (\d+): .+$")
ANY_REQUIREMENT_HEADING = re.compile(r"^### Requirement\b")
CRITERION_LINE = re.compile(r"^(\d+)\. (.+)$")
# 検証区分は 1 つ、または「、」で区切った複数（例: `（検証: V1、V2）`。 V1 の自動試験と V2 の実機の確認の両方が要る基準）。
VERIFICATION_CLASS = re.compile(r"（検証: V[123](?:、V[123])*）$")
ENGLISH_EARS_KEYWORD = re.compile(r"\b(When|While|Where|If|shall)\b")
# 設計に属する用語の例。利用者に見える形式名（TOML など）は対象外とする。
DESIGN_TERMS = ["SQLite", "tokio", "windows-sys", "ReadDirectoryChangesW",
                "crate", "mutex", "スレッド"]


def check_requirements(path: Path) -> tuple[list[str], list[str]]:
    """requirements.md を検査し、問題と受け入れ基準の ID を返す。

    Args:
        path: 検査する requirements.md。親ディレクトリ名を仕様名とする。

    Returns:
        問題の説明のリストと、受け入れ基準の ID のリスト。
    """
    spec_name = path.parent.name
    problems: list[str] = []
    criterion_ids: list[str] = []
    requirement_number: int | None = None
    in_criteria = False
    for line_number, line in enumerate(
            path.read_text(encoding="utf-8").splitlines(), 1):
        if ANY_REQUIREMENT_HEADING.match(line):
            match = REQUIREMENT_HEADING.match(line)
            requirement_number = int(match.group(1)) if match else None
            if match is None:
                problems.append(f"{line_number}: 見出しに数字の ID がない")
            in_criteria = False
            continue
        if line.startswith("#### Acceptance Criteria"):
            in_criteria = True
            continue
        if line.startswith("#") and not line.startswith("####"):
            in_criteria = False
        match = CRITERION_LINE.match(line)
        if not (in_criteria and requirement_number and match):
            continue
        if not VERIFICATION_CLASS.search(line):
            problems.append(f"{line_number}: 検証区分がない")
        if ENGLISH_EARS_KEYWORD.search(line):
            problems.append(f"{line_number}: 英語の EARS キーワードがある")
        for term in DESIGN_TERMS:
            if term in line:
                problems.append(f"{line_number}: 設計に属する用語 {term}")
        criterion_ids.append(
            f"{spec_name}/{requirement_number}.{match.group(1)}")
    if not criterion_ids:
        problems.append("受け入れ基準が 1 件もない")
    return problems, criterion_ids


def main(argv: list[str]) -> int:
    """コマンドライン引数を解釈し、検査結果を出力する。

    Args:
        argv: sys.argv。FILE を 1 つ指定する。--ids は任意。

    Returns:
        終了コード。問題があれば 1、なければ 0、引数の誤りは 2。
    """
    paths = [arg for arg in argv[1:] if not arg.startswith("--")]
    if len(paths) != 1:
        print(__doc__)
        return 2
    problems, criterion_ids = check_requirements(Path(paths[0]))
    for problem in problems:
        print("NG", problem)
    print(f"受け入れ基準: {len(criterion_ids)} 件、"
          f"問題: {len(problems)} 件")
    if "--ids" in argv:
        print("\n".join(criterion_ids))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
