#!/usr/bin/env python3
"""製品のコードから、禁止する API の使用を検出する（要件 nfr/1.6、nfr/4.5、nfr/10.2、actions/5.4）。

検出する対象:
  1. ANSI 版の関数と型（同名の W 版が windows-sys にあるもの）。 文字化けと名前の欠落を避けるため、W 版だけを使う
  2. レジストリへの書き込みの関数（Reg*Set*、Reg*Create*、Reg*Delete* など）。 読み取りは許す
  3. 自動起動の登録（Run キー、スタートアップ フォルダー、schtasks、タスク スケジューラ）
  4. cmd.exe の経由（"cmd.exe"、ComSpec）。 `eq_ignore_ascii_case("cmd.exe")` の比較は、起動ではないため対象にしない
使い方: python3 scripts/check_win_api.py [--root DIR] [--self-test]
  行末に「// check_win_api: allow」を書くと、その行を検査しない（試験用）。 コメントは検査しない。
依存: Python 3 の標準ライブラリ。 ANSI 版の判定に、windows-sys のソース（cargo の取得済みの依存）を読む。 書き換えは行わない。
"""
import argparse
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
ALLOW_MARK = "check_win_api: allow"
REG_WRITE = re.compile(
    r"\b(Reg(Set|Create|Delete|Copy|Save|Restore|Load|Replace|Rename|Write)\w*|"
    r"SH(Set|Delete)(Value|Key|Reg)\w*|SHRegSet\w*|SHRegWrite\w*|NtSetValueKey|NtCreateKey|NtDeleteKey)\b"
)
AUTOSTART = re.compile(
    r"(CurrentVersion\\{1,2}Run|schtasks|FOLDERID_Startup|CSIDL_STARTUP|shell:startup|ITaskService|TaskScheduler)",
    re.I,
)
CMD = re.compile(r'(cmd\.exe|\bComSpec\b|"/c")', re.I)
# 設定された実行ファイルが cmd.exe かの判定だけの比較。 起動ではないため対象にしない。
CMD_DETECTION = re.compile(r'eq_ignore_ascii_case\("cmd(\.exe)?"\)')
IDENT_A = re.compile(r"\b([A-Za-z][A-Za-z0-9_]*[a-z0-9_A-Z]A)\b")


def strip_comment(line: str) -> str:
    """行末の `//` コメントを除く。 文字列リテラルの中の `//`（`https://` など）は、コメントにしない。

    Args:
        line: ソースの 1 行。

    Returns:
        コメントを除いた行。
    """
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


def windows_sys_dir() -> pathlib.Path | None:
    out = subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=ROOT,
                         capture_output=True, text=True, check=False)
    if out.returncode != 0:
        # 黙って省くと、ANSI 版の検査をせずに「違反 0 件」と報告する（全体レビュー D22）。
        raise SystemExit("cargo metadata に失敗した（ANSI 版の検査ができない）: " + out.stderr.strip())
    import json
    for p in json.loads(out.stdout)["packages"]:
        if p["name"] == "windows-sys":
            return pathlib.Path(p["manifest_path"]).parent / "src"
    return None


def has_w_variant(ws: pathlib.Path | None, name: str, cache: dict) -> bool:
    if name in cache:
        return cache[name]
    ok = False
    if ws and ws.exists():
        w = name[:-1] + "W"
        r = subprocess.run(["grep", "-rlw", "--include=*.rs", w, str(ws)], capture_output=True, text=True, check=False)
        ok = bool(r.stdout.strip())
    cache[name] = ok
    return ok


def scan(root: pathlib.Path) -> list[str]:
    errs: list[str] = []
    ws = windows_sys_dir()
    cache: dict = {}
    files = [p for p in sorted(root.rglob("*.rs")) if "/target/" not in p.as_posix()]
    for f in files:
        in_block = False
        for n, raw in enumerate(f.read_text(encoding="utf-8", errors="replace").split("\n"), 1):
            if ALLOW_MARK in raw:
                continue
            line = raw
            if in_block:
                if "*/" in line:
                    in_block = False
                    line = line.split("*/", 1)[1]
                else:
                    continue
            if "/*" in line and "*/" not in line:
                in_block = True
                line = line.split("/*", 1)[0]
            line = strip_comment(line)
            loc = f"{f.relative_to(root)}:{n}"
            for m in REG_WRITE.finditer(line):
                errs.append(f"{loc}: レジストリへの書き込み: {m.group(0)}")
            if AUTOSTART.search(line):
                errs.append(f"{loc}: 自動起動の登録: {AUTOSTART.search(line).group(0)}")
            cmd_hit = CMD.search(CMD_DETECTION.sub("", line))
            if cmd_hit:
                errs.append(f"{loc}: cmd.exe の経由: {cmd_hit.group(0)}")
            for m in IDENT_A.finditer(line):
                if has_w_variant(ws, m.group(1), cache):
                    errs.append(f"{loc}: ANSI 版: {m.group(1)}")
    return errs


def self_test() -> int:
    with tempfile.TemporaryDirectory() as d:
        r = pathlib.Path(d)
        (r / "a.rs").write_text(
            'fn f() { RegSetValueExW(); }\nfn g() { let _ = "cmd.exe"; }\n'
            'fn h() { let _ = "Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Run"; }\n'
            "// RegSetValueExW と cmd.exe は、コメントの中なので、検出しない\n"
            'fn k() { let _ = "cmd.exe"; } // check_win_api: allow\n'
            'fn d(f: &str) -> bool { f.eq_ignore_ascii_case("cmd.exe") }\n'
            "fn ok() { RegQueryValueExW(); }\n"
            'fn url() { let _ = "https://x"; CreateFileA(); }\n',
            encoding="utf-8",
        )
        errs = scan(r)
    kinds = [e.split(": ")[1] for e in errs]
    want = ["レジストリへの書き込み", "cmd.exe の経由", "自動起動の登録", "ANSI 版"]
    good = kinds == want
    for e in errs:
        print(e)
    print("自己試験:", "成功" if good else f"失敗（期待 {want}）")
    return 0 if good else 1


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(ROOT / "crates"))
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    errs = scan(pathlib.Path(a.root))
    for e in errs:
        print("ERROR", e)
    print(f"検査した: {a.root}（違反 {len(errs)} 件）")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
