# Design Document

## Overview

本設計は、`nfr` の要件（要件 1〜10）を実現する、全仕様に共通の基盤と基準を定める。 基盤は、`furler-core` の共通モジュール群（上限値、診断、文字列の変換、設定の読み取り、保存、ログ）と、`furler-win` の小さな補助（既知フォルダーの解決、環境変数の取得、スレッドの優先度）である。 基準は、性能と資源の予算、測定の方法、ビルドと配布の検査である。
利用者は、標準ユーザの Windows 11 で、設定ファイルの誤りや破損したデータがあっても、Furler を使い続けられる。 他の仕様は、本設計の型と上限値を参照し、各機能の設定項目と診断を、自分の仕様で定義する。


### Goals

- 全仕様が共通に使う型（診断、設定の読み取り、保存、ログ）を 1 か所で定め、要件 4〜7 の規則が機能ごとにずれないようにする
- 要件 3 の目標値を、段階ごとの予算と測定の方法に分解し、V2 の検証が実施できる状態にする
- 要件 9、10 の検査（ARM64、ライセンス、既知の脆弱性、配布物の構成）を、再実行できる手順にする


### Non-Goals

- 個別の機能の設定項目と既定値（各仕様が持つ）
- スナップショットと履歴の形式と検証（`index`、`history-ranking` が持つ。 本設計は、保存と読み込みの共通の手順だけを提供する）
- 警告の表示、多重起動の判定、常駐の終了手段（`ui` が持つ）
- 自動起動の登録（要件 10.2 により、機能を持たない）


## Boundary Commitments

### This Spec Owns

- 共通値の正本: 設定ファイルとログの大きさの上限、ログの世代数、環境変数の展開後のパスの長さの上限、診断の表示名と重複の抑制の規則
- `furler-core` の `common` モジュール群と、その公開の型（`Diag`、`DiagKind`、`Detail`、`SafeText`、`NameConv`、`ConfigDoc`、`Section`、`Storage`、`LogWriter`）
- `furler-win` の `known_folders`、`env_lookup`、`thread_mode`、`dll_search`、`fs_path`（`\\?\` の付与。 パスを受け取るファイル システムの呼び出しは、すべてこれを経由する）
- 保存先のフォルダー構成（`%APPDATA%\Furler`、`%LOCALAPPDATA%\Furler`）と、ファイルの置き換えの手順
- 既定の設定ファイルの組み立てと、その内容が内蔵の既定値と一致する検査
- ワークスペースのビルド設定（`release` の設定、lint）、マニフェスト、配布物の構成、依存とライセンスの検査
- 性能と資源の予算の配分と、測定の方法（計測用の `timing-trace` 機能を含む）


### Out of Boundary

- 各仕様の設定キーの名前、既定値、診断の種類（各仕様の `DiagKind` の実装）
- スナップショットと履歴の中身、検証（チェックサム、版）、ファイル名
- 警告の画面での表示、ログの場所への導線（`ui`）
- 多重起動の判定（`ui`）。 本設計は、判定が保存先の初期化より先に行われることだけを前提にする
- 実行時の引用、パスの正準化、正規表現の上限、制御文字の可視化（要件 8 の分担先）


### Allowed Dependencies

- `furler-core`: 標準ライブラリと `toml`（設定の解析）だけ。 `unsafe` を使わず、OS の API を呼ばない
- `furler-win`: `windows-sys` と `furler-core`。 `*A` 形式（ANSI）の関数と、レジストリへの書き込みの関数を使わない
- 依存の追加は、MIT 互換のライセンスに限る（要件 9.3）。 他の仕様が `common` に依存することは許す。 `common` が他の仕様のモジュールに依存することは許さない


### Revalidation Triggers

- 上限値（設定ファイル、ログ、パス）の変更: 設定を読む仕様、`ui`（表示の文言）
- `Diag`、`Detail`、`SafeText` の型の変更: 診断を発行する全仕様、ログの内容（要件 6.3）
- `ConfigDoc`、`Section` の API の変更: 設定項目を定義する全仕様
- `Storage` の API、保存先のフォルダー構成の変更: `index`、`history-ranking`
- 起動処理の順序（多重起動の判定 → 保存先の初期化 → 設定の読み込み）の変更: `ui`
- マニフェストの変更: `ui`（DPI 設定など）、`actions`（長いパスの扱い）
- 性能の予算の配分の変更: `index`、`search`、`watcher-scanner`、`ui`


## Architecture

### Existing Architecture Analysis

実装はない。 構成は `docs/repository_layout.md`（3 crate、依存は `furler` → `furler-win` → `furler-core`）に従う。 `common` は `furler-core` の内部のモジュールで、独立した crate にしない（理由は `research.md` の「Architecture Pattern Evaluation」）。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Furler[furler binary]
    Win[furler-win]
    Core[furler-core common]
    Specs[other specs modules]
    Fs[File system]
    Os[Win32 API]
    Furler --> Win
    Furler --> Core
    Win --> Core
    Specs --> Core
    Core --> Fs
    Win --> Os
```

- Selected pattern: 共通の型を持つ層（`common`）に、OS 非依存の規則を集め、OS への依存は `furler-win` が、`common` の型を満たす形で提供する
- Domain/feature boundaries: `common` は、他の仕様のモジュールを知らない。 他の仕様は、`DiagKind` を実装して、診断を渡す
- Existing patterns preserved: コアは `unsafe` を使わない。 Win32 の呼び出しは `furler-win` に集約する
- New components rationale: 設定の読み取りとログの規則を 1 か所にして、要件 5、6 を機能ごとにずれさせない
- Steering compliance: `tech.md` の「資源の使用」（できる限り省メモリ・省リソース）と「移植性」に従う


### Technology Stack

- 言語・ターゲット: Rust 1.99.1、`x86_64-pc-windows-gnu`。 全体。 版の正本は `build/Containerfile`
- 設定の解析: `toml` 1.2.1（`display` を外す）。 要件 5.1、5.4〜5.6。 PoC-05 の判定。 `MIT OR Apache-2.0`
- Win32: `windows-sys` 0.61.2。 既知フォルダー、環境変数、スレッド優先度。 Win32 層だけが依存する
- 保存・ログ: 標準ライブラリ（`std::fs`、`std::time`）。 原子的な置き換え、ログ。 追加の依存なし
- 検査: Python 3（`scripts/`）、`cargo-deny`（Podman の環境）。 要件 9、10。 Claude のコンテナには新たに導入しない


## File Structure Plan

### Directory Structure

```
crates/
├── furler-core/
│   ├── src/common/
│   │   ├── mod.rs             # 公開の再エクスポート
│   │   ├── limits.rs          # 共通の上限値の正本
│   │   ├── diag.rs            # Severity、DiagKind、Diag、Detail、SafeText、StoreKind、DiagBag、表示用の整形
│   │   ├── text.rs            # UTF-16 から名前への変換（NameConv）
│   │   ├── env_expand.rs      # %NAME% の展開（取得関数を引数に取る）
│   │   ├── config_read.rs     # 構文解析、Section の読み取り、未知のキーの検出
│   │   ├── default_config.rs  # 既定の設定ファイルの作成（create_new）
│   │   ├── startup.rs         # 起動の共通の手順（保存先の確認、設定の読み込み、診断のログへの追記）
│   │   ├── store.rs           # Storage（フォルダー構成、置き換え、追記、退避、上限つきの読み込み）
│   │   ├── log.rs             # LogWriter（追記、世代の退避）
│   │   └── trace.rs           # timing-trace 機能の計測の記録（機能を有効にしたときだけ）
│   ├── src/appconfig.rs       # 各仕様の設定の読み取りを束ねる（起動と再読み込みが使う）
│   └── res/default_config.toml  # 説明つきの既定の設定（各仕様がセクションを足す）
├── furler-win/src/
│   ├── known_folders.rs       # %APPDATA%、%LOCALAPPDATA% の解決
│   ├── env_lookup.rs          # 環境変数の取得（Unicode）
│   ├── fs_path.rs             # パスを受け取るファイル システムの呼び出しに、\\?\ を付ける
│   ├── dll_search.rs          # DLL の探索先を System32 に限る（要件 1.7）
│   ├── sysdll.rs              # KnownDLLs でない OS の DLL を、System32 から実行時に読み込む（要件 1.7）
│   ├── sysinfo.rs             # OS の版、DPI、透明効果、起動中の判定（読み取りのみ。 furler-report が使う。 要件 10.6）
│   └── thread_mode.rs         # 走査・保存のスレッドを低優先度にする
├── furler-tools/src/          # 診断ツール（要件 10.4〜10.7）
│   ├── inspect.rs、redact.rs、report.rs  # 保存ファイルの表示、秘匿の置き換え、レポートの収集と整形（OS を呼ばない）
│   └── bin/furler_inspect.rs、furler_report.rs  # コンソールのバイナリ（収集は Windows だけ）
└── furler/
    ├── build.rs               # マニフェストとリソースの埋め込み
    ├── res/furler.manifest    # asInvoker、longPathAware、対応 OS、DPI（Per-Monitor v2。 ui の要件 7.2）
    └── src/
        └── main.rs            # 起動の順序、パニックのフック（`common/trace.rs` の初期化）
scripts/
├── check_licenses.py          # 依存のライセンスの検査と、THIRD_PARTY_LICENSES.txt の生成（要件 9.3、9.6）
├── check_win_api.py           # 禁止する API（ANSI 版、レジストリの書き込み）の検査
└── check_release.py           # 配布物の構成、取り込む DLL、README の記載の検査
build/
├── podman_build.sh            # release、audit、check-arm64 の副コマンドを追加する
└── licenses/                  # ビルドの道具が組み込むランタイムのライセンスの原文（要件 9.6）
tests/gui/
└── verify_nfr.ps1             # V2 の計測の補助（実行ファイルの大きさ、メモリ、CPU、フォルダーの差分）
Cargo.toml                     # [profile.release]、[workspace.lints]
deny.toml                      # ライセンスの許可リストと、脆弱性の検査の設定
LICENSE、README.md、README_ja.md # MIT のライセンス表示、利用者向けの手順（英語と日本語）
```


### Modified Files

- `scripts/setup_toolchain.sh`: ARM64 の型検査のため、Rust のターゲット `aarch64-pc-windows-msvc` を追加する
- `docs/steering/structure.md`: ワークスペースの作成後に、`common` の位置を実際の構造と同期する

> 各ファイルの責務は 1 つである。 `common` の中のファイルは、依存の向き（`limits` ← `diag` ← `text`・`env_expand`・`config_read`・`store`・`log`）に従い、逆向きの参照をしない。


## System Flows

### 起動と設定の読み込み

```mermaid
sequenceDiagram
    participant Main as furler main
    participant Win as furler-win
    participant Core as common
    Main->>Win: resolve folders
    Win-->>Main: StorageLayout or error
    Main->>Core: Storage ensure dirs
    Core-->>Main: StorageState
    Main->>Core: load config
    Core-->>Main: ConfigDoc and Diag list
    Main->>Core: LogWriter append Diag list
    Main->>Main: create window and register hotkey
    Main->>Core: restore snapshot in worker
```

- 多重起動の判定は、この図より前に行う。 後から起動したプロセスが、先行するプロセスの一時ファイルを削除しないようにする
- ウィンドウの作成とホットキーの登録を、スナップショットの復元より先に行う。 復元は、ワーカーが行い、完了するまで検索は「準備中」になる（表示は `ui`）
- 設定の読み込みの結果（`Diag` のリスト）は、ログに追記し、`ui` に渡す。 再読み込み（`ui` 要件 7.7、`keybindings-modes` 要件 4）も、同じ手順を使う


## Requirements Traceability

要件の ID は `requirements.md` の `N.M` である。 検証の区分は、`requirements.md` の値である。 確認の欄は、「Testing Strategy」の試験の分類を指す。

- 1.1（V2）: マニフェストの `supportedOS`（Windows 10 と 11 の GUID）。 起動時の版の検査はしない。 確認: 実機の起動
- 1.2（V2）: マニフェストの `asInvoker`。 確認: 実機の起動
- 1.3（V2）: 管理者権限の API を呼ばない（保存先は利用者のフォルダー）。 確認: 実機の操作
- 1.4（V3）: `build/podman_build.sh release` が x86_64 だけを出力する。 確認: 配布物の検査
- 1.5（V2）: `diag.rs` の整形が英語の定型文だけを出力する。 OS のメッセージ（`FormatMessage`）を使わない。 確認: 実機の表示
- 1.6（V1）: `text.rs`（UTF-16 の変換）、Win32 層は `*W` の API だけを使う。 確認: 試験 T-text
- 1.7（V2）: `dll_search::restrict_to_system32`（`main` の先頭で呼ぶ）。 確認: 実機の操作（Process Monitor）
- 2.1（V2）: 予算の配分（要件 3 を参照）。 確認: 実機の測定
- 2.2（V2）: 100 万件の索引での検索（`index`、`search` の設計に委ねる）。 確認: 実機の測定
- 3.1（V2）: `release` の設定、依存の最小化。 確認: 実機の測定
- 3.2（V2）: メモリの予算の配分。 確認: 実機の測定
- 3.3（V2）: ウィンドウの事前作成、表示時の処理の最小化。 確認: 実機の測定
- 3.4（V2）: 起動の順序、段階ごとの予算。 確認: 実機の測定
- 3.5（V2）: 検索と表示の予算、単一のワーカー。 確認: 実機の測定
- 3.6（V2）: アイドル時にタイマーと待機を持たない。 確認: 実機の測定
- 3.7（V2）: UI スレッドと、ワーカーの分離。 走査と保存の低優先度。 確認: 実機の操作
- 4.1（V2）: `Storage` の `config_dir`。 確認: 実機のフォルダー確認
- 4.2（V2）: `Storage` の `local_dir`。 確認: 実機のフォルダー確認
- 4.3（V2）: `Storage::ensure_dirs`。 確認: 実機のフォルダー確認
- 4.4（V2）: `StorageState::ReadOnly` と警告。 確認: 実機の操作
- 4.5（V2）: 書き込みを `Storage` に集約。 レジストリの書き込みの API を使わない。 確認: 実機のフォルダー確認
- 4.6（V1）: `Storage::write_atomic`。 確認: 試験 T-store
- 4.7（V1）: `Storage::read_limited` と、各仕様の検証の結果の扱い。 確認: 試験 T-store
- 5.1（V1）: `config_read.rs` の `parse`。 確認: 試験 T-config
- 5.2（V1）: `load` の `Missing` の分岐。 確認: 試験 T-config
- 5.3（V2）: `default_config.rs` の `create_new`。 確認: 実機のフォルダー確認
- 5.4（V1）: `ConfigError::Syntax` の行番号。 確認: 試験 T-config
- 5.5（V1）: `Section::finish` の未使用キー。 確認: 試験 T-config
- 5.6（V1）: `Section` の型つきの取得関数。 確認: 試験 T-config
- 5.7（V1）: `limits::CONFIG_MAX_BYTES` と読み込み前の検査。 確認: 試験 T-config
- 5.8（V1）: `env_expand.rs`。 確認: 試験 T-env
- 5.9（V1）: `ExpandError::Undefined` と、呼び出し側の定義の無効化。 確認: 試験 T-env
- 5.10（V3）: 設定ファイルの書き込みは `create_new` だけ。 確認: コードの照合
- 6.1（V1）: `LogWriter::append`。 確認: 試験 T-log
- 6.2（V1）: `LogWriter` の世代の退避。 確認: 試験 T-log
- 6.3（V3）: `Detail` が閉じた列挙型。 `SafeText` の呼び出し箇所の確認。 確認: コードの照合
- 6.4（V3）: 表示用の整形が `Diag` の定型文だけを使う。 確認: コードの照合
- 6.5（V2）: `LogWriter` の失敗の無視。 確認: 実機の操作
- 6.6（V1）: `LogWriter::set_level` と `append` の下限。 確認: 試験 T-log
- 6.7（V1）: `[log] level` の読み取りと警告。 確認: 試験 T-log
- 6.8（V2）: 再読み込みでの下限の更新。 確認: 実機の操作
- 7.1（V1）: `text.rs` の `name_from_utf16`。 確認: 試験 T-text
- 7.2（V1）: `read_limited` と各読み取りの検証。 パニックを起こさない lint。 確認: 試験 T-store、T-config
- 7.3（V2）: Win32 層の `\\?\` の付与。 マニフェストの `longPathAware`。 確認: 実機の操作
- 8.1（V3）: 要件 8 の分担先 4 仕様の受け入れ基準の存在の照合。 確認: 文書の照合
- 9.1（V3）: `build/podman_build.sh check-arm64`。 確認: 型検査
- 9.2（V1）: `cargo test --workspace` が Linux で通る構成。 確認: 試験の実行
- 9.3（V3）: `scripts/check_licenses.py`、`deny.toml`。 確認: 検査の実行
- 9.4（V3）: `build/podman_build.sh audit`（`cargo-deny` の advisories）。 確認: 検査の実行
- 9.5（V3）: 参照専用のディレクトリの除外。 文書とコードの照合。 確認: 文書の照合
- 9.6（V3）: `check_licenses.py` が生成する `THIRD_PARTY_LICENSES.txt`。 確認: 配布物の検査
- 10.1（V2）: 配布物が単独の実行ファイル。 取り込む DLL が OS 標準だけ。 確認: 実機の起動、配布物の検査
- 10.2（V3）: 自動起動の API（`Run` キー、スタートアップ、タスクの登録）を使わない。 確認: `check_win_api.py`
- 10.3（V3）: `README.md`（英語）と `README_ja.md`（日本語）の記載。 確認: `check_release.py`
- 10.4（V3）: 配布物の `tools` に 3 つの実行ファイルを置き、`furler.exe` と同じ静的インポートの検査を行う（「配布物のツール」）。 確認: `check_release.py`
- 10.5（V1）: `furler-tools` の `inspect.rs`。 確認: 試験（`nfr_10_5_*`）
- 10.6（V1）: `furler-tools` の `report.rs` と、`furler-win` の `sysinfo.rs`。 確認: 試験（レポートの整形）
- 10.7（V1）: `furler-tools` の `redact.rs`（`Redactor`）。 確認: 試験（`nfr_10_7_*`）


## Components and Interfaces

- limits（core）: 共通の上限値の正本。 要件: 5.7, 6.2。 依存: なし。 契約: State
- diag（core）: 診断の型と、利用者向けの整形。 要件: 1.5, 6.3, 6.4。 依存: limits（P0）。 契約: Service
- text（core）: UTF-16 から名前への変換。 要件: 1.6, 7.1。 依存: なし。 契約: Service
- env_expand（core）: 環境変数の展開。 要件: 5.8, 5.9。 依存: diag（P0）。 契約: Service
- config_read（core）: 設定の構文解析と項目の読み取り。 要件: 5.1〜5.7。 依存: toml（P0）, diag（P0）, env_expand（P1）。 契約: Service
- default_config（core）: 既定の設定ファイルの作成。 要件: 5.3, 5.10。 依存: config_read（P0）, store（P0）。 契約: Service
- store（core）: 保存先の構成と、保存・読み込みの手順。 要件: 4.1〜4.7, 7.2。 依存: limits（P0）, diag（P0）。 契約: Service, State
- log（core）: ログの追記と退避。 要件: 6.1, 6.2, 6.5。 依存: store（P0）, diag（P0）。 契約: Service
- known_folders（win）: 既知フォルダーの解決。 要件: 4.1, 4.2。 依存: windows-sys（P0）。 契約: Service
- env_lookup（win）: 環境変数の取得。 要件: 5.8。 依存: windows-sys（P0）。 契約: Service
- fs_path（win）: 絶対パスに `\\?\` を付ける（`LongPathsEnabled` が 0 でも、260 文字を超えるパスを扱う）。 要件: 7.3。 依存: なし。 契約: Service
- thread_mode（win）: 低優先度のスレッド。 要件: 3.7。 依存: windows-sys（P0）。 契約: Service
- dll_search（win）: DLL の探索先を System32 に限る。 要件: 1.7。 依存: windows-sys（P0）。 契約: Service
- main（binary）: 起動の順序、パニックのフック。 要件: 1.7, 3.4, 6.1。 依存: すべて。 契約: Batch
- trace（core の `common/trace.rs`）: 計測の記録（`timing-trace` のとき。 `furler-core`、`furler-win`、`furler` の 3 つの crate が、同じ名前の機能を持ち、連動する）。 区間は、ホットキーの受信から入力できる状態まで（`ui::window` の `WM_HOTKEY`）、入力から候補の更新まで（`EN_CHANGE` から `WM_APP_RESULT` の処理の後）、プロセスの開始（`init`）から検索できる状態まで（ウィンドウの作成とサービスの開始の後）。 要件: 3.3〜3.5。 依存: store（P1）。 契約: Event


### core

#### limits

| Field        | Detail                                         |
|--------------|------------------------------------------------|
| Intent       | 複数の仕様が参照する上限値を、1 か所に定義する |
| Requirements | 5.7, 6.2                                       |

- `CONFIG_MAX_BYTES = 1 MiB`（要件 5.7）
- `LOG_MAX_BYTES = 1 MiB`、`LOG_GENERATIONS = 2`（要件 6.2）
- `EXPANDED_PATH_MAX_UNITS = 32,767`（UTF-16 の符号単位の数。 Win32 のパスの上限）
- `DIAG_TEXT_MAX_CHARS = 64`（`SafeText` の長さ）
- `STORE_READ_MAX_BYTES_DEFAULT`: 上限を呼び出し側が指定する。 既定値は持たない（スナップショットは `index`、履歴は `history-ranking` が定める）
- 他の仕様の上限（パターンの長さ、件数の上限など）は、各仕様が持つ。 本仕様は複製しない


#### diag

| Field        | Detail                                               |
|--------------|------------------------------------------------------|
| Intent       | 警告とエラーを、表示とログに同じ内容で渡す型を定める |
| Requirements | 1.5, 6.3, 6.4                                        |

**Responsibilities & Constraints**

- `DiagKind` を実装した列挙型を、各仕様が持つ。 本仕様は、設定、保存先、ストアの破損、内部エラーの種類を持つ
- `Detail` は閉じた列挙型で、自由な文字列を受け取らない。 設定ファイルの内容に由来する文字列を `SafeText::from_config` で受け、読めなかったフォルダーのパス（`watcher-scanner/4.5`）を `SafeText::from_path` で受ける（ログ専用の診断だけ。 `DiagKind::log_only`）
- 同じ `id` の診断は、画面では 1 回の実行につき 1 回だけ表示する（`DiagBag` が数える）。 ログには毎回追記する
- 表示用の整形は、`Diag` の定型文（英語）と `Detail` だけを使う。 OS のメッセージ文字列を使わない（言語が OS に依存し、要件 1.5 を満たせないため）。 OS のエラーは、番号だけを `Detail::OsError` で渡す


##### Service Interface

```rust
pub enum Severity { Info, Warn, Error }

pub trait DiagKind: Copy {
    fn id(self) -> &'static str;        // 例: "config.unknown_key"
    fn severity(self) -> Severity;
    fn message(self) -> &'static str;   // 英語の定型文
    fn log_only(self) -> bool { false } // 真なら、画面に出さず、ログにだけ残す
}

pub struct SafeText(String);            // 制御文字を除き、64 文字までに切り詰める
impl SafeText {
    pub fn from_config(s: &str) -> SafeText;   // 64 文字まで
    pub fn from_path(s: &str) -> SafeText;     // 260 文字まで。 読めなかったフォルダーのパス専用
}

pub enum Detail {
    None,
    Key { key: SafeText, line: Option<u32> },
    Line(u32),
    OsError(u32),
    Count(u64),
    Name(SafeText),                     // 設定ファイルで利用者が付けた名前（インデックス名など）
    Store(StoreKind),                   // 保存するデータの種類
    Path(SafeText),                     // 読めなかったフォルダーのパス（ログ専用の診断だけ）
}

pub struct Diag { pub severity: Severity, pub id: &'static str, pub message: &'static str, pub detail: Detail }
impl Diag { pub fn new<K: DiagKind>(kind: K, detail: Detail) -> Diag; }
pub enum StoreKind { Config, History, Snapshot, Log, WindowPos }
pub struct DiagBag { /* 追加、重複の抑制、件数 */ }
```

- Preconditions: `SafeText::from_config` に渡す文字列は、設定ファイルから読んだものだけにする。 ファイル名、検索語、履歴の内容を渡さない（呼び出し箇所を V3 で照合する）
- Postconditions: `Diag` の表示用の文字列は、1 行で、制御文字を含まない
- Invariants: `Severity::Info` は、警告の原因が解消したことなど、利用者の対応を要しない出来事に使う。 ログに残り、画面の警告にはならない。 `Detail` に、`String` や `&str` を直接受ける変形を加えない（加える場合は、要件 6.3 の再確認の対象）。 `Detail::Path` は、再確認の結果、要件 6.3 に反しないと判断した（読めなかったフォルダーのパスは、検索語、検索結果のファイル名、実行履歴の内容のいずれでもない）。 `SafeText::from_path` の呼び出しは、`watch::skipped` の 1 か所に限る（V3 で照合する）


#### text

| Field        | Detail                                                                         |
|--------------|--------------------------------------------------------------------------------|
| Intent       | UTF-16 のファイル名を、検索と表示に使う UTF-8 の名前へ、異常終了せずに変換する |
| Requirements | 1.6, 7.1                                                                       |

```rust
pub struct NameConv { pub text: String, pub lossless: bool }
pub fn name_from_utf16(units: &[u16]) -> NameConv;
pub fn name_to_utf16(text: &str) -> Vec<u16>;
```

- 孤立したサロゲートは U+FFFD に置換し、`lossless = false` を返す。 サロゲート ペアは、1 つの文字に変換する
- `lossless = false` の項目の元の UTF-16 を保持し、実行に使う責務は `index`（索引の側表）が持つ。 `name_to_utf16` は、`lossless = true` の名前の復元にだけ使う
- 入力の長さに上限を設けない（OS が返す名前は 32,767 符号単位以下）。 空の入力は、空の名前を返す


#### env_expand

```rust
pub enum ExpandError { Undefined(String), TooLong }
pub fn expand_env(input: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Result<String, ExpandError>;
pub fn expand_env_lenient(input: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String;   // 未定義の変数と、長さの超過は、そのまま残す（実行モードの入力用）
```

- `%NAME%`（`NAME` は `%` を含まない 1 文字以上）を、`lookup` の結果で置換する。 閉じる `%` がない、または名前が空（`%%`）の場合は、そのまま文字として残す。 展開した結果は、再度展開しない（循環を避ける）
- 展開後の長さが `EXPANDED_PATH_MAX_UNITS` を超える場合は `TooLong` を返す
- `Undefined` を受けた呼び出し側は、そのパスを含む定義だけを無効にし、`Diag` を発行して、他の定義を使う（要件 5.9）
- `lookup` は、Win32 層の `env_lookup`（`GetEnvironmentVariableW`）を渡す。 試験では、固定の表を渡す


#### config_read

| Field        | Detail                                                                 |
|--------------|------------------------------------------------------------------------|
| Intent       | 設定ファイルの解析と、項目単位の型の検査と、未知のキーの検出を提供する |
| Requirements | 5.1〜5.7                                                               |

**Responsibilities & Constraints**

- 読み込み前に、ファイルの大きさを検査する。 `CONFIG_MAX_BYTES` を超える場合は、読まない（要件 5.7）。 UTF-8 として不正な内容は、構文エラーとして扱う
- 解析は `toml::Table` へ行う。 構文エラーは、行番号を持つ `ConfigError::Syntax` にする
- 各仕様は、`Section` を使って自分の項目を読む。 型または範囲が不正な項目は、その項目の既定値を返し、`Diag` を発行する（要件 5.6）。 `Section` が読まなかったキーは、`finish` で未知のキーとして警告する（要件 5.5）
- 設定ファイルを書き換えるコードを持たない（要件 5.10）。 再読み込みは、`load` の再実行である


##### Service Interface

```rust
pub enum ConfigLoad {
    Loaded(ConfigDoc),
    Defaulted(ConfigError),   // Missing / TooLarge / Unreadable / Syntax / NotUtf8
}
pub enum ConfigError { Missing, TooLarge { bytes: u64 }, Unreadable { os_error: u32 }, NotUtf8, Syntax { line: u32 } }

pub fn load(path: &Path, bag: &mut DiagBag) -> ConfigLoad;

impl ConfigDoc {
    pub fn section<'a>(&'a self, name: &str) -> Section<'a>;     // 存在しないセクションは空
}
pub enum Item<'a> { Str(&'a str), Int(i64), Bool(bool), Table(Section<'a>) }

impl Section<'_> {
    pub fn get_bool(&mut self, key: &str, default: bool, bag: &mut DiagBag) -> bool;
    pub fn get_int(&mut self, key: &str, range: RangeInclusive<i64>, default: i64, bag: &mut DiagBag) -> i64;
    pub fn get_str(&mut self, key: &str, default: &str, bag: &mut DiagBag) -> String;
    pub fn get_path(&mut self, key: &str, lookup: &dyn Fn(&str) -> Option<String>, bag: &mut DiagBag) -> Option<String>;
    pub fn subsection(&mut self, key: &str) -> Option<Section<'_>>;
    pub fn get_str_array(&mut self, key: &str, bag: &mut DiagBag) -> Option<Vec<String>>;   // 要素が文字列でない場合は None と警告
    pub fn get_array(&mut self, key: &str) -> Option<Vec<Item<'_>>>;       // 要素が文字列、整数、真偽、表の混在する配列
    pub fn items(&mut self, key: &str) -> Vec<Section<'_>>;      // 表の配列（インデックスの定義など）
    pub fn finish(self, bag: &mut DiagBag);                      // 未使用のキーを警告する
}
```

- Preconditions: `load` の呼び出しの前に、`Storage` の初期化が済んでいる必要はない（読み取りだけである）
- Postconditions: `Defaulted` のとき、呼び出し側は、各仕様の内蔵の既定値を使う。 `Loaded` のとき、項目単位の後退は `Section` が行う
- 異常系: ファイルが存在するが読めない（アクセス拒否、他のプロセスによるロック）場合は、`Unreadable` として警告し、内蔵の既定値で動作する。 このとき、既定の設定ファイルを作成しない（既存のファイルを上書きしないため）


#### default_config

- `res/default_config.toml` を `include_str!` で埋め込み、設定ファイルが存在せず、`StorageState` が書き込み可能のとき、`Storage::create_new`（内部は `OpenOptions::create_new`）で作成する（要件 5.3）。 `create_new` は、既存のファイルがあれば失敗するため、競合しても上書きしない
- 内容は、各仕様がセクションを追加する。 内蔵の既定値を変更したときに、ファイルの内容がずれないよう、「既定のファイルを読んだ結果が、内蔵の既定値と一致し、診断が 0 件」であることを試験で確認する
- 書き込みの途中で終了した場合、不完全なファイルが残り得る。 次の起動で構文エラーとして警告されるため、利用者はファイルを削除して回復できる（README に記載する）。 作成する内容は数 KB で、この窓は小さい


#### store

| Field        | Detail                                                             |
|--------------|--------------------------------------------------------------------|
| Intent       | 保存先のフォルダー構成と、置き換えと読み込みの共通の手順を提供する |
| Requirements | 4.1〜4.7, 7.2                                                      |

**Responsibilities & Constraints**

- 保存先は、`config_dir`（`%APPDATA%\Furler`）と `local_dir`（`%LOCALAPPDATA%\Furler`）の 2 つである。 パスの解決は、Win32 層が `StorageLayout` を作って渡す。 コアは、環境変数を読まない
- ファイルの作成とフォルダーの作成は、`Storage` を経由する。 他のモジュールが、保存先に直接書き込まない（要件 4.5）
- `Storage` は、フォルダーの作成の失敗と、アクセス拒否・書き込み保護のエラー（権限の失敗）を記録し、`StorageState::ReadOnly` に遷移する。 以後の書き込みは、実行せずに失敗を返す。 遷移の最初の 1 回だけ、警告を発行する（要件 4.4）。 読み込みは、状態によらず試みる


##### Service Interface

```rust
pub struct StorageLayout { pub config_dir: PathBuf, pub local_dir: PathBuf }
pub enum StorageState { Writable, ReadOnly }

pub struct Storage { /* layout, state */ }
impl Storage {
    pub fn new(layout: StorageLayout) -> Storage;
    pub fn ensure_dirs(&mut self, bag: &mut DiagBag) -> StorageState;       // 要件 4.3
    pub fn cleanup_stale_tmp(&mut self);                                      // 起動時に local_dir の *.tmp を削除する
    pub fn write_atomic(&mut self, dir: Dir, name: &str, bytes: &[u8], bag: &mut DiagBag) -> Result<(), StoreError>;
    pub fn read_limited(&self, dir: Dir, name: &str, max_bytes: u64) -> Result<Option<Vec<u8>>, StoreError>;
    pub fn create_new(&mut self, dir: Dir, name: &str, bytes: &[u8]) -> Result<(), StoreError>;   // 既存なら失敗する
    pub fn append(&self, dir: Dir, name: &str, bytes: &[u8]) -> Result<(), StoreError>;           // 状態を変えない
    pub fn rotate(&self, dir: Dir, name: &str, generations: u8) -> Result<(), StoreError>;        // name → name.1 → name.2
}
pub enum Dir { Config, Local }
pub enum StoreError { ReadOnly, TooLarge { bytes: u64 }, Io { os_error: u32 } }
```

- `write_atomic` の手順: 同じフォルダーの `<name>.tmp` を作成する → 書き込む → `sync_all` する → `rename` で置き換える。 途中で終了した場合、置き換え前の内容が残る。 `.tmp` は、起動時の `cleanup_stale_tmp` が削除する
- `create_new` は、設定ファイルの既定の作成に使う。 `append` と `rotate` は、ログと計測の記録に使う。 この 2 つの失敗は、`StorageState` を変えない（ログの失敗が、履歴の保存を止めないため）
- `read_limited` は、ファイルの大きさを先に取得し、`max_bytes` を超える場合は読まず `TooLarge` を返す。 ファイルが存在しない場合は `Ok(None)` を返す
- 内容の検証（チェックサム、版、構造）は、読み込んだ側の仕様が行う。 検証に失敗した場合、各仕様は `Diag`（`StoreKind` つき）を発行し、そのデータを使わずに起動を続ける（要件 4.7）。 破損したファイルは、削除も退避もしない。 次の保存で、置き換わる
- 名前（`name`）は、`/`、`\`、`..` を含まない固定の文字列だけを受ける。 利用者の入力や設定の内容から作らない


##### State Management

- 状態: `Writable` → `ReadOnly`（フォルダーの作成の失敗、またはアクセス拒否・書き込み保護のエラー）。 逆の遷移はない。 書き込めるようになった場合は、再起動で `Writable` になる
- ディスクの空き容量の不足や、共有違反（他のプロセスによるロック）は、一時的な失敗として `Io` を返し、状態を変えない。 次の保存の機会（終了時、保存コマンド）で、再度試みる。 同じ `id` の警告は、画面では 1 回だけ表示する
- `cleanup_stale_tmp` は、`local_dir` の `*.tmp` だけを対象にする。 `config_dir` は、利用者が編集と同期の対象にするため、削除しない（Furler は、`config_dir` に一時ファイルを作らない）
- 同時実行: `Storage` は、1 つのインスタンスを、`Mutex` で共有する。 同じ名前への同時の保存は、直列にする


#### log

| Field        | Detail                                       |
|--------------|----------------------------------------------|
| Intent       | 警告とエラーを、上限つきのファイルに追記する |
| Requirements | 6.1, 6.2, 6.5, 6.6, 6.7, 6.8                 |

- 形式は、1 行 1 件の `YYYY-MM-DDThh:mm:ssZ LEVEL id detail` である。 時刻は UTC で、`SystemTime` から整形する。 `detail` は、`Detail` の型ごとの定型の整形で作る
- ファイルは `%LOCALAPPDATA%\Furler\furler.log`、退避は `furler.log.1`、`furler.log.2` である。 追記の前に、現在の大きさと追記する行の合計が `LOG_MAX_BYTES` を超える場合、`.2` を削除し、`.1` を `.2` へ、現在のファイルを `.1` へ名前を変え、新しいファイルに書く（要件 6.2）
- 追記ごとにファイルを開いて閉じる。 常駐中にハンドルを持たず、回転を単純にする。 ログの頻度は低い（警告とエラーだけ）ため、費用は無視できる
- ファイルの操作は、`Storage` の `append` と `rotate` を使う。 書き込みに失敗した場合は、何もせずに動作を続ける（要件 6.5）。 失敗の回数を数え、画面には出さない
- 出力の下限（要件 6.6）: `LogWriter` が、下限の重大度を持ち（`set_level`。 複数のスレッドから使うため、原子型。 既定は `Info`）、下限より低い診断を書かない。 `Severity` は、`Info`、`Warn`、`Error` の順に大小を定める。 パニックの記録は `Error` で、常に残る。 ログに関する設定は、`[log]` の表にまとめる（現在は `level` だけ）
- 下限の適用の時点: 起動では、`startup` が、設定の読み込みの直後、最初の追記の前に、`read_level` で下限を求めて設定する（このときの警告は捨てる）。 値の警告は、`appconfig::read_all` の読み取りで出し、値を `AppSettings::log_level` に持つ。 再読み込みで新しい設定を適用する場合は、診断を追記する前に、`set_level` を呼ぶ（要件 6.8）。 現在の設定を維持する場合は、下限も変えない
- 異常系: 起動の時点で設定ファイルがない、読めない、構文の誤りがある場合は、`Info` にする。 `level` が文字列でない、または 3 つの値でない場合は、`Info` にして `config.invalid_value` で警告する。 値の照合は、他の列挙値と同じく、前後の空白を除き、ASCII の大文字と小文字を区別しない（`config-redesign` の要件 11.1）
- 既定の設定ファイル（`default_config.toml`）に、`[log]` の例をコメントで加える
- 検索語、検索結果のファイル名、履歴の内容を受け取る引数を持たない（`Detail` の型で担保する。 要件 6.3）


### win

#### known_folders

```rust
pub fn resolve_storage() -> Result<StorageLayout, u32>;   // Err は OS のエラー番号
pub fn profile_dir() -> Result<String, u32>;              // FOLDERID_Profile（実行モードの作業ディレクトリ用）
```

- `SHGetKnownFolderPath`（`FOLDERID_RoamingAppData`、`FOLDERID_LocalAppData`）で解決し、`Furler` を連結する。 環境変数の `%APPDATA%` は読まない（上書きや未設定の影響を避けるため）
- 失敗した場合は、保存先なしとして扱う。 設定は内蔵の既定値、保存と履歴とログは行わず、警告を表示する。 API の仕様（フラグ、戻り値の解放）は、実装時に Microsoft Learn で確認する


#### env_lookup

- `GetEnvironmentVariableW` で、環境変数を取得して返す。 未定義は `None` を返す。 値の長さは、32,767 符号単位までである


#### dll_search

```rust
pub fn restrict_to_system32() -> bool;   // 成功したとき true
```

- `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` を呼ぶ。 設定はプロセスの終了まで戻せず、他のプロセス（`ShellExecute` で起動する子プロセスを含む）に引き継がれない。 `LoadLibrary` を、フラグなしで呼ぶ場合と、フルパスの DLL の依存を解決する場合に効く
- 呼ぶ位置は、`main` の先頭である（他の DLL を読み込む処理より前）。 失敗しても、動作を続ける（Windows 10 以降で失敗する要因は想定しない。 ログは、この時点で未初期化のため書かない）
- 効かない範囲: 実行ファイルの静的インポートは、`main` の前に解決される。 静的インポートの探索先を限る `/DEPENDENTLOADFLAG` は MSVC のリンカーの指定で、GNU ld 2.44（`x86_64-pc-windows-gnu` のリンカー）には、対応する処理がない
- 静的インポートは、実行ファイルのフォルダーから置き換えられない DLL（KnownDLLs、API セット、並列アセンブリで解決するもの）に限る。 `scripts/check_release.py` が、許可した DLL 以外の静的インポートを、配布物の検査で失敗にする
- それ以外の OS の DLL（`dwmapi`、`msimg32`、`uxtheme`）は、`furler-win` の `sysdll.rs` が、`LoadLibraryExW` に `LOAD_LIBRARY_SEARCH_SYSTEM32` を指定して読み込み、`GetProcAddress` で呼ぶ。 失敗した場合は、失敗の戻り値を返し、呼び出し側の失敗の処理に任せる。 新しい OS の DLL の関数を使うときは、`sysdll.rs` に足す
- 2026-12-08 の実機の確認で、この 3 つの DLL の静的インポートは、実行ファイルのフォルダーの同名の DLL を読み込んでいた。 確認は `tests/gui/verify_dll_search.ps1`
- 代替案: `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`（実行ファイルのフォルダーを含む）は、ダウンロード先のフォルダーに置かれた DLL を読み込む経路を残すため、採用しない。 Furler は自前の DLL を持たない（Rust の静的リンク）。 同じ設定（System32 のみ、または System32 とユーザー指定のフォルダー）は、7-Zip、Chromium に同梱の LZMA SDK、Firefox の更新ツールが採用している


#### thread_mode

- 走査と保存のスレッドの開始時に、`SetThreadPriority` の `THREAD_MODE_BACKGROUND_BEGIN` を設定し、終了時に `THREAD_MODE_BACKGROUND_END` を設定する。 UI の応答（要件 3.7）と、他のアプリへの影響を小さくする
- 設定に失敗しても、動作を続ける。 検索のワーカーには適用しない（入力の応答に直結するため）


### binary

#### main（起動）

**Contracts**: Batch

- 起動の順序は、「DLL の探索先の制限（`dll_search`） → 多重起動の判定（`ui`） → 保存先の解決 → `ensure_dirs` → 一時ファイルの掃除 → 設定の読み込み → 既定の設定ファイルの作成（必要なとき） → 診断をログへ追記 → ウィンドウの作成とホットキーの登録 → スナップショットの復元（ワーカー）」である
- パニックのフックを、起動の直後に設定する。 フックは、`InternalPanic` の `Diag`（ソースの位置だけ。 パニックのメッセージの本文は書かない）をログへ追記して、プロセスを終了する。 利用者への表示に、内部の情報を含めない（要件 6.4）
- ビルドは、`panic = "abort"`、`lto = "fat"`、`codegen-units = 1`、`strip = true`、`opt-level = "s"` にする。 速度に効く crate（`furler-core`、`ruzstd`、`twox-hash`、`memchr`、`regex-lite`）だけは、`opt-level = 3` にする（`Cargo.toml` の `[profile.release.package.<名前>]`）。 理由: 画面、Win32 の呼び出し、設定の解析（`furler-win`、`toml` 系）は、起動時と操作時にだけ短く動き、大きさを優先しても応答に影響しない。 検索、索引、スナップショットの復元は、50 万件で要件 3.4、3.5 の時間に効く
- 実測（2026-11-25。 Windows 向けの `furler.exe`）: 全体を `3` にした 1,501,696 バイトに対して、この設定は 1,335,808 バイト（-11.0 %）である。 Linux での 50 万件の測定では、検索（部分一致、ワイルドカード、正規表現）は `3` と同等で、スナップショットの復元は約 8 % 遅い（約 125 ms から約 135 ms）。 復元の配分 150 ms の範囲内である
- 却下した設定: 全体を `"s"`（1,186,816 バイト）は、復元が約 30 %、ワイルドカードの検索が約 18 % 遅い。 全体を `"z"`（1,041,920 バイト）は、復元が約 75 %、正規表現の検索が約 2 倍遅い。 速度に効く crate を `3` にして、残りを `"z"` にする設定（1,291,264 バイト）は、`"s"` より 44,544 バイト小さいが、`"z"` はループのベクトル化と関数の展開を抑え、`furler-win` の走査と変更の通知の処理（Linux で測れない）を遅くし得るため、採用しない。 nightly が必要な手段（`build-std`、`-Zlocation-detail`、`-Zfmt-debug`）と、UPX による圧縮（ウイルス対策ソフトの誤検知の懸念）も、採用しない
- 内訳（`scripts/size_report.py` による、シンボルを残したビルドの集計）: `furler_core` 26 %、`core` 19 %、`furler_win` 12 %、`std` 11 %、`ruzstd` 6 %、`toml` 系 8 %。 標準ライブラリのバックトレースの解決（約 67 KB）は、`build-std` なしでは除けない。 設定ごとの大きさは、`bash build/podman_build.sh size` で比較できる。


#### trace

**Contracts**: Event

- `timing-trace` 機能を有効にしたビルドだけが、計測の記録を持つ。 配布物には含めない
- 記録する事象は、「ホットキーの受信から入力できる状態になるまで」「プロセスの開始から検索できる状態になるまで」「入力から候補の更新までの 1 回ごとの時間」である。 時刻（単調増加の刻み）と経過時間だけを `%LOCALAPPDATA%\Furler\timing.csv` へ追記する。 検索語とファイル名を含めない


## 配布物のツール

配布物の `tools` フォルダーに、3 つの実行ファイルを置く（要件 10.4〜10.7）。 利用者が、保存ファイルと Furler の状態を確かめ、サポートに情報を送るための道具である。 すべて、利用者のファイルを書き換えない。


### 構成

- crate `furler-tools`（ワークスペースの 4 つ目。 `furler-core` と `furler-win` に依存）に、`furler-inspect` と `furler-report` の 2 つのバイナリを置く。 コンソールのバイナリで、アイコンとマニフェストを持たない（`furler` の crate に置かない理由。 リソースを埋め込まないため）
- `furler-hooktrace.exe` は、`furler` の `hook-trace` 機能つきのビルドである。 リリースのビルドで、`furler.exe` を複製した後に、同じ出力先へ、機能つきでビルドし、`tools` に複製する
- `build/workspace_build.sh release` が、`dist/bin/tools/` に 3 つを置く。 `scripts/package_release.py` が、zip の `Furler/tools/` に入れる。 `scripts/check_release.py` は、`tools/` の 3 つを必須にし、`furler.exe` と同じ静的インポートの検査を、3 つの実行ファイルに行う


### `furler-inspect.exe`

従来の補助のツール（`furler-core` の `examples/inspect.rs`）を、`furler-tools` に移した（`examples/inspect.rs` は削除）。 マジックで種類（`FSNP`、`FHST`）を判定し、デコーダー（`index::snapshot::decode`、`history::codec::decode`）で読む。 引数がないとき、`%LOCALAPPDATA%\Furler` を走査し、`idx_*.snap` と `history.bin` を、大きさ、更新日時、種類、件数、検証の結果とともに一覧にする。 表示するパスと名前は、制御文字と幅のない文字を可視化する（既存の `render_dir`）。 保存先のファイルは、実行中の Furler が保存し直すため、読み取りだけを行い、複製しない（読み込みの間のみ、開く）。


### `furler-report.exe`

読み取りだけで、保存先を作らない（`startup::run` を使わない）。 項目は要件 10.6。 `furler-core` の既存の読み取り（設定の解析 `appconfig::read_all`、スナップショットと履歴のデコーダー、ログの診断 ID の行の形式）を使う。 OS の情報は、`furler-win` の新しいモジュール `sysinfo`（OS のビルドと表示バージョン（レジストリの読み取り）、表示倍率、透明効果、起動中の判定（単一インスタンスの名前つきミューテックスを開く））から得る。

- 出力: 標準出力。 `--out <ファイル>` で、UTF-8 のファイルに書く（コンソールの文字コードに依存しない）。 `--full` と `--no-log`（ログを含めない）、`--help`
- 秘匿（要件 10.7）: `Redactor`（`furler-tools` の純粋な型）が、出力する文字列に対して、`%USERPROFILE%` 配下のパス、`%LOCALAPPDATA%`、`%APPDATA%`、ユーザー名、コンピューター名を、`%USERPROFILE%`、`%LOCALAPPDATA%`、`%APPDATA%`、`<user>`、`<computer>` に置き換える。 長い値を先に置き換える。 2 バイトの語（2 文字の名前）は、前後が英数字、`_`、非 ASCII の文字でない位置だけを置き換える。 1 バイトの語は、置き換えない。 3 バイト以上の語は、位置を問わず置き換える。 大文字と小文字を区別せず、`\` と `/` の区切りの違いを吸収する。 ログの行にも適用する。 インデックスの項目と履歴のパスは、`--full` のとき、秘匿を適用した上で、ファイルごとに先頭の 20 件まで含める
- 異常系: ファイルがない（「なし」と書く）、読めない（権限、サイズが上限超過）、形式の誤り（検証の結果に、エラーの種類を書く。 内部のパスとスタックトレースは出さない）、設定が TOML として読めない（警告として書く）。 いずれも、終了せず、読めた分を出力する。 終了コードは 0（読み取りの失敗は、レポートの本文に書く）。 引数の誤りは 2
- 試験: `Redactor`（置き換えの順序、区切り、大文字小文字、空の値、短すぎる値を置き換えない）、レポートの整形（項目の欠落、件数、診断 ID の集計）を、OS を呼ばない形（入力を構造体で渡す）で、V1 で確認する


### `furler-hooktrace.exe`

`hook_trace.log`（`%LOCALAPPDATA%\Furler`）に、修飾キーと `hook_keys` のキーの押下と離しの時刻、判定の結果を追記する診断用のビルドである（記録する内容は `docs/verification/hook_trace_runbook.md`）。 通常の `furler.exe` と同時に動かせない（単一インスタンス）ため、README に、通常のビルドを終了してから使う手順を書く。 記録の内容に、入力した文字は含まれない。


## Data Models

### Domain Model

保存先のデータは、ファイルごとに所有者が決まっている。 本仕様が所有するのは、設定ファイル（利用者が編集する）の読み取りと、ログである。

| データ           | 保存先                  | ファイル                                | 所有者                               |
|------------------|-------------------------|-----------------------------------------|--------------------------------------|
| 設定             | `%APPDATA%\Furler`      | `config.toml`                           | 読み取りの規則は `nfr`、項目は各仕様 |
| ログ             | `%LOCALAPPDATA%\Furler` | `furler.log`、`.1`、`.2`                | `nfr`                                |
| スナップショット | `%LOCALAPPDATA%\Furler` | 名前は `index` の設計で定める           | `index`                              |
| 履歴             | `%LOCALAPPDATA%\Furler` | 名前は `history-ranking` の設計で定める | `history-ranking`                    |
| 計測の記録       | `%LOCALAPPDATA%\Furler` | `timing.csv`（`timing-trace` のとき）   | `nfr`                                |


### Logical Data Model

- 設定ファイルは、UTF-8 の TOML で、1 MiB 以下である。 キーの名前と値の型は、各仕様が定義する。 パスを指定する項目は、`%NAME%` の環境変数を含められる
- ログの 1 行は、時刻、種別（`INFO`、`WARN`、`ERROR` のいずれか）、診断の `id`、詳細からなる。 詳細に含められるのは、`Detail` の型で許す値だけである
- `.tmp` は、`<name>.tmp` の形式で、保存の途中の一時ファイルである。 完了すれば存在しない


## 性能と資源の予算

要件 3 の値は上限である。 `tech.md` の「資源の使用」に従い、目標値を満たすだけでなく、できる限り小さくする。


### 予算の配分

- 起動 → 検索できる状態（3.4）: 要件: 300 ms。 配分（設計の目標）: プロセスの開始からウィンドウの作成まで 50 ms、設定の読み込み 10 ms、スナップショットの復元 150 ms、余裕 90 ms。 根拠: PoC-10: 33〜47 ms、PoC-02: 復元 97 ms（50 万件、`ruzstd`）。
- 呼び出し → 入力できる状態（3.3）: 要件: 100 ms。 配分（設計の目標）: ウィンドウは起動時に作成して非表示にしておく。 表示時に、アイコンの取得や配置の再計算をしない。 根拠: PoC-06 の操作感の評価。
- 1 文字の入力 → 更新（3.5）: 要件: 16 ms / 50 ms。 配分（設計の目標）: 検索 10 ms（50 万件）、表示の更新 6 ms。 100 万件では、検索 40 ms、表示 10 ms。 正規表現のモードは、50 万件で 100 ms、100 万件で 200 ms 以内（要件）である。 根拠: PoC-01: p95 10.0 ms（50 万件、1 スレッド）。 100 万件の入力から表示は 17.8 ms 以下。
- 常駐メモリ（3.2）: 要件: 100 MiB。 配分（設計の目標）: 起動直後 2 MiB、設定と診断 1 MiB 以下、索引と検索の作業領域（`index`、`search` の設計で配分）。 根拠: PoC-10: 1.6 MB、PoC-01: 26.1〜168.1 MiB。
- アイドルの CPU（3.6）: 要件: 0.1% 未満。 配分（設計の目標）: 周期のタイマーを持たない。 起こされる要因は、ホットキー、変更の通知、`watcher-scanner` の存在確認（10 秒ごと、監視の対象が失われているときだけ）。 根拠: PoC-07。

- 起動時の最大の使用量は、復元の途中で、圧縮した入力と展開した結果が同時に存在するため、定常値より大きくなる。 圧縮した入力は、展開の直後に解放する（`index` の設計の制約。 要件外の目標）
- 性能の測定は、同じ機器の SSD で行う。 HDD は、測定の対象外である（PoC で未実施）


### 測定の方法

- 実行ファイルの大きさ（3.1）: 定義: 配布する版の `furler.exe` のバイト数。 手段: `tests/gui/verify_nfr.ps1`。 条件: `timing-trace` なしの `release`。
- 常駐メモリ（3.2）: 定義: 「プライベート ワーキング セット」。 タスク マネージャーの「アクティブなプライベート ワーキング セット」と同じ。 手段: `tests/gui/verify_nfr.ps1`（`Win32_PerfFormattedData_PerfProc_Process` の `WorkingSetPrivate`。 タスク マネージャーと同じ値の取得元）。 条件: ウィンドウ非表示、起動後 60 秒、50 万件。 件数は `-Entries` で指定し、50 万件以上で上限以下なら合格、50 万件以下で超えたら不合格、ほかは手作業とする。
- 表示の応答（3.3）: 定義: ホットキーの受信から、入力欄にフォーカスがある状態まで。 手段: `timing-trace` の記録。 条件: 20 回の中央値と最大。
- 起動（3.4）: 定義: プロセスの開始から、検索できる状態まで。 手段: `timing-trace` の記録。 条件: 10 回の中央値と最大。 ファイルのキャッシュが温まった状態。
- 入力の応答（3.5）: 定義: 入力から候補の更新まで。 手段: `timing-trace` の記録。 条件: 100 回以上の p95。 50 万件と 100 万件。
- アイドルの CPU（3.6）: 定義: プロセスの CPU 時間の増分 ÷ 経過時間。 手段: `tests/gui/verify_nfr.ps1`（`GetProcessTimes`）。 条件: ウィンドウ非表示、入力なし、60 秒（増分 60 ms 未満）。

測定に使う 50 万件の名前の分布は、合成データ（PoC-01 の標準）と、実際の分布（`C:\Windows` 型）の 2 種類を使う。 結果は `dist/verify/` に記録する。


## Error Handling

### Error Strategy

失敗は、処理の単位ごとに、次の 3 つに分類する。 1 つの失敗が、他の処理を止めない。

- 設定ファイルの構文エラー、1 MiB 超、UTF-8 でない、読めない: 分類: 継続。 挙動: 内蔵の既定値で起動し、警告する。 読めない場合は、既定の設定ファイルを作成しない。
- 設定の未知のキー、不正な値、未定義の環境変数: 分類: 隔離。 挙動: その項目（または定義）だけを、既定値（または無効）にして警告する。
- 保存先の作成の失敗、権限の失敗: 分類: 継続。 挙動: `ReadOnly` にして保存なしで動作する。 警告は 1 回。
- 一時的な書き込みの失敗（空き容量の不足、ロック）: 分類: 継続。 挙動: その保存だけを失敗として警告し、状態を変えない。 次の保存の機会に再度試みる。
- 履歴またはスナップショットの破損、大きさの超過: 分類: 隔離。 挙動: そのデータを使わず、警告する。 ほかのデータは使う。
- ログの書き込みの失敗: 分類: 継続。 挙動: 何もせずに続ける。
- 保存先の解決の失敗（`SHGetKnownFolderPath`）: 分類: 継続。 挙動: 保存先なしとして動作し、警告する。
- パニック（実装の不具合）: 分類: 致命。 挙動: ログに位置を追記して、終了する。
- メモリの確保の失敗: 分類: 致命。 挙動: 標準の動作（異常終了）。 外部の入力が宣言する大きさでは確保しない（上限の検査を先に行う）。

一時的な失敗（ファイルのロックなど）の再試行は、行わない。 保存は、次の機会（終了時、保存コマンド）に再度実行されるため、再試行の層を持たない。


### Error Categories and Responses

- 利用者へ見せる情報: `Diag` の定型文（英語）と、`Detail` の許可された値だけ。 パス、スタックトレース、OS のメッセージを含めない。 詳細は、ログの `id` と `Detail` で追う
- 破壊的な操作: 保存の置き換えは、`rename` の前に一時ファイルへの書き込みと `sync_all` が成功した場合だけ行う。 失敗した場合は、一時ファイルを残さず（削除を試み）、置き換え前の内容を保つ。 ログの退避は、`.2` の削除に失敗しても、続けて `.1` の名前変更を試みる。 失敗した場合は、現在のファイルへ追記を続ける（上限の超過を許す）
- 外部入力の上限: 設定 1 MiB、ストアの読み込みは呼び出し側が指定、展開後のパス 32,767 符号単位。 いずれも、読み込みまたは展開の前に検査する


### Monitoring

ログが唯一の記録である。 通知、警告、エラーだけを記録し（通常の動作は記録しない）、下限は `[log] level` で指定する。 テレメトリ、外部への送信、検索の内容の記録は行わない。


## Testing Strategy

検証の区分は、`requirements.md` の値に従う。 試験の関数名かコメントに、要件の ID（例: `nfr/5.7`）を含める。


### Unit Tests（V1、`furler-core`）

- T-text（1.6、7.1）: 孤立した上位・下位のサロゲート、末尾の上位サロゲート、サロゲート ペア、空、32,767 符号単位の入力、NUL を含む入力。 パニックしないこと、`lossless` の値、ペアが 1 文字になること
- T-env（5.8、5.9）: `%USERPROFILE%`、複数、`%` が 1 つだけ、`%%`、未定義、展開後の長さの超過、展開結果に `%` を含む場合に再展開しないこと
- T-config（5.1、5.2、5.4〜5.7、7.2）: 空、正常、構文エラー（行番号）、UTF-8 でない、BOM つき、ちょうど 1 MiB と 1 MiB + 1 バイト、深い入れ子（10 万段）、未知のキー、型の誤り、範囲外、巨大な整数、既定のファイルを読んだ結果が内蔵の既定値と一致し診断が 0 件
- T-store（4.6、4.7、7.2）: 置き換えの途中の中断（一時ファイルだけが残る状態）で、元の内容が読めること。 `ReadOnly` への遷移と警告が 1 回であること。 上限を超えるファイル、存在しないファイル、`name` に区切り文字を含む場合の拒否。 切り詰められた内容、空の内容（各仕様の検証の試験は各仕様が持つ）
- T-log（6.1、6.2）: 1 行の形式、上限での退避、世代が 2 に収まること、`.1` が存在しない場合、書き込めない場合に続行すること。 時刻は注入する
- T-diag（1.5、6.4）: すべての `Detail` の整形が 1 行で、制御文字を含まないこと。 `SafeText` が 64 文字に切り詰められること


### Integration Tests

- 起動の順序（`furler` の結合）: 保存先が書き込めない場合に、設定の読み込みと警告までが実行されること（V1。 `Storage` を一時フォルダーの読み取り専用で作る）
- `cargo test --workspace` が Linux で通ること（9.2）


### 実機の確認（V2）

利用者が、`tests/gui/verify_nfr.ps1` と `timing-trace` の版で実施し、`dist/verify/` に記録する。

- DLL の探索先（1.7）: Process Monitor で、起動、検索、アイコン表示、実行、終了の間に、`Furler.exe` が読み込む DLL のパスが `C:\Windows\System32`（と WinSxS）に限られること。 実行ファイルのフォルダーに `version.dll` などの名前の（無害な）DLL を置いて起動し、読み込まれないこと
- 標準ユーザの起動（1.1〜1.3）と、保存先の作成（4.1〜4.3）、保存先を書き込み不可にした状態の警告（4.4、6.5）、既定の設定ファイルの作成（5.3）
- 英語の表示（1.5）、260 文字を超えるパスの索引と実行（7.3）、zip を展開した場所からの起動（10.1）
- 保存先を除くファイル作成の有無（4.5）: 起動、検索、実行、終了の前後で、`%APPDATA%\Furler`、`%LOCALAPPDATA%\Furler`、実行ファイルのフォルダーの一覧を比較する。 レジストリは、`check_win_api.py` の静的な検査（書き込みの API を使わない）と併用する
- 性能（2.1、2.2、3.1〜3.7）: 「測定の方法」の表のとおり


### 文書とコードの照合（V3、Claude）

- 5.10: 設定ファイルへの書き込みが、`create_new` の 1 か所だけであること
- 6.3、6.4: `SafeText::from_config` の呼び出し箇所が、設定ファイル由来の文字列だけであること。 `Detail` に文字列を直接受ける変形がないこと
- 8.1: 要件 8 の分担先 4 仕様（`ui`、`actions`、`path-rules`、`search`）に、対応する受け入れ基準が存在すること
- 9.1: `cargo check --workspace --target aarch64-pc-windows-msvc`
- 9.3、9.6: `scripts/check_licenses.py`（許可リスト、`THIRD_PARTY_LICENSES.txt` の生成と配布物への同梱。 「ビルドの道具が組み込むランタイム」の節）
- 9.4: `build/podman_build.sh audit`（Podman の環境で `cargo-deny` を実行する。 利用者が実行する）
- 9.5: 参照専用のディレクトリが配布物とソースの管理の対象でないこと。 第三者の文章、アイコン、コードを、許諾の条件に反して含まないこと
- 10.2: `scripts/check_win_api.py` が、自動起動の API（`Run` キー、`schtasks`、スタートアップ フォルダーへの書き込み）の使用を検出しないこと
- 10.3: `scripts/check_release.py` が、`README.md`（英語の語で照合）と `README_ja.md`（日本語の語で照合）のそれぞれに、必要な 3 項目（スタートアップへの登録の手順、署名なしの警告の対処、NTFS 以外の保証なし）が存在することを確認する


### ビルドの道具が組み込むランタイム

実行ファイルには、`cargo metadata` の依存のほかに、ビルドの道具の部品が静的にリンクされる。 `check_licenses.py --notices` は、`build/licenses/` の原文を、依存の表示の後に連結する。

| 部品                                             | ライセンス                       | 原文                            |
|--------------------------------------------------|----------------------------------|---------------------------------|
| Rust の標準ライブラリ                            | MIT を選ぶ                       | `rust-LICENSE-MIT.txt`          |
| 標準ライブラリの Unicode の表                    | Unicode-3.0                      | `unicode-3.0.txt`               |
| `addr2line`、`gimli`、`object`、`rustc-demangle` | MIT を選ぶ                       | `<名前>-LICENSE-MIT.txt`        |
| compiler-builtins                                | MIT と Apache-2.0（LLVM の例外） | `compiler-builtins-LICENSE.txt` |
| mingw-w64 のランタイム                           | 複数                             | `mingw-w64-runtime.txt`         |

libgcc と libgcc_eh は、GPL 3 に GCC Runtime Library Exception が付く。 例外により、結合した実行ファイルを MIT で配布できる。 例外は表示を条件にしないため、原文を連結しない。
Unicode-3.0、ZPL-2.1、GPL と例外は、要件 9.3 の許可の一覧の外である。 要件 9.3 により、本節の部品（上の表の部品と、libgcc、libgcc_eh）に限って認める。

原文は、調べた版（Rust 1.99.1、mingw-w64 12.0.0）のものである。 `--notices` は、`build/Containerfile` の Rust の版と、ビルドのコンテナの `mingw-w64-x86-64-dev` の版が異なる場合、または版を読めない場合に、失敗する。 版を変えるときは、組み込まれる部品と原文を調べ直す。
`--notices` は、始めに前回の出力を消す。 失敗した場合に、古い表示が配布物に使われないようにするためである。


## Security Considerations

- 設定、スナップショット、履歴は、改ざんされ得る入力として扱う。 大きさを先に検査し、パニックを起こさない（要件 7.2）
- ログに、検索語、ファイル名、履歴の内容を書かない。 型で、書ける内容を閉じる（要件 6.3）。 ログは、利用者のプロファイルの中にあり、他の利用者から読めないことは、OS の権限に任せる
- 禁止する API を `check_win_api.py` で検出する: `*A` 形式の関数（ANSI の変換による文字化けと、名前の欠落を避ける）、レジストリの書き込み、自動起動の登録
- DLL の読み込みの探索先を System32 に限る（要件 1.7）。 現在のフォルダーや `PATH` に置かれた DLL を、読み込まない
- 配布する実行ファイルは、署名しない（利用者の決定）。 README に、警告と対処を書く


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- `SHGetKnownFolderPath` の実際の戻り値（`%APPDATA%` のリダイレクトを含む）: 実装時に確認する
- `toml` の再帰の上限: 深い入れ子の試験で確認する
- 原子的な置き換えの動作: NTFS で確認済み（PoC-02）。 FAT32、exFAT、ReFS は保証しない（要件 10.3）
- 常駐メモリ（`nfr/3.2`）の実測。 `C:\Windows` 型の 50 万件で 100 MiB を超える場合は、README に「名前が極端に長い対象は、保証の対象外」と書き、要件 3.2 の測定条件に追記する。 追記は、利用者の承認を得て行う
- HDD での起動時間: 未測定。 測定の対象外とする
- 低優先度のスレッド（`THREAD_MODE_BACKGROUND_BEGIN`）での走査の所要時間: 他のディスクの負荷があるときに、PoC の値（22 万ファイルで 6.4 秒、2 回目）より遅くなる可能性がある。 `watcher-scanner` の実装後に測定する


## Supporting References

- `docs/specs/nfr/research.md`: 調査の記録と、設計判断の代替案
- `docs/repository_layout.md`: crate の構成
