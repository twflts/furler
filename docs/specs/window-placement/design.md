# Design Document

## Overview

本機能は、Furler のウィンドウを表示するモニター、ウィンドウの大きさ、位置を、設定ファイルの `[ui.window.placement]` で指定できるようにする。 すべて省略した場合の表示は、現在と同じである。 あわせて、`monitor` に指定する番号を確かめるため、`furler-inspect --monitors` を足す。

利用者は、Furler を使う人である。 設定の読み込みと、画素への換算は、OS に依存しない純粋な計算として `furler-core` に置く（V1 で確かめる）。 Win32 の呼び出し（モニターの列挙、カーソルの位置、ウィンドウの配置）は、`furler-win` に置く。

既存の配置の入口は、`window.rs` の `plan_placement` の 1 つである（表示の開始、設定の再読み込み、DPI の変更が通る）。 本設計は、この関数が、設定の値から、モニター、幅、一覧の行数、位置を求めるように変える。 候補の行数は、設定（`settings.ui.rows`）と、実行中の値（実効の行数）を分け、`height` を画素または割合で指定したときだけ、実効の行数を換算した値にする。


### Goals

- 要件 1〜8 を満たす
- 設定を省略したとき、モニター、幅、高さ、位置が、現在の計算と一致する（回帰の試験で確かめる）
- 新しい依存を足さない


### Non-Goals

- ドラッグによる大きさの変更、大きさの保存、モニターごとの大きさの指定、`primary` の語
- `classic` の文字の大きさの既定の変更
- `furler-inspect.exe` へのマニフェストの追加（DPI 対応を実行時に指定する。 効かない場合の対処は、リスクの節）


## Boundary Commitments

### This Spec Owns

- 設定 `[ui.window.placement]`（`monitor`、`width`、`height`、`left`、`top`）の読み込み、範囲、既定値
- 設定の値から、モニターの選択、幅、一覧の行数、位置を求める計算
- 番号 `n` の定義（表示デバイスの名前 `\\.\DISPLAYn` の `n`）と、`furler-inspect --monitors` の出力
- 診断 `ui.monitor_unavailable`
- 実効の行数（`rows_shown`）。 一覧の描画、一覧のモデル、配置が、設定でなく、この値を読む


### Out of Boundary

- 位置の保存の形式と、保存の判断（`winpos.rs`、`ui` の要件 10）。 本設計は、保存した位置があるときの優先順位だけを定める
- 一覧の行の高さ、余白、フォントの決め方（`ui` の要件 8、9、11）。 本設計は、その結果（`Metrics`）を読むだけである
- 設定の再読み込みの仕組み（`effects.rs`）。 本設計は、再読み込みが通る `apply_reloaded_look` と `plan_placement` を使う
- `[ui.list] rows` の意味と範囲（`config-redesign` の要件 4）


### Allowed Dependencies

- `furler-core` の `common::config_read`（`Section`）、`common::diag`、`ui::layout`（`Rect`、`Placement`、`Metrics`、`compute_layout`、`window_width`）、`ui::settings`（`ROWS_MIN`、`ROWS_MAX`）
- `furler-win` の `ui::placement`（`monitor_data`）、`windows-sys` の既存の機能。 新しい機能の追加はしない
- `furler-core` は、OS に依存せず、`unsafe` を使わない。 `furler-tools` は、`furler-win` を介して Win32 を使う


### Revalidation Triggers

- `Layout` または `Metrics` の高さの計算が変わる（`rows_for_height` の「一覧以外の高さ」の求め方に影響する）
- `UiSettings.rows` の範囲が変わる（`rows_for_height` の上限と下限）
- `winpos.rs` の保存の形式、または優先順位が変わる
- 番号の定義（表示デバイスの名前の番号）を変える（`monitor`、`furler-inspect --monitors`、README の 3 か所）


## Architecture

### Existing Architecture Analysis

- 配置は、`plan_placement(hwnd, how)` が、モニターの作業領域と DPI を得て、寸法（`rebuild_resources`）と配置（`compute_layout`）を求め、位置を決める。 `how` は、`Fresh`（表示の開始）、`KeepClamped`（表示中の再読み込み）、`KeepExact`（移動中の DPI の変更）
- 設定は、`ConfigDoc` と `Section` で読む。 読んだキーを記録し、読まれなかったキーを未知のキーとして警告する。 型と範囲の誤りは、`Section::invalid` が警告する
- 診断は、`UiDiag` の列挙が定義し、`effects::report_diags` が、ログと状態の行に出す


### Architecture Pattern & Boundary Map

```mermaid
flowchart LR
    subgraph core[furler-core 純粋な計算]
        G[geometry.rs 設定の型 読み込み 換算 選択]
        M[monitors.rs MonitorInfo 番号 整形]
        L[layout.rs Metrics compute_layout]
        S[settings.rs WindowSettings]
    end
    subgraph win[furler-win Win32]
        E[monitors.rs 列挙 カーソル DPI 対応]
        P[ui/placement.rs monitor_data]
        W[ui/window.rs plan_placement]
    end
    subgraph tools[furler-tools]
        I[inspect.rs --monitors]
        R[report.rs 設定の報告]
    end
    S --> G
    W --> G
    W --> E
    W --> P
    W --> L
    E --> M
    I --> E
    I --> M
    R --> S
```

- 選んだ方式: 計算を `furler-core` の純粋な関数にし、`furler-win` が、OS の情報（モニターの一覧、カーソル）を渡して、結果を適用する。 既存の分担（`layout.rs`、`winpos.rs`）に合わせた
- 保つ既存の方式: `plan_placement` が配置の入口であること。 作業領域への補正（`clamp_to_work`）。 保存した位置の扱い（`to_placement`）
- 新しい部品の理由: `geometry.rs` は、設定の型と換算を 1 か所にし、V1 で網羅するため。 `monitors.rs` は、番号の定義を、`monitor` と `--monitors` が共有するため


### Technology Stack

- CLI / 設定: 選択: Rust、`toml`（既存）。 役割: 設定の読み込み。 備考: 追加の依存なし
- Win32: 選択: `windows-sys` 0.61.2（既存の機能）。 役割: モニターの列挙、カーソル、DPI。 備考: 追加の機能なし
- 配布: 選択: `scripts/check_release.py dlls`。 役割: `furler-inspect.exe` の静的インポートの検査。 備考: `user32`、`gdi32`、`shcore` が許可の一覧にあることを確かめる


## File Structure Plan

### New Files

- `crates/furler-core/src/ui/geometry.rs` — 設定の型（`Extent`、`Offset`、`MonitorChoice`、`PlacementSettings`）、範囲の定数、`read_placement`、`resolve_width`、`rows_for_height`、`resolve_position`、`choose_monitor`
- `crates/furler-core/src/ui/monitors.rs` — `MonitorInfo`、`display_number`、`sort_for_listing`、`format_listing`（`--monitors` の出力）
- `crates/furler-win/src/monitors.rs` — モニターの列挙（`enumerate`）、カーソルのあるモニター（`monitor_at_cursor`）、DPI 対応の指定（`enable_per_monitor_dpi_awareness`）。 `cfg(windows)`
- `tests/gui/verify_window_placement.ps1`、`tests/gui/configs/window_placement_*.toml`、`tests/gui/expected/window_placement.txt` — 実機の確認（V2）


### Modified Files

- `crates/furler-core/src/ui/mod.rs` — 2 つの新しいモジュールの宣言
- `crates/furler-core/src/common/config_read.rs` — `Section::get_parsed`（呼び出し側の解釈で読む項目。 範囲外と型の誤りを警告する）
- `crates/furler-core/src/ui/settings.rs` — `WindowSettings.placement` の追加と読み込み（`read_window` から `read_placement` を呼ぶ）、`UiDiag::MonitorUnavailable`
- `crates/furler-core/src/ui/layout.rs` — `place_window` を削除し（`resolve_position` に置き換える）、`window_width` は `Auto` の幅として残す
- `crates/furler-win/src/lib.rs` — `monitors` モジュールの宣言
- `crates/furler-win/src/ui/placement.rs` — 選択したモニターの `MonitorData` を返す関数（`monitor_for_show`）
- `crates/furler-win/src/ui/window.rs` — `plan_placement` が、設定の値で、モニター、幅、実効の行数、位置を求める。 `apply_reloaded_look` が、警告の抑止のフラグを戻す
- `crates/furler-win/src/ui/app.rs` — `rows_shown`、`monitor_warned` の追加。 `compute_layout` と一覧のモデルの作成が `rows_shown` を使う
- `crates/furler-win/src/ui/paint.rs`、`crates/furler-win/src/ui/effects.rs` — 行数を `rows_shown` から読む
- `crates/furler-tools/src/inspect.rs`、`crates/furler-tools/src/bin/furler_inspect.rs` — `--monitors`
- `crates/furler-tools/src/report.rs` — 設定の報告に 5 項目を足す
- `crates/furler-core/res/default_config.toml`、`README.md`、`README_ja.md`、`CHANGELOG.md`、`CHANGELOG_ja.md` — 文書
- `tests/scripts/test_check_gui_evidence.py` — 新しい期待の一覧に対応する試験


## System Flows

表示の開始（`Place::Fresh`）での、モニター、大きさ、位置の求め方を示す。

```mermaid
flowchart TD
    A[show_window] --> B[plan_placement Fresh]
    B --> C{monitor の指定}
    C -->|active| D[前面のウィンドウのモニター]
    C -->|cursor または 番号| E[モニターを列挙]
    E -->|列挙に失敗| D
    E --> F[choose_monitor]
    F -->|番号に該当なし| G[警告を 1 回 出して active]
    F --> H[選んだモニターの作業領域と DPI]
    D --> H
    G --> H
    H --> I[rebuild_resources 寸法]
    I --> J[resolve_width 幅]
    J --> K[rows_for_height 実効の行数]
    K --> L[compute_layout]
    L --> M{保存した位置あり かつ remember_position}
    M -->|あり| N[to_placement]
    M -->|なし| O[resolve_position left top]
    N --> P[SetWindowPos]
    O --> P
```

- 設定の再読み込み（`KeepClamped`）と DPI の変更（`KeepExact`）は、モニターを選び直さず、現在のウィンドウのモニターを使う。 大きさだけを、同じ手順（`resolve_width` 以降）で求め直す（要件 6.1、6.3）
- `monitor` が `active` のとき、モニターの列挙をしない（現在の処理と同じ。 表示までの時間に影響しない）


## Requirements Traceability

- 1.1, 1.2, 1.3, 1.4: 概要: 項目、値の形式、語の大小。 部品: `geometry.rs`。 インタフェース: `read_placement`、`Section::get_parsed`
- 1.5, 1.7: 概要: 既定値、省略時は現在と同じ。 部品: `geometry.rs`。 インタフェース: `PlacementSettings::default`、回帰の試験
- 1.6: 概要: 画素は DPI 倍、割合は作業領域。 部品: `geometry.rs`。 インタフェース: `resolve_width`、`rows_for_height`、`resolve_position`
- 2.1, 2.2: 概要: 不正な値は項目だけ既定、範囲。 部品: `geometry.rs`、`config_read.rs`。 インタフェース: `read_placement`、範囲の定数
- 2.3: 概要: 未知のキーの警告。 部品: `config_read.rs`（既存の機構）。 インタフェース: `ConfigDoc::report_unknown`
- 2.4: 概要: 作業領域に収める。 部品: `geometry.rs`。 インタフェース: `resolve_width`、`resolve_position`
- 3.1, 3.5: 概要: active、選んだモニターの作業領域と DPI。 部品: `placement.rs`（win）、`window.rs`。 インタフェース: `monitor_for_show`
- 3.2: 概要: cursor、取得できなければ active。 部品: `geometry.rs`、`monitors.rs`（win）。 インタフェース: `choose_monitor`、`monitor_at_cursor`
- 3.3, 3.4: 概要: 番号、該当なしは active と警告。 部品: `geometry.rs`、`monitors.rs`（core、win）、`app.rs`。 インタフェース: `choose_monitor`、`display_number`、`UiDiag::MonitorUnavailable`、`monitor_warned`
- 3.6: 概要: 表示のたびに構成を取得。 部品: `monitors.rs`（win）。 インタフェース: `enumerate`（表示のたびに呼ぶ）
- 3.7: 概要: 表示中の再呼び出し。 部品: `window.rs`（既存の `show_window` の早期の戻り）。 インタフェース: 変更なし
- 4.1, 4.2: 概要: 幅。 部品: `geometry.rs`。 インタフェース: `resolve_width`
- 4.3, 4.4, 4.5: 概要: 高さと行数。 部品: `geometry.rs`、`app.rs`、`paint.rs`、`effects.rs`。 インタフェース: `rows_for_height`、`rows_shown`
- 4.6: 概要: 作業領域に収める。 部品: `geometry.rs`、`winpos.rs`（既存）。 インタフェース: `resolve_width`、`clamp_to_work`
- 4.7, 4.8: 概要: タイトルバー、状態の行の一時の表示。 部品: `placement.rs`（既存の `outer_size`）、`compute_layout`（既存）。 インタフェース: 変更なし
- 5.1, 5.2, 5.3: 概要: 位置。 部品: `geometry.rs`。 インタフェース: `resolve_position`
- 5.4: 概要: はみ出しの補正。 部品: `geometry.rs`。 インタフェース: `resolve_position`（`clamp_to_work` と同じ規則）
- 5.5, 5.6, 5.7: 概要: 保存した位置との優先順位。 部品: `window.rs`。 インタフェース: `plan_placement` の分岐（上の流れ）
- 6.1, 6.2, 6.3: 概要: 再読み込み、DPI の変更。 部品: `window.rs`。 インタフェース: `apply_reloaded_look`、`plan_placement`
- 6.4: 概要: 既存の項目の意味を変えない。 部品: `settings.rs`。 インタフェース: 差分の確認（V3）
- 7.1, 7.4: 概要: 文書。 部品: `default_config.toml`、README、CHANGELOG。 インタフェース: —
- 7.2: 概要: README の例が警告なし。 部品: `appconfig.rs` の既存の試験。 インタフェース: README の TOML の例
- 7.3: 概要: 設定の報告。 部品: `report.rs`。 インタフェース: 5 項目
- 8.1, 8.2: 概要: 一覧の出力、番号の一致。 部品: `monitors.rs`（core、win）、`inspect.rs`。 インタフェース: `format_listing`、`enumerate`
- 8.3, 8.4, 8.5: 概要: 失敗、排他、識別子を含めない。 部品: `inspect.rs`、`monitors.rs`（core）。 インタフェース: 終了コード 1 と 2、`MonitorInfo` に識別子を持たない


## Components and Interfaces

- `geometry.rs`（core）: 層: 設定・計算。 目的: 設定の型、読み込み、換算、モニターの選択。 対応する要件: 1、2、3.2〜3.4、4、5。 依存: `config_read`（P0）、`layout`（P0）。 契約: Service
- `monitors.rs`（core）: 層: 計算・表示。 目的: 番号の解釈と、一覧の整形。 対応する要件: 3.3、8。 依存: なし。 契約: Service
- `monitors.rs`（win）: 層: Win32。 目的: モニターの列挙、カーソル、DPI 対応。 対応する要件: 3.2、3.3、3.6、8。 依存: `windows-sys`（P0）。 契約: Service
- `plan_placement`（win）: 層: Win32。 目的: 設定の値で配置を求めて適用する。 対応する要件: 3、4、5、6。 依存: 上の 3 つ（P0）、`winpos`（P0）。 契約: State
- `inspect.rs`（tools）: 層: CLI。 目的: `--monitors`。 対応する要件: 8。 依存: `monitors.rs`（core、win）（P0）。 契約: CLI


### furler-core

#### `geometry.rs`

| Field        | Detail                                                        |
|--------------|---------------------------------------------------------------|
| Intent       | 設定の値を、画素の寸法と位置に換算する。 純粋な関数だけを持つ |
| Requirements | 1、2、3.2〜3.4、4.1〜4.6、5.1〜5.4                            |

**Responsibilities & Constraints**
- OS に依存せず、`unsafe` を使わない。 画素の計算は、`i64` で行い、結果を `i32` に収める（乗算のあふれを避ける）
- 範囲の定数（下の表）を、読み込みと README の検査の正本とする

**Contracts**: Service [x]


##### Service Interface

```rust
/// 幅と高さの指定（96 DPI の画素、または作業領域に対する割合）。
pub enum Extent { Auto, Px(i32), Percent(u8) }
/// 左端と上端の指定。
pub enum Offset { Center, Px(i32), Percent(u8) }
/// 表示するモニターの指定。
pub enum MonitorChoice { Active, Cursor, Number(u32) }

pub struct PlacementSettings {
    pub monitor: MonitorChoice, pub width: Extent, pub height: Extent,
    pub left: Offset, pub top: Offset,
}
// Default: Active, Auto, Auto, Center, Percent(20)

pub fn read_placement(parent: &Section<'_>, bag: &mut DiagBag) -> PlacementSettings;
pub fn resolve_width(spec: Extent, work_width: i32, dpi: u32) -> i32;
/// `fixed_height` は、一覧の行数 0 のときの `compute_layout` の高さ。 `row_height` は 1 行の高さ。
pub fn rows_for_height(spec: Extent, work_height: i32, dpi: u32,
                       fixed_height: i32, row_height: i32, configured_rows: u8) -> u8;
/// `size` は、タイトルバーを含むウィンドウ全体の大きさ。
pub fn resolve_position(left: Offset, top: Offset, work: Rect, size: (i32, i32), dpi: u32) -> Placement;
pub struct MonitorPick { pub index: usize, pub number_missing: bool }
pub fn choose_monitor(choice: MonitorChoice, active: usize, cursor: Option<usize>,
                      numbers: &[Option<u32>]) -> MonitorPick;
```

- Preconditions: `numbers` の要素数は、モニターの数。 `active`、`cursor` は、その範囲の添え字
- Postconditions: `resolve_width` は、1 以上、作業領域の幅以下（作業領域の幅が 0 以下のときは 1）。 `rows_for_height` は、`ROWS_MIN` 以上、`ROWS_MAX` 以下。 `resolve_position` は、作業領域に収まる（`clamp_to_work` と同じ規則）
- Invariants: 既定の設定で、`resolve_width`、`resolve_position` の結果が、現在の `window_width`、`place_window` と一致する。 `h * 20 / 100` と `h / 5` は、非負の整数で常に等しい

値の範囲（要件 2.2）。 この定数が正本である。

| 項目          | 画素         | 割合    |
|---------------|--------------|---------|
| `monitor`     | 1 以上の整数 | —      |
| `width`       | 320〜7,680   | 20〜100 |
| `height`      | 1〜16,384    | 1〜100  |
| `left`、`top` | 0〜16,384    | 0〜100  |

- 文字列は、前後の空白を除き、語（`auto`、`center`、`active`、`cursor`）は、ASCII の大文字小文字を区別せずに照合する（要件 1.4）。 割合は、数字 1〜3 桁と `%` からなる（`"60%"`）。 `+`、小数点、数字と `%` の間の空白は、不正である（要件 1.3）
- `rows_for_height` は、`Px` と `Percent` のとき、目標の高さ（画素は DPI 倍、割合は `work_height × 割合 ÷ 100`）から `fixed_height` を引き、`row_height` で割った商（切り捨て。 負のときは 1 行）を、`ROWS_MIN`〜`ROWS_MAX` に収める。 `row_height` が 0 以下のときは `configured_rows` を返す（異常な `Metrics` への防御ではなく、0 での除算を避ける）


#### `config_read.rs`（追加）

```rust
/// 値を呼び出し側が解釈する項目。 省略は `None`。 `parse` が `None` を返した値（型の誤り、範囲外）は、
/// その項目だけを `None` にして `config.invalid_value` を警告する。
pub fn get_parsed<T>(&self, key: &str, parse: impl FnOnce(RawValue<'_>) -> Option<T>, bag: &mut DiagBag) -> Option<T>;
pub enum RawValue<'a> { Int(i64), Str(&'a str), Other }
```

- `RawValue` は、`toml` の型を公開しないための薄い列挙である


#### `monitors.rs`（core）

```rust
pub struct MonitorInfo {
    pub device: String,          // \\.\DISPLAYn（表示デバイスの名前）
    pub number: Option<u32>,     // device から求めた n。 求められないとき None
    pub primary: bool,
    pub bounds: Rect,            // 画面（画素）
    pub work: Rect,              // 作業領域（画素）
    pub dpi: u32,                // 実効の DPI
}
pub fn display_number(device: &str) -> Option<u32>;
pub fn format_listing(monitors: &[MonitorInfo]) -> String;
```

- `display_number`: 前置 `\\.\DISPLAY`（大文字小文字を区別しない）に、1〜4 桁の 10 進数だけが続くとき `Some(n)`（n ≥ 1）。 それ以外（`\\.\DISPLAYV1`、空、桁あふれ）は `None`
- `format_listing`: 番号の昇順（`None` は最後。 同じ番号と `None` どうしは、入力の順）に、1 行 1 モニターで整形する。 項目は、番号、デバイス名、主モニターか、画面の位置と大きさ、作業領域の位置と大きさ、DPI と倍率（`dpi × 100 ÷ 96` の %）。 機器の識別子は、`MonitorInfo` が持たない（要件 8.5）


### furler-win

#### `monitors.rs`（win）

```rust
pub struct MonitorEntry { pub handle: HMONITOR, pub info: MonitorInfo }
/// 接続しているモニターを、列挙の順に返す。 列挙に失敗、または 0 件のとき `None`。
pub fn enumerate() -> Option<Vec<MonitorEntry>>;
/// マウス カーソルのあるモニター。 カーソルの位置を得られないとき `None`。
pub fn monitor_at_cursor() -> Option<HMONITOR>;
/// プロセスを、モニターごとの DPI に対応させる（`furler-inspect --monitors` が、画素の値と DPI を、仮想化なしで得る）。
pub fn enable_per_monitor_dpi_awareness();
```

- `enumerate` は、`EnumDisplayMonitors`、`GetMonitorInfoW`（`MONITORINFOEXW`）、`GetDpiForMonitor` を使う。 `GetMonitorInfoW` が失敗したモニターは、一覧に入れない。 `monitor_data`（既存）が使う作業領域の取得と同じ関数を使い、値の食い違いを避ける
- `unsafe` のブロックには、`// SAFETY:` コメントを付ける（プロジェクトの規則）


#### `plan_placement` の変更

| Field        | Detail                                             |
|--------------|----------------------------------------------------|
| Intent       | 設定の値で、モニター、幅、実効の行数、位置を求める |
| Requirements | 3、4、5、6                                         |

- `Place::Fresh` のとき、`monitor_for_show`（`placement.rs`）で、モニターを選ぶ。 `monitor` が `Active` なら、既存の `monitor_of` と同じ。 `Cursor` または `Number` なら、`enumerate` で一覧を得て、前面のウィンドウのモニターの添え字（`active`）と、カーソルのモニターの添え字（`cursor`）を、ハンドルの一致で求め、`choose_monitor` に渡す。 `enumerate` が `None` のときは、`Active` として扱い、診断 `ui.monitor_enum_failed`（`UiDiag::MonitorEnumFailed`。 ログだけに残す）を出す。 `number_missing` が真で、`monitor_warned` が偽のとき、`UiDiag::MonitorUnavailable` を返す診断に加え、`monitor_warned` を真にする
- `Place::KeepClamped`、`Place::KeepExact` のとき、モニターは、既存どおり、ウィンドウ自身のモニターである
- 幅は `resolve_width(spec, work.width(), dpi)`。 `rebuild_resources` の後に、`rows_shown = rows_for_height(spec, work.height(), dpi, fixed, metrics.row_h, settings.ui.rows)` を求める。 `fixed` は、`compute_layout(metrics, width, label_w, 0, false).height`。 `rows_shown` が変わったとき、`a.list.set_rows` で一覧のモデルに反映する
- 位置は、保存した位置があり、`remember_position` が真なら、既存の `to_placement`。 それ以外は、`resolve_position(left, top, work, size, dpi)`。 `KeepClamped` は、現在の位置を `clamp_to_work` で収める（既存）

**State**: `App.rows_shown: u8`（初期値は `settings.ui.rows`。 `plan_placement` が更新する。 設定の再読み込みで、`settings.ui.rows` に戻す）、`App.monitor_warned: bool`（`apply_reloaded_look` で偽にする）

- `rows` を読む 5 か所（`app.rs` の `compute_layout` と `ListModel::with_count`、`effects.rs` の再読み込み、`paint.rs` の描画、`window.rs` の `ListModel::new`）は、`rows_shown` を読む。 実装の完了の検査で、`settings.ui.rows` の直接の参照が残っていないことを `grep` で確かめる


### furler-tools

#### `inspect.rs`（`--monitors`）

- `Options.monitors: bool` を足し、`--monitors` を解釈する。 ほかの処理を指定するオプション（ファイル、`--list`、`--find`、`--dirs`、`--top-dirs`、`--ext`、`--migrate-config`）と同時に指定したとき、既存の組み合わせの検査と同じ経路で `Err`（使い方を示す。 終了コード 2）にする
- 実行: Windows では、`enable_per_monitor_dpi_awareness()`、`enumerate()`、`format_listing` の順に実行して標準出力に書く。 `enumerate` が `None` のとき、原因を示して終了コード 1。 Windows 以外では、「Windows でだけ使える」と示して終了コード 1
- 読み取りだけを行い、ファイルを書き換えない


#### `report.rs`

- 設定の報告に、`ui.window.placement.monitor`、`.width`、`.height`、`.left`、`.top` の 5 項目を足す。 値は、設定ファイルと同じ書き方の文字列（`"active"`、`"60%"`、`800`）にする


## Data Models

永続化するデータはない。 設定の型は、「Components」の節のとおりである。 位置の保存（`positions`）の形式は変えない。 保存するのは位置だけで、大きさは保存しない（要件 5.5）。


## Error Handling

### Error Strategy

設定の誤りは、項目単位で隔離する（その項目だけ既定）。 実行時の失敗（列挙、カーソル）は、`active` に戻し、利用者の操作を妨げない。 番号の誤りだけが、利用者の設定の誤りなので、警告する。


### 異常系

- 値が文字列、整数以外（真偽値、小数、配列）: 挙動: その項目だけ既定にし、`config.invalid_value`。 要件: 2.1
- 範囲外（負、0、上限超え）、`"60 %"`、`"12.5%"`、`"+5%"`: 挙動: 同上。 要件: 1.3、2.2
- 未知のキー: 挙動: 無視して `config.unknown_key`。 要件: 2.3
- `placement` が表でない値: 挙動: 既存の `subsection_or_empty` の規則（警告して空の表）。 要件: 2.1
- `monitor` の番号に該当するモニターがない: 挙動: `active` で表示。 警告は、再読み込みまで 1 回。 要件: 3.4
- 仮想のディスプレイなど、番号を持たないモニター: 挙動: `monitor = N` で選べない。 `--monitors` は、番号を `-` と表示。 要件: 3.3、8.1
- `enumerate` の失敗、0 件: 挙動: 表示: `active` にし、ログにだけ残す。 `--monitors`: 終了コード 1。 要件: 3.2、8.3
- カーソルの位置を得られない: 挙動: `active`。 要件: 3.2
- 列挙から使うまでにモニターが消えた: 挙動: 既存の `monitor_data` の規則（`GetMonitorInfoW` の失敗は主画面の大きさ。 `WIN-13`）。 要件: 3.6
- 指定の幅が作業領域より大きい: 挙動: 作業領域の幅に収める。 要件: 4.6
- 指定の高さが、1 行分に満たない、30 行を超える: 挙動: 1 行、30 行。 要件: 4.5
- 指定の高さが、一覧以外の高さより小さい（商が負）: 挙動: 1 行。 要件: 4.5
- ウィンドウ全体が作業領域より大きい: 挙動: 既存の `clamp_to_work` と `refit_height` が、作業領域に収める。 要件: 2.4、4.6
- 位置の指定が、作業領域の外になる: 挙動: `resolve_position` が収める。 要件: 5.4
- `Metrics` の `row_h` が 0 以下: 挙動: `configured_rows` を返す（0 での除算を避ける）。 要件: 4.3
- 画素の乗算のあふれ（DPI × 値）: 挙動: `i64` で計算し、`i32` に収める。 要件: 1.6
- 表示中に再呼び出し: 挙動: 既存の早期の戻り。 配置を変えない。 要件: 3.7
- 表示中の再読み込みで、モニターの指定が変わる: 挙動: モニターと位置は変えない。 大きさだけ、求め直す。 要件: 6.1

利用者に見せる文に、内部のパスと状態を含めない。 `ui.monitor_unavailable` の文は、固定の英文（既存の `UiDiag` の規約）で、番号を含めない。 並行性: 配置は、画面のスレッドだけが行い、ロックを使わない。


### 診断（追加）

`UiDiag::MonitorUnavailable`（id `ui.monitor_unavailable`、`Severity::Warn`）。 文: "The monitor set by [ui.window.placement] monitor is not connected. The active window's monitor is used."


## Testing Strategy

受け入れ基準ごとの試験を、検証区分に従って割り当てる。 純粋な計算は、`furler-core` の単体試験（V1）にし、期待値は、実装と同じ式でなく、表の値を直接書く。


### Unit Tests（V1）

- 読み込み（1.1〜1.5、2.1〜2.3）: 各項目の正常な値、語の大文字小文字と前後の空白、割合の形式（`"60%"` は可。 `"60 %"`、`"12.5%"`、`"+5%"`、`"%"`、`"1000%"` は不可）、範囲の端（`width` の 319、320、7680、7681 など）、型の誤り、省略、未知のキー。 不正な項目が、ほかの項目に影響しないこと
- 換算（1.6、4.1〜4.6、5.1〜5.4）: `resolve_width` の自動が、`window_width` と一致すること（作業領域の幅 500〜6000、DPI 96〜288 の格子）。 画素の DPI 倍、割合、作業領域より大きい値。 `resolve_position` の既定が、現在の `place_window`（旧実装の期待値の表）と一致すること。 中央、画素、割合、はみ出しの補正（右、下、左、上）
- 高さ（4.3〜4.5）: 自動で `rows` を返すこと。 画素と割合で、商の切り捨て、1 行と 30 行の端、`fixed_height` 以下で 1 行、`row_height` が 0 以下
- モニターの選択（3.2〜3.4）: `choose_monitor` の全分岐（`Active`、`Cursor` と `None`、`Number` の一致、不一致、番号なしのモニター、一覧が 1 件）
- 番号と整形（8.1、8.5）: `display_number`（`\\.\DISPLAY1`、小文字、`\\.\DISPLAYV1`、`\\.\DISPLAY`、`\\.\DISPLAY0`、5 桁）、`format_listing` の順序（`None` が最後）と、識別子を含まないこと
- `--monitors` の引数（8.4）: ほかのオプションとの同時の指定が `Err`（使い方）。 Windows 以外の実行は、終了コード 1（8.3）
- 設定の報告（7.3）: 5 項目が出ること。 README の TOML の例（7.2）: 既存の `readmes()` の試験に、新しい例を含める


### 回帰（1.7）

- 設定を省略した配置が、旧実装の結果と一致する表（作業領域 1920×1040、2560×1400、3840×2120、DPI 96、144、192）。 旧実装の `place_window` を削除する前に、結果を表にして、試験の期待値に固定する


### 変異テスト

`geometry.rs`、`monitors.rs`（core）、`config_read.rs` の追加部分、`inspect.rs` の追加部分を対象にする（`scripts/mutants.py`）。 生存は 0 にする。


### 実機の確認（V2。 `tests/gui/verify_window_placement.ps1`）

自動の判定（`checks.csv`）にする項目は、`GetWindowRect` と、一覧の行数（撮影の画素から）を測る。 モニターが 1 台の機材でできない項目は、`MANUAL` とする。

- 既定: 設定なしで、幅、位置が、作業領域から計算した値と一致する（1.7）
- 幅と位置: 画素、割合、中央の組み合わせで、矩形が期待と一致する（4.2、5.1〜5.3）
- 高さ: 画素の指定で、行数が換算どおりになる。 `rows` を併用しても、`height` が優先される（4.3〜4.5）
- 保存した位置: `remember_position` が真で、保存した位置が `left` と `top` に勝つ（5.5〜5.7）
- 再読み込み: 表示中に `width` を変えて、位置が変わらず、幅が変わる（6.1）
- モニター（2 台以上）: `cursor`、番号 1 と 2、接続していない番号 9（警告が出て、`active`）。 DPI の異なるモニターで、画素の値が DPI 倍になる（3.1〜3.5、6.3）
- `furler-inspect --monitors`: 出力の番号、主モニター、位置が、`probe_monitors.ps1` の記録と一致する（8.1、8.2）。 モニターの構成の変更（接続、切断）の直後の表示（3.6）は、手作業とする
- タイトルバーあり: 幅と高さが、内容の大きさになる（4.7）。 状態の領域を表示しない設定で、一時の表示が出たとき、高さが、状態の行の分だけ増える（4.8）


### 配布の検査（V3）

- `scripts/check_release.py dlls` が、`furler-inspect.exe` の静的インポートを許可すること。 `scripts/check_win_api.py` が、違反を出さないこと
- 6.4: `[ui.window]` の既存の項目の読み込みの差分がないこと（差分の確認）


## Security Considerations

- 設定の値は、外部の入力である。 範囲と形式を、読み込みで検証し、あふれと 0 での除算を避ける
- `--monitors` の出力に、モニターの機器の識別子（製品の識別子、シリアル番号）を含めない。 ホスト名、利用者名も含めない（要件 8.5）


## Performance & Scalability

- `monitor` が `active`（既定）のとき、追加の処理は、`rows_for_height` と `resolve_*` の算術だけである
- `cursor` と番号のとき、表示のたびに `EnumDisplayMonitors` と `GetMonitorInfoW` を、モニターの数だけ呼ぶ。 モニターは、通常 1〜4 台で、表示までの時間（`nfr` の要件 3）に影響しない。 実機で、`HotkeyToReady` の測定（既存のトレース）で確かめる


## Supporting References

- 調査と決定の記録: `docs/specs/window-placement/research.md`
- 設計案と、利用者の回答の経緯: `.claude/memo/issue/T20261217-1_window_geometry/design.md`
- 既存の仕様: `docs/specs/ui/requirements.md`（要件 1.3、10）、`docs/specs/config-redesign/requirements.md`（要件 4）、`docs/specs/nfr/requirements.md`（要件 3、5）
