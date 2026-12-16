#!/bin/bash
# Furler のビルド用コンテナ（Podman）を操作する。
# 使い方: bash build/podman_build.sh {image|check|poc|test|release|check-arm64|audit|testtools|size|package|clean}
# 前提: Podman が使える Linux シェル（WSL など）で、どこからでも実行できる。
# コンテナ内でのみ Rust と mingw-w64 を使い、ホストの環境には何も導入しない。
# 出力（Claude が読む）:
#   dist/logs/<名前>_<日時>.log   実行ごとの完全なログ（先頭に実行コマンド、
#                                 末尾に "# exit: 終了コード"）
#   dist/logs/<名前>_latest.log   最新の実行のコピー
#   dist/bin/                     ビルドの成果物（*.exe。 release は dist/bin/furler.exe）

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)" || exit 1
readonly SCRIPT_DIR
readonly PROJECT_DIR="${SCRIPT_DIR%/*}"
readonly LOG_DIR="${PROJECT_DIR}/dist/logs"

# イメージの名前の版は、build/Containerfile の `FROM .../rust:X.Y.Z-...` から読む（版の正本は Containerfile だけ。
# scripts/check_rust_version.py が、他の記載との一致を検査する）。
CONTAINER_TAG="$(sed -n 's|^FROM .*/rust:\([^@ ]*\).*$|\1|p' "${SCRIPT_DIR}/Containerfile" | head -n 1)"
readonly CONTAINER_TAG
if [[ -z "${CONTAINER_TAG}" ]]; then
  echo "build/Containerfile から Rust の版を読めない" >&2
  exit 1
fi
readonly IMAGE_NAME="localhost/furler-build:rust${CONTAINER_TAG}"

err() {
  echo "[$(date +'%Y-%m-%dT%H:%M:%S%z')]: $*" >&2
}

#######################################
# コマンドを実行し、出力を画面とログファイルの両方に残す。
# Globals:
#   LOG_DIR
# Arguments:
#   $1: ログの名前（例: check）。
#   $2...: 実行するコマンドと引数。
# Outputs:
#   dist/logs/<名前>_<日時>.log と <名前>_latest.log を作る。
# Returns:
#   実行したコマンドの終了コード。ログを作れない場合は 1。
#######################################
run_logged() {
  local name="$1" log status
  shift
  mkdir -p "${LOG_DIR}" || return 1
  log="${LOG_DIR}/${name}_$(date +%Y%m%d_%H%M%S).log"
  {
    echo "# command: $*"
    echo "# start: $(date +%Y-%m-%dT%H:%M:%S%z)"
    "$@"
    echo "# exit: $?"
  } 2>&1 | tee "${log}"
  cp -- "${log}" "${LOG_DIR}/${name}_latest.log" || return 1
  # 実行したコマンドの出力に `# exit:` の行があっても、最後の行（このスクリプトが書いたもの）を使う。
  status="$(sed -n 's/^# exit: //p' "${log}" | tail -n 1)"
  return "${status:-1}"
}

build_image() {
  run_logged image podman build --tag "${IMAGE_NAME}" \
    --file "${SCRIPT_DIR}/Containerfile" "${SCRIPT_DIR}"
}

#######################################
# コンテナ内でクロスコンパイル環境を検査する。ネットワークは使わない。
# 実行ファイルは dist/bin/ に出力される。
#######################################
check_toolchain() {
  run_logged check podman run --rm --network=none --cap-drop=all \
    --security-opt=no-new-privileges \
    --volume "${PROJECT_DIR}:/work" --workdir /work \
    "${IMAGE_NAME}" bash build/toolchain_check.sh
}

#######################################
# PoC（poc/）をビルドする。実行ファイルは dist/bin/poc/ に出力される。
# 依存クレートの取得のため、ネットワークを使う。権限は最小にする。
# 取得した依存は dist/cargo-home に残り、2 回目以降は再利用される。
#######################################
build_poc() {
  run_logged poc podman run --rm --cap-drop=all \
    --security-opt=no-new-privileges \
    --volume "${PROJECT_DIR}:/work" --workdir /work \
    --env CARGO_HOME=/work/dist/cargo-home \
    "${IMAGE_NAME}" bash build/poc_build.sh
}

#######################################
# ワークスペースの操作を、コンテナ内の build/workspace_build.sh で実行する。
# 依存クレートの取得のため、ネットワークを使う（権限は最小にする）。
# Arguments:
#   $1: 副コマンド（test、release、check-arm64、audit、testtools、size、package）。 ログの名前にも使う。
#######################################
run_workspace() {
  run_logged "$1" podman run --rm --cap-drop=all \
    --security-opt=no-new-privileges \
    --volume "${PROJECT_DIR}:/work" --workdir /work \
    --env CARGO_HOME=/work/dist/cargo-home \
    "${IMAGE_NAME}" bash build/workspace_build.sh "$1"
}

remove_image() {
  run_logged clean podman image rm "${IMAGE_NAME}"
}

main() {
  if ! command -v podman > /dev/null; then
    err "podman not found"
    exit 1
  fi
  case "${1:-}" in
    image) build_image || exit 1 ;;
    check) check_toolchain || exit 1 ;;
    poc) build_poc || exit 1 ;;
    test | release | check-arm64 | audit | testtools | size | package) run_workspace "$1" || exit 1 ;;
    clean) remove_image || exit 1 ;;
    *)
      err "usage: bash build/podman_build.sh {image|check|poc|test|release|check-arm64|audit|testtools|size|package|clean}"
      exit 2
      ;;
  esac
}

main "$@"
