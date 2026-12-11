#!/bin/bash
# PoC（poc/）を Windows 向けにビルドし、dist/bin/poc/ に実行ファイルを置く。
# ビルド用コンテナ内で実行する（build/podman_build.sh poc から呼ばれる）。
# PoC-10 のために、footprint を、依存と最適化の組み合わせごとにビルドする。
# 依存クレートは、crates.io から取得する（コンテナはネットワークを使う）。

readonly TARGET="x86_64-pc-windows-gnu"
readonly OUT_DIR="/work/dist/bin/poc"

err() {
  echo "[$(date +'%Y-%m-%dT%H:%M:%S%z')]: $*" >&2
}

#######################################
# footprint を 1 通りの設定でビルドして、OUT_DIR/footprint/ に置く。
# Arguments:
#   $1: 出力する名前。
#   $2: cargo の profile（release または size）。
#   $3: 機能の指定。空文字なら機能なし。
#   $4: RUSTFLAGS の値。空文字なら追加なし。
# Returns:
#   0: 成功、1: ビルドまたはコピーに失敗。
#######################################
build_footprint() {
  local name="$1" profile="$2" features="$3" rustflags="$4"
  local target_dir="target"
  local args=(build --profile "${profile}" --target "${TARGET}"
    -p poc-win --bin poc-footprint)

  if [[ -n "${rustflags}" ]]; then
    target_dir="target-static"
  fi
  if [[ -n "${features}" ]]; then
    args+=(--features "${features}")
  fi
  echo "=== footprint: ${name} (profile=${profile} features='${features}')"
  RUSTFLAGS="${rustflags}" CARGO_TARGET_DIR="${target_dir}" \
    cargo "${args[@]}" || return 1
  cp -- "${target_dir}/${TARGET}/${profile}/poc-footprint.exe" \
    "${OUT_DIR}/footprint/${name}.exe" || return 1
  stat -c '%n %s bytes' "${OUT_DIR}/footprint/${name}.exe"
}

main() {
  local all="with-regex,with-memchr,with-ruzstd,with-toml"
  local static_flags="-C target-feature=+crt-static"
  local exe

  cd /work/poc || exit 1
  mkdir -p "${OUT_DIR}/footprint" || exit 1
  rustc --version
  cargo build --release --target "${TARGET}" --workspace || exit 1
  for exe in "target/${TARGET}/release/"*.exe; do
    cp -- "${exe}" "${OUT_DIR}/" || exit 1
  done
  cp -- mock.toml README.md "${OUT_DIR}/" || exit 1
  # テスト ケースの PowerShell スクリプト。成果物と一緒に、ソースなしで実行できるようにする。
  rm -rf -- "${OUT_DIR}/tests" || exit 1
  cp -r -- tests "${OUT_DIR}/tests" || exit 1

  build_footprint base release "" "" || exit 1
  build_footprint regex release "with-regex" "" || exit 1
  build_footprint regex_memchr release "with-regex,with-memchr" "" || exit 1
  build_footprint regex_memchr_zstd release \
    "with-regex,with-memchr,with-ruzstd" "" || exit 1
  build_footprint all release "${all}" "" || exit 1
  build_footprint size_base size "" "" || exit 1
  build_footprint size_all size "${all}" "" || exit 1
  build_footprint static_base release "" "${static_flags}" || exit 1
  build_footprint static_size_all size "${all}" "${static_flags}" || exit 1
  echo "完了: ${OUT_DIR}"
  ls -l "${OUT_DIR}" "${OUT_DIR}/footprint"
}

main "$@"
