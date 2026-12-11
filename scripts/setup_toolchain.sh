#!/bin/bash
# Claude のコンテナに Rust の開発環境を導入する（コンテナの初期化後に使う）。
# 使い方: bash scripts/setup_toolchain.sh {check|install}
#   check  : 導入済みで、版が一致するかを確認する（終了コード 0 なら導入済み）
#   install: 未導入または版が違う場合に導入する（冪等）
# 依存: curl、sha256sum、root 権限（gcc が無い場合の apt のみ）
# 版の正本: build/Containerfile の `rust:X.Y.Z`（Podman のビルド環境と一致
#   させるため）。環境変数 RUST_VERSION で上書きできる。
# 導入するもの: rustup、rustc/cargo、clippy、rustfmt、
#   x86_64-pc-windows-gnu の標準ライブラリ（cargo check/clippy 用。
#   リンクは行わないため mingw-w64 は不要。完全なビルドは Podman で行う）。
# 導入先: ~/.cargo と ~/.rustup（プロジェクトの外。コンテナの初期化で消える）。
# 使用前に: . "$HOME/.cargo/env"

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)" || exit 1
readonly SCRIPT_DIR
readonly PROJECT_DIR="${SCRIPT_DIR%/*}"
readonly RUSTUP_URL="https://static.rust-lang.org/rustup/dist/\
x86_64-unknown-linux-gnu/rustup-init"
readonly WINDOWS_TARGET="x86_64-pc-windows-gnu"
readonly ARM64_TARGET="aarch64-pc-windows-msvc"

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
# 導入する Rust の版を決める。環境変数、なければ Containerfile から読む。
# Outputs:
#   版（例: 1.99.1）を STDOUT に出力する。
# Returns:
#   0: 成功、1: 版を決められない。
#######################################
resolve_rust_version() {
  local version="${RUST_VERSION:-}"
  if [[ -z "${version}" ]]; then
    version="$(sed -n 's|^FROM .*/rust:\([0-9.]*\)-.*|\1|p' \
      "${PROJECT_DIR}/build/Containerfile")"
  fi
  if [[ -z "${version}" ]]; then
    err "cannot determine the Rust version"
    return 1
  fi
  echo "${version}"
}

#######################################
# 指定した版の rustc と、Windows ターゲットが導入済みかを確認する。
# Arguments:
#   $1: 期待する版。
# Returns:
#   0: 導入済み、1: 未導入または版が違う。
#######################################
is_installed() {
  local expected="$1" actual
  [[ -x "${HOME}/.cargo/bin/rustc" ]] || return 1
  actual="$("${HOME}/.cargo/bin/rustc" --version)" || return 1
  [[ "${actual}" == "rustc ${expected} "* ]] || return 1
  local installed
  installed="$("${HOME}/.cargo/bin/rustup" target list --installed)" || return 1
  grep -qx "${WINDOWS_TARGET}" <<< "${installed}" || return 1
  grep -qx "${ARM64_TARGET}" <<< "${installed}" || return 1
  # clippy と rustfmt が無いと、検査と整形が失敗する（導入の途中で止まった場合など）。
  local components
  components="$("${HOME}/.cargo/bin/rustup" component list --installed)" \
    || return 1
  grep -q '^clippy' <<< "${components}" || return 1
  grep -q '^rustfmt' <<< "${components}"
}

#######################################
# リンカーとして使う gcc が無ければ、apt で導入する。
# Returns:
#   0: 利用可能、1: 導入に失敗。
#######################################
ensure_linker() {
  command -v cc > /dev/null && return 0
  apt-get update -qq || return 1
  apt-get install -y -qq --no-install-recommends gcc libc6-dev || return 1
}

#######################################
# rustup-init を取得してチェックサムを検証し、指定の版を導入する。
# Arguments:
#   $1: 導入する版。
# Returns:
#   0: 成功、1: 失敗。
#######################################
install_rust() {
  local version="$1"
  tmp_dir="$(mktemp -d)" || return 1
  curl --proto '=https' --tlsv1.2 -fsSL -o "${tmp_dir}/rustup-init" \
    "${RUSTUP_URL}" || return 1
  curl --proto '=https' --tlsv1.2 -fsSL \
    -o "${tmp_dir}/rustup-init.sha256" "${RUSTUP_URL}.sha256" || return 1
  (cd "${tmp_dir}" && sha256sum -c rustup-init.sha256) || return 1
  chmod +x "${tmp_dir}/rustup-init" || return 1
  "${tmp_dir}/rustup-init" -y --no-modify-path --profile minimal \
    --default-toolchain "${version}" || return 1
  "${HOME}/.cargo/bin/rustup" component add clippy rustfmt || return 1
  "${HOME}/.cargo/bin/rustup" target add "${WINDOWS_TARGET}" || return 1
  "${HOME}/.cargo/bin/rustup" target add "${ARM64_TARGET}" || return 1
}

main() {
  local version
  trap cleanup EXIT
  version="$(resolve_rust_version)" || exit 1
  case "${1:-}" in
    check)
      is_installed "${version}" || { err "not ready: Rust ${version}"; exit 1; }
      echo "ready: Rust ${version}"
      ;;
    install)
      if is_installed "${version}"; then
        echo "already installed: Rust ${version}"
        exit 0
      fi
      ensure_linker || { err "failed to install gcc"; exit 1; }
      install_rust "${version}" || { err "failed to install Rust"; exit 1; }
      echo 'done. run: . "$HOME/.cargo/env"'
      ;;
    *)
      err "usage: bash scripts/setup_toolchain.sh {check|install}"
      exit 2
      ;;
  esac
}

main "$@"
