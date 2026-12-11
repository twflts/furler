# PoC 実行手順書（Windows と PowerShell）

利用者は、`build\poc_run.ps1` を 1 回実行する。 スクリプトは、Podman でのイメージ作成、コンテナ内での PoC のビルド、Windows での自動テストの実行、結果の集約を、止まらずに順に行う。 画面を操作して確かめる項目だけは、手動で行う。
**このスクリプトは、作成した環境に PowerShell がなく、一度も実行できていない。** 構文の検査もできていない（括弧の対応の確認のみ）。 最初の実行で不具合があれば、`dist\logs\*_latest.log` を Claude が読んで直す。


## 前提

1. Windows 11 の x86_64 の PC。 PoC-07 は、**管理者権限のない通常の PowerShell** で実行する（管理者で実行すると、スクリプトは終了コード 2 で止まる。 `-AllowAdmin` で許可できるが、PoC-07 の結果は標準ユーザの結果ではなくなる）
2. Podman for Windows をインストールし、`podman machine init` と `podman machine start` を済ませておく（`podman info` が成功する状態）
3. Windows PowerShell 5.1 または PowerShell 7（Windows PowerShell 5.1 で実行を確認した）
4. インターネット接続（初回のイメージ作成と、依存クレートの取得）
5. 空き容量: 約 5 GiB（イメージ、依存クレート `dist\cargo-home`、成果物）。 `-Size Full` は、さらに数 GiB のメモリを使う
6. プロジェクトを Git で複製した場合、`build\*.sh` の改行コードが CRLF に変換されていないこと。 CRLF だと、コンテナ内の bash が失敗する（`$'\r': command not found`）。 失敗した場合は、`git config core.autocrlf input` で再取得する


## 実行方法

プロジェクトのルートで、次を実行する。

```powershell
powershell -ExecutionPolicy Bypass -File build\poc_run.ps1
```

ダウンロードして展開したファイルは、実行が拒否される場合がある。 その場合は、`Unblock-File build\poc_run.ps1` を先に実行する。

よく使う指定:

```powershell
# 数分で終わる縮小版（動作確認用）
powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -Size Quick

# 500 万件を含む完全版（30 分以上）
powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -Size Full -Tag mypc

# ビルド済みの成果物で、PoC-01 と 07 だけを再実行
powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -SkipBuild -Only 01,07

# 自動起動の登録・削除（PoC-11）と、画面を操作する項目の案内を含める
powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -IncludeInteractive
```

標準の所要時間は、未測定である。 `-Size Normal` の見積もりは約 15 分（ビルドを除く）で、実測の後に直す。


## パラメーター

- `-Tag`（既定: `win`）: 実行した機器を区別する短い名前。 個人を特定する名前を使わない。 結果のフォルダー名とレポートに入る
- `-Size`（既定: `Normal`）: 測定の規模。 `Quick`（10 万〜50 万件）、`Normal`（50 万〜100 万件）、`Full`（500 万件を含む。規模の上限が 100 万件に決まったため、参考値）
- `-SkipImage`: イメージの作成を省略する（作成済みなら、指定しなくても省略される）
- `-SkipBuild`: ビルドを省略し、`dist\bin\poc` の既存の成果物でテストする
- `-SkipTests`: テストを省略し、ビルドだけ行う
- `-Only`: 実行する PoC の番号（例: `01,07`）。 PoC-06 と 09 は、`-IncludeInteractive` と併用する
- `-ScanRoot`（既定: ドキュメント フォルダー）: 列挙と名前の分布の集計の対象。 集計の結果には、名前とパスを含めない（`scanstat` は件数と分布だけを出力する）
- `-WatchRoot`（既定: `%TEMP%` の下の作業フォルダー）: 監視の試験に使う場所。 終了時に削除する
- `-IncludeInteractive`: 画面を操作する項目を、順に起動して案内する。 利用者の操作を待つため、無人では実行できない
- `-StopOnError`: テストが失敗したら、そこで止める
- `-AllowAdmin`: 管理者権限での実行を許可する


## 実行の流れ

1. 前提の検査: 管理者権限でないこと、`podman` コマンドがあること、`podman info` が成功すること
2. イメージの作成: `localhost/furler-build:rust1.99.1-trixie` が無ければ `build\Containerfile` から作成する
3. ビルド: コンテナで `build/poc_build.sh` を実行する（`--cap-drop=all`、`--security-opt=no-new-privileges`、プロジェクトのルートだけをマウントする）。 成果物は `dist\bin\poc\` に置かれる
4. 自動テスト: `docs/poc/poc_test_items.md` の自動項目（A01〜）を順に実行する。 1 項目が失敗またはタイムアウトしても、次へ進む（`-StopOnError` なしの場合）
5. 後始末: 作業フォルダーの削除、自動起動の登録の削除、結果の集約、`summary.md` の作成


## 出力

- `dist\logs\image_<日時>.log`、`dist\logs\poc_<日時>.log`: Podman の実行ログ。 `*_latest.log` が最新のコピー
- `dist\verify\poc\<日時>_<Tag>\summary.md`: 実行環境、ビルドの結果、項目ごとの判定、実行ファイルの大きさ、手動の項目の一覧
- `dist\verify\poc\<日時>_<Tag>\environment.md`: OS、CPU、メモリ、ドライブ、モニター数、Defender の状態など
- `dist\verify\poc\<日時>_<Tag>\<項目 ID>_stdout.log`、`_stderr.log`: 各項目の標準出力と標準エラー
- `dist\verify\poc\<日時>_<Tag>\poc-results\`: 各ツールが書いた Markdown のレポート（`poc01_*.md` など）とログ
- `profile.txt`: `scanstat` が出力した名前の長さなどの分布（名前とパスを含まない）

Claude は、`dist\verify\poc\` から直接読む。 結果の貼り付けは求めない。 「実行した」と伝えるだけでよい。


## PoC ごとのテスト スクリプト

`poc\tests\` に、PoC ごとのスクリプトがある。 ビルド後は、`dist\bin\poc\tests\` にも複製される。 ビルドは行わず、`dist\bin\poc` の成果物を使う。 1 つの PoC だけを繰り返し実行するときに使う。
出力先は、`dist\verify\poc\<日時>_<Tag>_<スクリプト名>\` で、`summary.md` と各項目のログ、`poc-results\` が置かれる。 共通の引数は、`-Tag`、`-Size`、`-BinDir`（成果物のフォルダー。省略時は自動で判定）。

```powershell
# PoC-07（標準ユーザ）。列挙の対象を指定する
powershell -ExecutionPolicy Bypass -File poc\tests\poc07_watch.ps1 -ScanRoot D:\Projects -Tag win2

# PoC-01。名前の分布の集計の対象を指定する
powershell -ExecutionPolicy Bypass -File poc\tests\poc01_index.ps1 -ScanRoot D:\Projects -Tag win2

# PoC-06（手動）。呼び出しキーと前面化の方式を変えて、複数回実行する
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -Hotkey Win+Ctrl+I -Activate 2

# PoC-09（手動）
powershell -ExecutionPolicy Bypass -File poc\tests\poc09_mock.ps1 -Source startmenu,evil

# 自動で実行できる PoC をまとめて実行（ビルドなし）
powershell -ExecutionPolicy Bypass -File poc\tests\run_auto.ps1 -Size Quick -ScanRoot D:\Projects
```

`build\poc_run.ps1` の自動項目と、`poc\tests\` のスクリプトは、同じ ID（A01〜）と同じ引数を持つ。 一方を変更したときは、もう一方も直す。


## 判定の意味

- 合格: 自動の基準（例: パターンの意味の不一致が 0 件）を満たした
- 不合格: 自動の基準を満たさなかった
- 失敗: ツールが異常終了した、または起動できなかった
- タイムアウト: 制限時間内に終わらず、強制終了した
- 完了: ツールは正常に終了した。 数値の判定は、`docs/poc/poc0N_*.md` の判定の基準（案）と比べて、利用者と Claude が行う

自動の基準があるのは、一部の項目だけである。 項目ごとの基準は、`docs/poc/poc_test_items.md` を参照する。


## 手動で行う項目

利用者の操作が要る項目は、対話式の 1 本のスクリプトにまとめた（約 15 分）。 手順と内容は `docs/poc/poc_manual_quick.md`。

```powershell
powershell -ExecutionPolicy Bypass -File poc\tests\manual_quick.ps1
```

PoC-06 は完了している。 旧版のチェックシート（`docs/poc/templates/`）は、詳細版として残してあり、通常は使わない。


## 副作用と後始末

- `dist\bin\poc\poc-evil\`: PoC-08 の `make-files` が、特殊な名前のファイルを作る。 一部の名前は、エクスプローラーで削除できない。 削除するときは、`cmd /c rd /s /q "\\?\<絶対パス>\dist\bin\poc\poc-evil"` を使う
- `dist\bin\poc\poc-results_before_<日時>\`: 前回の実行のレポート。 実行の開始時に退避する
- `%TEMP%\poc-work-<PID>`: 作業フォルダー。 異常終了で残った場合は、手で削除する
- Windows Defender などが、未署名の実行ファイルを隔離する場合がある。 隔離された場合は、`environment.md` の Defender の状態と、隔離された事実を記録する（これは PoC-11 の測定対象でもある）


## 失敗したときの確認

1. `podman` が見つからない: Podman for Windows をインストールし、PowerShell を開き直す
2. `podman info` に失敗する: `podman machine init`、続けて `podman machine start` を実行する
3. ボリュームのマウントに失敗する: `podman machine` が Windows のドライブを共有しているかを確認する。 Windows のパス（`C:\...`）をそのままボリュームに渡している。 失敗する場合は、`dist\logs\poc_latest.log` の内容を Claude に知らせる
4. ビルドが `$'\r'` のエラーで失敗する: 前提の 6 を参照する
5. リンクに失敗する: `dist\logs\poc_latest.log` の末尾を Claude が読んで直す
6. 項目が「失敗」になる: `<項目 ID>_stderr.log` を確認する。 ツールの不具合の場合は、PoC の不具合として Claude が直す


## 参照

- `docs/poc/poc_test_items.md`: テスト項目の一覧
- `docs/poc/README.md`: PoC の計画
- `poc/README.md`: 個別のツールの手動での実行方法
