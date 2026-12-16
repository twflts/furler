#!/bin/bash
# ワークスペース（crates/）の試験、リリースのビルド、ARM64 の型検査を行う。
# ビルド用コンテナ内で実行する（build/podman_build.sh {test|release|check-arm64} から呼ばれる）。
# 使い方: bash build/workspace_build.sh {test|release|check-arm64|audit|testtools|size|package}
# 依存: cargo、rustup（x86_64-pc-windows-gnu と aarch64-pc-windows-msvc のターゲット）、file、
#       release は mingw-w64 のリンカー。 Claude のコンテナでは、test と check-arm64 を実行できる。

readonly WIN_TARGET="x86_64-pc-windows-gnu"
readonly ARM_TARGET="aarch64-pc-windows-msvc"
readonly OUT_DIR="dist/bin"
readonly DENY_VERSION="0.20.2"

err() {
  echo "[$(date +'%Y-%m-%dT%H:%M:%S%z')]: $*" >&2
}

#######################################
# 試験（Linux）、Windows ターゲットの型検査、書式の検査を行う。
# Returns:
#   0: すべて成功、1: いずれかが失敗。
#######################################
run_test() {
  cargo test --workspace --locked || return 1
  cargo clippy --workspace --all-targets --locked --target "${WIN_TARGET}" -- -D warnings || return 1
  cargo fmt --check || return 1
}

#######################################
# ARM64 向けの型検査を行う（リンカーは使わない。 要件 nfr/9.1）。
# Returns:
#   0: 成功、1: 失敗。
#######################################
run_check_arm64() {
  cargo check --workspace --locked --target "${ARM_TARGET}"
}

#######################################
# x86_64 の Windows 向けに、リリースをビルドして、dist/bin/furler.exe に置く。
# ARM64 の成果物は作らない（要件 nfr/1.4）。 出力を検査して、x86-64 だけを確認する。
# Returns:
#   0: 成功、1: ビルドまたは検査に失敗。
#######################################
run_release() {
  local exe="target/${WIN_TARGET}/release/furler.exe" kind
  cargo build --release --workspace --locked --target "${WIN_TARGET}" || return 1
  mkdir -p "${OUT_DIR}" || return 1
  cp -- "${exe}" "${OUT_DIR}/furler.exe" || return 1
  kind="$(file -b "${OUT_DIR}/furler.exe")" || return 1
  echo "furler.exe: ${kind}"
  echo "size: $(stat -c %s "${OUT_DIR}/furler.exe") bytes"
  [[ "${kind}" == *"x86-64"* ]] || { err "not x86-64: ${kind}"; return 1; }
  build_tools || return 1
  if find "${OUT_DIR}" -maxdepth 1 \( -iname '*aarch64*' -o -iname '*arm64*' \) | grep -q .; then
    err "ARM64 artifact found in ${OUT_DIR}"
    return 1
  fi
}

#######################################
# 配布する診断ツールを dist/bin/tools/ に置く（`nfr/10.4`）。 `run_release` が、furler.exe を複製した後に呼ぶ。
# furler-inspect、furler-report: `cargo build --workspace` が作った furler-tools のバイナリ。
# furler-hooktrace: furler.exe を `hook-trace` つきでビルドしたもの。 通常の版（target/）を上書きしないよう、専用の出力先（target/hook-trace）を使う。
# Returns:
#   0: 成功、1: 失敗。
#######################################
build_tools() {
  local tool kind dest="${OUT_DIR}/tools"
  mkdir -p "${dest}" || return 1
  for tool in furler-inspect furler-report; do
    cp -- "target/${WIN_TARGET}/release/${tool}.exe" "${dest}/${tool}.exe" || return 1
  done
  CARGO_TARGET_DIR="target/hook-trace" cargo build --release --locked -p furler --features hook-trace --target "${WIN_TARGET}" || return 1
  cp -- "target/hook-trace/${WIN_TARGET}/release/furler.exe" "${dest}/furler-hooktrace.exe" || return 1
  for tool in furler-inspect furler-report furler-hooktrace; do
    kind="$(file -b "${dest}/${tool}.exe")" || return 1
    echo "tools/${tool}.exe: ${kind} ($(stat -c %s "${dest}/${tool}.exe") bytes)"
    [[ "${kind}" == *"x86-64"* ]] || { err "not x86-64: ${tool}: ${kind}"; return 1; }
  done
}

#######################################
# 依存の既知の脆弱性、ライセンス、取得元を、cargo-deny で検査する（要件 nfr/9.4）。
# cargo-deny は、初回だけ導入し、CARGO_HOME（dist/cargo-home）に残る。 脆弱性のデータの取得に、ネットワークを使う。
# Returns:
#   0: 問題なし、1: 検査の失敗、または導入の失敗。
#######################################
run_audit() {
  if ! command -v cargo-deny > /dev/null; then
    cargo install cargo-deny --locked --version "${DENY_VERSION}" || return 1
  fi
  cargo deny check
}

#######################################
# 実機の確認用の補助のプログラム（配布しない）を、dist/bin/test に作る（`actions/4.1`）。
# echoargs: 受け取った引数を、環境変数 ECHOARGS_OUT のファイル（なければ %TEMP%\echoargs.txt）に、1 行 1 引数で書く。
# furler-trace: 計測用の furler.exe（`timing-trace` の機能つき。 配布しない）。
# furler-hooktrace: 診断用の furler.exe（`hook-trace` の機能つき。 hook_keys の経過を hook_trace.log に追記する。 配布しない）。
# furler-inspect: スナップショット（idx_*.snap）と履歴（history.bin）の内容を表示する（crates/furler-tools。 配布する tools/ のものと同じ）。
# Returns:
#   0: 成功、1: 失敗。
#######################################
run_testtools() {
  local kind
  cargo build --release --locked -p furler-win --example echoargs --target "${WIN_TARGET}" || return 1
  mkdir -p "${OUT_DIR}/test" || return 1
  cp -- "target/${WIN_TARGET}/release/examples/echoargs.exe" "${OUT_DIR}/test/echoargs.exe" || return 1
  kind="$(file -b "${OUT_DIR}/test/echoargs.exe")" || return 1
  echo "echoargs.exe: ${kind}"
  cargo build --release --locked -p furler-tools --bin furler-inspect --target "${WIN_TARGET}" || return 1
  cp -- "target/${WIN_TARGET}/release/furler-inspect.exe" "${OUT_DIR}/test/furler-inspect.exe" || return 1
  kind="$(file -b "${OUT_DIR}/test/furler-inspect.exe")" || return 1
  echo "furler-inspect.exe: ${kind}"
  # 計測用のビルド（`timing-trace`）。 時刻と経過時間だけを、%LOCALAPPDATA%\Furler\timing.csv に追記する（`nfr/3.3`〜`3.5`）。
  # 配布する furler.exe とは別のファイルに置く。 通常の版を上書きしないよう、専用の出力先（target/timing-trace）を使う。
  CARGO_TARGET_DIR="target/timing-trace" cargo build --release --locked -p furler --features timing-trace --target "${WIN_TARGET}" || return 1
  cp -- "target/timing-trace/${WIN_TARGET}/release/furler.exe" "${OUT_DIR}/test/furler-trace.exe" || return 1
  kind="$(file -b "${OUT_DIR}/test/furler-trace.exe")" || return 1
  echo "furler-trace.exe: ${kind}"
  # 診断用のビルド（`hook-trace`）。 フックと前面化の経過を、%LOCALAPPDATA%\Furler\hook_trace.log に追記する（`hooktrace`）。
  CARGO_TARGET_DIR="target/hook-trace" cargo build --release --locked -p furler --features hook-trace --target "${WIN_TARGET}" || return 1
  cp -- "target/hook-trace/${WIN_TARGET}/release/furler.exe" "${OUT_DIR}/test/furler-hooktrace.exe" || return 1
  kind="$(file -b "${OUT_DIR}/test/furler-hooktrace.exe")" || return 1
  echo "furler-hooktrace.exe: ${kind}"
}

#######################################
# 実行ファイルの大きさの調査用に、同じソースを、設定を替えて 6 通りにビルドする（配布しない。 `docs/specs/nfr/3.1`）。
# 出力は dist/bin/size/。 設定ごとに別の出力先（target/size-<名前>）を使い、`release` の成果物と混ざらない。
#   base: 現在のリリースの設定（比較の基準）
#   sym : base と同じコードで、シンボルを残す（scripts/size_report.py で、クレートごとの大きさを調べる）
#   s   : opt-level = "s"
#   z   : opt-level = "z"
#   mix : 全体を "s" にし、速度に効く crate（furler-core、ruzstd、twox-hash、memchr、regex-lite）だけ 3 にする
#   mixz: mix の "s" を "z" にする
# Returns:
#   0: すべて成功、1: いずれかが失敗。
#######################################
run_size() {
  local hot=(
    --config "profile.release.package.furler-core.opt-level=3"
    --config "profile.release.package.ruzstd.opt-level=3"
    --config "profile.release.package.twox-hash.opt-level=3"
    --config "profile.release.package.memchr.opt-level=3"
    --config "profile.release.package.regex-lite.opt-level=3"
  )
  mkdir -p "${OUT_DIR}/size" || return 1
  build_size_variant base || return 1
  build_size_variant sym CARGO_PROFILE_RELEASE_STRIP=none || return 1
  build_size_variant s CARGO_PROFILE_RELEASE_OPT_LEVEL=s || return 1
  build_size_variant z CARGO_PROFILE_RELEASE_OPT_LEVEL=z || return 1
  build_size_variant mix CARGO_PROFILE_RELEASE_OPT_LEVEL=s -- "${hot[@]}" || return 1
  build_size_variant mixz CARGO_PROFILE_RELEASE_OPT_LEVEL=z -- "${hot[@]}" || return 1
  ls -l "${OUT_DIR}/size/"
}

#######################################
# 設定を替えて furler.exe をビルドし、dist/bin/size/furler-<名前>.exe に置く。
# Arguments:
#   $1: 名前
#   $2...: 環境変数の指定（CARGO_PROFILE_RELEASE_... = 値）。 `--` の後は、cargo build への追加の引数。
# Returns:
#   0: 成功、1: 失敗。
#######################################
build_size_variant() {
  local name="$1"
  shift
  local envs=()
  while [[ $# -gt 0 && "$1" != "--" ]]; do
    envs+=("$1")
    shift
  done
  [[ "${1:-}" == "--" ]] && shift
  env "${envs[@]}" CARGO_TARGET_DIR="target/size-${name}" \
    cargo build --release --locked -p furler --target "${WIN_TARGET}" "$@" || return 1
  cp -- "target/size-${name}/${WIN_TARGET}/release/furler.exe" "${OUT_DIR}/size/furler-${name}.exe" || return 1
}

#######################################
# 配布用の zip を作り、検査する（要件 nfr/10.1、9.6）。 `release` の後に実行する。
# THIRD_PARTY_LICENSES.txt を生成し（依存のソースを読む）、zip を作り、構成と DLL とリリース文書を検査する。
# Returns:
#   0: 成功、1: いずれかの段階が失敗。
#######################################
run_package() {
  python3 scripts/check_licenses.py --notices || return 1
  python3 scripts/package_release.py || return 1
}

main() {
  case "${1:-}" in
    test) run_test || exit 1 ;;
    check-arm64) run_check_arm64 || exit 1 ;;
    release) run_release || exit 1 ;;
    audit) run_audit || exit 1 ;;
    testtools) run_testtools || exit 1 ;;
    size) run_size || exit 1 ;;
    package) run_package || exit 1 ;;
    *)
      err "usage: bash build/workspace_build.sh {test|release|check-arm64|audit|testtools|size|package}"
      exit 2
      ;;
  esac
}

main "$@"
