#!/usr/bin/env python3
"""全仕様の requirements.md から、承認前の確認用の一覧を作る。

仕様ごとに、概要、要件の見出しと受け入れ基準の数（検証区分つき）、未決事項を集め、
未決事項は仕様をまたいだ通し番号を付ける。 利用者が番号で回答できるようにするため。

使い方:
    python3 scripts/requirements_overview.py [--out FILE]
    既定の出力先は docs/requirements_overview.md。 --out - で標準出力。
依存: Python 3 の標準ライブラリのみ。 requirements.md は読み取りだけで、書き換えない。
終了コード: 成功で 0、仕様が見つからなければ 2。
"""
import re
import sys
from collections import Counter
from pathlib import Path

# 実行時の作業ディレクトリに依存しない（全体レビュー D25）。
ROOT = Path(__file__).resolve().parent.parent
SPECS_DIR = ROOT / "docs" / "specs"
# 依存の順序（steering/roadmap.md の順）に近い読み順。 未知の仕様は末尾に並べる。
ORDER = ["nfr", "index", "watcher-scanner", "path-rules", "search", "actions",
         "history-ranking", "keybindings-modes", "ui"]
HEADING = re.compile(r"^### Requirement (\d+): (.+)$")
CRITERION = re.compile(r"^(\d+)\. (.+)$")
# 検証区分は 1 つ、または「、」で区切った複数（`（検証: V1、V2）`）。 複数は、区分ごとの件数に、それぞれ数える。
VERIFY = re.compile(r"（検証: (V[123](?:、V[123])*)）\s*$")


def section(text: str, title: str) -> list[str]:
    """`## title` から次の `## ` までの行を返す。"""
    lines = text.split("\n")
    out: list[str] = []
    inside = False
    for line in lines:
        if line.startswith("## "):
            if inside:
                break
            inside = line[3:].strip() == title
            continue
        if inside:
            out.append(line)
    return out


def summarize(spec: str) -> dict:
    """仕様 1 件の概要、要件ごとの基準の数、未決事項を求める。"""
    text = (SPECS_DIR / spec / "requirements.md").read_text(encoding="utf-8")
    intro = [l for l in section(text, "Introduction") if l.strip()]
    requirements: list[tuple[str, str, Counter]] = []
    number, title, counts = "", "", Counter()
    in_criteria = False
    for line in text.split("\n"):
        m = HEADING.match(line)
        if m:
            if number:
                requirements.append((number, title, counts))
            number, title, counts, in_criteria = m.group(1), m.group(2), Counter(), False
            continue
        if line.startswith("#### Acceptance Criteria"):
            in_criteria = True
            continue
        if line.startswith("## "):
            if number:
                requirements.append((number, title, counts))
            number, in_criteria = "", False
            continue
        if in_criteria:
            c = CRITERION.match(line)
            if c:
                v = VERIFY.search(c.group(2))
                counts["all"] += 1
                for klass in (v.group(1).split("、") if v else ["?"]):
                    counts[klass] += 1
    if number:
        requirements.append((number, title, counts))
    open_items = []
    for title in ("未決事項", "設計で定める事項"):
        for line in section(text, title):
            c = CRITERION.match(line)
            if c:
                open_items.append((title, c.group(2).strip()))
    return {"spec": spec, "intro": intro[0] if intro else "", "requirements": requirements,
            "open": open_items}


def render(summaries: list[dict]) -> str:
    out = ["# 要件の一覧（承認前の確認用）", "",
           "`scripts/requirements_overview.py` が `docs/specs/*/requirements.md` から生成した。 手で編集しない。",
           "要件の本文は各仕様の `requirements.md` が正本で、本書には複製しない（概要と件数、未決事項だけを集めた）。",
           "", ""]
    total = Counter()
    for s in summaries:
        for _, _, c in s["requirements"]:
            total.update(c)
    out += ["## 全体", "",
            f"- 仕様: {len(summaries)} 件、受け入れ基準: {total['all']} 件"
            f"（V1 {total['V1']} 件: コアの自動テスト、V2 {total['V2']} 件: Windows 実機、V3 {total['V3']} 件: 文書とコードの照合。 複数の区分を持つ基準は、それぞれに数える）",
            f"- 未決事項: {sum(1 for s in summaries for k, _ in s['open'] if k == '未決事項')} 件（利用者の確認が要る項目。回答がない項目は推奨案で進める）",
            f"- 設計で定める事項: {sum(1 for s in summaries for k, _ in s['open'] if k == '設計で定める事項')} 件（利用者の確認は要らない）",
            "", ""]
    out += ["## 仕様の一覧", "", "| 仕様 | 要件 | 受け入れ基準 | V1 | V2 | V3 | 未決事項 | 設計で定める事項 |", "| --- | --- | --- | --- | --- | --- | --- | --- |"]
    for s in summaries:
        c = Counter()
        for _, _, k in s["requirements"]:
            c.update(k)
        out.append(f"| {s['spec']} | {len(s['requirements'])} | {c['all']} | {c['V1']} | {c['V2']} | {c['V3']} | {sum(1 for k, _ in s['open'] if k == '未決事項')} | {sum(1 for k, _ in s['open'] if k == '設計で定める事項')} |")
    out += ["", ""]
    for s in summaries:
        out += [f"## {s['spec']}", "", s["intro"], "", "要件:", ""]
        for number, title, c in s["requirements"]:
            out.append(f"- 要件 {number} {title}: 受け入れ基準 {c['all']} 件")
        out += [""]
    out += ["", "## 未決事項と設計で定める事項", "",
            "未決事項は、利用者の確認が要る項目。 設計で定める事項は、設計の段階で決める項目と、実機で未確認の項目。 番号は仕様名と仕様内の通し番号（例: `ui-3`）。",
            ""]
    for s in summaries:
        if not s["open"]:
            continue
        out += [f"### {s['spec']}", ""]
        for i, (kind, item) in enumerate(s["open"], 1):
            out.append(f"- `{s['spec']}-{i}`（{kind}）: {item}")
        out += [""]
    if not any(s["open"] for s in summaries):
        out += ["なし。", ""]
    return "\n".join(out) + "\n"


def main(argv: list[str]) -> int:
    out_path = ROOT / "docs" / "requirements_overview.md"
    if "--out" in argv:
        i = argv.index("--out")
        if i + 1 >= len(argv):
            print("--out の後に出力先が要る", file=sys.stderr)
            return 2
        out_path = Path(argv[i + 1])
    specs = [d.name for d in SPECS_DIR.iterdir() if (d / "requirements.md").exists()]
    if not specs:
        print("docs/specs/*/requirements.md が見つからない", file=sys.stderr)
        return 2
    specs.sort(key=lambda n: (ORDER.index(n) if n in ORDER else len(ORDER), n))
    text = render([summarize(n) for n in specs])
    if str(out_path) == "-":
        sys.stdout.write(text)
    else:
        out_path.write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
