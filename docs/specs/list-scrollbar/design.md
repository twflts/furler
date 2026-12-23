# Design Document

## Overview

本機能は、候補の一覧に、縦のスクロールバーを表示できるようにする。 設定（`[ui.list] scrollbar`）で、表示と非表示を選び、既定は非表示である。 表示する設定のとき、バーは、一覧の内容の件数が表示の行数を超える間だけ、一覧の右端に現れる。 バーを出さない間の表示と操作は、変更の前と同じである。

利用者は、Furler を使う人である。 `classic` のバーは、Windows の標準のスクロールバー（`SCROLLBAR` 子ウィンドウ）を使い、ドラッグ、空き部分のクリック、矢印のクリックを OS の標準の挙動で得る。 `modern` のバーは、Windows 11 風の細いバーで、公式の標準部品がないため、Furler が描き、マウスの操作も処理する（`research.md`）。 つまみの長さと位置の計算、位置から先頭の行への逆算は、純粋な関数にして、両方の方式で共有する。


### Goals

- 要件 1〜5 を満たす
- バーを出さない設定と、出さない状況で、行の幅、文字の位置、操作が、変更の前と同じである
- 操作の結果が、一覧のモデルの 1 つの入口を通り、現在の候補と複数選択を変えない


### Non-Goals

- 横のスクロールバー、矢印の長押しの繰り返し、`modern` のバーの自動の隠れ方、ホバーでの幅の変化
- ダーク テーマでの `classic` のバーの色の変更（OS の標準の見た目のまま）
- `modern` のバーのキーボード操作（入力欄が、常にフォーカスを持つ）


## Boundary Commitments

### This Spec Owns

- 設定 `[ui.list] scrollbar` の読み込みと既定値
- バーを出すかの判定、バーと行の領域の分割、つまみの長さと位置、位置から先頭の行への逆算（純粋な計算）
- `classic` の子ウィンドウの作成、更新、破棄と、`WM_VSCROLL` の処理
- `modern` のバーの描画、ホバーとドラッグの状態、マウスの処理
- 一覧のモデルの、先頭の行を直接指定する入口と、件数と先頭の行の取得


### Out of Boundary

- 一覧のスクロールの規則（キー、ホイールの量。 `ui` の要件 3.5）と、現在の候補の移動の規則
- 行の高さ、行の数（`rows`、`window-placement` の `height` の換算）の決め方。 本設計は、一覧のモデルの表示の行数を読むだけである
- 外観のスタイル、配色、背景の素材と不透明度の決め方（`ui` の要件 13、15、16）。 本設計は、その結果の色を読む
- 一覧の行の描画の内容（アイコン、文字、強調）


### Allowed Dependencies

- `furler-core` の `ui::listmodel`、`ui::layout`（`Rect`）、`ui::style`（配色、混色）、`ui::settings`
- `furler-win` の `ui`（`App`、`paint`、`window`、`effects`）、`windows-sys` の既存の機能
- 依存の方向: `furler-core` は OS に依存しない。 `furler-win` は、`furler-core` の関数を呼ぶ。 逆はしない


### Revalidation Triggers

- `ListModel` の、先頭の行と表示の行数の意味（`scroll_by`、`scroll_to_current`）が変わる
- 一覧の矩形（`Layout.list`）の決め方、または行の描画の領域が変わる
- `window-placement` の実効の行数（`rows_shown`）の入口が変わる（バーの 1 ページの大きさに影響する）
- 外観のスタイルの種類が増える（バーの見た目の割り当てが要る）


## Architecture

### Existing Architecture Analysis

- 一覧は、オーナー描画である。 行の矩形は、`Layout.list` と行の高さ（`Metrics.row_h`）から求め、`paint.rs` の描画と、`on_mouse` のクリックの判定が、同じ矩形を使う
- スクロールの状態は、`ListModel` の `top`（先頭の行）と `rows`（表示の行数）である。 ホイールは `scroll_by` を呼び、現在の候補を変えない。 キーでの移動は、現在の候補が見える最小の量だけ `top` を動かす
- 表示中の一覧のモデルは、通常は `app.list`、External Launcher のときは `method_choice.list` である
- `Layout.list` は、枠、余白、部品の間の外にあり、`is_drag_area` は、一覧を移動の領域にしない。 バーを一覧の中に置けば、バーの操作は、ウィンドウを移動しない（要件 3.6）


### Architecture Pattern & Boundary Map

```mermaid
flowchart LR
    subgraph core[furler-core 純粋な計算]
        B[ui/scrollbar.rs 判定 分割 つまみ 逆算]
        L[ui/listmodel.rs scroll_to len top]
        S[ui/settings.rs list.scrollbar]
    end
    subgraph win[furler-win]
        W[ui/scrollbar.rs classic 子ウィンドウ modern 描画とマウス]
        P[ui/paint.rs 行の領域 modern の描画]
        H[ui/window.rs マウス WM_VSCROLL]
        E[ui/effects.rs redraw の中の同期]
    end
    S --> W
    B --> W
    L --> W
    W --> P
    H --> W
    E --> W
```

- 選んだ方式: 計算は `furler-core`、OS の呼び出しと描画は `furler-win`。 既存の分担（`layout.rs`、`listmodel.rs`）に合わせる
- 一覧の矩形と、行の領域とバーの矩形を、描画とクリックの判定の時点で、分割する関数（`split_list`）で求める。 `Layout` を変えない。 理由は、バーを出すかが、検索結果の件数で変わり、そのたびに配置全体を求め直す（`relayout`）必要をなくすためである
- 新しい部品の理由: `ui/scrollbar.rs`（core）は、2 つの方式が共有する計算を、V1 で網羅するため。 `ui/scrollbar.rs`（win）は、2 つの方式の OS 依存の処理を、1 か所に集めるため


### Technology Stack

- 計算: 選択: Rust（`furler-core`）。 役割: バーの判定、つまみ、逆算。 備考: 追加の依存なし
- `classic`: 選択: `SCROLLBAR` 子ウィンドウ、`SetScrollInfo`、`GetScrollInfo`。 役割: OS の標準のバー。 備考: `windows-sys` の既存の機能
- `modern`: 選択: GDI の描画（既存の `surface_rounded`）。 役割: 細いバー。 備考: 新しい API の追加なし


## File Structure Plan

### New Files

- `crates/furler-core/src/ui/scrollbar.rs` — 定数（バーの幅、つまみの幅、長さの下限、混色の割合）、`bar_needed`、`bar_width`、`split_list`、`thumb`、`top_from_thumb_offset`、`hit`、`page_top`
- `crates/furler-win/src/ui/scrollbar.rs` — `classic` の子ウィンドウの作成、位置と範囲の更新、破棄、`WM_VSCROLL` の処理。 `modern` の描画、ホバーとドラッグの状態、マウスの処理
- `tests/gui/verify_list_scrollbar.ps1`、`tests/gui/configs/list_scrollbar_*.toml`、`tests/gui/expected/list_scrollbar.txt` — 実機の確認（V2）


### Modified Files

- `crates/furler-core/src/ui/mod.rs` — モジュールの宣言
- `crates/furler-core/src/ui/listmodel.rs` — `scroll_to`（先頭の行を直接指定。 範囲に収め、現在の候補を変えない）、`len`、`top`
- `crates/furler-core/src/ui/settings.rs` — `UiSettings.scrollbar`（真偽値。 既定は偽）と、`[ui.list] scrollbar` の読み込み
- `crates/furler-win/src/ui/app.rs` — ドラッグとホバーの状態、`classic` の子ウィンドウのハンドル、表示中の一覧のモデルの取得
- `crates/furler-win/src/ui/paint.rs` — 行を、`split_list` の行の領域に描く。 `modern` のバーを描く
- `crates/furler-win/src/ui/window.rs` — `on_mouse`、マウスの移動、ボタンを離す、ホイール、`WM_VSCROLL`、`WM_CAPTURECHANGED` の処理を、`ui/scrollbar.rs`（win）へ渡す。 クリックの判定を、行の領域に限る
- `crates/furler-win/src/ui/effects.rs` — `redraw` の中で、`classic` の子ウィンドウを、一覧のモデルに同期する。 設定の再読み込みで、バーの作成と破棄をやり直す
- `crates/furler-tools/src/report.rs` — 設定の報告に `ui.list.scrollbar` を足す
- `crates/furler-core/res/default_config.toml`、`README.md`、`README_ja.md`、`CHANGELOG.md`、`CHANGELOG_ja.md` — 文書
- `tests/scripts/test_check_gui_evidence.py`、`tests/gui/README.md` — 新しい期待の一覧と説明


## System Flows

バーの操作から、一覧の更新までの流れを示す。

```mermaid
flowchart TD
    A[操作] --> B{方式}
    B -->|classic| C[WM_VSCROLL]
    B -->|modern| D[WM_LBUTTONDOWN MOUSEMOVE LBUTTONUP]
    C --> E[行の位置を求める]
    D --> E
    E --> F[ListModel scroll_to]
    F --> G[refresh_rows]
    G --> H[redraw]
    H --> I[classic の SetScrollInfo または modern の再描画]
    C --> J[SB_ENDSCROLL でフォーカスを入力欄へ]
```

- 現在の候補と複数選択は、`scroll_to` が変えない（要件 3.4）
- ホイールは、既存の `on_wheel`（3 行ずつ）が、バーの上でも同じ量を動かす。 `classic` の子ウィンドウの上のホイールは、子ウィンドウが処理せず、親（Furler のウィンドウ）の `WM_MOUSEWHEEL` に届く（実機で確かめる。 V2）


## Requirements Traceability

- 1.1, 1.3: 概要: 設定の既定と型の誤り。 部品: `settings.rs`。 インタフェース: `UiSettings.scrollbar`
- 1.2: 概要: 無効のときは従来と同じ。 部品: `scrollbar.rs`（core）。 インタフェース: `split_list`（バーなしのとき、行の領域が一覧の矩形と同じ）
- 1.4: 概要: 再読み込みでの反映。 部品: `effects.rs`、`scrollbar.rs`（win）。 インタフェース: 子ウィンドウの作成と破棄のやり直し
- 2.1, 2.2: 概要: 表示の条件。 部品: `scrollbar.rs`（core）。 インタフェース: `bar_needed`
- 2.3: 概要: 行の領域を狭める。 部品: `scrollbar.rs`（core）、`paint.rs`、`window.rs`。 インタフェース: `split_list`
- 2.4, 2.7: 概要: つまみの長さと位置、両端。 部品: `scrollbar.rs`（core）。 インタフェース: `thumb`、`top_from_thumb_offset`
- 2.5, 2.6: 概要: 追従と更新。 部品: `effects.rs`（`redraw`）、`paint.rs`。 インタフェース: `classic` の同期、`modern` の再描画
- 3.1, 3.2: 概要: ドラッグ、空き部分のクリック。 部品: `scrollbar.rs`（core、win）。 インタフェース: `hit`、`top_from_thumb_offset`、`page_top`、`WM_VSCROLL`
- 3.3: 概要: ホイール。 部品: `window.rs`（既存の `on_wheel`）。 インタフェース: 変更なし
- 3.4: 概要: 現在の候補を変えない。 部品: `listmodel.rs`。 インタフェース: `scroll_to`
- 3.5: 概要: フォーカス。 部品: `scrollbar.rs`（win）。 インタフェース: `SB_ENDSCROLL` で `SetFocus`、`modern` はフォーカスを動かさない
- 3.6: 概要: ウィンドウの移動と候補の選択をしない。 部品: `window.rs`。 インタフェース: バーの矩形は一覧の中（`is_drag_area` の外）。 `on_mouse` がバーを先に判定
- 3.7: 概要: 方法の一覧。 部品: `app.rs`。 インタフェース: 表示中の一覧のモデルの取得
- 4.1, 4.2: 概要: `classic` の見た目と矢印。 部品: `scrollbar.rs`（win）。 インタフェース: `SCROLLBAR` 子ウィンドウ、`SB_LINEUP`、`SB_LINEDOWN`
- 4.3, 4.4, 4.5, 4.6: 概要: `modern` の見た目、色、ハイ コントラスト、素材の上。 部品: `scrollbar.rs`（core、win）、`paint.rs`。 インタフェース: 定数、混色の割合、配色
- 4.7: 概要: DPI。 部品: `scrollbar.rs`（core）。 インタフェース: `bar_width`、長さの下限の拡大
- 4.8: 概要: スタイルの切り替え。 部品: `effects.rs`、`scrollbar.rs`（win）。 インタフェース: 再読み込みでの作成と破棄
- 5.1, 5.4: 概要: 文書。 部品: `default_config.toml`、README、CHANGELOG
- 5.2: 概要: README の例。 部品: `appconfig.rs` の既存の試験
- 5.3: 概要: 設定の報告。 部品: `report.rs`


## Components and Interfaces

### furler-core

#### `ui/scrollbar.rs`

| Field        | Detail                                                |
|--------------|-------------------------------------------------------|
| Intent       | バーの判定と、つまみ、逆算を、OS に依存せずに計算する |
| Requirements | 1.2, 2.1〜2.4, 2.7, 3.1, 3.2, 4.7                     |

**Responsibilities & Constraints**
- 純粋な関数だけを持つ。 `unsafe` を使わない。 画素の計算は、64 ビットで行い、結果を 32 ビットに収める
- 件数 `count` は `usize`、先頭の行 `top` と表示の行数 `rows` は `usize`。 `rows` は 1 以上

```rust
pub struct Scroll { pub count: usize, pub rows: usize, pub top: usize }
pub struct Thumb { pub offset: i32, pub len: i32 }
pub enum BarPart { Thumb, Before, After }

/// 件数が表示の行数を超えるか（要件 2.1、2.2）。
pub fn bar_needed(count: usize, rows: usize) -> bool;
/// バーの幅（画素）。 `classic` は OS の幅（呼び出し側が DPI で得た値）、`modern` は 96 DPI の定数を DPI 倍する。
pub fn bar_width(modern: bool, system_px: i32, dpi: u32) -> i32;
/// 一覧の矩形を、行の領域とバーの矩形に分ける。 `width` が 0 以下、または `needed` が偽のとき、バーの矩形は幅 0 で、行の領域は一覧の矩形と同じ。
pub fn split_list(list: Rect, width: i32, needed: bool) -> (Rect, Rect);
/// トラックの長さに対する、つまみの長さと位置（要件 2.4）。 長さは `min_len` 以上、トラックの長さ以下。
pub fn thumb(track_len: i32, s: Scroll, min_len: i32) -> Thumb;
/// つまみの位置（トラックの上端から）から、先頭の行を求める。 `thumb` の逆算で、0 で先頭、最大で `count - rows`（要件 2.7）。
pub fn top_from_thumb_offset(track_len: i32, s: Scroll, min_len: i32, offset: i32) -> usize;
/// トラック上の位置（上端から）が、つまみか、その上か、その下か。 トラックの外は `None`。
pub fn hit(track_len: i32, s: Scroll, min_len: i32, y: i32) -> Option<BarPart>;
/// 空き部分のクリックの移動先（`rows` 行ぶん。 範囲に収める。 要件 3.2）。
pub fn page_top(s: Scroll, forward: bool) -> usize;
```

- Preconditions: `rows >= 1`、`track_len >= 0`
- Postconditions: `thumb` は、`count <= rows` のとき、トラック全体を覆う。 `top_from_thumb_offset(thumb(...).offset)` は、`top` と一致する（丸めの誤差が 1 行以内。 端は厳密に一致する）
- Invariants: 長さの下限は、96 DPI で 16 画素を DPI 倍した値（トラックより長いときは、トラックの長さ）

定数（正本）: `modern` のバーの幅 96 DPI で 8 画素。 つまみの幅は、静止時 4 画素、ホバーとドラッグの間は 6 画素。 つまみの長さの下限は 16 画素（要件 4.3、2.4）。 つまみの色は、一覧の背景に、文字の色を混ぜた色。 割合は、静止時 35 %、ホバーとドラッグの間は 60 %（要件 4.4）。 ハイ コントラストの間は、文字の色（システムの色）である（要件 4.5）。


#### `ListModel`（追加）

```rust
pub fn scroll_to(&mut self, top: usize);   // 先頭の行を直接指定する。 0..=最大に収める。 現在の候補は変えない
pub fn len(&self) -> usize;                // 件数
pub fn top(&self) -> usize;                // 先頭の行
```


#### `settings.rs`

- `[ui.list] scrollbar` を、真偽値として読む（既定は偽。 型の誤りは、その項目だけ既定にして `config.invalid_value`）。 `UiSettings.scrollbar` に持つ。 既存の `rows` の読み込みと同じ節から読み、未知のキーの警告は、既存の機構に従う


### furler-win

#### `ui/scrollbar.rs`

| Field        | Detail                                                      |
|--------------|-------------------------------------------------------------|
| Intent       | 2 つの方式のバーを、OS に依存する処理として、1 か所に集める |
| Requirements | 1.4, 2.5, 2.6, 3.1〜3.7, 4.1〜4.8                           |

- 方式の選択: 外観のスタイルが `classic` なら標準のバー、`modern` なら自前のバー。 設定が偽のときは、どちらも作らない
- `classic`: Furler のウィンドウの子ウィンドウ（`SCROLLBAR`、縦）を、バーの矩形に置く。 範囲は 0〜`count - 1`、1 ページの大きさは `rows`、位置は `top`（`SetScrollInfo`）。 `needed` が偽の間は、子ウィンドウを隠す。 `WM_VSCROLL` は、`SB_LINEUP`、`SB_LINEDOWN` を 1 行、`SB_PAGEUP`、`SB_PAGEDOWN` を `page_top`、`SB_THUMBTRACK` と `SB_THUMBPOSITION` を `GetScrollInfo` の `SIF_TRACKPOS`（32 ビット）、`SB_TOP`、`SB_BOTTOM` を端として、`scroll_to` する。 `SB_ENDSCROLL` で、フォーカスを入力欄に戻す
- 子ウィンドウは、`WS_EX_LAYERED` で作り、アルファ 255 で合成させる。 OS の部品が描く画素にはアルファがなく、背景の素材の上で透けるためである。 子ウィンドウのレイヤードは、Windows 8 以降で、マニフェストの対応 OS の宣言が要る [^1]
- 描画（`WM_PAINT`）の前に、子ウィンドウの全体を `COLOR_3DFACE` で塗る。 OS の部品は、矢印ボタンをバーの幅より狭く描くことがあり、描かれない画素に背後の画面が写るためである
- `modern`: `paint_window` が、バーの矩形に、つまみを丸い角で描く（トラックは描かない）。 マウスの処理は、次のとおりである
- 状態（`modern`）:
    - 待機: ボタンが押されていない
    - ドラッグ中（つまみの上端からの押した位置を保つ）: つまみの上で `WM_LBUTTONDOWN` したとき、マウスを捕捉して入る。 `WM_MOUSEMOVE` で、`top_from_thumb_offset` から先頭の行を求めて `scroll_to` する。 `WM_LBUTTONUP`、`WM_CAPTURECHANGED`、ウィンドウを隠したとき、一覧のモデルを替えたとき（External Launcher の出入り）、待機に戻る
    - 空き部分のクリック: トラックの、つまみの上または下で `WM_LBUTTONDOWN` したとき、`page_top` へ 1 回だけ動かす
- ホバーの状態: ポインタがバーの上にある間、つまみを濃い色と広い幅で描く。 ポインタの追跡は、行のホバー（`ui/16.4`）の既存の仕組みを使う
- `on_mouse`（既存）は、バーの矩形を先に判定し、バーの上のクリックを、行のクリック（現在の候補の変更、ダブルクリックでの実行）に渡さない（要件 3.6）

**State**: `App` に、ドラッグ中の押した位置（`Option<i32>`）、ホバーの真偽値、`classic` の子ウィンドウのハンドル（`Option`）を持つ。 `redraw` の中で、`classic` の子ウィンドウの位置、範囲、表示を、表示中の一覧のモデルに同期する。 `modern` は、描画の時点で、一覧のモデルから求める


## Data Models

永続化するデータはない。 設定は `UiSettings.scrollbar`（真偽値）の 1 項目である。


## Error Handling

### Error Strategy

設定の誤りは、項目単位で隔離する。 実行時の失敗（子ウィンドウの作成、`SetScrollInfo`）は、バーを出さずに、ほかの操作を続ける。


### 異常系

- `scrollbar` の値が、真偽値でない: 既定（非表示）にし、`config.invalid_value`（要件 1.3）
- 件数が 0 または表示の行数以下: バーを出さず、領域も確保しない（要件 2.2）
- 件数が極端に大きい（数十万）: つまみは、長さの下限で止まる。 逆算は、64 ビットで行い、あふれない
- 表示の行数が 1: トラックが短い。 トラックが、長さの下限より短いとき、つまみはトラック全体になる
- トラックの長さが 0 以下（異常な寸法）: バーを描かず、操作を受けない
- `CreateWindowExW`（`classic`）の失敗: バーを出さず、既存の診断 `ui.resource_failed` を出す。 一覧の操作は、続けられる
- ドラッグの途中で、ウィンドウを隠す、モードが替わる、捕捉が失われる: ドラッグを終え、待機に戻る。 一覧の位置は、そのまま保つ
- 設定を再読み込みして、方式が替わる: 子ウィンドウを破棄または作成し、ドラッグの状態を捨てる
- 検索結果が替わり、件数が表示の行数以下になる: バーを隠す。 件数が増えたら、再び出す。 先頭の行は、一覧のモデルが範囲に収める（既存）
- ハイ コントラスト、ダークの配色: `modern` は、配色から求めた色で描く。 `classic` は、OS の標準の見た目のまま使う（ダークでの色は、リスクとして記録済み）

利用者に見せる文に、内部のパスと状態を含めない。 並行性: 画面のスレッドだけが扱い、ロックを使わない。


## Testing Strategy

### Unit Tests（V1）

- `scrollbar.rs`（core）: `bar_needed`（件数が行数以下、行数 + 1、0 件）、`bar_width`（`modern`、`classic`、DPI 96、144、192）、`split_list`（バーあり、なし、幅 0 以下）、`thumb`（長さの比例、下限、トラックより短い、`count <= rows`、巨大な件数）、`top_from_thumb_offset`（先頭、末尾、中間、範囲外のオフセット）、`hit`（つまみ、上、下、トラックの外）、`page_top`（前、後ろ、端）。 つまみと逆算の往復が、1 行以内で一致すること。 期待値は、表の値を直接書く
- `listmodel.rs`: `scroll_to`（範囲外、0、最大）。 現在の候補が変わらないこと。 `len`、`top`
- `settings.rs`: `scrollbar` の正常な値、型の誤り（文字列、整数）、省略、未知のキー
- 設定の報告（5.3）と README の TOML の例（5.2）: 既存の試験に含める


### 変異テスト

`ui/scrollbar.rs`（core）、`listmodel.rs` と `settings.rs` の追加部分を対象にする。 生存は 0 にする。


### 実機の確認（V2。 `tests/gui/verify_list_scrollbar.ps1`）

- 既定（非表示）: 行の幅と描画が、変更の前と同じである（撮影の比較。 1.2）
- `classic` と `modern`: 結果が表示の行数を超えるとき、バーが出る。 以下のとき、出ない（2.1、2.2）。 行の文字が、バーに重ならない（2.3）。 撮影から、つまみの位置と長さが、件数と先頭の行に合うことを、固定の規則で判定する（2.4、2.5）
- 操作: つまみのドラッグ、空き部分のクリック、バーの上のホイール、`classic` の矢印のクリック。 操作の後の、現在の候補（クリップボード経由のパスの確認）が、変わらないこと。 入力欄に、続けて文字を入力できること（3.1〜3.5）。 バーの上のクリックで、ウィンドウが移動しないこと（3.6）
- External Launcher: 方法の一覧に、バーが出て、操作できること（3.7）
- 見た目: ライトとダーク、ハイ コントラスト、背景の素材（Mica）、全体の透過（`layered`）、DPI の異なるモニター、スタイルの切り替えと再読み込み（4.1〜4.8、1.4）。 画像でしか測れない項目は、`image_checks.csv` で判定する。 人の目視が要る項目（`classic` のダークでの見え方）は、`MANUAL` にする


### 配布の検査（V3）

- `scripts/check_win_api.py` が、違反を出さないこと
- 5.1、5.4: 文書の照合


## Performance & Scalability

- 描画のたびの追加の計算は、つまみの長さと位置の算術だけである（件数に依存しない）
- 件数が数十万でも、行のデータは表示の範囲だけ取得する既存の方式のまま、変更しない
- `classic` の `SetScrollInfo` は、`redraw` ごとに呼ぶが、値が変わらないときは、呼ばない（直前の値と比較）


## Supporting References

- 調査と決定の記録: `docs/specs/list-scrollbar/research.md`
- 既存の仕様: `docs/specs/ui/requirements.md`（要件 3.5、3.11、3.13、3.16、10.3、13）、`docs/specs/window-placement/design.md`（実効の行数）

[^1]: Microsoft. "Using Windows"（Using Layered Windows）. https://learn.microsoft.com/en-us/windows/win32/winmsg/using-windows （アクセス日 2026-12-23）
