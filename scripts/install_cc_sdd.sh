#!/bin/bash
# cc-sdd（SDD ツール）のスキルとテンプレートを、プロジェクトへ導入する。
# 使い方: bash scripts/install_cc_sdd.sh [--force]
#   既定: 既存のファイルは上書きしない（局所の変更を保つ）。
#   --force: 既存のファイルも上書きする（版を上げるときだけ使う）。
# 依存: node、npx、ネットワーク（npm レジストリ）
# 方針: cc-sdd のインストーラーは、CLAUDE.md を強制的に置き換える。
#   そのため、空の一時ディレクトリで生成し、CLAUDE.md を除いて
#   プロジェクトへコピーする。CLAUDE.md は手作業で統合する。
# 導入先: .claude/skills/kiro-*、docs/settings/（--kiro-dir docs）。

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)" || exit 1
readonly SCRIPT_DIR
readonly PROJECT_DIR="${SCRIPT_DIR%/*}"
readonly CC_SDD_VERSION="3.1.0"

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
# 空の一時ディレクトリで cc-sdd を実行し、生成物を作る。
# Globals:
#   CC_SDD_VERSION, tmp_dir
# Returns:
#   0: 成功、1: 失敗。
#######################################
generate_in_temp_dir() {
  (cd "${tmp_dir}" && npx --yes "cc-sdd@${CC_SDD_VERSION}" \
    --agent claude-code-skills --lang ja --kiro-dir docs \
    --overwrite force --yes) || return 1
}

#######################################
# 生成物から CLAUDE.md を除いたファイルを、プロジェクトへコピーする。
# Arguments:
#   $1: "force" なら既存のファイルも上書きする。それ以外は上書きしない。
# Outputs:
#   コピーしたファイル数と、保持したファイル数を STDOUT に出力する。
# Returns:
#   0: 成功、1: コピーに失敗。
#######################################
copy_to_project() {
  local mode="$1" copied=0 kept=0 relative
  local -a files
  readarray -t files < <(cd "${tmp_dir}" \
    && find .claude docs -type f | sort)
  # find の失敗は、プロセス置換では検出できない。 生成物が 0 件なら、失敗として扱う。
  if [[ "${#files[@]}" -eq 0 ]]; then
    err "no generated files found in ${tmp_dir}"
    return 1
  fi
  for relative in "${files[@]}"; do
    if [[ -e "${PROJECT_DIR}/${relative}" && "${mode}" != "force" ]]; then
      kept=$((kept + 1))
      continue
    fi
    mkdir -p "${PROJECT_DIR}/${relative%/*}" || return 1
    cp -- "${tmp_dir}/${relative}" "${PROJECT_DIR}/${relative}" || return 1
    copied=$((copied + 1))
  done
  echo "copied: ${copied}, kept existing: ${kept}"
}

main() {
  local mode="${1:-}"
  if [[ -n "${mode}" && "${mode}" != "--force" ]]; then
    err "usage: bash scripts/install_cc_sdd.sh [--force]"
    exit 2
  fi
  trap cleanup EXIT
  tmp_dir="$(mktemp -d)" || exit 1
  generate_in_temp_dir || { err "cc-sdd failed"; exit 1; }
  copy_to_project "${mode#--}" || { err "copy failed"; exit 1; }
  echo "cc-sdd ${CC_SDD_VERSION} installed. CLAUDE.md was not modified."
}

main "$@"
