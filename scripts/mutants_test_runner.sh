#!/bin/bash
# cargo が試験の実行ファイルを起動するときの実行ラッパー。
# scripts/mutants.py が、変異テストのときだけ使う。
# 目的: 試験のプロセス 1 つのデータ領域に、上限をかける。 メモリを確保し
#   続ける変異体を、時間切れを待たずに止め、並列のジョブの合計で、
#   ホストのメモリを使い尽くさないようにする（上限を超えた試験は異常終了
#   し、検出に数えられる）。 cargo の runner は、試験とプログラムの起動に
#   だけ使われ、コンパイラには掛からない。
# 使い方: CARGO_TARGET_<ホストの三つ組>_RUNNER に、このファイルの絶対パス
#   を設定する。 上限（KiB）は MUTANTS_TEST_DATA_KIB で指定する
#   （未設定なら 1 GiB）。
# 依存: bash の ulimit -d。

readonly DATA_LIMIT_KIB="${MUTANTS_TEST_DATA_KIB:-1048576}"

ulimit -d "${DATA_LIMIT_KIB}" || exit 1
exec "$@"
