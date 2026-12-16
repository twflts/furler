# 検証区分と検証の出力先

受け入れ基準の検証区分（V1、V2、V3）と、実機の確認の記録の置き場所、要件 ID の形式を定める。 仕様（`docs/specs/*/requirements.md`）の「（検証: V1|V2|V3）」は、この区分である。


## 検証区分

受け入れ基準の末尾に `（検証: V1|V2|V3）`（両方が要る基準は、`（検証: V1、V2）` のように「、」で区切って複数書く） を付ける。実装の完了は、V1 と V2 の結果を受け取った時点とする。

- V1: OS 非依存のコア（`furler-core`）の自動テスト。開発者が、Linux のコンテナで `cargo test` を実行して確認する
- V2: Windows 実機での確認（監視、ホットキー、前面化、IME、アイコン、起動）。Win32 層が対象。利用者が実行する
- V3: 文書とコードの照合。開発者が行う静的な確認。Win32 層の `cargo check`/`clippy`（`--target x86_64-pc-windows-gnu`）による型検査を含む


## 利用者の操作の結果の出力先（dist/）

`dist/` は、利用者のビルドで作られる。記録は、プロジェクトの中に置き、開発者が直接読む。

- `dist/bin/`: ビルドの成果物（`*.exe`）
- `dist/logs/<名前>_<yyyymmdd_hhmmss>.log`: スクリプトの実行ログ。`build/podman_build.sh` が自動で残す。先頭に実行コマンドと開始時刻、末尾に `# exit: 終了コード`。`<名前>_latest.log` が最新のコピー。`<名前>` は `image`・`check`・`poc`・`test`・`release`・`check-arm64`・`audit`・`testtools`・`package`・`clean`
- `dist/verify/<yyyymmdd_hhmmss>_<対象>.md`: V2 の記録。利用者が `tests/gui/verify_template.md` を複製して書く。受け入れ基準の ID ごとに、合格・不合格・未実施を書く
- スクリーンショットやアプリのログは `dist/verify/` に置き、記録から参照する
- PoC（`docs/poc/`）の結果は `dist/verify/poc/` に、PoC の実行ファイルは `dist/bin/poc/` に置く
- `dist/` は、`.gitignore` の対象である（Git で管理しない）


## 要件 ID

- 形式は `<仕様名>/<N.M>`（例: `search/2.1`）。`N` が要件の番号、`M` が受け入れ基準の番号（cc-sdd の数値 ID に仕様名を付ける）
- 要件の本文は `requirements.md` だけに書く。設計・タスク・テストは ID で参照し、本文を複製しない
- テストの関数名かコメントに、受け入れ基準の ID を含める


## GUI（実機）の確認の作り方

実機の確認は、スクリプトで再現できる形にし、判定を機械的にする（CUI の試験と同じく、ブレをなくす）。 確認する人が誰でも、同じ結果になること。 手順の詳細は `tests/gui/README.md`。

- 置き場所: 確認のスクリプト、設定の fixture（`configs/`）、期待する項目の一覧（`expected/`）は、`tests/gui/`。 判定は `scripts/check_gui_evidence.py`、その試験は `tests/scripts/`
- fixture は、コミットする。 ユーザ名、開発のフォルダーなど、個人のパスを書かない。 パスは、環境変数（`%TEMP%`、`%FURLER_TEST_BIN%`）で渡し、試験の対象のフォルダーは、スクリプトが作る
- 記録（撮影、ログ、CSV）は、`dist/verify/<区分>/<日時>/` に出す。 コミットしない（個人の情報を含み得る）。 プロジェクトの中に置き、開発者が直接読める
- 項目の判定は、スクリプトが測れるものは、`checks.csv`（PASS、FAIL、MANUAL）に残す。 画像でしか測れないものは、`image_checks.csv` に残し、`check_gui_evidence.py` が、固定の規則（しきい値を含む）で判定する。 人が画像を見て判断する項目を、増やさない
- 確認する人は、判定のコマンドを実行し、出力をそのまま報告する。 FAIL の原因を、推測しない
- 利用者の対応が要るもの（IME など、環境に左右されるもの）は、手作業の手順書（`docs/verification/`）に回し、判定は MANUAL にする
- 操作が効いたことを、スクリプトの中で確かめる（例: ドラッグの後の選択を `EM_GETSEL` で確かめる）。 効かないまま撮らない
