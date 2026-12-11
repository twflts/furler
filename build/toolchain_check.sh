#!/bin/bash
# ビルド用コンテナ内で実行する（build/podman_build.sh check から呼ばれる）。
# 使い捨ての crate を /tmp に作り、Windows 向けに 2 通り（動的・静的 CRT）で
# ビルドして、版・ファイル種別・取り込む DLL・サイズを標準出力に出力する。
# 実行ファイルは dist/bin/ に置く。ログは呼び出し側が dist/logs/ に残す。
# 静的 CRT（-C target-feature=+crt-static）の効果は、公式文書で確認
# できていないため、この検査で実測する。

readonly TARGET="x86_64-pc-windows-gnu"
readonly LINKER="x86_64-w64-mingw32-gcc-posix"
readonly OBJDUMP="x86_64-w64-mingw32-objdump"
readonly BIN_DIR="/work/dist/bin"

tmp_dir=""

err() {
  echo "[$(date +'%Y-%m-%dT%H:%M:%S%z')]: $*" >&2
}

cleanup() {
  if [[ -n "${tmp_dir}" ]]; then
    rm -rf "${tmp_dir:?}"
  fi
}

#######################################
# 最小サイズ設定の使い捨て crate を作る。
# Arguments:
#   $1: crate を作るディレクトリ。存在すること。
#######################################
write_hello_crate() {
  local crate_dir="$1"
  mkdir -p "${crate_dir}/src" "${crate_dir}/.cargo"
  cat > "${crate_dir}/Cargo.toml" <<'EOF'
[package]
name = "hello"
version = "0.0.0"
edition = "2024"

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
EOF
  printf 'fn main() {\n    println!("hello");\n}\n' > "${crate_dir}/src/main.rs"
  cat > "${crate_dir}/.cargo/config.toml" <<EOF
[target.${TARGET}]
linker = "${LINKER}"
EOF
}

#######################################
# 1 通りの設定でビルドし、結果を表示して dist/ に実行ファイルを置く。
# Arguments:
#   $1: 名前（dynamic または static）。
#   $2: RUSTFLAGS の値。空文字なら追加なし。
# Returns:
#   0: 成功、1: ビルドまたはコピーに失敗。
#######################################
build_and_report() {
  local variant="$1" rustflags="$2"
  local crate_dir="${tmp_dir}/hello"
  local exe="${tmp_dir}/target_${variant}/${TARGET}/release/hello.exe"

  echo "=== variant: ${variant} (RUSTFLAGS='${rustflags}')"
  (cd "${crate_dir}" && RUSTFLAGS="${rustflags}" \
    CARGO_TARGET_DIR="${tmp_dir}/target_${variant}" \
    cargo build --release --target "${TARGET}") || return 1
  file "${exe}"
  "${OBJDUMP}" -p "${exe}" | grep 'DLL Name'
  stat -c '%n %s bytes' "${exe}"
  cp "${exe}" "${BIN_DIR}/hello_${variant}.exe" || return 1
}

run_checks() {
  echo "date: $(date +'%Y-%m-%dT%H:%M:%S%z')"
  rustc --version
  cargo --version
  "${LINKER}" --version | sed -n 1p
  x86_64-w64-mingw32-ld --version | sed -n 1p
  write_hello_crate "${tmp_dir}/hello"
  build_and_report dynamic "" || return 1
  build_and_report static "-C target-feature=+crt-static" || return 1
}

main() {
  trap cleanup EXIT
  tmp_dir="$(mktemp -d)" || exit 1
  mkdir -p "${BIN_DIR}" || exit 1
  run_checks || { err "toolchain check failed"; exit 1; }
}

main "$@"
