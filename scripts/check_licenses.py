#!/usr/bin/env python3
"""依存のライセンスを検査し、第三者のライセンス表示の文書を生成する（要件 nfr/9.3、nfr/9.6）。

目的: 依存が、許可リスト（MIT、Apache-2.0、BSD、ISC、Zlib、Unlicense）のライセンスだけであることを確認する。
      配布物に同梱する THIRD_PARTY_LICENSES.txt を、依存のライセンス ファイルと、build/licenses/ の原文
      （ビルドの道具が実行ファイルに組み込むランタイム。 cargo metadata に現れない）から作る。
使い方:
  python3 scripts/check_licenses.py                 検査だけ（失敗で終了コード 1）
  python3 scripts/check_licenses.py --notices       検査して、dist/THIRD_PARTY_LICENSES.txt を生成する
  python3 scripts/check_licenses.py --allow MIT     許可リストを指定（試験用。 複数回指定可）
  python3 scripts/check_licenses.py --self-test     式の評価、版の照合、原文の連結の自己試験
依存: Python 3 の標準ライブラリと、cargo（cargo metadata。 依存が取得済みであること）。
      --notices は、mingw-w64 の版を dpkg-query で確かめるため、ビルドのコンテナで実行する。
      製品のコードに依存せず、書き込むのは --notices のときの dist/ だけである。
"""
from __future__ import annotations

import argparse
import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-gnu"
DEFAULT_ALLOW = {
    "MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense",
}
# MPL、LGPL、GPL は、採用前に利用者へ確認する（プロジェクトの方針）。 許可リストに含めない。

LICENSE_DIR = ROOT / "build" / "licenses"
# build/licenses/ の原文と、下の一覧を調べた版。 版を変えるときは、組み込まれる部品と原文を調べ直す。
TOOLCHAIN_RUST = "1.99.1"
TOOLCHAIN_MINGW = "12.0.0"
MINGW_PACKAGE = "mingw-w64-x86-64-dev"
# （見出し、build/licenses/ の原文のファイル）。 libgcc は、GCC Runtime Library Exception が表示を条件にしないため、含めない。
TOOLCHAIN_NOTICES = (
    (
        f"Rust standard library {TOOLCHAIN_RUST}  （MIT OR Apache-2.0。 MIT を適用する）\n"
        "std::backtrace: Copyright (c) 2014 Alex Crichton\n"
        "std::sync::mpmc: Copyright (c) 2019 The Crossbeam Project Developers",
        "rust-LICENSE-MIT.txt",
    ),
    ("Unicode data in the Rust standard library  （Unicode-3.0）", "unicode-3.0.txt"),
    ("addr2line 0.27.1  （Apache-2.0 OR MIT。 MIT を適用する）", "addr2line-LICENSE-MIT.txt"),
    ("gimli 0.34.0  （MIT OR Apache-2.0。 MIT を適用する）", "gimli-LICENSE-MIT.txt"),
    ("object 0.39.1  （Apache-2.0 OR MIT。 MIT を適用する）", "object-LICENSE-MIT.txt"),
    ("rustc-demangle 0.1.28  （MIT OR Apache-2.0。 MIT を適用する）", "rustc-demangle-LICENSE-MIT.txt"),
    ("compiler-builtins  （MIT AND Apache-2.0 WITH LLVM-exception）", "compiler-builtins-LICENSE.txt"),
    (f"MinGW-w64 runtime {TOOLCHAIN_MINGW}", "mingw-w64-runtime.txt"),
)


def tokenize(expr: str) -> list[str]:
    expr = expr.replace("/", " OR ")
    return re.findall(r"\(|\)|[A-Za-z0-9.+\-]+", expr)


class _BadExpression(Exception):
    """式の構文の誤り（字句が足りない、余る、括弧が対応しない）。 許可しない扱いにする。"""


def evaluate(expr: str, allow: set[str]) -> bool:
    """SPDX の式を評価する。 OR は、いずれかが許可、AND は、すべてが許可、WITH は、例外を無視する。

    構文が不正な式（演算子の後に字句がない、字句が余る、括弧が閉じない）は、許可しない（全体レビュー D21）。
    """
    toks = tokenize(expr)
    pos = 0

    def peek():
        return toks[pos] if pos < len(toks) else None

    def take():
        nonlocal pos
        if pos >= len(toks):
            raise _BadExpression
        pos += 1
        return toks[pos - 1]

    def atom() -> bool:
        t = take()
        if t == "(":
            v = or_expr()
            if take() != ")":
                raise _BadExpression
            return v
        if t == ")" or t.upper() in {"AND", "OR", "WITH"}:
            raise _BadExpression
        ok = t.rstrip("+") in allow or t in allow
        if peek() and peek().upper() == "WITH":
            take()
            take()
        return ok

    def and_expr() -> bool:
        v = atom()
        while peek() and peek().upper() == "AND":
            take()
            r = atom()
            v = v and r
        return v

    def or_expr() -> bool:
        v = and_expr()
        while peek() and peek().upper() == "OR":
            take()
            r = and_expr()
            v = v or r
        return v

    if not toks:
        return False
    try:
        v = or_expr()
    except _BadExpression:
        return False
    return v and pos == len(toks)


def metadata() -> dict:
    out = subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET],
        cwd=ROOT, capture_output=True, text=True, check=False,
    )
    if out.returncode != 0:
        print(out.stderr, file=sys.stderr)
        raise SystemExit("cargo metadata に失敗した（依存が取得済みか確認する）")
    return json.loads(out.stdout)


def reachable(meta: dict, root_ids: list[str], normal_only: bool) -> set[str]:
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen: set[str] = set()
    stack = list(root_ids)
    while stack:
        i = stack.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            kinds = {k.get("kind") for k in d["dep_kinds"]}
            if normal_only and None not in kinds:
                continue
            stack.append(d["pkg"])
    return seen


def license_files(pkg: dict) -> list[pathlib.Path]:
    d = pathlib.Path(pkg["manifest_path"]).parent
    pats = re.compile(r"^(LICEN[CS]E|COPYING|UNLICENSE|NOTICE)", re.I)
    return sorted(p for p in d.iterdir() if p.is_file() and pats.match(p.name))


def containerfile_rust_version(text: str) -> str | None:
    """Containerfile の FROM 行の Rust の版（X.Y.Z）を返す。 読めなければ None。"""
    m = re.search(r"(?m)^FROM\s+\S*rust:(\d+\.\d+\.\d+)-", text)
    return m.group(1) if m else None


def installed_mingw_version() -> str | None:
    """導入されている mingw-w64 の Debian パッケージの版を返す。 確かめられなければ None。"""
    try:
        out = subprocess.run(
            ["dpkg-query", "-W", "-f=${Version}", MINGW_PACKAGE],
            capture_output=True, text=True, check=False,
        )
    except FileNotFoundError:
        return None
    if out.returncode != 0:
        return None
    return out.stdout.strip() or None


def toolchain_problems(rust: str | None, mingw: str | None) -> list[str]:
    """ビルドの道具の版が、原文を調べた版と一致するかを確かめる。

    Args:
        rust: Containerfile の Rust の版。 読めなければ None。
        mingw: mingw-w64 のパッケージの版（Debian の版の接尾辞を含んでよい）。 確かめられなければ None。

    Returns:
        一致しない項目の説明。 すべて一致すれば空。
    """
    problems = []
    if rust != TOOLCHAIN_RUST:
        problems.append(f"Rust の版が、原文を調べた版 {TOOLCHAIN_RUST} と一致しない: {rust or '版を読めない'}")
    upstream = mingw.split("-", 1)[0] if mingw else None
    if upstream != TOOLCHAIN_MINGW:
        problems.append(
            f"mingw-w64 の版が、原文を調べた版 {TOOLCHAIN_MINGW} と一致しない: "
            f"{mingw or '版を確かめられない（ビルドのコンテナで実行する）'}"
        )
    return problems


def toolchain_notices(directory: pathlib.Path) -> list[str]:
    """ビルドの道具が組み込むランタイムの表示を、THIRD_PARTY_LICENSES.txt の断片の並びにする。

    Args:
        directory: 原文のあるディレクトリ。

    Returns:
        部品ごとの見出しと原文。

    Raises:
        OSError: 原文を読めない場合。
        ValueError: 原文が空の場合。
    """
    parts = []
    for heading, name in TOOLCHAIN_NOTICES:
        text = (directory / name).read_text(encoding="utf-8")
        if not text.strip():
            raise ValueError(f"原文が空である: {name}")
        parts.append("=" * 72 + f"\n{heading}\n")
        parts.append(f"--- {name} ---\n{text}\n")
    return parts


def toolchain_self_test() -> list[str]:
    """版の照合と原文の連結を試験し、失敗した項目の名前を返す。"""
    failed = []

    def expect(ok: bool, name: str) -> None:
        """条件が偽なら、名前を記録する。"""
        if not ok:
            failed.append(name)

    rust, mingw = TOOLCHAIN_RUST, TOOLCHAIN_MINGW
    expect(toolchain_problems(rust, f"{mingw}-5") == [], "調べた版は合格")
    expect(toolchain_problems(rust, f"{mingw}-5+deb13u1") == [], "Debian の改訂の違いは合格")
    for bad_rust in ("1.99.0", "", None):
        expect(len(toolchain_problems(bad_rust, f"{mingw}-5")) == 1, f"Rust の版の不一致: {bad_rust!r}")
    for bad_mingw in ("12.0.1-1", "112.0.0-1", "13.0.0-1", "", None):
        expect(len(toolchain_problems(rust, bad_mingw)) == 1, f"mingw-w64 の版の不一致: {bad_mingw!r}")
    expect(len(toolchain_problems(None, None)) == 2, "両方の不一致")

    sample = "FROM docker.io/library/rust:1.2.3-trixie\n"
    expect(containerfile_rust_version("# comment\n" + sample) == "1.2.3", "FROM 行の版")
    expect(containerfile_rust_version("# " + sample) is None, "コメントの行は読まない")
    expect(containerfile_rust_version("FROM debian:trixie\n") is None, "Rust のイメージでない")
    real = (ROOT / "build" / "Containerfile").read_text(encoding="utf-8")
    expect(containerfile_rust_version(real) == rust, "現在の Containerfile の版")

    joined = "".join(toolchain_notices(LICENSE_DIR))
    for marker in (
        "The Rust Project Contributors", "Unicode, Inc.", "The gimli Developers", "The Gimli Developers",
        "Alex Crichton", "compiler-builtins", "CREDITS.TXT", "by the mingw-w64 project",
        "Redistributions in binary form must reproduce",
    ):
        expect(marker in joined, f"表示に含まれる語: {marker}")
    expect(all(f"\n{heading}\n" in joined for heading, _ in TOOLCHAIN_NOTICES), "部品ごとの見出し")
    listed = sorted(name for _, name in TOOLCHAIN_NOTICES)
    expect(sorted(p.name for p in LICENSE_DIR.iterdir()) == listed, "原文のファイルと一覧の一致")

    with tempfile.TemporaryDirectory() as tmp:
        directory = pathlib.Path(tmp)
        for _, name in TOOLCHAIN_NOTICES:
            (directory / name).write_text("text\n", encoding="utf-8")
        first = directory / TOOLCHAIN_NOTICES[0][1]
        for broken, error in (("  \n", ValueError), (None, OSError)):
            if broken is None:
                first.unlink()
            else:
                first.write_text(broken, encoding="utf-8")
            try:
                toolchain_notices(directory)
                failed.append(f"原文の欠陥を検出しない: {broken!r}")
            except error:
                pass
    return failed


def self_test() -> int:
    a = DEFAULT_ALLOW
    cases = [
        ("MIT", True), ("MIT OR Apache-2.0", True), ("MIT/Apache-2.0", True), ("GPL-3.0-only", False),
        ("MIT AND GPL-3.0-only", False), ("MIT OR GPL-3.0-only", True), ("(MIT OR GPL-3.0) AND ISC", True),
        ("Apache-2.0 WITH LLVM-exception", True), ("MPL-2.0", False), ("LGPL-2.1 OR MPL-2.0", False),
        ("Unlicense OR MIT", True), ("", False),
        # 構文が不正な式は許可しない。
        ("MIT GPL-3.0", False), ("MIT AND", False), ("(MIT", False), ("MIT)", False), ("OR MIT", False),
        ("MIT AND (GPL-3.0 OR", False), ("(MIT OR Apache-2.0) AND Unicode-3.0", False),
    ]
    bad = [(e, w) for e, w in cases if evaluate(e, a) != w]
    for e, w in bad:
        print("NG", e, "期待", w)
    failed = toolchain_self_test()
    for name in failed:
        print("NG", name)
    print("自己試験:", "成功" if not (bad or failed) else "失敗")
    return 1 if bad or failed else 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--notices", action="store_true")
    ap.add_argument("--allow", action="append")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    allow = set(a.allow) if a.allow else DEFAULT_ALLOW
    out = ROOT / "dist" / "THIRD_PARTY_LICENSES.txt"
    if a.notices:
        # 生成に失敗した場合に、前回の表示が配布物に使われないように、先に消す。
        out.unlink(missing_ok=True)
    meta = metadata()
    pkgs = {p["id"]: p for p in meta["packages"]}
    members = set(meta["workspace_members"])
    all_ids = reachable(meta, sorted(members), normal_only=False)
    bad = []
    for i in sorted(all_ids - members):
        p = pkgs[i]
        lic = p.get("license") or ""
        if not evaluate(lic, allow):
            bad.append((p["name"], p["version"], lic or "(license なし)"))
    print(f"依存 {len(all_ids - members)} 件を検査した")
    for n, v, l in bad:
        print(f"ERROR 許可リスト外: {n} {v}: {l}")
    if bad:
        return 1
    if a.notices:
        containerfile = (ROOT / "build" / "Containerfile").read_text(encoding="utf-8")
        problems = toolchain_problems(containerfile_rust_version(containerfile), installed_mingw_version())
        for problem in problems:
            print(f"ERROR {problem}")
        if problems:
            return 1
        furler = next(i for i in members if pkgs[i]["name"] == "furler")
        shipped = sorted(reachable(meta, [furler], normal_only=True) - members, key=lambda i: pkgs[i]["name"])
        out.parent.mkdir(exist_ok=True)
        parts = ["Furler が使う第三者のソフトウェアのライセンス表示\n"]
        for i in shipped:
            p = pkgs[i]
            parts.append("=" * 72 + f"\n{p['name']} {p['version']}  （{p.get('license')}）\n{p.get('repository') or ''}\n")
            files = license_files(p)
            if not files:
                parts.append("(ライセンス ファイルが、パッケージに含まれていない。 上記のライセンスに従う)\n")
            for f in files:
                parts.append(f"--- {f.name} ---\n{f.read_text(encoding='utf-8', errors='replace')}\n")
        parts.extend(toolchain_notices(LICENSE_DIR))
        out.write_text("\n".join(parts), encoding="utf-8")
        print(f"生成した: {out}（依存 {len(shipped)} 件、ランタイム {len(TOOLCHAIN_NOTICES)} 件）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
