# Furler の PoC（概念実証）

要件の草案の未確認事項と暫定の値を、実測と実機の操作で確かめるための、使い捨てのアプリケーション群である。 製品のコードではない。 計画とテスト設計は `docs/poc/` にある。

PoC は、PoC-01〜20 の実施を終え、凍結した（以降、修正しない）。 以降の仕様の正本は、`docs/specs/` と `crates/` である。 PoC のコードと手順書は、当時の測定の再現と記録のために残す。 全体レビューの PoC の指摘（POC-01〜04、06〜10）は、凍結のため、直していない（再実行する場合は、先に直す）。


## テストケースのスクリプト（PowerShell）

`poc/tests/` に、PoC ごとのテスト ケースがある（Windows 11 で実行を確認した）。 利用者の操作が要る項目は、`manual_quick.ps1` の 1 本（約 15 分）にまとめてある（`docs/poc/poc_manual_quick.md`）。 ビルド後は `dist\bin\poc\tests\` にも複製される。 1 つの PoC だけを繰り返し実行するときに使う。 一覧と手順は `docs/poc/poc_test_items.md`。

```powershell
# 例: PoC-07 だけ、ファイル数の多いフォルダーを対象に実行
powershell -ExecutionPolicy Bypass -File poc\tests\poc07_watch.ps1 -ScanRoot D:\Projects -Tag win2
```


## 構成

- `crates/poc-core`: OS 非依存の部品（合成データ、索引の複数の構成、検索、パターン、スナップショット、表示の変換、設定の解析）
- `crates/poc-bench`: 測定ツール `poc-bench`。 Linux と Windows の両方で動く
- `crates/poc-win`: Windows 専用のツール
    - `poc-window.exe`: ウィンドウ、ホットキー、IME の実験（PoC-06、11）
    - `poc-watch.exe`: 監視と列挙（PoC-07）
    - `poc-exec.exe`、`argecho.exe`: 実行と引数の引用（PoC-08）
    - `poc-mock.exe`: 操作モック（PoC-09）
    - `poc-footprint.exe`: サイズとメモリ（PoC-10）
    - `poc-iconscale.exe`、`poc-iconkind.exe`、`poc-cloudattr.exe`: アイコンの縮小、種類の判定、クラウドの属性（PoC-13、14、15）
    - `poc-win11look.exe`、`poc-transparent.exe`: Windows 11 の見た目、ウィンドウの透過（PoC-16、20）
- `poc-bench` の `iconscale`、`decor`: アイコンの縮小の計算（PoC-13）、装飾の規則の評価（PoC-18）の時間


## 一括実行（Windows の PowerShell）

Podman for Windows がある PC では、プロジェクトのルートで次を実行すると、イメージの作成、ビルド、自動テスト、結果の集約までを止まらずに行う（Windows 11 で実行を確認した）。 手順は `docs/poc/poc_runbook.md`、項目は `docs/poc/poc_test_items.md`。

```powershell
powershell -ExecutionPolicy Bypass -File build\poc_run.ps1
```

以下は、WSL2 などの Linux シェルでのビルドと、個別のツールを手で実行する方法である。


## ビルド（Windows 向け）

Podman が使える Linux シェル（WSL2 など）で、プロジェクトのルートから実行する。 イメージが未作成なら、先に `bash build/podman_build.sh image` を実行する。

```sh
bash build/podman_build.sh poc
```

出力は `dist/bin/poc/` に置かれる。 ログは `dist/logs/poc_latest.log`。 依存クレートの取得のため、ネットワークを使う（取得した依存は `dist/cargo-home` に残る）。
ビルドに失敗した場合は、「実行した」と伝えてほしい。 ログは Claude が直接読む。


## 実行

`dist\bin\poc\` を Windows のエクスプローラーで開き、**管理者権限のない通常のコマンド プロンプト**で実行する。 結果は、実行ファイルの隣の `poc-results\` に書かれる。

```bat
:: PoC-01、02（コンテナとの比を得る）
poc-bench.exe index --count 500000 --tag mypc
poc-bench.exe snapshot --count 500000 --codecs raw,ruzstd,lz4,deflate --tag mypc
poc-bench.exe atomic --iterations 100 --tag mypc
poc-bench.exe scanstat C:\Users\<自分のフォルダー> --profile-out profile.txt
poc-bench.exe index --count 500000 --profile profile.txt --tag mypc-real

:: PoC-07（監視と列挙）
poc-watch.exe access
poc-watch.exe selftest %TEMP% --ops 200
poc-watch.exe stress %TEMP% --files 50000
poc-watch.exe enum C:\Users\<自分のフォルダー>

:: PoC-08（実行と引用）
poc-exec.exe make-files
poc-exec.exe quote
poc-exec.exe assoc C:\Windows\notepad.exe
poc-exec.exe runmode "notepad a.txt" --dry
poc-exec.exe canon "C:\Program Files\..\Windows"

:: PoC-06（ウィンドウ、ホットキー、IME）。画面を持つため、引数を変えて起動する
poc-window.exe --hotkey CapsLock --activate 1
poc-window.exe --hotkey Win+Ctrl+I --activate 2

:: PoC-09（操作モック）
poc-mock.exe
poc-mock.exe --source evil --source startmenu
poc-mock.exe --source synthetic:1000000

:: PoC-10、11
footprint\base.exe
```

画面を持つ `poc-window.exe` と `poc-mock.exe` は、起動時にウィンドウを表示する。 呼び出しキーで表示と非表示を切り替える。 終了は、通知領域のアイコンのメニューから行う。 設定は、同じフォルダーの `mock.toml`。

モックの操作キー: Emacs 風（Ctrl+B と Ctrl+F が入力欄のカーソルの左右、Ctrl+A と Ctrl+E が先頭と末尾、Ctrl+N と Ctrl+P が候補の下と上。IME の変換中は IME が処理する）、Enter 実行、Ctrl+Enter 外部アプリケーション、Esc 閉じる、上下と PageUp・PageDown 移動、Tab 選択の切り替え、F2 検索モード、F3 と Shift+F3 インデックス、F4 実行モード、F5 設定の再読み込み、F6 履歴の消去。


## 結果の置き場所

`poc-results\` の内容と、`docs/poc/templates/` のチェックシートへの記入を、`dist/verify/poc/` に置く。 Claude は、そこから直接読む。


## 制約

- Claude のコンテナには、Windows の実行環境とリンカー（mingw-w64）がない。 Windows 向けのコードは、型検査（`cargo check --target x86_64-pc-windows-gnu`）だけを行った。 最初のビルドと実行は、利用者の環境で行う。 ビルドや実行で不具合があれば、PoC の不具合として知らせてほしい
- 合成データの名前は、実際のファイル名より短い可能性がある。 `scanstat` の結果で再較正する
