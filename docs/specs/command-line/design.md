# Design Document

## Overview

`furler.exe` に起動のオプションを追加する。 引数の解析と保存先の決定は `furler-core` の純粋な関数にし、Win32 層は、環境変数、現在のフォルダー、ドライブの種類、既定のフォルダーを渡す。 多重起動の判定は、データ フォルダーごとにする。


### Goals

- 要件 1〜7 を満たす
- オプションを指定しない起動の挙動（保存先、ミューテックスの名前、ウィンドウのクラス名）を変えない


### Non-Goals

- 起動中の Furler への、終了以外の指示
- 保存先の間の移行


## Boundary Commitments

### This Spec Owns

- 起動のオプションの解析、保存先の決定、指定の誤りの表示
- 多重起動の単位と、`--quit`
- 通知領域のツールチップの名前


### Out of Boundary

- 設定ファイルの内容の解釈（`config-redesign`、各仕様）
- ログの下限の適用（`nfr` の `LogWriter::set_level`）


### Allowed Dependencies

- 追加のクレートはない。 `windows-sys` の既存の機能と、`std::path::absolute`（Rust 1.79 以降。 Windows では `GetFullPathNameW` と同じで、ファイル システムを参照しない [^1] ）を使う


### Revalidation Triggers

- `StorageLayout` の変更は、`furler-report` と `furler-inspect` に影響する
- ウィンドウのクラス名の変更は、`tests/gui/` の共通の処理に影響する


## Architecture

### 起動の順序

```mermaid
flowchart TD
    A[DLL の探索先の制限] --> B[引数の解析]
    B -->|誤り| E[ダイアログ、終了コード 2]
    B -->|help、version| H[ダイアログ、終了コード 0]
    B --> C[保存先の決定と指定先の検査]
    C -->|誤り| E
    C -->|quit| Q[対象のインスタンスに終了を指示]
    C --> D[インスタンスの名前の決定]
    D --> M{同じ名前のインスタンスがある}
    M -->|ある| S[表示を要求して終了]
    M -->|ない| R[startup と画面の起動]
```

誤りの検査は、フォルダーの作成より前に、すべて終える（要件 4.3）。


## File Structure Plan

### New Files

| ファイル                               | 責務                                                       |
|----------------------------------------|------------------------------------------------------------|
| `crates/furler-core/src/common/cli.rs` | 引数の解析、保存先の決定、ヘルプの文言、インスタンスの名前 |
| `crates/furler-win/src/cli.rs`         | 環境の取得、ダイアログ、`--quit`                           |
| `tests/gui/verify_command_line.ps1`    | 実機の確認                                                 |
| `tests/gui/expected/command_line.txt`  | 実機の確認の項目の一覧                                     |


### Modified Files

- `common/store.rs`: `StorageLayout` に `config_file: Option<PathBuf>` を足す。 `config_path()` と `read_config()` を足す
- `common/startup.rs`、`config_read.rs`、`default_config.rs`: 設定ファイルの読み込みと作成を、上の操作にする。 `startup::run` は、ログの下限の指定を受け取る
- `appconfig.rs`: `apply_overrides`
- `index/snapshot_mgr.rs`: `fnv1a64` を `common` に移して共用する
- `furler/src/main.rs`: 起動の順序
- `furler-win/src/ui/{instance,window,app,tray,effects}.rs`: 名前の接尾辞、終了の要求、ツールチップ、再読み込みでの上書き
- `furler-tools/src/{report.rs,inspect.rs,bin/*}`: 保存先のオプションと置き換え
- `README.md`、`README_ja.md`、`CHANGELOG.md`、`CHANGELOG_ja.md`


## Requirements Traceability

| 要件     | 要素                                                                      |
|----------|---------------------------------------------------------------------------|
| 1.1      | `StorageLayout::config_file`、`config_path()`、通知領域の設定を開く項目   |
| 1.2〜1.6 | `cli::resolve_locations`                                                  |
| 1.7      | 標準の引数の分割（`std::env::args_os`）                                   |
| 1.8、1.9 | `Storage::ensure_dirs`、`create_if_missing`                               |
| 1.10     | `apply_overrides`                                                         |
| 1.11     | `cli::resolve_locations`（ドライブの形式と種類の検査）                    |
| 2.1、2.2 | `cli::parse_args`、`startup::run`、`apply_overrides`                      |
| 3.1〜3.3 | `cli::instance_suffix`、`instance::acquire`                               |
| 3.4      | `cli::tray_tip`、`tray.rs`                                                |
| 4.1〜4.3 | `cli::parse_args`、`resolve_locations`、`furler-win` の `cli::show_error` |
| 5.1、5.2 | `cli::help_text`、ダイアログ                                              |
| 5.3〜5.5 | `furler-win` の `cli::quit`、ウィンドウ プロシージャの終了の要求          |
| 6.1〜6.4 | `furler-tools`、`resolve_locations` の共用、`redact` の規則の追加         |
| 7.1、7.2 | README、CHANGELOG                                                         |


## Components and Interfaces

### furler-core

#### 引数の解析

```rust
pub enum Command { Run, Help, Version, Quit }

pub struct Options {
    pub command: Command,
    pub config: Option<String>,
    pub profile_dir: Option<String>,
    pub data_dir: Option<String>,
    pub log_level: Option<Severity>,
}

pub fn parse_args(args: &[OsString]) -> Result<Options, UsageError>;
```

- 値は、次の引数である。 次の引数がないか、`--` で始まる場合は、値の欠落にする
- オプションでない引数は、未知のオプションと同じ誤りにする。 ファイルを `furler.exe` にドラッグして起動した場合も、誤りになる
- Unicode に変換できない引数は、誤りにする
- `Help`、`Version`、`Quit` を複数指定した場合は、この順で優先する。 `Help` と `Version` は、保存先を決めない


#### 保存先の決定

```rust
pub struct Env<'a> {
    pub lookup: &'a dyn Fn(&str) -> Option<String>,
    pub absolute: &'a dyn Fn(&str) -> Option<String>,
    pub is_remote_drive: &'a dyn Fn(&str) -> bool,
}

pub struct Locations {
    pub layout: StorageLayout,
    pub profile_dir: Option<PathBuf>, // 診断の出力の置き換え
    pub custom_name: Option<String>, // --profile-dir、なければ --data-dir のフォルダー名
}

pub fn resolve_locations(
    opts: &Options,
    default: Option<&StorageLayout>,
    env: &Env<'_>,
) -> Result<Locations, UsageError>;
```

- 順序は、`%NAME%` の展開（`env_expand`）、`"` の検査、絶対パス化、ドライブ文字の形式の検査、ドライブの種類の検査である。 `\\?\` と `\\server` で始まる結果は、誤りにする
- 既定のフォルダーを得られない場合でも、必要な場所がすべて指定されていれば、起動を続ける
- `--config` のファイルの存在は、呼び出し側が確かめる（要件 4.2）


#### インスタンスの名前とツールチップ

- `instance_suffix(data, default) -> Option<String>`: 2 つの正規化したパス（末尾の `\` を除き、小文字にする）が等しければ `None`、違えば、16 進 16 桁の FNV-1a を返す
- `tray_tip(name) -> String`: `Furler`、または `Furler - <name>`。 UTF-16 で 127 単位以下に切り詰める


### furler-win

#### 多重起動

- 既定のデータ フォルダーでは、ミューテックス `Local\Furler.SingleInstance` とクラス名 `FurlerMainWindow` を変えない。 0.2.1 以前の Furler とも、互いに検出できる
- それ以外は、両方の名前の末尾に `.<接尾辞>` を付ける。 ミューテックスの名前の長さは、パスの長さに依存しない
- 正規化したパスは、存在する最も深い祖先を `std::fs::canonicalize` で変換し、残りの要素をつないだものにする（`cli::canonical_path`）。 フォルダーを作らずに求まる。 ジャンクションと 8.3 形式の名前は、同じフォルダーになる。 どの祖先も変換できない場合は、絶対パスの文字列にする
- 正規化の結果がネットワーク上になる場合は、指定の誤りにする（作成の前に分かる）


#### 終了の指示

1. 接尾辞を付けたクラス名でウィンドウを探す。 なければ、ミューテックスがない場合は終了コード 0、ある場合（起動の途中、権限の高いプロセス）は 1 で終了する
2. ウィンドウのプロセスを `SYNCHRONIZE` の権限で開き、登録したメッセージ `Furler.Quit` を投稿する
3. 10 秒以内にプロセスが終了すれば 0、そうでなければ 1 で終了する

受け取った側は、通知領域のメニューの終了と同じ処理を実行する。 データ フォルダーが存在しない場合も、名前は同じ方法で決まり、何も作成しない。 0.2.1 以前の Furler は、この要求を処理しないため、1 になる。


#### 上書きの適用

`apply_overrides` は、設定の読み取りの直後に、起動と再読み込みの両方で呼ぶ。 `--log-level` は `log_level` を置き換え、`--data-dir` は `ui.icon_cache_dir` を消す。


## Error Handling

### 異常系

| 状況                                              | 挙動                                                       |
|---------------------------------------------------|------------------------------------------------------------|
| 指定の誤り                                        | 英語の文と一覧のダイアログ。 終了コード 2。 何も作成しない |
| データ フォルダーを作成できない（同名のファイル） | `nfr` の要件 4.4 のとおり、警告して、保存なしで動く        |
| `--config` のファイルを読めない、構文の誤り       | 既定の設定ファイルと同じ扱い                               |
| 再読み込みの時点で `--config` のファイルがない    | 既定の設定ファイルがない場合と同じ扱い                     |
| 同時に起動した 2 つのプロセス                     | ミューテックスで 1 つになる（現在と同じ）                  |
| 2 つのインスタンスの呼び出しキーが同じ            | 後の登録が失敗し、警告する（現在の規則）                   |
| `--quit` の対象が応答しない、権限が高い           | 終了コード 1                                               |

`--config` を指定した場合、そのファイルのフォルダーには、作成も削除もしない（一時ファイルの掃除もしない）。


## Testing Strategy

### Unit Tests（V1）

- `parse_args`: 各オプション、欠落、空、重複、未知、位置引数、`--log-level` の大文字と小文字
- `resolve_locations`: 優先の順、相対パス、環境変数（未定義を含む）、`"`、UNC、ネットワーク ドライブ、既定のフォルダーがない場合
- `instance_suffix`、`tray_tip`: 大文字と小文字、末尾の区切り、長い名前
- `Storage`: `config_file` がある場合の読み込み、作成と掃除をしないこと
- `apply_overrides`、`startup::run` の下限
- `furler-tools`: 引数の解析と、パスの置き換え


### 変異テスト

`common/cli.rs`、`common/store.rs`、`appconfig.rs` を対象にし、生存を 0 にする。


### 実機の確認（V2。 `tests/gui/verify_command_line.ps1`）

`%TEMP%` の下のプロファイルを使い、利用者の設定ファイルを変えない。 判定は `checks.csv` に残す。

- 保存先のファイル、ログの内容、プロセスの数、終了コード、ウィンドウのクラス名で判定する
- 指定の誤り、ヘルプ、版のダイアログは、ウィンドウの存在を確かめて閉じる
- 要件 5.5 は、対象のプロセスを一時停止して作る（方式は未確認。 作れなければ `MANUAL`）
- 要件 3.4 のツールチップは `MANUAL`
- 要件 1.5 の既定の保存先は、既存の確認のスクリプトが通ることで確かめる


## 参考文献

[^1]: The Rust Project、"std::path::absolute"、https://doc.rust-lang.org/stable/std/path/fn.absolute.html （アクセス日 2026-12-23）
