#!/usr/bin/env python3
"""Mutation Testing（cargo-mutants）を、共通のサンドボックスの中で実行する。

目的: furler-core の試験が、コードの変更（変異）を検出できるかを調べる。
プロジェクトのソースは書き換えない。 安全の仕組みは、同じフォルダーの
scripts/mutation_sandbox.py（複製、環境、プロセス、ネットワーク、検知の 5 層。
先頭の説明を参照）に任せる。 本スクリプトは、cargo-mutants に要る設定を渡すだけにする。
    - 複製: ビルドと試験に要るもの（COPY_ITEMS）だけを複製する
    - 環境: rustup と cargo の場所（HOME の下）を明示して渡し、オフラインにする
    - メモリ: 試験のプロセスに、データ領域の上限をかける（実行ラッパー）
    - 速さ: 変異のビルドでは、デバッグ情報を作らない
    - 結果: mutants.out を持ち帰り、件数と生存の一覧を表示する
使い方:
    python3 scripts/mutants.py install
        cargo-mutants（版は固定）を ~/.cargo に導入する（導入済みなら何もしない）
    python3 scripts/mutants.py run --sandbox DIR [-f GLOB ...] [--re RE]
                                   [-j N] [--list] [-- 追加の引数]
        -f は、対象のファイルの glob（例: crates/furler-core/src/keys/wintap.rs）。
        省略すると furler-core の全体（3,223 個。 -j 8 で約 28 分。 10 分を
        超えるため、実行の前に利用者に確認する）。 範囲は .cargo/mutants.toml。
        DIR は、存在しないか、空か、共通ツールが作った場所（.mutation-sandbox）。
        結果は DIR/out/collected/mutants.out、実行の記録は DIR/out/run.log と
        DIR/out/report.json に残る。
依存: Python 3.12 以上（標準ライブラリ）、cargo、cargo-mutants、
    scripts/mutation_sandbox.py（同梱）。 Linux（unshare、/proc）。
終了コード: 共通ツールの終了コードを返す（0 = 全件を検出、2 = 生存あり、
    3 = タイムアウトあり、4 = 変異なしの試験が失敗、64 = 拒否、70 = 元のファイルが
    変わった、71 = プロセスか一時ファイルが残った、73 = 使用中、74 = 必要な出力が
    ない、75 = 中断、124 = 時間切れ）。 ほかに、1 = 本スクリプトの検査の失敗
    （cargo-mutants がない、複製の名前の衝突、変異が 0 件）。
"""

import argparse
import os
import subprocess
import sys
from pathlib import Path

MUTANTS_VERSION = "27.1.0"
PROJECT_DIR = Path(__file__).resolve().parent.parent
SANDBOX_TOOL = Path(__file__).resolve().parent / "mutation_sandbox.py"
# 複製する最上位の項目。 ビルドと試験に要るものだけにする。 これ以外の最上位の
# 項目（target/、dist/、利用者のファイル など）は、除外する。
COPY_ITEMS = {
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo",
    "crates",
    "scripts",
    # `furler-core` の試験が、`include_str!` で README.md、README_ja.md と tests/gui/configs の設定を読む（appconfig.rs）。
    "README.md",
    "README_ja.md",
    "tests",
}
# どの階層でも複製しない名前（ビルドの出力と、前回の結果）。
ALWAYS_EXCLUDE = ["target", "__pycache__", "mutants.out", "mutants.out.old"]
TEST_RUNNER = "scripts/mutants_test_runner.sh"
# 試験のプロセス 1 つのデータ領域の上限（KiB）。 変異のない試験の最大は
# 約 128 MiB（実測）。
TEST_DATA_LIMIT_KIB = 1024 * 1024
# 子のプロセス全体（コンパイラを含む）のデータ領域の上限（MiB）。 試験の上限より
# 緩く、コンパイラの最大（約 0.5 GiB。 実測）に余裕を持たせる。
PROCESS_DATA_LIMIT_MB = 4096
# 共通ツールの時間切れ（秒）。 全件の実測（28 分）の約 3 倍。
TIMEOUT_SECONDS = 5400
EXIT_CHECK_FAILED = 1
OUTCOMES = ["caught", "missed", "timeout", "unviable"]


def installed_version() -> str | None:
    """導入済みの cargo-mutants の版を返す。 なければ None。"""
    try:
        out = subprocess.run(
            ["cargo", "mutants", "--version"],
            capture_output=True,
            text=True,
            check=False,
        )
    except FileNotFoundError:
        return None
    if out.returncode != 0:
        return None
    return out.stdout.strip().split()[-1]


def cmd_install() -> int:
    """cargo-mutants を、固定の版で導入する（冪等）。"""
    if installed_version() == MUTANTS_VERSION:
        print(f"cargo-mutants {MUTANTS_VERSION} は導入済み")
        return 0
    spec = f"cargo-mutants@{MUTANTS_VERSION}"
    command = ["cargo", "install", "--locked", spec]
    return subprocess.run(command, check=False).returncode


def exclude_patterns() -> list[str]:
    """複製から除くパターンを返す。

    共通ツールは、パターンを、相対パスと名前の両方に照合する。 最上位の名前で
    除くと、同じ名前の下位の項目も除かれるため、複製する木の中に同じ名前が
    ないことを確かめる。

    Raises:
        SystemExit: 除く最上位の名前と同じ名前が、複製する木の中にある場合。
    """
    top_level = sorted(
        p.name for p in PROJECT_DIR.iterdir() if p.name not in COPY_ITEMS
    )
    kept_names = set()
    for item in COPY_ITEMS:
        base = PROJECT_DIR / item
        if not base.is_dir():
            continue
        for path in base.rglob("*"):
            if "target" not in path.relative_to(PROJECT_DIR).parts:
                kept_names.add(path.name)
    clash = sorted(set(top_level) & kept_names)
    if clash:
        raise SystemExit(f"複製する木に、除く名前と同じ名前がある: {clash}")
    return top_level + ALWAYS_EXCLUDE


def host_triple() -> str:
    """Rust のホストのターゲット（例: x86_64-unknown-linux-gnu）を返す。"""
    out = subprocess.run(
        ["rustc", "-vV"], capture_output=True, text=True, check=True
    ).stdout
    for line in out.splitlines():
        if line.startswith("host: "):
            return line.removeprefix("host: ").strip()
    raise SystemExit("rustc -vV に host がない")


def toolchain_env(sandbox: Path) -> list[str]:
    """子に設定する環境変数（KEY=VALUE）を返す。

    共通ツールは HOME を複製の中へ向けるため、HOME の下の rustup と cargo の
    場所を、明示して渡す。 依存は取得済みで、ビルドはオフラインで行う。
    """
    home = Path.home()
    cargo_home = os.environ.get("CARGO_HOME", str(home / ".cargo"))
    rustup_home = os.environ.get("RUSTUP_HOME", str(home / ".rustup"))
    triple = host_triple().upper().replace("-", "_")
    runner = sandbox / "src" / TEST_RUNNER
    return [
        f"CARGO_HOME={cargo_home}",
        f"RUSTUP_HOME={rustup_home}",
        "CARGO_NET_OFFLINE=true",
        "CARGO_TERM_COLOR=never",
        # 変異のビルドでは、デバッグ情報を作らない（全体の時間が約 23 % 短く、
        # 生存の一覧は変わらなかった。 実測）。
        "CARGO_PROFILE_DEV_DEBUG=0",
        "CARGO_PROFILE_TEST_DEBUG=0",
        f"CARGO_TARGET_{triple}_RUNNER={runner}",
        f"MUTANTS_TEST_DATA_KIB={TEST_DATA_LIMIT_KIB}",
    ]


def mutants_command(args: argparse.Namespace) -> list[str]:
    """複製の中で実行する cargo mutants の引数を組み立てる。"""
    command = ["cargo", "mutants"]
    if args.list:
        command.append("--list")
    else:
        command += ["--jobs", str(args.jobs)]
    for glob in args.file or []:
        command += ["--file", glob]
    if args.re:
        command += ["--re", args.re]
    # `--` の後の引数は、cargo mutants へそのまま渡す。
    # 先頭の `--`（argparse が残す区切り）だけを 1 回取り除く。 後ろの `--` は、`cargo test` への区切りのため、残す（BLD-06）。
    extra = args.extra[1:] if args.extra[:1] == ["--"] else args.extra
    command += extra
    return command


def summarize(result_dir: Path) -> int:
    """結果の一覧とスコアを表示し、変異の総数を返す（結果がなければ 0）。"""
    lines_by_outcome = {}
    for name in OUTCOMES:
        path = result_dir / f"{name}.txt"
        text = path.read_text() if path.exists() else ""
        lines_by_outcome[name] = text.splitlines()
    counts = {n: len(v) for n, v in lines_by_outcome.items()}
    # スコアは (検出 + タイムアウト) ÷ (検出 + タイムアウト + 生存)。
    detected = counts["caught"] + counts["timeout"]
    judged = detected + counts["missed"]
    score = f"{100 * detected / judged:.1f} %" if judged else "なし"
    print("\n== 結果 ==")
    print("  ".join(f"{n}: {c}" for n, c in counts.items()), f"score: {score}")
    for name in ["missed", "timeout", "unviable"]:
        for line in lines_by_outcome[name]:
            print(f"[{name}] {line}")
    print(f"詳細: {result_dir}")
    return sum(counts.values())


def cmd_run(args: argparse.Namespace) -> int:
    """共通のサンドボックスで、cargo mutants を実行する。"""
    if installed_version() != MUTANTS_VERSION:
        message = f"cargo-mutants {MUTANTS_VERSION} がない。 install を実行する"
        print(message, file=sys.stderr)
        return EXIT_CHECK_FAILED
    if not SANDBOX_TOOL.is_file():
        print(f"共通ツールがない: {SANDBOX_TOOL}", file=sys.stderr)
        return EXIT_CHECK_FAILED
    sandbox = Path(args.sandbox).resolve()
    command = [sys.executable, "-B", str(SANDBOX_TOOL), "run"]
    command += ["--project", str(PROJECT_DIR), "--sandbox", str(sandbox)]
    for pattern in exclude_patterns():
        command += ["--exclude", pattern]
    for item in toolchain_env(sandbox):
        command += ["--env-set", item]
    command += ["--mem-mb", str(PROCESS_DATA_LIMIT_MB)]
    command += ["--timeout", str(TIMEOUT_SECONDS)]
    if not args.list:
        command += ["--collect", "mutants.out"]
        # 1 件以上を試験したことを、cargo-mutants の最後の行で確かめる。
        command += ["--require-output", r"^\d+ mutants tested in "]
    command += ["--", *mutants_command(args)]
    print("実行:", " ".join(command[4:]), flush=True)
    code = subprocess.run(command, check=False).returncode
    if args.list:
        return code
    result_dir = sandbox / "out" / "collected" / "mutants.out"
    if summarize(result_dir) == 0 and code == 0:
        print("変異が 0 件。 -f の指定を確かめる", file=sys.stderr)
        return EXIT_CHECK_FAILED
    print(f"共通ツールの記録: {sandbox / 'out' / 'report.json'}")
    return code


def main() -> int:
    """引数を解釈して、副コマンドを実行する。"""
    # 標準出力を行ごとに書き出し、標準エラー出力との順序を保つ。
    sys.stdout.reconfigure(line_buffering=True)
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("install", help="cargo-mutants を導入する")
    run = sub.add_parser("run", help="共通のサンドボックスで実行する")
    run.add_argument(
        "--sandbox",
        required=True,
        help="複製の場所（プロジェクトの外。 空か、共通ツールが作った場所）",
    )
    run.add_argument(
        "-f", "--file", action="append", help="対象のファイルの glob（複数可）"
    )
    run.add_argument("--re", help="対象の変異の名前の正規表現（--list の表示と照合）")
    run.add_argument(
        "-j",
        "--jobs",
        type=int,
        default=8,
        help="並列の数（既定は 8。 1 つにつき、ビルドの出力が 1 つ作られる）",
    )
    run.add_argument(
        "--list", action="store_true", help="変異の一覧だけを表示する（実行しない）"
    )
    run.add_argument(
        "extra",
        nargs=argparse.REMAINDER,
        help="-- の後に書いた引数を、cargo mutants へそのまま渡す",
    )
    args = parser.parse_args()
    if args.command == "install":
        return cmd_install()
    return cmd_run(args)


if __name__ == "__main__":
    sys.exit(main())
