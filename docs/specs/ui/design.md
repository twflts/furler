# Design Document

## Overview

本設計は、`ui` の要件（要件 1〜17）を実現する、入力ウィンドウ、入力欄と IME、候補の表示、ファイル名の安全な表示、警告とエラーの表示、通知領域のアイコン、フォントと色と DPI、行と状態の書式、領域ごとの書体と色と余白の設定、ウィンドウの移動と位置の保存とタイトルバー、アイコンの大きさと縮小、外観のスタイル（`modern`、`classic`）と角と背景の素材と透過、文字の装飾、Windows の色への追従、Windows 11 のデザイン ガイドに合わせた既定の外観を定める。 画面は、Win32 の API だけで作る。 入力欄は標準の `EDIT` をサブクラス化し、候補の一覧は、1 つの自前の子ウィンドウに、GDI で描画する。 表示の内容を決める処理（ファイル名の安全な変換、行の書式、配色の決定、フォントの選択、候補の移動とスクロール、IME の状態）は、OS に依存しない関数として `furler-core` に置き、V1 の自動テストで確認する。
利用者は、呼び出しキーで入力ウィンドウを前面に出し、日本語を含む文字を入力しながら候補を絞り込み、キーボードのフォーカスを入力欄に置いたまま実行できる。 偽装された拡張子と見えない文字は、候補の表示で識別できる。


### Goals

- ウィンドウを、事前に作成して非表示にしておき、表示の要求から 100 ms 以内に入力できる状態にする（`nfr/3.3`）
- ファイル名の表示変換を、純粋な関数にし、31 事例（PoC-04）を含めて V1 で網羅する。 書式の設定で無効にできない
- 設定（フォント、色、テーマ、行の書式、領域ごとの書体と色と余白）の変更を、再起動なしで反映する
- 領域の寸法と配置の計算を、純粋な関数にして `furler-core` に置き、`classic` の既定の設定で従来の寸法と一致することを V1 で確認する
- 待機中の資源の使用を最小にする（タイマーを、点滅の間だけ持つ）。 アイコンの取得では、ディスクの読み取りを最小にする（拡張子で決まる種類はファイルを読まない。 パスと添字の組を、上限つきで保持する）


### Non-Goals

- 検索、実行、履歴、索引の挙動、キー割り当てとモードの切り替えの規則（それぞれの仕様）
- 設定を編集する画面（設けない。 設定ファイルを編集する）
- 候補の行へのサイズと更新日時の表示（索引が持たない）
- ダーク モードの、公式に文書化されていない部分の描画（タイトル バーとコントロールの描画に、非公開の手段を使わない。 ダーク モードの指定は、文書のある DWM の属性 `DWMWA_USE_IMMERSIVE_DARK_MODE` だけである。 文書のないテーマのクラス `DarkMode_Explorer::TaskDialog` は、ダークの背景と文字の色を読むだけに使い、読めないときは固定値にする。 要件 10.15、16.12）


## Boundary Commitments

### This Spec Owns

- メインウィンドウ（位置、前面化、非表示、タスクバーと Alt+Tab への非表示）、単一インスタンスの制御、通知領域のアイコンとメニュー
- 入力欄（サブクラス化）、IME の状態と、検索の更新の条件
- 候補の一覧の描画、スクロール、選択の表示、マウスの操作、アイコンの取得（表示中の行だけ）
- ファイル名とパスの安全な表示（対象文字の一覧、可視化の記号、拡張子の強調、省略）
- 候補の行と入力ボックスのラベルの文字の装飾（規則の解釈、拡張子の補い、検索語に一致した部分の利用、装飾ごとのフォントでの描画）
- 警告、エラー、確認の表示と、状態の表示
- フォント、色、テーマ、DPI の扱い
- 入力ボックス、候補の一覧、状態の領域ごとの書体、色、余白の設定と、寸法と配置の計算、入力ボックスの描画
- 行と状態の書式（TOML の表記、検証、描画）
- 外観のスタイルの既定値、角と背景の素材の DWM の属性、背景の素材を使うときの描き方
- `[ui]` の設定キー


### Out of Boundary

- 検索結果と順位（`search`、`history-ranking`）、実行と失敗の原因（`actions`）、キー割り当て、モードの状態遷移、効果の種類（`keybindings-modes`）、索引と走査の状態（`index`、`watcher-scanner`）
- 警告の発生と、ログへの記録、保存先（`nfr`）
- マニフェストの管理（`nfr`。 本設計は、DPI の宣言を依頼する）


### Allowed Dependencies

- `search`（`SearchEngine`、`ResultSet`、`SearchOutcome`、`ItemInfo`、`Matcher`、`Query`）、`path-rules`（`Pattern`）、`actions`（`Selection`、`LaunchReport`、`ActionService`）、`keybindings-modes`（`Controller`、`Effect`、`KeyRouter`、`HotkeyService`）、`index`（`IndexSet`、状態）、`nfr` の `common`（`Section`、`Diag`、`Storage` のパス）
- `furler-win`: `windows-sys`（`Win32_Graphics_Gdi`、`Win32_UI_WindowsAndMessaging`、`Win32_UI_Shell`、`Win32_UI_Input_Ime`、`Win32_UI_HiDpi`、`Win32_UI_Controls`（バッファ描画とテーマの文字の描画を含む）、`Win32_Graphics_Dwm`、`Win32_System_Registry`（読み取りだけ）、`Win32_Globalization`）。 `furler-core` は、OS に依存せず、`unsafe` を使わない


### Revalidation Triggers

- `Effect` と `Action` の変更（`keybindings-modes`）
- `ResultSet`、`ItemInfo`、`SearchOutcome` の変更（`search`）
- `LaunchReport`、`LaunchError` の変更（`actions`）
- 行と状態の書式のキー、要素の種類の変更（既定の設定ファイル）
- マニフェストの DPI 宣言の変更（`nfr`）
- 外観の設定のキー、範囲、既定値の変更（既定の設定ファイル）
- 文字の装飾の規則のキー、`[ui.list]` と `[ui.status]` の `default_decoration`、`[ui.list] allow_plain_extension`、`[ui.input.label]` の変更（既定の設定ファイル、README）
- `Matcher`、`Query`（`search`）、`Pattern`（`path-rules`）、`ItemFlags`（`index`）の変更（検索語に一致した部分と、項目の条件が使う）


## Architecture

### Existing Architecture Analysis

実装はない。 PoC-06（前面化、ホットキー、IME）、PoC-09（操作モック。 オーナー描画の一覧、入力欄のサブクラス化、配色、表示形式 A、B、C、100 万件での応答）の結果が入力である。 SetForegroundWindow だけで、前面化の失敗は 0 件だった。 CorvusSKK では、変換中に入力欄の文字列が変わらず、確定後にだけ変わった。 入力から表示までは、中央値 0.11 ms、p95 1.61 ms、最大 17.81 ms（100 万件）だった。 常駐メモリ（プライベート）は、100 万件の索引を含めて 68〜70 MiB だった。 利用者は、表示形式 C（名前を左、パスを右端、拡張子を下線、制御文字をコードポイントの形）を選んだ。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Win[main window win]
    Edit[edit subclass]
    List[list view]
    Paint[paint]
    Icons[icon worker]
    Tray[tray]
    Ime[ime state]
    Safe[safe text]
    Fmt[row format]
    Theme[theme and font]
    Notice[notice center]
    Model[list model]
    Search[search engine]
    Ctl[controller]
    Win --> Edit
    Win --> List
    Win --> Tray
    Edit --> Ime
    Edit --> Ctl
    List --> Model
    List --> Paint
    Paint --> Fmt
    Fmt --> Safe
    Paint --> Theme
    Paint --> Icons
    Model --> Search
    Win --> Notice
```

- Selected pattern: 描画に必要な判断を、OS に依存しない関数（安全な変換、書式の解釈、配色、フォントの選択、一覧の状態）に分け、`furler-win` は、メッセージの処理と、GDI の描画だけを行う。 UI スレッドは、メッセージの処理だけを行い、検索、アイコンの取得、実行は、別のスレッドに任せる
- Domain/feature boundaries: 候補の行の文字列は、`safe_text` を必ず通る。 書式は、`safe_text` の結果を並べるだけで、迂回できない
- Steering compliance: GUI のフレームワークを使わない。 待機中に、周期のタイマーを持たない


### Technology Stack

- ウィンドウ: `WS_POPUP`、`WS_EX_TOOLWINDOW`（タスクバーと Alt+Tab に表示しない）、枠なし。 子ウィンドウ: `EDIT`（サブクラス化）、自前の一覧
- 描画: GDI（メモリ DC による二重バッファ）。 テキストは `TextOutW` と `GetTextExtentPoint32W`
- アイコン: `SHGetFileInfoW`（`SHGFI_SYSICONINDEX | SHGFI_SMALLICON`）で、システム イメージ リストの添字を、ワーカーで取得し、`ImageList_Draw` で描画する（公式文書: `SHGetFileInfo` は、バックグラウンドのスレッドから呼ぶ）
- 通知領域: `Shell_NotifyIconW`。 `TaskbarCreated` の登録メッセージで再追加する
- DPI: マニフェストで Per-Monitor v2。 `GetDpiForWindow`、`WM_DPICHANGED`
- 色: `GetSysColor`（`COLOR_WINDOW`、`COLOR_WINDOWTEXT`、`COLOR_HIGHLIGHT`、`COLOR_HIGHLIGHTTEXT`、`COLOR_GRAYTEXT`）、`SystemParametersInfoW(SPI_GETHIGHCONTRAST)`。 テーマは、レジストリの `AppsUseLightTheme` の読み取りと、`WM_SETTINGCHANGE`（`ImmersiveColorSet`）で判定する
- 依存の追加なし


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/ui/
├── mod.rs          # 公開の再エクスポート
├── messages.rs     # 検索語の拒否と実行の計画の拒否の定型文
├── settings.rs     # UiSettings（[ui]、[ui.icons]、[ui.warnings]、[ui.font]、[ui.colors]、[ui.window]、[ui.backdrop]、[ui.input]、[ui.list]、[ui.status] の外観の読み取り）、診断の種類
├── textstyle.rs    # 文字の装飾の型（ColorSpec、Attrs、Decor、Patch）。 最下層
├── safe_text.rs    # 制御文字と幅のない文字の可視化、拡張子の強調、省略（Seg は Decor を持つ）
├── decor.rs        # 文字の装飾の規則（解釈、適用、拡張子の補い、表示する色の決定）
├── rowfmt.rs       # 行と状態の書式（解析、検証、既定、配置）、Measure
├── theme.rs        # Palette、領域ごとの配色 Style、配色の決定、色の解析
├── style.rs        # 外観のスタイル（modern、classic）の既定値、角と背景の素材の決定、透かす領域とフレームの拡張の計算
├── fontcfg.rs      # 書体の選択（領域ごと、英数字と CJK）、大きさの検証、FontProbe、文字の分類と連なりの分割
├── listmodel.rs    # 候補の一覧の状態（選択、先頭の行、移動、スクロール、件数の表示）
├── layout.rs       # place_window（ウィンドウの位置と幅の決定）、寸法 Metrics と領域の配置 Layout の計算
├── winpos.rs       # モニターごとのウィンドウの位置（保存する距離、補正、ファイルの読み取りと書き込み）
├── ime.rs          # ImeState、検索を更新する条件
├── notice.rs       # NoticeCenter（最新の警告、総数、未表示）
└── status.rs       # 状態の表示の内容（モード、インデックス、件数、作成中）
crates/furler-win/src/ui/
├── mod.rs          # 公開（run）
├── app.rs          # 画面の状態（thread_local）。 寸法と配置は、core の layout を呼ぶ
├── window.rs       # メイン ウィンドウ、入力欄のサブクラス、一覧のマウス、メッセージ ループ
├── effects.rs      # 効果の実行、検索と実行の結果の取り込み、再読み込み、終了
├── services.rs     # 索引、監視、検索、履歴の組み立て（起動と再読み込みで共通）
├── instance.rs     # 単一インスタンス
├── placement.rs    # モニターの情報と識別子、外側の大きさ、タイトルバーの切り替え、保存した位置の読み込みと保存
├── paint.rs        # 領域の背景、入力ボックスの枠と背景、行と状態の GDI 描画（連なりの描画、省略、二重バッファ、装飾ごとのフォント）
├── gdi.rs          # システム色、ハイ コントラスト、ダーク判定、領域ごとのフォントの組の生成（飾りの組を遅延して作る）、連なりごとの文字列の測定
├── look.rs         # DWM の属性（ダーク モード、角、背景の素材）とフレームの拡張
├── icons.rs        # アイコンのワーカー
└── tray.rs         # 通知領域のアイコン、メニュー
crates/furler/res/furler.ico             # アイコン（新規に作成する）
```


### Modified Files

- `docs/specs/nfr/design.md`: マニフェストに、Per-Monitor v2 の DPI 宣言と、Common Controls の宣言（不要なら省く）を持たせる（`ui/7.2`）
- `crates/furler-core/src/search/matcher.rs`: `Matcher::hit_ranges` を足す（要件 14.6）。 既存の契約は変えない
- `crates/furler-core/src/rules/pattern.rs`: `Pattern::find_ranges` を足す（要件 14.6）。 既存の契約は変えない。 実装のときに、`search` と `path-rules` の設計書に、追加のメソッドを 1 行ずつ足す
- `crates/furler-core/src/ui/settings.rs`: `[ui.list]` の `default_decoration`、`allow_plain_extension`、`[ui.status] default_decoration`、`[ui.input.label]` の読み取りと、`UiDiag` の `ExtPlainRestored`（`ui.ext_plain_restored`）を足す
- `crates/furler-core/src/ui/rowfmt.rs`、`safe_text.rs`、`crates/furler-win/src/ui/gdi.rs`、`paint.rs`、`window.rs`: `Elem`、`Seg`、`Atom`、`Measure`、`FontStyle` の変更（要件 14）

> 依存の向きは、`textstyle` ← `safe_text` ← `decor` ← `rowfmt` ← `listmodel`・`status`、`theme`・`fontcfg` ← `settings` である。 `furler-win` は、`furler-core` の型を使う。 逆向きに参照しない。


## System Flows

### 呼び出しから表示まで

```mermaid
sequenceDiagram
    participant H as hotkey
    participant W as main window
    participant C as controller
    participant S as search engine
    H->>W: show request
    W->>W: foreground monitor work area
    W->>W: position and SetForegroundWindow
    W->>C: reset
    W->>W: clear edit and selection
    W->>S: submit empty query
    S-->>W: result set
    W->>W: paint rows
```

- 表示の要求は、ウィンドウの位置と前面化を先に行い、検索は、表示の後に非同期で行う（100 ms の予算。 `nfr/3.3`）
- 前面にできなかった場合（`GetForegroundWindow` が自分でない）は、ウィンドウを表示したまま、通知領域のアイコンを点滅させる（要件 1.4）


### 入力から候補の更新まで

```mermaid
sequenceDiagram
    participant E as edit
    participant I as ImeState
    participant S as search engine
    participant L as list
    E->>I: EN_CHANGE
    I-->>E: update or skip
    E->>S: submit request seq n
    S-->>L: outcome via WM_APP
    L->>L: keep latest seq only and paint
```


## Requirements Traceability

- 1.1（V2）: `window.rs` が表示し、入力欄にフォーカスを置く。 確認: 実機の操作
- 1.2（V2）: 表示のたびに、入力欄を空にする。 確認: 実機の操作
- 1.3（V2）: `window.rs` が、前面のウィンドウのあるモニターの作業領域で、位置を決める。 確認: 実機の操作、T-place
- 1.4（V2）: 前面化の失敗で、通知領域のアイコンを点滅させる。 確認: 実機の操作
- 1.5（V2）: `WS_EX_TOOLWINDOW`。 確認: 実機の操作
- 1.6（V2）: `close_on_blur`（既定は `false`）。 確認: 実機の操作
- 1.7（V2）: 実行の成功で非表示にする。 確認: 実機の操作
- 1.8（V2）: 実行の失敗で、ウィンドウを閉じずに示す。 確認: 実機の操作
- 1.9（V2）: 名前つきミューテックスと、既存のウィンドウへの通知。 確認: 実機の操作
- 2.1（V2）: `EN_CHANGE` で検索を更新する。 確認: 実機の操作
- 2.2（V2）: `ImeState` が、変換中は更新せず、確定後に更新する。 確認: 実機の操作、T-ime
- 2.3（V2）: 変換中の Enter を、IME が処理する（`VK_PROCESSKEY`）。 確認: 実機の操作
- 2.4（V2）: 標準の `EDIT` の編集操作。 確認: 実機の操作
- 3.1（V2）: `rowfmt` の既定の書式（名前、パス）。 確認: 実機の表示
- 3.2（V2）: `icons.rs` が、システム イメージ リストの添字を取得する。 確認: 実機の表示
- 3.3（V2）: `[ui.icons] enabled`。 確認: 実機の表示
- 3.4（V2）: `[ui.list] rows`（1〜30）。 確認: 実機の表示、T-settings
- 3.5（V2）: `listmodel` のスクロール。 確認: 実機の表示、T-list
- 3.6（V2）: 現在の候補の強調と、選択の記号。 確認: 実機の表示
- 3.7（V2）: 「No matches」の表示。 確認: 実機の表示
- 3.8（V2）: 総数と上位の件数の表示。 確認: 実機の表示、T-status
- 3.9（V2）: 状態の表示。 確認: 実機の表示
- 3.10（V2）: 状態の書式の `mode`、`index`。 確認: 実機の表示
- 3.11（V2）: マウスのクリックとダブルクリック。 確認: 実機の操作
- 3.12（V2）: 引数入力モードの表示。 確認: 実機の表示
- 3.16（V2）: 方法の一覧の表示（行、状態の行の `External Launcher`、マウスの無視）。 確認: 実機の表示
- 3.17（V2）: 方法が 2 つ以上のときのラベル。 確認: 実機の表示
- 3.13（V2）: クリックの後に、入力欄へフォーカスを戻す。 確認: 実機の操作
- 3.14（V2）: 拡張子ごとの判定と、`SHGFI_USEFILEATTRIBUTES` による取得。 確認: PoC-14、実機の表示
- 3.15（V2）: `SHChangeNotifyRegister` の通知で、保持を捨てる。 確認: 実機の操作
- 4.1（V1）: `safe_text` の双方向制御文字。 確認: T-safe
- 4.2（V1）: `safe_text` の対象文字の一覧と、ZWJ と ZWNJ の規則。 確認: T-safe
- 4.3（V2）: 行ごとの方向の隔離（`TextOutW` の左から右の指定と、方向制御文字を可視化した文字列）。 確認: 実機の表示
- 4.4（V2）: 既定の拡張子の下線と、規則の結果が区別を失う場合の補い（要件 14.10）。 補いをなくすのは、`allow_plain_extension` だけ（要件 14.11）。 確認: 実機の表示、T-decor
- 4.5（V1）: 拡張子を優先する省略。 確認: T-safe
- 4.6（V1）: 孤立したサロゲートの代替の文字と、元の名前の保持。 確認: T-safe
- 4.7（V1）: 表示の変換が、元の名前を変更しない。 確認: T-safe
- 4.8（V2）: Unicode の描画（`TextOutW`）。 確認: 実機の表示
- 5.1（V2）: `NoticeCenter` の最新の警告と総数の表示。 確認: 実機の表示、T-notice
- 5.2（V2）: 非表示の間の警告の、次の表示での提示。 確認: 実機の表示、T-notice
- 5.7（V2）: 保存の再開による、保存の失敗の警告の取り下げ。 確認: T-notice（`resolve`）、実機の表示
- 5.8（V2）: 読めないフォルダーの警告の、表示の時間による取り下げと、設定。 確認: T-notice（`tick`）、T-settings、実機の表示
- 5.3（V2）: 状態の行のエラーの表示と、前回の結果の維持。 確認: 実機の表示
- 5.10、5.11、5.12、5.13（V2）: 状態の行の一時の表示、500 ミリ秒の後の `Starting...`、状態の領域を表示しない設定、呼び出しキーの案内。 確認: T-message（文の選択と配置）、実機の表示
- 5.4（V2）: `LaunchError` の定型文の表示。 確認: 実機の表示
- 5.5（V2）: 履歴の消去の確認の表示。 確認: 実機の操作
- 5.9（V2）: External Launcher モードを開始できなかったときの理由の表示（`messages::external_launcher_unavailable_text`。 試験は、文言の分岐）。 確認: 実機の表示
- 5.6（V2）: 通知領域のメニューの「Open data folder」で、ログのあるフォルダーを開く。 確認: 実機の操作
- 6.1（V2）: `tray.rs` が `NIM_ADD`。 確認: 実機の表示
- 6.2（V2）: アイコンのクリックでウィンドウを表示する。 確認: 実機の操作
- 6.3（V2）: メニューの 5 項目。 確認: 実機の操作
- 6.4（V2）: 「Quit」で `Effect::Quit`。 確認: 実機の操作
- 7.1（V2）: `theme.rs` と `style.rs` の配色（`classic` のライトはシステムの色）。 確認: 実機の表示、T-theme、T-uistyle
- 7.2（V2）: `WM_DPICHANGED` で、フォントとアイコンの大きさを再計算する。 確認: 実機の表示
- 7.3（V2）: `fontcfg` の選択。 確認: 実機の表示、T-font
- 7.4（V2）: `[ui.colors]` の指定色。 確認: 実機の表示、T-theme
- 7.5（V1）: 不正な大きさ、色を、既定にして警告する。 確認: T-settings、T-theme
- 7.6（V2）: 書体がすべてない場合の警告。 確認: 実機の表示、T-font
- 7.7（V2）: 再読み込みで、フォントと色を反映する。 確認: 実機の操作
- 7.8（V2）: 指定がないとき、OS のアプリのテーマに合わせる。 確認: 実機の表示、T-theme
- 7.9（V2）: `theme = "light"` と `"dark"`。 確認: 実機の表示、T-theme
- 7.10（V2）: `WM_SETTINGCHANGE` で、再起動せずに切り替える。 確認: 実機の操作
- 8.1（V2）: `[[ui.list.line]]` の書式の描画。 確認: 実機の表示
- 8.2（V3）: 要素の種類と TOML の表記を、本設計に定めること。 確認: 文書の照合
- 8.3（V2）: 要素のキー（色、飾り（太字、斜体、下線、取り消し線）、前後の文字列、最大の桁数、省略の位置）。 文字の一部への飾りは、要件 14。 確認: 実機の表示、T-rowfmt
- 8.4（V2）: 複数行の書式。 確認: 実機の表示
- 8.5（V2）: 既定の書式。 確認: 実機の表示
- 8.6（V1）: 不正な書式を、既定にして警告する。 確認: T-rowfmt
- 8.7（V1）: 書式で無効にできない安全な表示（制御文字の可視化、拡張子を省略しないこと）。 拡張子の強調は、要件 4.4、14.10、14.11 に従う。 確認: T-rowfmt
- 8.8（V2）: 状態の書式。 確認: 実機の表示
- 8.9（V2）: 再読み込みで、書式を反映する。 確認: 実機の操作
- 8.10、8.11（V1）: 要素 `kind` と `filter`。 確認: 「要件 8.10、8.11」の試験
- 9.1（V2）: `settings`、`theme`、`fontcfg`、`style` が、領域ごとの指定を、全体の指定、スタイルとテーマの既定値、OS の順に引き継ぐ。 確認: 実機の表示、T-style、T-font
- 9.2（V2）: `fontcfg` の `face` と `cjk_face`。 `paint.rs` が、連なりごとに書体を選ぶ。 確認: 実機の表示、T-script
- 9.3（V1）: `fontcfg::script_of` と `split_runs`。 確認: T-script
- 9.4（V2）: 入力欄の書体は `face` だけ。 `cjk_face` は読まない。 確認: 実機の表示
- 9.5（V2）: `theme::resolve_style` の領域ごとの色。 確認: 実機の表示、T-style
- 9.6（V1）: ハイ コントラストでは、利用者の色を使わない。 確認: T-style
- 9.7（V2）: `[ui.window]`、`[ui.input]`、`[ui.list]`、`[ui.status]` の余白。 確認: 実機の表示
- 9.8（V1）: `layout::metrics` と `layout::compute_layout`。 確認: T-metrics
- 9.9（V1）: 範囲外、型と形式の誤りを、引き継ぎ先の値にして警告する。 確認: T-settings
- 9.10（V2）: 領域ごとの書体がすべてない場合の警告。 確認: 実機の表示、T-font
- 9.11（V2）: 再読み込みで、資源、寸法、ウィンドウの大きさと位置を作り直す。 確認: 実機の操作
- 9.12（V2）: `classic` の既定の値が、従来の固定値と同じ（ラベルの間隔は、`pad` から `label_gap` に置き換えて、既定で同じ）。 確認: 実機の表示、T-metrics
- 9.17（V2）: `[ui.status] visible` の読み取りと、`compute_layout` の状態の領域の除去。 確認: T-settings、T-metrics、実機の表示
- 9.16（V1）: `[ui.input] label_gap` の読み取りと、`compute_layout` の入力欄の左端。 確認: T-settings、T-metrics
- 9.13（V2）: 領域の文字の高さを、2 つの書体の、上の最大と下の最大の和にし、基線を揃える。 確認: 実機の表示、T-metrics
- 9.14（V2）: `EDIT` を入力ボックスの内側に置く。 確認: 実機の操作
- 10.1（V1）: `[ui.window] remember_position`、`title_bar`。 確認: T-settings
- 10.2（V2）: `WM_NCHITTEST`。 確認: 実機の操作
- 10.3（V2）: 部品の領域は `HTCLIENT`。 確認: 実機の操作
- 10.4（V2）: 保存が無効のとき、`plan_placement` の位置。 確認: 実機の操作
- 10.5（V2）: `WM_EXITSIZEMOVE` で保存する。 確認: 実機の操作
- 10.6（V2）: `plan_placement` が保存した位置を使う。 確認: 実機の操作
- 10.7（V1）: `to_saved`、`to_placement`。 確認: T-winpos
- 10.8（V1）: `PositionTable` が、接続されていないモニターの項目を保持する。 確認: T-winpos
- 10.9（V1）: `PositionTable::parse`。 確認: T-winpos
- 10.10（V2）: `WS_CAPTION | WS_SYSMENU`。 確認: 実機の表示
- 10.11（V2）: `AdjustWindowRectExForDpi` で、外側の大きさを求める。 確認: 実機の表示
- 10.12（V2）: `WM_CLOSE` の既存の処理。 確認: 実機の操作
- 10.13（V2）: `apply_reloaded_look`。 確認: 実機の操作
- 10.14（V2）: 移動中の `WM_DPICHANGED`。 確認: 実機の操作（異なる DPI の 2 枚のモニター）
- 10.15（V2）: `DWMWA_USE_IMMERSIVE_DARK_MODE`（`look.rs`。 要件 13.11）。 確認: 実機の表示（ダークとライトのテーマ、ハイ コントラスト）
- 13.1〜13.19: 「要件 13: 外観のスタイル、角、背景の素材」の節の「要件との対応」
- 14.1〜14.17: 「要件 14: 文字の装飾」の節の「要件との対応」
- 11.1〜11.12: 「要件 11: アイコンの大きさと、行と入力欄の高さ」の節の「要件との対応」
- 12.1〜12.16: 「要件 12: アイコンの縮小の方式と、縮小した画像の保持」の節の「要件との対応」
- 15.1〜15.12: 「要件 15: Windows の色への追従」の節の「要件との対応」
- 16.1〜16.13: 「要件 16: Windows 11 のデザイン ガイドに合わせた既定の外観」の節の「要件との対応」
- 17.1〜17.11: 「要件 17: ウィンドウの透過」の節の「要件との対応」
- 9.15（V1）: `[ui.list.font] same_as_input`。 一覧の `face` と `size` の引き継ぎ先を、入力ボックスの解決後の値にする。 確認: T-font


## Components and Interfaces

- `settings`（core）: `[ui]` と外観の読み取り。 要件: 3.3、3.4、7.5、9.1、9.7、9.9。 依存: `common::config_read`（P0）。 契約: Service
- `safe_text`（core）: 安全な表示。 要件: 4.1、4.2、4.5〜4.7。 依存: なし。 契約: Service
- `rowfmt`（core）: 書式。 要件: 8.1〜8.8、3.1。 依存: `safe_text`（P0）、`common::config_read`（P0）。 契約: Service
- `theme`、`fontcfg`（core）: 配色とフォントの決定、文字の分類。 要件: 7.1、7.3〜7.6、7.8、7.9、9.1〜9.6、9.10。 依存: `style`（P0）。 契約: Service
- `textstyle`（core）: 文字の装飾の型（`ColorSpec`、`Attrs`、`Decor`、`Patch`）。 要件: 14.1、14.5。 依存: なし。 契約: State
- `decor`（core）: 文字の装飾の規則の解釈、拡張子の補い、表示する色の決定。 要件: 4.4、14.1〜14.11、14.16、14.17。 依存: `textstyle`（P0）、`safe_text`（P0）、`rules::Pattern`（P0）、`search::Matcher`（P1）、`index::ItemFlags`（P0）、`theme::Palette`（P0）。 契約: Service
- `style`（core）: 外観のスタイルの既定値、角と背景の素材、透かす領域。 要件: 13.1〜13.4、13.6、13.7、13.10、13.12。 依存: なし。 契約: Service
- `look`（win）: DWM の属性とフレームの拡張。 要件: 10.15、13.5、13.6、13.9、13.11、13.13。 依存: `style`（P0）、`windows-sys`（P0）。 契約: Service
- `listmodel`、`status`、`layout`（core）: 一覧の状態、状態の表示の内容、ウィンドウの位置、寸法と配置。 要件: 1.3、3.5、3.6、3.8、3.9、3.10、9.7、9.8、9.12、9.13。 依存: `search::ResultSet`（P0）。 契約: State
- `ime`（core）: 検索を更新する条件。 要件: 2.2。 依存: なし。 契約: State
- `notice`（core）: 警告の保持。 要件: 5.1、5.2。 依存: `common::diag`（P0）。 契約: State
- `window`、`edit`、`list`、`paint`（win）: ウィンドウと描画。 要件: 1、2、3、4.3、4.4、14.1、14.7、14.12、14.13、14.16。 依存: core の各部（P0）、`key_input`（P0）。 契約: Event
- `icons`（win）: アイコンの取得。 要件: 3.2。 依存: `windows-sys`（P0）。 契約: Service
- `tray`（win）: 通知領域。 要件: 6。 依存: `windows-sys`（P0）。 契約: Service


### core

#### settings

```toml
[ui]
close_on_blur = false           # 他のウィンドウがアクティブになったとき、閉じる
theme = "system"                # "system"、"light"、"dark"
style = "modern"                # "modern"（既定）、"classic"（要件 13）
ime_live = false                # true のとき、変換中も検索を更新する

[ui.list]
rows = 10                       # 候補の行数（1〜30）

[ui.icons]
enabled = true                  # アイコンの表示

[ui.font]
face = ["Yu Gothic UI", "Meiryo UI"]   # 先頭から順に、インストールされているものを使う。 省略時はスタイルの書体（classic は OS のフォント）
size = 10                              # ポイント（6〜72。 0.1 単位の小数を受け付ける）。 省略時はスタイルの大きさ（classic は OS のフォントの大きさ）

[ui.colors]                     # "#RRGGBB"。 省略した色は、スタイルとテーマの色
background = "#202020"
foreground = "#E0E0E0"

[ui.list.selection]             # 選択した行の色
background = "#264F78"
foreground = "#FFFFFF"
```

- 値の誤り（型、範囲、書式）は、その項目だけ既定にして警告する（`nfr/5.6`。 要件 7.5）。 `theme` の未知の値は、`"system"` にして警告する
- `ime_live` は、要件の概要が述べる「変換中の更新を設定で選べる」ための設定である。 既定は、要件 2.2 のとおり、変換中に更新しない


#### safe_text

```rust
pub enum Style { Plain, Ext, Mark }                          // 通常、拡張子、可視化した記号
pub struct Seg { pub text: String, pub style: Style, pub decor: Decor }   // decor は textstyle（要件 14）
pub struct Rendered { pub segs: Vec<Seg> }
pub fn render_name(name: &str) -> Rendered;                  // 名前: 可視化し、拡張子に Ext を付ける
pub fn render_dir(path: &str) -> Rendered;                   // パス: 可視化だけ（拡張子の強調なし）
pub fn name_from_utf16_display(units: &[u16]) -> String;     // 孤立したサロゲートを U+FFFD にする（表示専用）
pub fn truncate(r: &Rendered, max_cols: usize, from: TruncateFrom, ellipsis: &str, keep_ext: bool) -> Rendered;
pub fn cell_width(c: char) -> usize;                         // 半角 1、全角 2
```

- 可視化の記号は、`‹U+202E›` の形（コードポイントを 16 進数の大文字で、4 桁以上）である。 利用者が選んだ形式（C）である。 `Style::Mark` で描画し、通常の文字と、色で区別する
- 可視化する文字（要件 4.1、4.2）は、次のとおりである。 制御文字（U+0000〜001F、007F〜009F）、行と段落の区切り（U+2028、2029）、双方向制御文字（U+061C、200E、200F、202A〜202E、2066〜2069）、幅のない文字と結合の制御（U+00AD、034F、115F、1160、180E、200B、2060〜2064、206A〜206F、3164、FEFF、FFA0）、タグ文字（U+E0000〜E007F）、非文字（U+FDD0〜FDEF、FFF9〜FFFB、各面の末尾の FFFE と FFFF）。 ZWJ（U+200D）と ZWNJ（U+200C）は、後述の規則による
- ZWJ は、前後が絵文字（U+1F300〜1FAFF、2600〜27BF、1F1E6〜1F1FF、2B00〜2BFF）のとき、ZWNJ は、前後が ZWNJ を使う文字（U+0600〜06FF、0750〜077F、0900〜0DFF）のとき、可視化しない。 それ以外では、可視化する（PoC-04 の方式 c。 31 事例で、見逃し 0 件、正当な事例の失敗 0 件）
- 拡張子は、最後の `.` 以降である。 先頭の `.` だけの名前（`.gitignore`）は、拡張子なしとして扱う。 可視化した記号が、拡張子の中に入る場合は、記号の後ろも拡張子に含める
- 省略（`truncate`）は、列（`cell_width` の合計）で数える。 名前では、拡張子を省略せず、拡張子の前の部分から削る。 拡張子の後ろの記号は、幅に余裕があるときだけ残す。 結合文字と、ZWJ で連なる絵文字は、途中で切らない。 パス（`TruncateFrom::Start`）は、末尾を残して、先頭を省略する
- 入力は、`index` が置換して保持する UTF-8 の名前である。 `ui` は、元の UTF-16 を表示に使わない。 検索と実行は、`index` の元の名前を使う（要件 4.6、4.7）


#### rowfmt

```toml
[[ui.list.line]]                                   # 行。 複数書くと、候補 1 件が複数行になる
elements = [
  { type = "mark", suffix = " " },
  { type = "icon" },
  { type = "name", max_width = 60 },
  { type = "fill" },
  { type = "dir", color = "dim", truncate = "start" },
]

[[ui.status.line]]
elements = [
  { type = "mode", suffix = " " }, { type = "index", prefix = "[", suffix = "]" },
  { type = "fill" }, { type = "notice", suffix = "  ", max_width = 36 }, { type = "selection", suffix = "  " }, { type = "count" }, { type = "state", prefix = " " },
]
```

- 候補の行の要素の種類: `mark`（選択の記号。 選択されていれば `*`、そうでなければ同じ幅の空白）、`icon`、`name`、`dir`、`kind`（項目の種類。 要件 8.10）、`text`（固定の文字列。 `text` キー）、`space`（`width` 桁の空白）、`fill`（残りの桁を埋める空白）
- 状態の行の要素の種類: `mode`（検索モード。 実行モードでは `Run`、引数入力モードでは `Args`、External Launcher モードでは `External Launcher`）、`index`（インデックスの名前）、`count`（一致の総数。 総数が 1,000 を超えるときは、`1234 (top 1000)`）、`state`（`Indexing...`、`Scanning...`、`Rebuilding...`）、`selection`（選択した件数）、`notice`（警告の最新と総数）、`filter`（種類の絞り込み。 要件 8.11）、`text`、`space`、`fill`
- 共通のキー: `color`（`"#RRGGBB"` または、テーマの役割 `"dim"`、`"accent"`）、`bold`（真偽）、`prefix`、`suffix`（値があるときだけ表示する）、`max_width`（桁。 1 以上）、`ellipsis`（既定は `…`）、`truncate`（`"end"`、`"start"`、`"middle"`。 `name` は、拡張子を残すため、`"end"` だけ）。 `text` の `text` キー、`space` の `width` キーは、その種類だけで使える
- 使えないキーの例: `ext_style`、`safe`（制御文字の可視化と、拡張子を省略しないことを、書式で無効にするキーは存在しない。 要件 8.7）。 `underline`、`italic`、`strike` は、要素のキーとして使える（要件 14）
- 検証（要件 8.6）: 未知の要素の種類、その種類で使えないキー、値の型の誤り、`max_width` が 0 以下、行が 0 件、`fill` が 1 行に 2 つ以上、を、書式全体の誤りとして扱う。 誤りの書式は、既定の書式にして警告する（候補の行と状態の行は、それぞれ別に扱う）。 `mark` と `name` のない候補の行は、有効である
- 既定の候補の行は、`mark`（`suffix = " "`）、`icon`、`name`、`fill`、`dir`（`color = "dim"`、`truncate = "start"`）の 1 行である（案 C）。 既定の状態の行は、上の例のとおりである。 `notice` は、既定の行に含める（要件 5.1、5.2。 含まれていなかったため、警告が、ログにだけ残っていた。 実機で判明: 2026-11-16）。 長い警告が他の要素と重ならないよう、`max_width = 36` で省略する。 全文は、ログにある（要件 5.6）
- 配置: 要素を左から並べ、`fill` で、残りの桁を埋める。 幅が足りないとき、`max_width` のない `dir`、`name`、`max_width` のある `dir`、`notice`、`index` の順に、削る（`dir` を先に省略する。 後ろの 2 つは、状態の行で、右端の件数と作業の状態を残すため）。 `name` は、拡張子を残して削り、それでも足りないときは、`dir` を 0 桁にする。 描画は、行の領域（`paint_lines` の `area`）で切り取り、領域の外へ描かない。 External Launcher モードの間、`count` は、方法の一覧の件数にせず、直前の検索結果の件数のままにする（要件 3.16）。 幅は、`Measure` トレイト（`fn width(&self, s: &str, attrs: Attrs) -> i32`。 画素。 要件 14.13）で測る。 `max_width` は、桁（`cell_width`）で数える


#### theme と fontcfg

```rust
pub struct Palette { pub bg: Rgb, pub fg: Rgb, pub sel_bg: Rgb, pub sel_fg: Rgb, pub dim: Rgb, pub accent: Rgb, pub mark: Rgb }
pub struct SysColors { pub window: Rgb, pub window_text: Rgb, pub highlight: Rgb, pub highlight_text: Rgb, pub gray_text: Rgb }
pub fn resolve_palette(theme: ThemeSetting, os_dark: bool, high_contrast: bool, sys: &SysColors, user: &UserColors) -> Palette;
pub fn parse_color(s: &str) -> Result<Rgb, ColorError>;

pub trait FontProbe { fn is_installed(&self, face: &str) -> bool; }
pub struct FontChoice { pub face: Option<String>, pub points: Option<f32> }
pub fn choose_font(cfg: &FontConfig, probe: &dyn FontProbe, bag: &mut DiagBag) -> FontChoice;
```

- 配色の決定: ハイ コントラストが有効なら、システムの色だけを使う（利用者の色も、テーマも使わない。 読めることを優先する）。 そうでなければ、スタイルが `modern` なら、テーマのライトとダークに応じた `modern` の配色（「要件 13」の節）を使う。 `classic` なら、テーマが `light` ならシステムの色、`dark` なら組み込みのダークの配色、`system` なら OS のアプリのテーマに従う（ライトならシステムの色、ダークなら組み込みのダークの配色）。 その上に、利用者が指定した色を、項目ごとに重ねる（要件 7.1、7.4、7.8、7.9）。 組み込みのダークの配色は、背景 `#202020`、文字 `#E0E0E0`、選択の背景 `#264F78`、選択の文字 `#FFFFFF`、`dim` `#9A9A9A`、`accent` `#4FC1FF`、記号 `#FFB454` である（案。 実機で調整する）
- システムの色が、ダーク モードに追従するかは、公式文書にない（不明）。 そのため、ダークの配色を組み込みで持つ
- フォント: `face` を先頭から `is_installed` で確認し、最初にあるものを使う。 一部がない場合は、警告せずに、次を使う。 すべてない場合は、スタイルの書体、なければ OS のフォント（`SPI_GETNONCLIENTMETRICS` のメッセージ フォント）を使い、警告する（要件 7.6）。 `size` が範囲外または数値でない場合は、既定（OS の大きさ）にして警告する（要件 7.5）。 グリフがない文字は、GDI のフォント リンクに任せる（実装が複雑になる場合は、行わない）


#### 外観の設定

領域は、入力ボックス（`input`）、候補の一覧（`list`）、状態（`status`）の 3 つである。 ウィンドウ全体（`window`）は、余白と枠だけを持つ。

```toml
[ui.font]                       # 全領域の既定
face = ["Consolas"]             # 英数字などの書体。 先頭から、インストールされている最初のものを使う
cjk_face = ["BIZ UDGothic", "Yu Gothic UI"]   # CJK の文字の書体。 省略時は face
size = 10                       # ポイント（6〜72）

[ui.colors]                     # "#RRGGBB"。 全領域の既定
background = "#202020"          # 既存
foreground = "#E0E0E0"          # 既存
dim = "#9A9A9A"                 # 目立たせない文字（パスなど）
accent = "#4FC1FF"              # 強調、入力ボックスのラベル
mark = "#FFB454"                # 可視化した記号、エラー
border = "#9A9A9A"              # ウィンドウの枠

[ui.window]                     # 寸法は、96 DPI の画素。 表示するモニターの DPI に合わせて拡大する
padding = 8                     # ウィンドウの縁から中身まで。 枠の太さを含む（0〜64）
border_width = 1                # 枠の太さ（0〜8。 0 は枠なし）
gap = 4                         # 入力ボックス、一覧、状態の間（0〜32）
remember_position = false       # true: 移動した位置を、モニターごとに保存し、次の表示で使う（要件 10。 既定は無効）
title_bar = false               # true: タイトルバー（タイトルと閉じるボタン）を表示する（要件 10。 既定は無効）

[ui.input]
padding_x = 6                   # 入力ボックスの内側。 枠から文字まで（0〜32）
padding_y = 6                   # 同（0〜32）
[ui.input.font]                 # face、size
[ui.input.colors]               # background、foreground、border、label

[ui.list]
row_padding = 3                 # 候補 1 件の上下の余白（0〜16）
line_spacing = 6                # 1 行の文字の高さに足す高さ（0〜32）
[ui.list.font]                  # face、cjk_face、size、same_as_input
same_as_input = false           # true: face と size の引き継ぎ先を、入力ボックスの書体と大きさにする
[ui.list.colors]                # background、foreground、dim、accent、mark、hover_background
[ui.list.selection]             # background、foreground（選択した行の色。 要件 15）。 ほかのキーは、要件 15、16 の節

[ui.status]                     # 既存の書式（[[ui.status.line]]）と同じ表
row_padding = 3                 # 状態の上下の余白（0〜16）
line_spacing = 6                # （0〜32）
[ui.status.font]                # face、cjk_face、size
[ui.status.colors]              # background、foreground、dim、accent、mark
```

- 引き継ぎの順序: 領域の指定、全体の指定（`[ui.font]`、`[ui.colors]`、`[ui.window]`）、スタイルとテーマの既定値（「要件 13」の節）、OS の色とフォントの順に、項目ごとに決める（要件 9.1、13.2）。 `face` と `cjk_face` は、別の項目として引き継ぐ。 `size` も同じ
- `[ui.list.font] same_as_input = true` のとき、一覧の `face` と `size` の引き継ぎ先は、全体の指定でなく、入力ボックスの解決後の値（入力ボックスの指定、全体の指定、OS の順に決めた結果）になる。 順序は、一覧に書いた項目、入力ボックスの解決後の値、の順である。 `cjk_face` は、入力ボックスが使わないため、対象外で、一覧の指定、全体の指定の順に決める。 入力ボックスの書体がインストールされていない警告は、入力ボックスの分だけ出す（一覧で重ねない）。 `same_as_input` が真偽値でない場合は、`false` にして警告する。 状態の領域には、この指定を設けない（要件 9.15）
- `cjk_face` を省略した設定では、`face` が全文字に使われる。 `face` だけの既存の設定は、従来と同じに動く。 `[ui.input.font]` は `cjk_face` を読まない（要件 9.4）。 指定した場合は、未知の項目の警告（`nfr/5.5`）が出る
- 領域の意味のない項目は読まない。 入力ボックスの色は `background`、`foreground`、`border`、`label`（既定は、ウィンドウの背景、文字、全体の `border`、`accent`。 `modern` の背景は、スタイルの入力ボックスの背景）。 状態の色は `background`、`foreground`、`dim`、`accent`、`mark`。 一覧と状態の領域は、それぞれの `background` で塗り、領域の間（`gap`）と余白は、ウィンドウの背景（全体の `background`、またはスタイルとテーマの色）のままにする
- `[ui.status]` の書式の読み取り（`read_status_format`）は、`line` だけを読む。 `line` のない表は、書式の指定ではないため、既定の書式を使い、警告しない（`[ui.list]` も同じ）。 `font`、`colors`、`row_padding`、`line_spacing` は、画面の設定の読み取りが読み、「読んだ」と記録する。 記録がないと、未知の項目の警告が出る
- 範囲外の数値、数値でない値、`#RRGGBB` でない色は、その項目だけ、引き継ぎ先の値にして警告する（要件 9.9）。 余白と大きさの範囲外、型の誤りは、共通の `config.invalid_value`（他の設定と同じ）、色の形式の誤りは、`ui.color_invalid` で警告する。 診断の詳細に、キーのパス（`ui.input.padding_x` など）を含める
- 状態の領域の非表示（要件 9.17）: `[ui.status] visible`（真偽値。 既定 `true`）。 `compute_layout` に `status_visible` を渡し、偽のとき、状態の領域の高さを 0 にし、その前の間隔（`gap`）も足さない（`Layout::status` は、高さ 0 の長方形）。 ウィンドウの高さは、その分だけ低くなる。 描画は、状態の高さが 0 のとき、状態の領域を塗らず、文字も描かない。 状態の文字の内容を作る処理（`status`）は、変えない。 通知は、状態の領域が出す表示で、非表示のとき、利用者には見えない。 ログへの記録（`[ui.warnings] unreadable` の「ログだけ」と同じ）は、変えない。 理由: 状態の領域を持たない、最小の表示にしたいため。 利用者の操作に対する文は、非表示の設定でも示す（「状態の行の一時の表示」）。 `[ui.status]` の書式の読み取り（`read_status_format`）は `line` だけを読み、`visible` は、画面の設定の読み取りが読み、「読んだ」と記録する（記録がないと、未知の項目の警告が出る）
- ラベルと入力欄の間隔（要件 9.16）: `[ui.input] label_gap`（0〜32、既定 8。 96 DPI の画素）。 `Metrics::input_label_gap` に、DPI で拡大した値を持ち、`compute_layout` が、ラベルの幅 `label_w` が 0 より大きいときだけ、入力欄の左端を `ラベルの左端 + label_w + input_label_gap` にする（`label_w` が 0 のときは、従来と同じ）。 `label_w`（`window.rs` の `label_width`）は、ラベルの文字の幅だけにする。 従来は、ウィンドウの余白 `pad` を足していた（既定 8 で、これがラベルと入力欄の間隔だった）。 `label_gap` に置き換えたため、足さない。 足すと、既定で 16、`padding = 64` で 64 以上の間隔になる。 入力欄の幅は、その分だけ狭くなる（下限は従来と同じ）。 通常のモードは、ラベルがないため、影響を受けない。 理由: ラベルの文字（`Args: firefox.exe`）と入力した文字が、続いて見えるため（`firefox.exe-p`）。 既定の 8 は、ラベルと入力した文字を、見分けられる程度の間隔として選んだ値で、実機の表示で調整する。 ラベルの幅を広げる方法（ラベルの末尾に空白を足す）は、フォントの幅に依存し、DPI で拡大する数値の設定にならないため、採用しなかった
- `classic` の既定値は、従来の固定値と同じである（要件 9.12）。 `modern` の既定値は、「要件 13」の節の表に従う。 `classic` の値: `padding` 8（枠を含む縁から中身まで）、`border_width` 1、`gap` 4、`padding_x` 6、`padding_y` 6、`row_padding` 3、`line_spacing` 6。 理由: 設定がなければ、見た目を変えないため。 余白と枠の太さの関係は、中身の位置を `max(padding, border_width)` にする（枠が余白より太い場合に、枠に重ならないため）


##### 書体と文字の分類

```rust
pub enum Script { Cjk, Other }
pub fn script_of(c: char) -> Script;                       // コードポイントだけで決まる（要件 9.3）
pub fn split_runs(s: &str) -> Vec<(Script, std::ops::Range<usize>)>;   // 同じ分類が続く文字の連なり。 バイトの範囲
pub struct AreaFonts { pub latin: FontChoice, pub cjk: FontChoice }
pub struct FontSources<'a> { pub global: &'a FontConfig, pub input: &'a FontConfig, pub list: &'a FontConfig, pub list_same_as_input: bool, pub status: &'a FontConfig }
pub struct AreaFontSet { pub input: AreaFonts, pub list: AreaFonts, pub status: AreaFonts }
pub fn resolve_fonts(src: &FontSources<'_>, probe: &dyn FontProbe, bag: &mut DiagBag) -> AreaFontSet;
```

- CJK の範囲（Unicode）: ひらがなとカタカナ（U+3040〜30FF）、CJK の記号と句読点（U+3000〜303F）、注音字母（U+3100〜312F）、ハングル互換字母（U+3130〜318F）、囲み CJK 文字と互換（U+3200〜33FF）、CJK 統合漢字拡張 A（U+3400〜4DBF）、CJK 統合漢字（U+4E00〜9FFF）、ハングル音節（U+AC00〜D7AF）、ハングル字母（U+1100〜11FF）、CJK 互換漢字（U+F900〜FAFF）、半角と全角の形（U+FF00〜FFEF）、CJK 統合漢字拡張 B 以降（U+20000〜2FFFF）。 これ以外は `Other`。 `→`、`①` などの記号（U+2000〜2BFF）は `Other`
- 判定を、書体の字形の有無（`GetGlyphIndicesW`）でなく、コードポイントで行う理由: 結果がフォントに依存せず、V1 で網羅できる。 描画のたびに OS へ問い合わせない
- 書体の選択（`resolve_fonts`）は、`face` と `cjk_face` を、別に `is_installed` で確認する。 領域の指定、全体の指定（`same_as_input` の一覧は、間に入力ボックスの指定）の順に調べ、インストールされている最初の書体を使う。 すべての出どころにない項目は、OS のフォントにする。 すべてない出どころは、その設定のキー（`ui.list.font.face` など）を詳細にして、1 回だけ警告する。 同じ出どころを引き継ぐ複数の領域で、警告を重ねない（要件 9.10）。 入力ボックスの `cjk` は、`latin` と同じにし、`cjk_face` は調べない
- どちらの書体にも字形がない文字は、OS のフォント リンクに任せる（実機で未確認）


##### 領域ごとの配色

```rust
pub type AreaColors = Palette;   // 項目は、描画に使う配色と同じ
pub struct InputColors { pub bg: Rgb, pub fg: Rgb, pub border: Rgb, pub label: Rgb }
pub struct Style { pub window_bg: Rgb, pub border: Rgb, pub input: InputColors, pub list: AreaColors, pub status: AreaColors }
pub struct UserStyle { pub global: UserColors, pub input: InputUserColors, pub list: UserColors, pub status: UserColors }
pub fn resolve_style(style: UiStyle, theme: ThemeSetting, os_dark: bool, high_contrast: bool, sys: &SysColors, user: &UserStyle) -> Style;   // UiStyle は「要件 13」の節
```

- `resolve_palette`（既存）が決める配色を土台にし、`UserStyle`（全体と領域の指定）を、領域ごと、項目ごとに重ねる。 ハイ コントラストが有効なら、利用者の色をすべて使わず、システムの色だけを使う。 書体と余白は使う（要件 9.6）
- `UserColors` は、全体の指定（8 項目: 背景、文字、選択の背景と文字、`dim`、`accent`、`mark`、`border`）と、一覧と状態の指定（`border` を除く 7 項目）に使う。 `resolve_palette` は、全体の `dim`、`accent`、`mark` も反映する。 `Style` の `list` は、全体の指定だけのとき、`resolve_palette` の結果と同じで、既存の呼び出しを壊さない（段階的に `Style` へ移す）


##### 寸法と配置

```rust
pub struct Spacing { pub window_padding: i32, pub border_width: i32, pub gap: i32, pub input_padding_x: i32, pub input_padding_y: i32, pub input_label_gap: i32,
                     pub list_row_padding: i32, pub list_line_spacing: i32, pub status_row_padding: i32, pub status_line_spacing: i32 }   // 96 DPI の画素
pub struct TextHeights { pub input: i32, pub list: i32, pub status: i32 }    // 画素。 領域の書体の、上の最大と下の最大の和
pub struct Metrics { pub pad: i32, pub border: i32, pub gap: i32, pub input_box_h: i32, pub input_inset_x: i32, pub input_label_gap: i32, pub input_text_h: i32, pub list_line_h: i32, pub list_vpad: i32, pub row_h: i32,
                     pub status_line_h: i32, pub status_vpad: i32, pub status_h: i32, pub icon_cell: i32 }
pub struct Layout { pub width: i32, pub height: i32, pub input_box: Rect, pub label: Rect, pub edit: Rect, pub list: Rect, pub status: Rect }
pub fn metrics(sp: &Spacing, h: &TextHeights, dpi: u32, row_lines: u32, status_lines: u32, icon_px: i32) -> Metrics;   // icon_px: 0 はアイコンなし
pub fn compute_layout(m: &Metrics, width: i32, label_w: i32, rows: u32, status_message: bool) -> Layout;   // status_message: 状態の行の一時の表示の有無
```

- 寸法と配置の計算（現在 `furler-win/ui/app.rs` の `compute_metrics` と `compute_layout`）を、`furler-core/ui/layout.rs` へ移す。 Windows の呼び出し（フォントの測定、`GetDpiForWindow`）は、`furler-win` に残し、結果の数値だけを渡す
- 各寸法に `dpi / 96` を掛ける（小数点以下は切り捨てる。 従来の `scale` と同じ）。 入力ボックスの上下の余白と枠は、合計を掛ける（個別に切り捨てると、従来の寸法と 1 画素ずれる）。 計算は、整数で、あふれを `saturating` で防ぐ。 行数 0 は 1 行として扱う。 入力ボックスの内側は、左から、枠と余白、ラベル、入力欄、余白と枠の順で、入力欄は上下の中央に置く
- 入力ボックスの高さ: 入力欄の文字の高さ + 2 × （`border_width` + `padding_y`）。 候補の行の高さ: 行数 × （一覧の文字の高さ + `line_spacing`）+ 2 × `row_padding`。 状態も同様。 中身の左端と上端: `max(window_padding, border_width)`。 部品の間隔: `gap`
- 領域の文字の高さは、書体の組（英数字、CJK。 通常、太字、斜体、太字と斜体の 8 個）の `tmAscent` の最大と `tmDescent` の最大の和にする。 下線と取り消し線は、寸法を変えない（要件 14）。 基線は、上端から `tmAscent` の最大の位置（要件 9.13）。 従来は、1 つの書体の `tmHeight` の最大で、同じ書体なら、結果は同じである


#### winpos

```rust
pub struct MonitorId(String);                       // 表示デバイスの識別子（下記）
pub struct SavedPos { pub dx: i32, pub dy: i32 }    // 作業領域の左上からの距離。 96 DPI の画素
pub struct PositionTable { /* MonitorId -> SavedPos。 最大 32 件。 出現の順 */ }
impl PositionTable {
    // 項目単位で読む。 読めずに捨てた項目の数を返す。 構文として読めないとき（全体が読めない）は None
    pub fn parse(text: &str) -> Option<Parsed>;
    pub fn to_text(&self) -> String;
    pub fn get(&self, id: &MonitorId) -> Option<SavedPos>;
    pub fn set(&mut self, id: MonitorId, pos: SavedPos);        // 同じ項目は置き換えて末尾にする。 32 件を超えるとき、最後に保存していない項目を捨てる
}
pub fn to_saved(window: Point, work: Rect, dpi: u32) -> SavedPos;                 // 画面の位置から 96 DPI の距離へ
pub fn to_placement(saved: SavedPos, work: Rect, dpi: u32, size: (i32, i32)) -> Placement;   // 拡大し、作業領域に収まるよう補正する
```

- 保存先は、ローカル用フォルダーの `window_pos.toml`（`%LOCALAPPDATA%\Furler`。 モニターの識別子は、この PC に固有であり、PC 間で共有する設定用フォルダーに置かない）。 `nfr/4` の `Storage::write_atomic` で書く（一時ファイルに書いてから置き換える）。 設定ファイルは書き換えない（`nfr/5`）
- 形式は TOML で、モニターごとに `[[monitor]]` の表を持つ。 `id`（リテラル文字列）、`x`、`y`（整数）。 読み取りは `common::config_read` の構文解析を使う。 項目単位で読み、識別子がない、整数でない、範囲外（±16,384）の項目は捨てて、警告する（`store.corrupt`。 詳細は `[window_pos]`。 1 回の読み込みで 1 件）。 未知の項目は、版の違いのため、警告せずに無視する。 全体が構文として読めない（UTF-8 でない場合を含む）とき、元のファイルを `window_pos.toml.bad` に退避し、警告して、空で始める。 上限を超えるファイルは、読まず、退避もせず、警告して、空で始める（次の保存で置き換わる）。 読み込みの入出力の失敗（他のプロセスのロクなど）は、破損と区別し、警告（`store.unreadable`）して、空で始める（退避も、書き換えもしない）。 同じモニターで位置を保つ（`KeepClamped`）ときは、`winpos::clamp_to_work` で、画素の位置のまま作業領域に収める（96 DPI への往復の換算を通さない）。 読み込みだけでは、`window_pos.toml` を書き換えない。 `winpos::load` と `winpos::save` が、`Storage` を使って、読み込みと保存を行う
- ファイルの大きさの上限は 64 KiB。 超えるときは、全体が読めないものとして扱う
- `to_placement` は、`x = work.left + dx × dpi / 96`、`y = work.top + dy × dpi / 96` を求め、`place_window` の補正（水平方向は作業領域の内、下にはみ出すときは上へ、収まらなければ上端に揃える。 作業領域より大きいときは作業領域に縮める）と同じ規則で、収める。 モニターが接続されていない間は、そのモニターの項目に触れず、保持する（再接続で使う）。 保持する項目は最大 32 件で、超えるときは、最後に保存していない項目から捨てる
- 表示中に高さが変わるとき（行の増減、状態の領域を表示しない設定での一時の表示）は、`relayout` が `refit_height` で上端と高さを求める。 高さは作業領域を超えない。 変更前は下端が作業領域の内で、変更後にはみ出すときだけ、上へ動かす。 利用者が下端の外へ出して置いたウィンドウは、動かさない。 上へ動かした位置は保存せず、行が減っても戻さない（次の表示で、位置を求め直す）。 ドラッグでの移動の間は、この補正をしない


#### 状態の行の一時の表示

利用者の操作に対する文は、状態の領域の 1 行目に、その行の書式の代わりに、全幅で描く。 2 行目以降は、書式のとおりに描く。 収まらない分は、切り取る。 書体と背景は、状態の領域のものを使う。

| 優先 | 文                        | 出す条件                               | 消す条件                             | 色           |
|------|---------------------------|----------------------------------------|--------------------------------------|--------------|
| 1    | `Starting...`             | 実行の開始から 500 ミリ秒で、未完了    | 実行の完了、次の表示                 | 状態の文字色 |
| 1    | 実行の失敗、入れない理由  | 実行の失敗、開始の機能の無効           | 入力欄の変更、次の実行、次の表示     | `mark`       |
| 2    | 検索語のエラー（`error`） | 検索の結果が `Invalid`（通常のモード） | 有効な検索語の結果の採用、次の表示   | `mark`       |
| 3    | 呼び出しキーの案内        | 呼び出せるキーがない                   | 入力欄の変更（次の表示で、再び出す） | `mark`       |

- 文の選択は、core の関数にする（`status::select_message`。 引数は、実行の失敗の文、`Starting...` の表示中かどうか、検索語のエラー、案内を示すかどうか、状態の領域を表示する設定かどうか。 戻り値は、文と、エラーかどうか）。 V1 の対象である
- 実行の文（`launch_msg`）と検索語のエラー（`error`）は、別に持つ。 検索の結果の採用は、`error` だけを消す（背景の索引の更新による再検索で、実行の失敗の表示が消えないため）
- `Starting...`: 実行の開始で `TIMER_STARTING`（500 ミリ秒）を設定し、発火の時点で未完了なら、表示中の印（`starting`）を立てて描き直す。 完了の処理は、タイマーを止める
- 状態の領域を表示しない設定: 文がある間だけ、状態の領域を 1 行分の高さで配置し、その文だけを描く（`compute_layout` の `status_message`）。 `Starting...` は、選ばない。 `Metrics` は、設定によらず、1 行分の高さ（`status_message_h`）と間隔（`status_message_gap`）を持つ
- 理由: 一覧の区画に、警告を出さないため。 `notice` の要素に入れる案は、36 桁で切れ、`notice` を書かない書式では表示されないため、採用しなかった

異常系は、次のとおりである。

- 実行が完了する前にウィンドウを閉じた場合: タイマーを止め、`Starting...` を出さない
- 500 ミリ秒の前に次の実行を始めた場合: タイマーを、新しい実行から数え直す
- タイマーを設定できない場合（`SetTimer` が 0）: `Starting...` を、すぐに出す
- タイマーの発火が、完了の処理の後になった場合: 未完了の実行がないため、何も出さない

テスト（T-message）は、core の `select_message` の優先順と非表示の条件、`compute_layout` の `status_message` の有無と状態の領域の表示の有無の組み合わせである。


#### listmodel

```rust
pub struct ListModel { /* ids、現在の位置、先頭の行、rows、seq、total */ }
impl ListModel {
    pub fn set_results(&mut self, rs: &ResultSet);                  // 新しい結果。 現在の位置を先頭にする
    pub fn apply_move(&mut self, kind: MoveKind);                   // Up、Down、First、Last、PageUp、PageDown。 端で止まる
    pub fn click(&mut self, row: usize) -> Option<usize>;           // 現在の候補にする
    pub fn visible(&self) -> Range<usize>;                          // 表示する範囲
    pub fn current(&self) -> Option<u32>;
    pub fn summary(&self) -> CountSummary;                          // total、shown、limited
}
```

- 現在の位置が、表示範囲の外に出たとき、範囲を、最小の量だけ動かす（要件 3.5）。 新しい結果は、`seq` が最新のものだけを採用する（古い結果は、捨てる）
- 結果が 0 件のとき、`current` は `None` で、「No matches」を表示する（要件 3.7）


#### ime

```rust
pub struct ImeState { /* composing: bool、live: bool */ }
impl ImeState {
    pub fn on_start(&mut self); pub fn on_end(&mut self);
    pub fn on_text_changed(&self) -> UpdateDecision;               // Update、Skip
    pub fn on_composition_committed(&self) -> UpdateDecision;      // 確定後の更新
}
```

- 変換中（`WM_IME_STARTCOMPOSITION` から `WM_IME_ENDCOMPOSITION` まで）は、`EN_CHANGE` を無視する（`ime_live` が真なら、無視しない）。 変換が終わったとき、確定した文字列で、1 回、更新する。 IME の種類によらず、同じ規則である（要件 2.2）。 CorvusSKK では、変換中に `EN_CHANGE` が来ないため、規則は、どちらの IME でも成立する。 Microsoft IME は、未確認である（規則は、変換中の通知の有無に依存しない）
- 変換中の Enter は、`VK_PROCESSKEY` として IME に渡り、`keybindings-modes` が、実行しない（要件 2.3）


#### notice

```rust
pub struct NoticeCenter { /* 警告の列（最大 256 件。 超えた分は総数に含める）、未表示の印 */ }
impl NoticeCenter { pub fn push(&mut self, d: Diag); pub fn resolve(&mut self, id: &str) -> bool; pub fn latest(&self) -> Option<&Diag>; pub fn count(&self) -> usize; pub fn take_unseen(&mut self) -> bool; pub fn mark_seen(&mut self); }
```

- 警告は、`DiagBag` から来る。 画面には、識別子ごとの最初の 1 件だけを出す（`first_per_id`。 `nfr` の重複の抑制。 ログには、全件を残す）。 ウィンドウが非表示の間は、未表示の印を立て、次の表示のときに、状態の領域に、最新の警告と総数を示す（要件 5.2）。 文言は、`Diag` の英語の定型文と、`Detail` だけで、内部の情報を含めない
- 原因の解消（要件 5.7）: 履歴の保存が成功したとき（`save_history`。 失敗の後の再開を含む）、`resolve("store.write_failed")` で、保存の失敗の警告を外す。 総数と最新の警告は、残りから求める。 ログには、残す。 実機で、解消後も警告が残り続けることが判明した（2026-11-17）。 制限: スナップショットの保存の失敗も、同じ種類（`store.write_failed`）のため、履歴の保存の成功で外れる。 保存先の書き込みは、どれも同じ原因（権限、共有違反）で失敗するため、許容する


### win

#### window

- 登録するウィンドウ クラスは 1 つ。 `WS_POPUP`、`WS_EX_TOOLWINDOW`、`WS_EX_NOACTIVATE` は付けない（入力を受けるため）。 枠は、1 画素の線を、自前で描く。 起動時に作成し、非表示にする
- 表示の手順: 呼び出し時の `GetForegroundWindow` から、`MonitorFromWindow`（`MONITOR_DEFAULTTONEAREST`）、`GetMonitorInfo` の作業領域を得る。 幅は、作業領域の幅の 50%（DPI 換算で 640〜1,100 画素に収める）。 水平方向は中央、上端は、作業領域の上端から高さの 20% である（要件 1.3）。 `SetWindowPos`、`ShowWindow`、`SetForegroundWindow`、入力欄に `SetFocus`。 続いて、`GetForegroundWindow` が自分でなければ、点滅を始める（要件 1.4）
- 点滅は、通知領域のアイコンを、500 ms ごとに、通常と強調で切り替える（`SetTimer`）。 6 回か、ウィンドウが前面になったときに止める。 タイマーは、点滅の間だけ存在する
- 非表示の手順: `ShowWindow(SW_HIDE)`。 状態（入力欄、選択、`Controller`）は、次の表示のときに、初期化する（要件 1.2）
- 表示中の表示の要求（2 つ目の起動、通知領域のメニューの「表示」）は、前面化と、入力欄へのフォーカスだけを行い、状態を初期化しない（入力中の検索語を消さない）
- 表示の回の番号（`show_gen`）: 表示のたびに増やす。 実行の開始で記録し、完了の報告に付ける。 完了の処理は、番号が今の表示と一致し、表示中のときだけ、ウィンドウを閉じる、または状態の行に失敗を示す。 一致しないとき（閉じて開き直した、閉じている）は、閉じず、失敗を警告（状態の行とログ）にする（全体レビュー U27。 2026-11-17）
- 自動で外す警告（`Diag.auto_dismiss`。 読めないフォルダーの `scan.access_denied`）: ウィンドウを表示している間だけ、1 秒ごとのタイマー（`TIMER_NOTICE`）で、警告ごとの表示時間を数え、`[ui.warnings] unreadable_seconds`（既定 10。 0 は外さない）に達したら外す（要件 5.8）。 閉じている間は数えず、閉じている間に出た警告は、次に開いたときから数える。 外した後は、読めない数が変わるまで、再び出ない（`SkipTracker` が、数が変わったときだけ診断を出すため）。 `[ui.warnings] unreadable = false` のときは、この警告を、ログにだけ残し、画面に出さない。 理由: 読めないフォルダーは、権限の問題で、利用者が対応できないことが多く、どのフォルダーかも示さない。 条件が続く間、出し続けると、役目を終えた警告が、毎回の起動で残る（実機で判明: 2026-11-17）
- 背景のスレッド（走査、索引のワーカー）の診断は、チャネルに送ると同時に、`WM_APP_DIAG` を画面に送り、画面がすぐ取り出して、警告に示す（`DiagSender`）。 取り出しを、ウィンドウの表示と、60 秒ごとの保守だけに任せると、ウィンドウを開いている間に起きた警告が、最大 60 秒、見えない（実機で、走査の警告が出なかったとの報告があった: 2026-11-17）
- 完了の報告の置き場は、`App` が持つ（設定の再読み込みで作り直さない）。 `Services` に置くと、実行の途中の再読み込みで、報告が失われ、`Starting...` が残る
- 状態の行の一時の表示: 次の「状態の行の一時の表示」の節に定める
- 引数入力モードは、入るときに検索語を保存し、出るとき（Esc）に入力欄へ戻す（カーソルは末尾）。 設定の再読み込みで、通常のモード以外だった場合も、同じ検索語（実行モードでは空）に戻す
- 検索語のエラー（`SearchOutcome::Invalid`）は、通常のモードのときだけ示す（実行モードと引数入力モードの入力欄は、検索語でない）
- 他のウィンドウがアクティブになったとき（`WM_ACTIVATE` の `WA_INACTIVE`）、`close_on_blur` が真で、モーダルなダイアログ（確認、メニュー）を出していないなら、非表示にする（要件 1.6）
- 単一インスタンス: 起動の最初（保存先の初期化より前）に、名前つきミューテックス（`Local\Furler.SingleInstance`）を作る。 既に存在する場合は、既存のメイン ウィンドウ（クラス名で `FindWindowW`）に、`AllowSetForegroundWindow` を呼んだ後、登録メッセージ（`RegisterWindowMessageW`）を送り、終了する。 既存のウィンドウは、このメッセージで、表示する（要件 1.9）。 ハング、または権限の違いで送れない場合は、何もせずに終了する


#### edit と list

- 入力ボックスは、親ウィンドウが、枠（`border` の色、`border_width` の太さ）と背景（入力ボックスの背景）を描き、その内側に、標準の `EDIT` を置く。 `EDIT` には、`WS_BORDER` を付けない（システムが描く枠は、色を変えられないため）。 ラベル（`Run:`、`Args:`）は、入力ボックスの内側の左に、入力欄の書体と `label` の色で描く。 `EDIT` は、ボックスの内側の、左右と上下の余白を除いた領域に置き、縦は中央にする。 `EM_SETMARGINS`（`EC_LEFTMARGIN` と `EC_RIGHTMARGIN`、`lParam` は 0）で、`EDIT` の左右の余白を 0 にする。 送るのは、`WM_SETFONT` の後である（フォントの設定で余白が変わりうるため。 Microsoft Learn は、単一行の `EDIT` で 0 を指定した結果を述べていない。 実機で確認する）。 `WM_CTLCOLOREDIT` が返すブラシ（入力ボックスの背景）が、`EDIT` の背景を塗る。 既定の枠の色は、全体の `border`（テーマの `dim`）で、従来のシステムの枠（`#646464`）と少し違う。 IME の変換中の窓は、`EDIT` の位置に従い、入力ボックスの内側に出る（要件 9.14）
- 入力欄は、標準の `EDIT`（`ES_AUTOHSCROLL`）で、`SetWindowSubclass` により、サブクラス化する。 キーは `key_input`（`keybindings-modes`）へ渡し、IME の通知（`WM_IME_STARTCOMPOSITION`、`WM_IME_ENDCOMPOSITION`）は `ImeState` へ渡す。 入力の長さの上限は、`EM_LIMITTEXT` で 4,096 文字にする（検索側の上限 1,024 文字は、`search` が判定する）。 色は、`WM_CTLCOLOREDIT` で、入力ボックスの背景と文字の色のブラシを返す。 書体は、入力欄の英数字などの書体の 1 つだけ（`WM_SETFONT`）
- 一覧と状態は、メイン ウィンドウの領域に描く（子ウィンドウを持たない。 `WS_CLIPCHILDREN` で、入力欄の領域を避ける）。 フォーカスは常に入力欄にあり、クリックの後に、入力欄に `SetFocus` する（要件 3.13）。 描画は、`WM_PAINT` で、表示する行と状態を、メモリ DC に描き、転送する。 マウスは、クリックで現在の候補（要件 3.11）、ダブルクリックで実行（`Effect::ExecuteSelection`）、ホイールでスクロールを扱う。 選択の記号は、`mark` 要素である（色以外でも識別できる。 要件 3.6）
- 引数入力モードの間、入力欄の左に、対象の名前を、`safe_text` を通して、示すラベル（`Args: <名前>`）を描く。 実行モードでは、`Run:` のラベルと、空の一覧を描く（要件 3.12）。 引数入力モードでは、入力欄の文字列が引数であるため、検索せず、一覧も変えない。 External Launcher モード（`keybindings-modes` の要件 3.10）の間は、一覧の領域に、`App::method_choice` の行を描く（検索結果の `rows` と `list` に代えて使う。 行の書式、アイコン、現在の行の強調は、候補と同じ。 `actions` の「方法の選択」）。 ラベルは、現在の対象の方法が 2 つ以上のとき、`Args[<方法の名前>]: <名前>`（要件 3.17。 方法の名前は、`safe_text` を通す）。 External Launcher モードの間は、`External Launcher: <名前>`。 方法の一覧を表示したまま引数を入力している間（`method_choice` が残っている引数入力モード）は、強調中の方法の名前を使い（`App::chosen_method_name`）、強調を動かすたびに、ラベルの幅を取り直す。 実行（Enter）も、強調中の方法を使う。 この状態を出るとき（`LeaveArgsMode`）は、検索結果の一覧に触れていないため、検索し直さない `label_decor` は、`Args` と同じ指定を使う。 External Launcher モードの間、方法の一覧の行へのクリックとダブルクリックは、無視する（要件 3.16）。 対象は、モードに入った時点の 1 件（選択があれば選択、なければ現在の候補）を保持し、実行（Enter）はその対象に引数を渡す


#### paint と icons

- `Rendered` と `Seg` を、`Seg` の装飾（`decor`。 要件 14。 既定は、`Ext` が下線、`Mark` が記号の色）のフォントと色で、`TextOutW`（`TA_LEFT | TA_BASELINE`、左から右。 `&` を、下線の指定に解釈しない）で描く。 行ごとに、描画の方向を左から右に固定し、方向制御文字は、可視化済みの文字列にして、周囲の並びに影響しない（要件 4.3）。 省略は、`GetTextExtentPoint32W` を使う `Measure` で、`safe_text::truncate` に従う。 要素の文字列は、`split_runs` で、英数字などと CJK の連なりに分け、連なりごとの書体を選んで描く。 すべての連なりを、`SetTextAlign` の `TA_BASELINE` で、共通の基線に揃える。 `Measure` は、装飾（`Attrs`）を引数に取り、連なりごとの幅の和を返す。 領域の背景は、領域ごとに塗る（要件 9.1、9.2、9.13）
- アイコンは、表示する行の項目（最大 30 件）だけを、ワーカーが取得する。 取得の方法、添字の保持、取得し直しは、「要件 3.14、3.15: アイコンの添字の取得」の節に従う。 取得までは、起動時に 1 度取得した汎用のファイルとフォルダーのアイコンの添字を、代替として描く（要件 3.2）。 取得の呼び出しが止まった場合（遅いネットワーク パス）は、後続の要求を、ワーカーが待つ。 UI は止まらない


#### tray

- `Shell_NotifyIconW(NIM_ADD)` で追加し、`uCallbackMessage` で、クリックとメニューを受ける。 `TaskbarCreated` の登録メッセージで、再追加する（エクスプローラーの再起動への対応）
- 左クリックで、ウィンドウを表示する。 右クリックで、メニュー（`Show`、`Open settings file`、`Reload settings`、`Open data folder`、`Quit`）を、`TrackPopupMenu` で出す。 メニューの前に `SetForegroundWindow`、後に `WM_NULL` を送る（メニューが閉じない問題への対応）。 `Open settings file` は、設定ファイルを、`ShellExecuteExW` で開く（関連付けがない場合は、`notepad.exe` で開く）。 `Open data folder` は、`%LOCALAPPDATA%\Furler`（ログの場所）を開く。 `Reload settings` と `Quit` は、`Effect::ReloadConfig`、`Effect::Quit` を発行する


#### 移動、位置の保存、タイトルバー

- 配置の補助は、`furler-win/ui/placement.rs` に置く（モニターの情報、外側の大きさ、タイトルバーの切り替え、保存した位置の読み込みと保存）。
- 移動: `WM_NCHITTEST` は、まず既定の処理（`DefWindowProcW`）の結果を得る。 結果が `HTCLIENT` のとき、スクリーン座標をクライアント座標に直し、`Layout::is_drag_area`（コア。 `input_box`、`err`、`list`、`status` のいずれにも含まれない点）が真なら `HTCAPTION`、偽なら `HTCLIENT` を返す（要件 10.2、10.3）。 タイトルバーの表示中の、タイトルバーと閉じるボタンは、既定の処理の結果をそのまま返す。 `DefWindowProc` が、ドラッグによる移動を行う。 `WM_NCLBUTTONDBLCLK`（`HTCAPTION`）は、何もしない（最大化しない）。 子の `EDIT` は、自分で判定する
- 位置の保存（`remember_position`）が有効で、`WM_EXITSIZEMOVE` を受けたとき、`GetWindowRect` と、そのウィンドウのあるモニター（`MonitorFromWindow`、`MONITOR_DEFAULTTONEAREST`）の作業領域と DPI から、`to_saved` で距離を求め、そのモニターの識別子で `PositionTable` に記録し、ただちにファイルへ書く（移動の完了のたびに 1 回。 小さなファイルのため、画面のスレッドで書く）。 書き込みに失敗したときは、診断（`StoreKind`）を示し、次の移動の完了で、再び書く
- 表示（`plan_placement` の `Place::Fresh`）: 保存が有効で、表示するモニター（要件 1.3）の識別子が `PositionTable` にあれば、`to_placement` の位置を使う。 なければ、`place_window` の位置を使う。 保存が無効なら、`PositionTable` を引かない。 `PositionTable` は、起動時に、保存が有効なときだけ読み込む。 再読み込みで有効になったときに、読み込む
- モニターの識別子: `GetMonitorInfoW`（`MONITORINFOEXW`）の `szDevice` を `EnumDisplayDevicesW(szDevice, 0, ..., 0)` に渡して得る `DeviceID`（`MONITOR\<製品の ID>\{...}\<番号>`）。 得られないとき（空）は、`szDevice`（`\\.\DISPLAY1` など）を使う。 `HMONITOR` は、再起動と構成の変更で変わるため、使わない
- 移動中の `WM_DPICHANGED`（`WM_ENTERSIZEMOVE` から `WM_EXITSIZEMOVE` の間）: 位置を求め直さない。 資源、寸法、配置を、新しい DPI で作り直し、`GetWindowRect` の左上を保ったまま、大きさだけを `SetWindowPos`（`SWP_NOMOVE`）で変える（要件 10.14）。 移動中でない `WM_DPICHANGED` は、従来どおり（`Place::Fresh`）。 設定の再読み込みで、ウィンドウを表示している場合は、利用者が移動した位置を保ち、作業領域に収まるよう補正する（`Place::KeepClamped`。 保存の有無によらない）
- タイトルバー: `title_bar` が真のとき、ウィンドウのスタイルを `WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN` にする（最小化と最大化のボタン、大きさの変更の枠は付けない）。 偽のときは、`WS_POPUP | WS_CLIPCHILDREN`。 切り替えは、`SetWindowLongPtrW(GWL_STYLE)` と、`SetWindowPos(SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)`。 `Layout` の幅と高さは、クライアント領域の大きさ（従来のウィンドウ全体）のままとし、ウィンドウ全体の大きさは、`AdjustWindowRectExForDpi(スタイル, 偽, 拡張スタイル, DPI)` で、クライアント領域の大きさから求める（要件 10.11）。 配置（`place_window`）には、この外側の大きさを渡す。 描画は、クライアント領域に行う。 タイトルは、ウィンドウ クラスの作成時の「Furler」。 タイトルバーは、Windows 標準のものを使い、自前で描かない。 色は、既定では、OS のダーク設定に関係なく、ライトになる（`DWMWINDOWATTRIBUTE` の文書: 「For compatibility reasons, all windows default to light mode regardless of the system setting.」）。 Furler の配色のテーマ（`resolve_style` が使う、設定 `theme` と OS の設定から決めたダークかライトか）がダークで、ハイ コントラストでないとき、`DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE (20), &BOOL, 4)` に真を渡す（ダークの判定は、コアの `ThemeSetting::is_dark`）。 それ以外は、偽を渡す（要件 10.15）。 タイトルバーの表示の有無によらず渡す（要件 13.11。 背景の素材の色合いも、この属性に従うため）。 指定は `look.rs` が行い、時機は「要件 13」の節の「DWM の属性の指定」に従う。 この属性は、Windows 11 ビルド 22000 以降の文書に記載がある。 Windows 10 では、効かない可能性があり、その場合は、ライトのまま（動作に影響しない）。 `windows-sys` の `Win32_Graphics_Dwm` を、`furler-win` の `features` に加える（新しい依存ではない）
- 閉じるボタン（`SC_CLOSE`）は、`WM_CLOSE` になり、既存の処理（非表示）を行う（要件 10.12）。 `WS_SYSMENU` により、Alt+Space で、システム メニューが開く（タイトルバーの表示が有効のときだけ）


#### 配色、DPI、再読み込み

- 起動時、設定の再読み込み、`WM_SETTINGCHANGE`（`ImmersiveColorSet`、または `SPI_SETHIGHCONTRAST`）、`WM_DPICHANGED` のたびに、`resolve_palette`、`choose_font` を呼び、ブラシとフォントを作り直し、再描画する（要件 7.2、7.7、7.10）。 設定の再読み込みでは、さらに、領域ごとのフォントの組、ブラシ、寸法、配置を作り直し、ウィンドウを表示している場合は、`plan_placement` で、大きさと位置を求め直す（要件 9.11。 `apply_reloaded_look`。 DWM の属性とフレームの拡張も、`look.rs` で指定し直す（要件 13.13）。 通知領域のメニューから操作すると、アクティブなウィンドウがタスクバーになるため、モニターは、アクティブなウィンドウでなく、Furler 自身のウィンドウのあるモニターにする）。 アプリのダーク判定は、`HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` の `AppsUseLightTheme`（DWORD）の読み取りで行う。 公式の方式（WinRT の `UISettings`）は、COM と WinRT の依存を増やすため採らない。 レジストリの読み取りは、書き込みではない（`nfr/4.5`）。 この値の扱いは、公式文書に記述がない（不明）。 実機で確認する
- 行の高さ: 文字の行の高さ（領域ごとの `Fonts.text_height`）は、指定した文字の高さ（`lfHeight`）でなく、フォントの実際の高さ（`GetTextMetricsW` の `tmAscent` の最大と `tmDescent` の最大の和。 書体の組のすべて）とし、これに行間を足して行の高さにする。 理由: `lfHeight` は、フォントの上下の余白を含まず、大きなフォントで、`g`、`y` の下端が行から出て切れる（実機で判明: 2026-11-19）
- DPI: フォントの高さは `-MulDiv(pt, dpi, 72)`、行の高さ、余白、アイコンの大きさは、`dpi / 96` を掛ける。 DPI は、`GetDpiForWindow` で得る。 表示するモニターが変わったとき（`WM_DPICHANGED`）、再計算する（要件 7.2）。 再計算は、OS の推奨の矩形を使わず、表示と同じ計算（`plan_placement`: アクティブなウィンドウのあるモニターの作業領域と DPI から、幅と位置を求める）で行う。 理由: 推奨の矩形は、移動元の DPI の大きさを比率で拡大したもので、表示が移動先の DPI で決めた幅を、二重に拡大する（実機の 150% と 125% のモニターで、幅が 1650 から 1972、1280 から 1059 になった）


## 要件 8.10、8.11: 種類の要素と、種類の絞り込みの表示

### 種類の要素（8.10）

- 要素 `kind`（候補の行だけで使える）。 キーは、ほかの要素と同じ `color`、`bold`、`prefix`、`suffix` に加え、種類ごとの文字列 `dir`、`link`、`system`、`cloud`、`file`
- 既定の文字列: `dir = "\\"`、`link = "@"`、`system = ""`、`cloud = ""`、`file = ""`
- 値: 項目の印（`ItemFlags`）から、当てはまる種類の文字列を、`dir`、`link`、`system`、`cloud` の順に連結する（例: ジャンクションは `\@`）。 どれにも当たらなければ `file` の文字列。 結果が空なら、要素を描かない（`prefix` と `suffix` も描かない）
- 設定の文字列は、`safe_text` の変換を通す（既存の `text` の要素と同じ）
- 既定の行の書式は変えない。 README と `default_config.toml` に、名前の直後に置く例を書く


### 種類の絞り込みの表示（8.11）

- 要素 `filter`（状態の行だけで使える）。 値は、ファイルだけで `Files`、フォルダーだけで `Folders`、すべてで空（描かない）
- 既定の状態の書式の、モードの後に置く（すべての間は空のため、従来と見た目が変わらない）


### 試験

- V1: 種類ごとの文字列、連結の順、すべて空で描かない、未知のキーの警告、既定の書式が変わらないこと、`filter` の 3 つの値、`kind` と `filter` を使えない場所（状態の行と候補の行）での警告


## 要件 11: アイコンの大きさと、行と入力欄の高さ

要件 11 の設計。 寸法の規則は `furler-core` の純粋な関数に集め（V1 と Mutation Testing の対象）、`furler-win` は、取得と描画だけを行う。


### 設定

| 設定                   | 値                  | 既定     | 範囲（96 DPI の画素） |
|------------------------|---------------------|----------|-----------------------|
| `[ui.icons] size`      | `"auto"` または整数 | `"auto"` | 12〜64                |
| `[ui.icons] min_size`  | 整数                | 16       | 12〜64                |
| `[ui.list] row_height` | `"auto"` または整数 | `"auto"` | 12〜128               |
| `[ui.input] height`    | `"auto"` または整数 | `"auto"` | 16〜128               |

- 範囲外、型の誤り、`"auto"` 以外の文字列は、その項目を既定値にし、外観の設定の警告（要件 9.9）と同じ仕組みで知らせる（11.11）
- `[ui.icons] min_size` は、自動のときだけ使う。 値の指定（`[ui.icons] size = 20`）には、かけない


### 寸法の規則（core: `ui/layout.rs`）

`SizeSpec { Auto, Px(i32) }` を、設定の値の型にする。


#### アイコンと行の高さ

- アイコンの大きさ（11.2、11.3）: `icon_px(shown, spec, min, text_h, dpi) -> i32`
    - `Auto`: 標準の大きさ（16、20、24、32、40、48、64）のうち、DPI で拡大した値が、候補の一覧の文字の高さ以下で最も大きいものを選び、拡大した最小の大きさと比べて大きい方にする
    - `Px(v)`: v を DPI で拡大する
    - アイコンを表示しない設定（要件 3.3）では、0 にする（従来どおり）
- 1 行分の高さ（11.5）: `line_h = max(text_h + 行間, icon_px)`。 アイコンが文字の高さより大きくても、行間の範囲に収まるなら、行の高さは変わらない。 既定の寸法（96 DPI でアイコン 16 画素、行間 6）では、従来の行の高さと一致する（11.10）
- 行の高さの値の指定（11.6、11.8）:
    - 要る高さ `need = 行数 × max(text_h, icon_px)`。 指定の拡大した値が `need` より小さい場合は、`need` に切り上げ、切り上げたことを返す
    - 1 行分の高さは `max(max(text_h, icon_px), 指定 ÷ 行数)`、上下の余白は、残りの半分（0 以上）にする。 文字とアイコンは、1 行分の中で上下の中央に置く（11.9。 描画は従来の `(line_h − size) / 2`）


#### 入力欄の高さと、その他の規則

- 入力欄の高さの値の指定（11.7、11.8）:
    - 要る高さ `need = 入力の文字の高さ + 枠 × 2`。 小さい場合は、切り上げる
    - 上下の内側の余白は、`(高さ − 文字の高さ − 枠 × 2) ÷ 2` で求め直す。 IME の変換の位置は、入力欄の文字の矩形から求めるため、要件 9.14 を保つ
- `metrics()` は、`Metrics` に加えて、切り上げた項目（行、入力欄）の印を返す。 `furler-win` は、設定の読み込み（起動、再読み込み）ごとに 1 回だけ警告（`ui.height_raised`。 キーは `ui.list.row_height` か `ui.input.height`）を出す（表示のたびと、DPI の変更では出さない）
- 画像の大きさの選び方は、要件 12 の `plan_icon_draw` として、core に置く（V1 と Mutation Testing の対象）


### アイコンの取得と描画（win: `ui/icons.rs`）

推奨の方法（利用者の承認: 2026-11-28）。

- システムのイメージ リストを、`SHGetImageList` で、`SHIL_SMALL`、`SHIL_LARGE`、`SHIL_EXTRALARGE`、`SHIL_JUMBO` の順に取得し、それぞれの実際の大きさを `ImageList_GetIconSize` で得る（`SHIL_SMALL` と `SHIL_LARGE` の大きさは、OS の表示倍率で変わる）
- 添字は、従来どおり `SHGetFileInfoW`（`SHGFI_SYSICONINDEX`）でワーカーが取得する。 システムのイメージ リストの添字は、大きさによらず共通である
- 描く大きさ `size` に対し、元にするリストと描き方（そのまま、縮小、中央）を、要件 12 の「描き方の計画」で決める。 縮小だけを行い、引き伸ばさない（11.4）
- `IID_IImageList` は、windows-sys が COM のインタフェースを定義しないため、値（`46EB5926-582E-4017-9FDF-E8998DAA0950`。 Microsoft の windows-rs で確認）を書く。 `SHGetImageList` の返すポインタは、`HIMAGELIST` として使い、`Icons` の破棄で `Release` する
- 描く大きさは、ウィンドウを表示するモニターの DPI で求める（11.3）。 DPI の変更（`WM_DPICHANGED`）と再読み込み（11.12）で、求め直す
- 縮小した画像の保持は、要件 12 の方式の設定に従う
- `SHIL_JUMBO` は、一部の種類で、画像の中央に小さいアイコンを置いた形になり得る。 64 画素を超える描く大きさ（48 画素を超える指定と高い DPI の組み合わせ）でだけ使う


### 要件との対応

| 要件                   | 実現                                     | 確認   |
|------------------------|------------------------------------------|--------|
| 11.1、11.11            | 設定の読み込み（`SizeSpec`、範囲、警告） | V1     |
| 11.2、11.3、11.10      | `icon_px`                                | V1     |
| 11.4                   | `plan_icon_draw` と、縮小だけの描画      | V1、V2 |
| 11.5、11.6、11.7、11.8 | `metrics()` と、切り上げの印             | V1     |
| 11.9                   | 1 行分の中央への配置                     | V2     |
| 11.12                  | 再読み込みでの求め直し                   | V2     |


### 試験

- V1（`furler-core`）:
    - `icon_px`: 自動の境界（文字の高さがちょうど 24 と 23、最小の大きさを下回る場合）、DPI（96、144）、値の指定、表示しない設定
    - `metrics()`: 既定の設定で従来の寸法と一致すること（既存の `old_metrics` の表に、アイコンの組を足す）、行と入力欄の値の指定、切り上げ（ちょうど要る高さと、1 画素下）
    - 設定: 範囲の境界（11 と 12、64 と 65、128 と 129）、`"auto"`、型の誤り
- Mutation Testing: 変更した `ui/layout.rs` と、設定の読み込みのファイルを対象にする（`cargo mutants -f`）
- V2: 表示倍率 100 % と 150 % で、アイコンの大きさ 16、24、32、48 の鮮明さ。 小さい書体と大きいアイコンで、行からはみ出さないこと。 入力欄の高さの指定と IME。 再読み込み


### 実機で未確認の事項

- `DrawIconEx` の縮小の画質は、実機の確認で粗かった。 縮小の方式は、要件 12 で定める
- `SHGetImageList` を、COM を初期化していない UI のスレッドで呼んで、取得できるか。 取得できない大きさは使わず、`SHGetFileInfoW` の小さいアイコンのリストで描く（引き伸ばさない）


## 要件 3.14、3.15: アイコンの添字の取得

アイコンの添字を、ディスクの読み取りが最小になる方法で取得する。 拡張子で決まる種類は、候補のファイルを読まずに、拡張子ごとに 1 回だけ問い合わせる。 それ以外は、パスごとに問い合わせ、結果を上限つきで保持する。 判定の規則と保持の表は `furler-core` に置き（V1 と Mutation Testing の対象）、OS の呼び出しは `furler-win` のワーカーのスレッドで行う。


### 判定の根拠

- アイコン ハンドラーを登録する種類は、`DefaultIcon` の既定の値を `"%1"` にし、ProgID のキーの下の `Shellex\IconHandler` にハンドラーを置く。 シェルは、その種類のファイルを表示するたびに、ハンドラーに問い合わせる
- `SHGetFileInfoW` は、`SHGFI_USEFILEATTRIBUTES` を付けると、`pszPath` のファイルにアクセスしない。 拡張子と `FILE_ATTRIBUTE_NORMAL` を渡すと、その種類の情報を得られる
- アイコン ハンドラーは、`*`、`AllFileSystemObjects`、`Folder` には登録できない（これらに登録できるのは、ショートカット メニュー、プロパティ シート、動詞だけである）
- したがって、`DefaultIcon` が `"%1"` を含まず、ProgID にアイコン ハンドラーがない種類は、ファイルによらず同じアイコンである。 判定に迷う場合は、パスごとに問い合わせる（誤ると、ファイルごとのアイコンが、汎用のアイコンで表示されるため）


### 拡張子の取り出し（core: `ui/iconkind.rs`）

- `icon_key(name, flags) -> IconKey` は、候補の名前と、インデックスが記録した種類と属性（`ItemFlags`。 `index` の要件 9）から、問い合わせの単位を決める
    - 内容がローカルにないファイル（印の `ONLINE_ONLY`）: 拡張子ごと（`Type`）。 ほかのすべての規則（既定でパスごとの拡張子、拡張子のない名前、システム属性）より優先する。 パスごとの問い合わせは、ファイルを読み、ダウンロードを起こし得るため（Explorer も、オフラインのファイルを、個別のアイコンのために読まない）。 フォルダーは、パスごとのまま
    - 再解析ポイントとシステム属性: `PerPath`（リンク先や属性で、アイコンが変わり得るため）
    - フォルダー: `PerPath`（フォルダーごとに問い合わせる。 `desktop.ini` による個別のアイコンを表示するため）
    - 名前の最後の `.` より後ろを拡張子とする。 ASCII の英字は小文字にそろえる
    - 拡張子がない名前（`.` がない、または `.` で終わる）: `PerPath`（PoC-14 で、システムの属性を持つ拡張子のないファイルが、汎用のファイルと異なるアイコンで表示された。 属性は、ファイルを読まないと分からない）
    - 拡張子が 1〜16 文字で、英数字と `_`、`-`、`+`、`~` だけからなる場合: `Type(拡張子)`
    - それ以外（空白や記号を含む、17 文字以上）: `PerPath`（シェルの拡張子の解釈との食い違いを避ける）
- 既定でパスごとにする拡張子: `exe`、`lnk`、`url`、`ico`。 ファイルごとのアイコンが既知で、ランチャーで最も多く表示される種類である。 レジストリの判定が誤っても、これらは汎用のアイコンにならない


### 種類の判定（win: `ui/icons.rs` のワーカー）

ワーカーは、初めて見た拡張子ごとに 1 回だけ、次の順に判定し、結果を `TypeClass::{PerType(添字), PerPath}` として拡張子の表に入れる。 レジストリだけを読み、候補のファイルを読まない。

1. `AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_DEFAULTICON, ".拡張子")`: 値が `%1` を含む場合は `PerPath`
2. `AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_PROGID, ".拡張子")` で ProgID を得て、`HKEY_CLASSES_ROOT` の `<ProgID>\ShellEx\IconHandler` を `RegOpenKeyExW` で開く。 開ければ `PerPath`。 `.拡張子\ShellEx\IconHandler` と `SystemFileAssociations\.拡張子\ShellEx\IconHandler` も同じく調べる（登録の場所の揺れに備える。 開くだけで、値は読まない）
3. 1 と 2 の失敗が「関連付けがない」「キーがない」（`ERROR_NO_ASSOCIATION`、`ERROR_FILE_NOT_FOUND` と、その HRESULT）以外の場合は `PerPath`
4. それ以外は、`SHGetFileInfoW(".拡張子", FILE_ATTRIBUTE_NORMAL, SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES)` で添字を得て `PerType(添字)`

- バッファーが足りない場合（`E_POINTER`）は、返された長さで 1 回だけ取り直す。 値の長さの上限は 32,767 単位とし、超える場合は `PerPath`
- 判定の結果の分類（`TypeClass` を決める規則。 1〜3 の結果の組から決める部分）は、core の純粋な関数 `classify_type(default_icon, has_handler, failure) -> TypeDecision` にする


### 保持の表

| 表         | 鍵               | 値                           | 上限 | 捨て方                         |
|------------|------------------|------------------------------|------|--------------------------------|
| 拡張子の表 | 拡張子（小文字） | `PerType(添字)` か `PerPath` | 1024 | 最も長く使われていない項目から |
| パスの表   | 候補のパス       | 添字                         | 4096 | 最も長く使われていない項目から |

- 2 つの表と、要件 12 の `IconStore` は、core の `LruMap`（鍵の表と、最後に使った順番の `BTreeMap`。 追加、参照、削除が O（log n））を使う
- 上限は、設定にしない。 パスの表の 1 件は、パスの文字列と添字で、4096 件でも約 1 MB 以下である
- 表は、UI のスレッドとワーカーで共有する（`Mutex`）。 ワーカーは、結果を書き込んだ後に `WM_APP_ICON` を送る
- 候補の描画（`index_for`）の順: 拡張子の表で `PerType` ならその添字、`PerPath` か `PerPath` の名前ならパスの表、どちらにもなければ、ワーカーに要求して、代替の添字を返す


### 通知による取得し直し（3.15）

- メイン ウィンドウの作成の後に、`SHChangeNotifyRegister`（`SHCNRF_ShellLevel | SHCNRF_NewDelivery`、`SHCNE_ASSOCCHANGED | SHCNE_UPDATEIMAGE`、デスクトップの PIDL を対象）を 1 回呼び、メッセージ `WM_APP_SHELLNOTIFY` で受ける。 終了で `SHChangeNotifyDeregister` を呼ぶ
- 受けたとき、`SHChangeNotification_Lock` でイベントの種類を得て、`SHChangeNotification_Unlock` で解放する
    - `SHCNE_ASSOCCHANGED`: 拡張子の表とパスの表を空にする。 `IconStore` の起動中の鍵を外す（保存の鍵の項目は残す）
    - `SHCNE_UPDATEIMAGE`: 同じく空にする（変わった添字だけを選ぶ処理は、頻度が低いため設けない）
    - 空にした後、再描画する。 表示中の行は、代替の添字で描かれ、ワーカーが取得し直す
- `WM_SETTINGCHANGE` の `SPI_SETNONCLIENTMETRICS` でも、同じく空にする（システムのイメージ リストが作り直され得るため）
- 登録に失敗した場合は、ログに 1 行（`ui.shell_notify_failed`）を記録し、通知なしで動く（関連付けの変更は、再起動まで反映されない）


### ディスクの読み取り

| 種類                              | 候補のファイル        | レジストリ | 回数                                |
|-----------------------------------|-----------------------|------------|-------------------------------------|
| 拡張子で決まる種類（`.txt` など） | 読まない              | 読む       | 拡張子ごとに 1 回                   |
| パスごとの種類（`.exe` など）     | 読む                  | 読む       | パスごとに 1 回（表から捨てるまで） |
| フォルダー                        | 読む（`desktop.ini`） | 読む       | フォルダーごとに 1 回               |


### 試験

- V1（`furler-core`）:
    - `icon_key`: フォルダー、拡張子なし（`PerPath`）、`.` で終わる、`.` で始まる名前、複数の `.`（`a.tar.gz` は `gz`）、大文字（`TXT` と `txt` が同じ）、16 文字と 17 文字、空白と記号、既定でパスごとの 4 種（大文字を含む）
    - `classify_type`: `%1` を含む、ハンドラーあり、関連付けなし、キーなし、その他の失敗、すべて正常
    - `LruMap`: 上限ちょうどと 1 つ超え、参照で順番が新しくなる、最も古い項目から捨てる、空にする、上限 1
- Mutation Testing: `ui/iconkind.rs`、`ui/lru.rs`
- PoC-14（実装の前、利用者が実行）: 指定したフォルダーの下のファイルを走査し、各ファイルについて、判定の結果と、パスごとの `SHGetFileInfoW` の添字を比べる。 `PerType` と判定した種類で、パスごとの添字と異なるファイルがあれば、判定の誤りとして一覧にする。 拡張子ごとの判定の時間と、パスごとの問い合わせの時間も測る
- V2: 関連付けを変えたとき（既定のアプリの変更）に、アイコンが変わること。 `.exe`、`.lnk`、`.url`、フォルダーの個別のアイコンが表示されること


### 実機で未確認の事項

- PoC-14 で確かめた事項: `ASSOCSTR_PROGID` は、利用者の既定のアプリの選択を反映した（`.txt` が `Applications\sakura.exe`、`.png` が `IrfanView.png`）。 「関連付けがない」場合の HRESULT は `0x80070483`（`ERROR_NO_ASSOCIATION`）だった。 拡張子ごとと判定した 434 種類（10,662 ファイル）で、パスごとの添字との食い違いはなかった
- PoC-14（`C:\Windows\Cursors`、`System32`、`Fonts`）で、`.cur`、`.ani`、`.scr`（`DefaultIcon` が `%1`）と `.msc`（`%1` とハンドラー）をパスごとと判定した。 拡張子ごとと判定した 115 種類（`.dll`、`.mui`、`.cpl` など）に、食い違いはなかった。 拡張子のない名前で、システムの属性を持つファイルが食い違ったため、拡張子のない名前をパスごとにした
- `AssocQueryStringW` が、候補のファイルを読まないこと（文書は「レジストリから取得する」と書く。 `ASSOCF_VERIFY` を付けない）
- 既定のアプリの変更で、`SHCNE_ASSOCCHANGED` が届くこと。 届かない場合は、再起動で反映する（既知の制約）
- 内容がローカルにないファイルのアイコン（3.14）。 開発の環境に OneDrive がなく、PoC-15 と実機の確認を保留した。 パスごとの `SHGetFileInfoW` が、そのファイルをダウンロードするかも未確認である。 設計は、Explorer の方針（オフラインのファイルを、個別のアイコンのために読まない）に合わせ、ダウンロードを起こし得る操作を避ける側にした


## 要件 12: アイコンの縮小の方式と、縮小した画像の保持

要件 12 の設計。 描き方の計画、縮小、保持の規則は `furler-core` の純粋な関数と型に集め（V1 と Mutation Testing の対象）、`furler-win` は、画素の取得、描画、ファイルの読み書きのスレッドだけを持つ。 方式の比較は `docs/poc/poc13_icon_scale.md` にある。


### 設定

| 設定                       | 値                                                | 既定              | 範囲      |
|----------------------------|---------------------------------------------------|-------------------|-----------|
| `[ui.icons] scaling`       | `"fast"`、`"smooth"`、`"smooth_cached"`、`"none"` | `"smooth_cached"` | 左の 4 つ |
| `[ui.icons] cache_entries` | 整数                                              | 256               | 32〜65536 |
| `[ui.icons] cache_dir`     | 絶対パスの文字列（`%名前%` を展開する）           | 指定なし          | 下記      |

- `[ui.icons] cache_dir` の指定がない場合、保存先は、ローカル用の保存先（`%LOCALAPPDATA%\Furler`）の下の `icon_cache` である
- `[ui.icons] cache_dir` は、ドライブ文字で始まる絶対パスだけを受け付ける。 相対パス、ネットワークのパス（`\\` で始まる）、定義されていない環境変数を含むパスは、既定の保存先にして警告する（要件 9.9 と同じ仕組み）。 指定した場所は、`nfr` の要件 4.5 の保存先として扱う
- 範囲の下限 32 は、表示する行の上限（30）を下回らないための値である。 上限 65536 は、利用者が、アイコンの種類が多い環境で、保持の数を増やせるための値である。 メモリの使用量は、件数とは別に、画素の合計の上限（256 MiB。 下記）で抑える


### 描き方の計画（core: `ui/iconscale.rs`）

- `plan_icon_draw(target, lists, scaling) -> IconPlan` を、設定の読み込みと DPI の変更のときに 1 回だけ求め、`App` に持つ（12.3）。 `lists` は、システムのイメージ リストの大きさと、ジャンボかどうかの組である
- `IconPlan` は、次のいずれかである
    - `Native { list }`: 描く大きさと同じ大きさのリストがある。 方式によらず `ImageList_Draw` で描く（12.2）
    - `Center { list }`: `"none"` の場合。 描く大きさ以下で最も大きいリストを、元の大きさで、描く領域の中央に描く（12.12）
    - `Scale { list, scaling }`: それ以外。 描く大きさ以上で最も小さいリストを元にし、方式で縮小する。 ジャンボは、描く大きさが 64 画素を超えるときだけ使う（要件 11 の設計と同じ）
- 元にできるリストがない場合（`"none"` で、描く大きさ以下のリストがない場合）は、`Scale { scaling: Fast }` にする（12.12）。 縮小の元にできるリストもない場合は、最も大きいリストの `Center` にする（引き伸ばさない。 11.4）
- アイコンを表示しない設定（要件 3.3）では、計画を持たない


### 縮小と描画

- `fast`: `ImageList_DrawIndirect` に `ILD_SCALE` を付けて描く（12.4）。 PoC-13 で、`DrawIconEx` と同じ画質で、約 17 倍速かった
- `smooth`: 画素を取り出し、面積平均で縮小し、`AlphaBlend` で描く。 縮小した画像を保持しない（12.5）
- `smooth_cached`: `smooth` と同じ方法で縮小し、保持の表（下記）に入れる。 次からは、表の画像を `AlphaBlend` で描く（12.6）

- 画素の取り出し: `ImageList_GetIcon`、`GetIconInfo`、`GetDIBits`（32 bpp、上から下）。 アルファがすべて 0 の画像は、マスクから不透明度を作る。 画素を事前乗算してから縮小する（core の `premultiply`、`apply_mask_alpha`、`downscale_area`）。 PoC-13 で、暗い背景でも白い縁取りが出ないことを確かめた
- 描画: 縮小した画素を、描く大きさの作業用の DIB セクション（1 つを使い回す。 大きさが変わったら作り直す）に写し、`AlphaBlend`（`AC_SRC_ALPHA`）で描く。 表の項目ごとに GDI のオブジェクトを持たない（GDI のハンドルの数を増やさない）
- 画素の取り出しと縮小は、UI のスレッドで行う（システムのイメージ リストを、ワーカーのスレッドから使わないため）。 1 個あたり約 120 マイクロ秒（PoC-13、36 画素）


### 保持の表（core: `ui/iconcache.rs`）

`IconStore` は、縮小した画像を、2 つの鍵で引けるように持つ。 方式が `smooth_cached` のときだけ使う。

- 項目: 元のリストの大きさ、描く大きさ、事前乗算した画素、アイコンの場所（下記。 ない場合もある）、最後に使った順番
- 起動中の鍵: `(システムのイメージ リストの添字, 描く大きさ)`。 シェルは、同じアイコンを表すファイル（同じ関連付けの拡張子など）に、同じ添字を返す前提である（実機で未確認。 下記）。 この鍵で、起動中の重複がまとまる（12.9）
- 保存の鍵: `(アイコンの場所, 元のリストの大きさ, 描く大きさ)`。 次の起動の後の重複と、保存したファイルの照合に使う（12.9）
- 上限: 項目の数が `[ui.icons] cache_entries` 以下、画素の合計が 256 MiB 以下。 超える場合は、最後に使った順番が最も古い項目から捨てる（12.7）
    - 画素の合計の上限は、固定の値である。 大きいアイコンと多い件数を組み合わせた設定（128 画素で 65536 件は 4 GiB）で、メモリを使い切らないための値である。 36 画素なら約 51,000 件を保持できる
    - 最後に使った順番は、増え続ける番号（`u64`）で表し、番号から鍵への順序つきの表（`BTreeMap`）を持つ。 使うたびの番号の付け替えと、最も古い項目の取り出しは、O（log n） である
- 状態: 最後の保存より後の変更の有無と、変更の最初の時刻を持つ。 インデックスと同じく、最初の変更から 5 分（`SAVE_DELAY`）で保存する


### アイコンの場所（重複の判定と、変更の検出）

- ワーカーのスレッドは、方式が `smooth_cached` で、計画が `Scale` の場合に限り、添字の取得に続けて、`SHGetFileInfoW`（`SHGFI_ICONLOCATION`）で、アイコンを持つファイルのパスと番号を得る。 さらに、そのファイルの大きさと最終更新日時を `GetFileAttributesExW` で得る
    - 拡張子で決まる種類（要件 3.14）は、拡張子ごとに 1 回だけ、`SHGFI_USEFILEATTRIBUTES` を付けて場所を得る（候補のファイルを読まない）。 パスごとの種類は、パスごとに得る
- アイコンの場所は、`IconLocation { path（UTF-16 のまま）, index, file_size, last_write }` である。 鍵には、パス（ASCII の大文字と小文字を区別しない）と番号を使い、大きさと最終更新日時は、照合に使う（12.10）
- 場所が得られない場合（空のパス、ファイルの情報が得られないなど）は、起動中の鍵だけで保持し、保存しない
- `.txt` などの同じ関連付けのファイルは、同じアイコンの場所（関連付けたアプリのファイルと番号）になるため、保存の鍵でまとまる。 実行ファイルごとに異なるアイコンは、実行ファイルごとの項目になる
- 追加のディスクの読み取りは、パスごとの種類では新しいパスごとに 2 回、拡張子で決まる種類では拡張子ごとに 1 回（アイコンを持つファイルの情報の取得）である（ワーカーのスレッドで行う）。 計画が `Native` の場合と、`smooth_cached` 以外の方式では、行わない


### 保存のファイル（core: `ui/iconcache.rs` の `encode`、`decode`）

- 名前: 保存先のフォルダーの `icons.bin`。 書き込みは、同じフォルダーの `icons.bin.tmp` に書いてから置き換える（`Storage::write_atomic`。 `nfr` の要件 4.6）
- 保存先のフォルダーは、本体の保存先とは別の `Storage` で扱う。 キャッシュの保存先に書けなくても、本体の保存先の状態（`ReadOnly`）を変えない
- 形式（リトル エンディアン）:
    - 先頭（32 バイト）: 識別子 `FURLICO\0`（8 バイト）、版 `u32`（1）、予約 `u32`（0）、項目の数 `u32`、本体の長さ `u32`、本体の CRC32 `u32`、先頭の 28 バイトの CRC32 `u32`
    - 項目（項目の数だけ並べる）: パスの長さ `u16`（UTF-16 の単位で 1〜1024）、パス `u16[]`、番号 `i32`、ファイルの大きさ `u64`、最終更新日時 `u64`（FILETIME）、元のリストの大きさ `u16`、描く大きさ `u16`（1〜256）、縮小の方法 `u8`（1: 面積平均）、予約 `u8`、画素 `u32[描く大きさ × 描く大きさ]`（事前乗算した BGRA）

- 項目は、最後に使った順番の新しい順に並べる。 保存では、ファイルが上限を超えない分だけを書く。 読み込みでは、上限（項目の数と、画素の合計の 256 MiB）に収まる分だけを先頭から使う
- パスが 1024 単位を超えるアイコンの場所は、保存しない（起動中の鍵だけで保持する）。 パスの上限（`nfr` の 32,767 単位）より小さくし、壊れたファイルの読み込みで確保する量を抑える
- ファイルの大きさの上限は 264 MiB（画素の上限の 256 MiB と、パスなどの 8 MiB。 `Storage::read_limited`。 `nfr` の要件 7.2）。 超える場合は読まない
- 読み込みの失敗（読めない、上限を超える、識別子・版・CRC の不一致、途中で終わる、項目の値が範囲外）は、ファイル全体を使わず、ログに 1 行（`ui.icon_cache_unreadable`。 内容とパスを含めない）を記録する。 画面には警告を表示しない。 次の保存で、上書きする（12.11）
- ファイルがない場合（初回の起動）は、0 件の読み込みとして扱う。 読み込みの件数は、ログに 1 行（`ui.icon_cache_loaded`。 通知）を記録する（実機の確認で、保存した画像を使ったことを確かめるため）
- 版が異なるファイルも、同じく使わずに上書きする（形式を変えたときは、版を上げる）


### 読み込みと保存の時機（12.8、12.13、12.14）

- 読み込み: 方式が `smooth_cached` で計画が `Scale` になったとき（起動、再読み込み、DPI の変更）に、別のスレッドで 1 回だけ読み、解読する。 結果を UI のスレッドに通知し、保存の鍵だけで表に入れる。 読み込みが終わるまでの描画は、表を待たず、縮小して描く
- 照合: ワーカーから、添字とアイコンの場所が届いたとき、保存の鍵で表を引く。 項目があり、ファイルの大きさと最終更新日時が一致すれば、起動中の鍵にも結び付ける。 一致しなければ、その項目を捨てる（12.10）
- 保存: 変更から 5 分後と、終了のときに保存する。 UI のスレッドで、表を写した値（エンコードした `Vec<u8>`）を作り、別のスレッドで書く（終了のときは、終了の処理の中で書く）
- 方式が `smooth_cached` 以外のとき、計画が `Native` のときは、読み込みも保存もしない（12.13）


### 再読み込み（12.16）

- 方式を `smooth_cached` から他に変えた場合: 表を、保存せずに捨てる
- 方式を他から `smooth_cached` に変えた場合: 読み込みから始める
- `[ui.icons] cache_entries` を変えた場合: 上限を超える分を、古い順に捨てる
- `[ui.icons] cache_dir` を変えた場合: 保存の鍵だけの項目（前の保存先から読んだもの）を捨て、新しい保存先から読み込む。 起動中の鍵を持つ項目は残し、次の保存で新しい保存先に書く
- 大きさ（`[ui.icons] size`、書体、DPI）が変わった場合: 計画を求め直す。 表の古い大きさの項目は、上限で古い順に捨てる


### 異常系

- 保存先のフォルダーを作れない、書き込めない（権限、容量不足）: 表は使い続け、保存をやめる。 警告（`ui.icon_cache_write_failed`）を起動中に 1 回表示する（`nfr` の要件 4.4）
- 保存の途中でプロセスが終わる: 一時ファイルへの書き込みと置き換えのため、前回の `icons.bin` が残る
- 保存のファイルが壊れている、形式が異なる: 使わずにログに記録し、次の保存で上書きする（12.11）
- 画素の取り出しに失敗する（GDI の失敗など）: `fast` と同じく縮小して描く。 表に入れない
- アイコンの場所が得られない: 起動中の鍵だけで保持し、保存しない
- アイコンのファイルの内容が、大きさと最終更新日時を変えずに変わる: 検出できない（既知の制約）。 古い画像のまま表示される。 `icons.bin` を消すと作り直す
- 2 つ目のプロセス: 単一インスタンス（要件 1.9）のため、書き手は 1 つである

- ログと警告には、保存のファイルのパスとアイコンの場所のパスを含めない（`nfr` のログの規則）
- 保存のファイルは、アイコンを持つファイルのパス（主に実行ファイルと DLL）を含む。 インデックスのスナップショットと同じく、ローカル用の保存先にだけ置く


### 要件との対応

| 要件        | 実現                                                    | 確認   |
|-------------|---------------------------------------------------------|--------|
| 12.1、12.15 | 設定の読み込み（`IconScaling`、範囲、パスの検証、警告） | V1     |
| 12.2        | `IconPlan::Native` と `ImageList_Draw`                  | V1、V2 |
| 12.3        | `plan_icon_draw` を設定の読み込みと DPI の変更で求める  | V1     |
| 12.4        | `ILD_SCALE`                                             | V2     |
| 12.5        | `downscale_area` と、表を使わない描画                   | V1     |
| 12.6、12.7  | `IconStore`（2 つの鍵、上限、古い順に捨てる）           | V1     |
| 12.8        | 保存先の決定、読み込みと保存の時機                      | V1、V2 |
| 12.9        | 起動中の鍵と保存の鍵                                    | V1、V2 |
| 12.10       | 大きさと最終更新日時の照合                              | V1     |
| 12.11       | `decode` の失敗の分類                                   | V1     |
| 12.12       | `IconPlan::Center`                                      | V1、V2 |
| 12.13       | 方式と計画による、読み書きの有無                        | V1     |
| 12.14       | 読み込みと保存の別スレッド                              | V2     |
| 12.16       | 再読み込みの扱い                                        | V2     |


### 試験

- V1（`furler-core`）:
    - `plan_icon_draw`: 同じ大きさのリストがある（4 方式のすべてで `Native`）、`none` の中央と、元にできるリストがない場合、ジャンボの規則（64 と 65）、すべてのリストが小さい場合
    - `downscale_area`、`premultiply`、`apply_mask_alpha`: PoC-13 の試験（同じ大きさ、2 × 2 の平均、整数でない比、重みの和、一様な画像、大きさ 0）
    - `IconStore`: 起動中の鍵の当たりと外れ、保存の鍵の結び付け、照合の不一致で捨てる、項目の数の上限（ちょうどと 1 つ超え）、画素の合計の上限（試験では上限を注入して小さい値で確かめる）、古い順に捨てる、使った項目の順番の付け替え、異なる添字で同じ場所の項目がまとまる
    - `encode` と `decode`: 往復、識別子・版・CRC・長さの不一致、途中で終わる、範囲外の値（パスの長さ 0 と 1025、描く大きさ 0 と 257）、上限を超える項目の数
    - 設定: 方式の値、範囲の境界（31 と 32、65536 と 65537）、型の誤り、保存先のパスの規則（相対、`\\`、未定義の環境変数）
- Mutation Testing: `ui/iconscale.rs`、`ui/iconcache.rs`、設定の読み込みのファイル
- V2: 表示倍率 100 % と 150 % での 4 方式の見た目、既定の設定で縮小しないこと、再起動の後に保存した画像を使うこと（ログの読み込みの件数）、2 つの `.txt` ファイルが 1 つの項目になること、保存先を書き込めない場所にしたときの警告、再読み込みでの切り替え


### 実機で未確認の事項

- シェルが、同じアイコンを表すファイルに、同じ添字を返すこと。 返さない場合も、保存の鍵でまとまるため、正しさは変わらない（起動中に、同じ画像の項目が複数になる）
- `SHGFI_ICONLOCATION` が返す内容（`.lnk`、`.url`、フォルダー、アイコンのハンドラーを持つ種類）。 実装の前に一次情報で確かめる。 場所が得られない種類は、保存しない
- `ImageList_DrawIndirect` の `ILD_SCALE` は、PoC-13（150 %）で、comctl32 v6 のマニフェストなしで動いた。 100 % では未確認


## 要件 13: 外観のスタイル、角、背景の素材

外観のスタイル（`modern`、`classic`）を、外観の各項目の既定値の組として加える。 引き継ぎの順序（領域、全体、OS）の、OS の前に、スタイルの段を 1 つ入れる。 角と背景の素材は、Windows の DWM の属性で実現し、Furler は形と素材を描かない。 背景の素材を使う間は、ウィンドウを入力欄、候補の一覧、状態の行の 3 つの区画に分け、区画ごとに、領域の中とマージンの不透明度を選べる（要件 13.14）。 入力欄（`EDIT`）は、描画を横取りして、面だけを半透明にし、文字とカーソルを不透明に描く。 PoC-16 で、角、背景の素材、タイトルバーとの組み合わせを、PoC-17 で、入力欄、一覧、マージン、選択した行の半透明の描き方を、Windows 11（build 26300）の実機で確かめた。


### 設定

```toml
[ui]
style = "modern"          # "modern"（既定）、"classic"

[ui.window]
corner = "round"          # "system"、"round"、"small"、"square"。 既定はスタイルに従う

[ui.backdrop]
type = "none"             # "none"、"mica"、"acrylic"、"mica_alt"（要件 17 は "transparent"、"layered"）。 既定は、どちらのスタイルも "none"
background_opacity = 0    # 背景の不透明度（%）の全体の既定（0〜100。 0 は素材だけ、100 は不透明）。 背景の素材を使う間だけ効く
margin_opacity = 0        # マージンの背景の不透明度の全体の既定。 省略時は background_opacity

[ui.input]
border_width = 1          # 入力ボックスの枠の太さ（0〜8）。 省略時はスタイルの既定（[ui.window] border_width を引き継がない）
background_opacity = 100  # 入力ボックスの中の背景の不透明度。 省略時は [ui.backdrop] background_opacity、なければスタイルの既定
margin_opacity = 0        # 入力欄の区画のマージンの不透明度。 省略時は [ui.backdrop] margin_opacity

[ui.list]
background_opacity = 0    # 候補の一覧の中の背景の不透明度
margin_opacity = 0        # 一覧の区画のマージンの不透明度

[ui.list.selection]
background_opacity = 100   # 選択した行の背景の不透明度（0〜100。 既定 100。 全体の既定を引き継がない）

[ui.status]
background_opacity = 0
margin_opacity = 0

[ui.input.colors]
caret = "#1A1A1A"         # 入力欄のカーソルの色（入力ボックスだけ。 label と同じ）。 省略時は入力欄の文字の色
```

- `corner` の値と DWM の値: `system` は属性を指定しない。 `round` は `DWMWCP_ROUND`、`small` は `DWMWCP_ROUNDSMALL`、`square` は `DWMWCP_DONOTROUND`（属性は `DWMWA_WINDOW_CORNER_PREFERENCE`）
- `[ui.backdrop] type` の値と DWM の値: `mica` は `DWMSBT_MAINWINDOW`、`acrylic` は `DWMSBT_TRANSIENTWINDOW`、`mica_alt` は `DWMSBT_TABBEDWINDOW`、`none` は `DWMSBT_NONE`（属性は `DWMWA_SYSTEMBACKDROP_TYPE`）。 値の名前は、利用者が設定アプリと文書で知る名前にした
- `[ui.input] border_width`: 入力ボックスの枠の太さを、ウィンドウの枠と別に指定できるようにする。 理由: `modern` では、ウィンドウの枠を DWM が描き（Furler は描かない）、入力ボックスには枠を描くため、1 つの値では表せない。 省略時は、スタイルの既定を使い、`[ui.window] border_width`（全体の指定）を引き継がない。 理由: ウィンドウの枠の太さを変えたときに、入力ボックスの枠が、暗黙に変わらないようにするため。 範囲は、`[ui.window] border_width` と同じ 0〜8
- 書体の大きさ（`size`）は、0.1 ポイント単位の小数を受け付ける（`10.5` など。 範囲は 6〜72 のまま）。 内部では、0.1 ポイントの整数（`u16`）で持つ。 理由: `modern` の既定の 10.5 ポイント（Fluent の Body の 14 epx）を表すため。 読み取りは、整数と小数の両方を受け付け、有限の数でない値（TOML の `nan`、`inf`）と負の値は、値の誤り（`config.invalid_value`）にして引き継ぎ先を使う。 0.1 単位に四捨五入してから、範囲（6〜72）を確かめる
- 不透明度（`background_opacity`、`margin_opacity`、`[ui.list.selection] background_opacity`）: 0〜100 の整数（%）。 小数、範囲外、型の誤りは、値の誤り（`config.invalid_value`）にして、その項目だけ引き継ぎ先を使う。 不透明度は、背景の素材を使う間だけ効き、`none` の間は、すべての部分を不透明に描く（従来と同じ）。 区画の範囲と引き継ぎは、下の「値の決め方」と「背景の素材の描き方」に書く
- 不透明度の項目を、色の表（`colors`）でなく、領域の節に置く理由: 余白の設定（`padding`、`gap`）と同じく、部分の描き方の設定だからである。 色の表には、色（`caret` を含む）だけを置く
- キーの名前は、透ける色のキーの名前に `_opacity` を付けた形にした（`background` → `background_opacity`、`[ui.list.selection] background` → `[ui.list.selection] background_opacity`）。 理由: `opacity` だけでは、文字ごとウィンドウが透ける設定と読めるため。 透けるのは背景の面だけで、文字、枠の線、アイコン、カーソルは、常に不透明である。 マージンの色は、全体の背景の色（`[ui.colors] background`）で、キーは `margin_opacity` とした
- 用語: マージンは、外周の余白（`[ui.window] padding`）と、部品の間隔（`gap`）の部分である。 入力ボックスの内側の余白（`[ui.input] padding_x`、`padding_y`）は、入力ボックスの中に含み、入力欄の `background_opacity` で塗る
- `caret` は、入力ボックスの色の表（`[ui.input.colors]`）だけに置く。 理由: カーソルは入力欄にしかなく、同じく入力ボックスにしかない `label` と揃えるため。 `[ui.colors] caret` は、未知のキーとして警告する
- `[ui.list.selection] background_opacity` に 0 を指定すると、選択した行は、文字の色（`[ui.list.selection] foreground`）でしか見分けられない。 値としては受け付け、README に注意を書く
- 文字の高さ（`lfHeight`）は、`-round(0.1 ポイント単位の値 × DPI ÷ 720)` で求める（四捨五入は、0 から遠い方へ）。 整数の大きさのとき、従来の `-MulDiv(pt, dpi, 72)` と同じ結果になる（`MulDiv` も四捨五入する）。 これを T-uistyle で、6〜72 のすべての整数と、96、120、144、192 の DPI で確かめる（要件 13.3 を保つため）


### スタイルの既定値（core: `ui/style.rs`）

既定値の正本は、`style.rs` の表と、この節の表だけである。 要件、設定ファイルの説明は、値を複製せず、この節を参照する。

```rust
pub enum UiStyle { Modern, Classic }           // 既定は Modern（要件 13.1）
pub enum Corner { System, Round, Small, Square }
pub enum Backdrop { None, Mica, Acrylic, MicaAlt, Transparent, Layered }   // Transparent は面だけを透かす方式、Layered はウィンドウの全体を透かす方式（要件 17）
pub struct StyleDefaults {
    pub corner: Corner,
    pub backdrop: Backdrop,
    pub spacing: Spacing,                       // 96 DPI の画素
    pub fonts: StyleFonts,                      // 領域ごとの FontConfig。 空は OS のフォント
    pub palette: Option<StylePalette>,          // None は、従来の配色（resolve_palette の結果）
}
pub fn style_defaults(style: UiStyle, dark: bool) -> StyleDefaults;
```

寸法（96 DPI の画素）:

| 項目                       | `classic` | `modern` |
|----------------------------|-----------|----------|
| `[ui.window] padding`      | 8         | 12       |
| `[ui.window] border_width` | 1         | 0        |
| `[ui.window] gap`          | 4         | 8        |
| `[ui.input] border_width`  | 1         | 1        |
| `[ui.input] padding_x`     | 6         | 8        |
| `[ui.input] padding_y`     | 6         | 8        |
| `[ui.input] label_gap`     | 8         | 8        |
| `[ui.list] row_padding`    | 3         | 4        |
| `[ui.list] line_spacing`   | 6         | 8        |
| `[ui.status] row_padding`  | 3         | 4        |
| `[ui.status] line_spacing` | 6         | 8        |
| `[ui.window] corner`       | `system`  | `round`  |
| `[ui.backdrop] type`       | `none`    | `none`   |

不透明度（%。 背景の素材または `transparent` を使う間の既定）:

| 部分                       | `modern`                          | `classic`                         |
|----------------------------|-----------------------------------|-----------------------------------|
| 入力ボックスの中           | 100                               | 100                               |
| 候補の一覧と状態の行の中   | ライト 50、ダーク 30（`ui/16.7`） | ライト 50、ダーク 30（`ui/16.7`） |
| マージン（3 つの区画とも） | 0                                 | 0                                 |
| 選択した行                 | 100（書いたときの扱いは下記）     | 100                               |

- `modern` と `classic` の既定は、入力ボックスを不透明、マージンを素材、一覧と状態の行の中を、背景の色の薄い層（素材の上の内容の層。 `ui/16.7`）にする。 層を使わない（素材だけ）場合は、`background_opacity = 0` を指定する。 素材も `transparent` も使わない `classic` は、すべての部分を 100 にするため、見た目が変わらない。 入力ボックスの中を半透明にするかは、利用者が `[ui.input] background_opacity` で選ぶ（PoC-17 では 70 % で読みやすかった）
- 層の既定は、スタイルによらず、背景の素材（`mica`、`acrylic`、`mica_alt`）または `transparent` を使うときに使う（`UiSettings::layer_dark`。 配色がダークかを返す）。 背景の素材が `none` と `layered` のときは、すべての部分を 100 にする（「値の決め方」）。 選択した行の既定が、利用者の書いた一覧の不透明度に追従する条件（`modern`、または `transparent`）は、層の選択と別の判定である（`UiSettings::selected_follows_list`）

書体:

- `classic`: すべての領域で、書体と大きさを指定しない（OS のフォント。 `SystemParametersInfoForDpi` の `lfMessageFont`）。 従来と同じである
- `modern`: 英数字などは `["Segoe UI Variable Text", "Segoe UI"]`、CJK の文字は `["Yu Gothic UI", "Meiryo UI"]`。 大きさは、入力ボックスと候補の一覧が 10.5 ポイント、状態が 9 ポイント
- スタイルの書体がすべてインストールされていない場合は、OS のフォントを使い、警告しない（要件 13.4。 利用者の設定の誤りでないため）。 `resolve_fonts` の出どころに、スタイルの段を加え、この段だけ、警告の対象から外す

配色:

- `classic`: `palette` は `None`。 従来の `resolve_palette`（ライトはシステムの色、ダークは組み込みのダークの配色）を使う
- `modern`: 下の表の配色を使う。 ライトは OS の色から、ダークは、OS のテーマから取得した背景と文字（取得できないとき、または値が妥当でないときは固定値）から求める（要件 16.11、16.12。 取得の方法は「ダークの背景と文字の取得」）。 `style_palette(style, dark, sys)` が、`SysColors` を受け取る。 薄い文字は `derive_dim`、強調と記号の読みやすさは `ensure_contrast`（どちらも `wincolor.rs`）

| 項目                             | ライト                                                                  | ダーク                               |
|----------------------------------|-------------------------------------------------------------------------|--------------------------------------|
| `background`                     | `COLOR_WINDOW`                                                          | OS から取得（固定値は `#202020`）    |
| `foreground`                     | `COLOR_WINDOWTEXT`                                                      | OS から取得（固定値は `#EEEEEE`）    |
| `[ui.list.selection] background` | 背景に黒を 4 %                                                          | 背景に白を 6 %                       |
| `[ui.list.selection] foreground` | `foreground` と同じ                                                     | 同じ                                 |
| `dim`                            | 背景に `foreground` を 55 %（対比 4.5 まで増やす）                      | 同じ式                               |
| `accent`                         | `AccentDark1`（なければ `COLOR_HIGHLIGHT`）。 対比 4.5 まで文字へ寄せる | `AccentLight2`（なければ `#60CDFF`） |
| `mark`                           | `#C42B1C`（固定。 対比 4.5 まで文字へ寄せる）                           | `#FF99A4`（固定）                    |
| `border`                         | 背景に `foreground` を 18 %                                             | 同じ式                               |
| 入力ボックスの背景               | `COLOR_WINDOW`                                                          | 背景に `foreground` を 5 %           |

- 入力ボックスの背景は、`classic` では、従来どおり、ウィンドウの背景を引き継ぐ
- カーソルの色（`caret`）: 入力ボックスの指定、入力欄の文字の色（解決後の値）の順に決める。 `InputUserColors` に `caret` を足し、解決後の `InputColors` に `caret: Rgb` を足す


### 値の決め方

```rust
pub fn resolve_style(style: UiStyle, theme: ThemeSetting, os_dark: bool, high_contrast: bool, sys: &SysColors, user: &UserStyle) -> Style;
pub fn resolve_spacing(style: UiStyle, user: &UserSpacing) -> StyleSpacing;   // UserSpacing は、項目ごとの Option。 UiSettings::spacing が layout::Spacing に直す
pub fn effective_backdrop(user: Option<Backdrop>, high_contrast: bool) -> Backdrop;   // どちらのスタイルも既定は None
pub fn resolve_opacity(backdrop: Backdrop, user: &UserOpacity, layer_dark: bool, selected_follows_list: bool) -> Opacities;   // layer_dark: 一覧と状態の層の選択（配色がダークなら 30、ライトなら 50。 スタイルによらない。 要件 16.7、17.2）。 selected_follows_list: 選択した行の既定が、書いた一覧の不透明度に追従するか（`modern`、または `transparent`。 要件 16.13）。 2 つは、別の判定
pub fn sections(layout: &Layout) -> Sections;                            // core: layout.rs
pub fn opacity_alpha(percent: u8) -> u8;                                  // 0〜100 % を 0〜255 にする（四捨五入）
pub fn backdrop_hidden(in_use: Backdrop, opacities: &Opacities) -> bool; // ui.backdrop_hidden の判定
pub fn font_pixel_height(size_tenths: u16, dpi: u32) -> i32;
pub fn effective_corner(user: Option<Corner>, style: UiStyle) -> Corner;
```

- 色: 領域の指定、全体の指定、スタイルの配色（`modern`）または従来の配色（`classic`）の順に、項目ごとに決める。 ハイ コントラストの間は、従来どおり、システムの色だけを使う（要件 9.6）
- 書体: 領域の指定、全体の指定（`same_as_input` の一覧は、間に入力ボックスの解決後の値）、スタイルの書体、OS のフォントの順に、`face`、`cjk_face`、`size` を別々に決める
- 寸法: 領域の指定、スタイルの既定の順（`[ui.window] border_width` は、ウィンドウの枠だけの値で、入力ボックスの枠に波及しない。 `[ui.input] border_width` が未指定なら、スタイルの既定）。 寸法の設定は、従来、読み取りで既定値を入れていた。 これを、項目ごとの `Option` にし、`resolve_spacing` でスタイルの既定を入れる
- 角と背景の素材: 利用者の指定、スタイルの既定の順。 ハイ コントラストの間は、背景の素材を `None` にする（要件 13.10）
- 不透明度（`resolve_opacity`）: 引数の `backdrop` は、実際に使う素材（`backdrop_in_use` の結果。 ハイ コントラストと、属性の指定の失敗を反映した値）である。 これが `None` なら、すべて 100 にする（素材を表示できない間に、半透明の面が黒く見えないため）。 それ以外は、部分ごとに次の順で決める（要件 13.14）
    - 領域の中（入力、一覧、状態）: 領域の `background_opacity`、`[ui.backdrop] background_opacity`、スタイルの既定（入力 100。 一覧と状態は、上の表のとおり）
    - マージン: 領域の `margin_opacity`、`[ui.backdrop] margin_opacity`、`[ui.backdrop] background_opacity`、スタイルの既定（0）
    - 選択した行: `[ui.list.selection] background_opacity`、既定 100。 全体の既定を引き継がない。 理由: 全体を半透明にしても、選択した行は、どの候補を選んでいるかを示すため、既定では不透明に保つ。 `selected_follows_list` が真（`modern`、または `transparent`）のときは、利用者が `[ui.list] background_opacity`（なければ `[ui.backdrop] background_opacity`）を書いたときだけ、その値を既定にする（要件 16.13、17.2。 実機で、背景 25 % のとき、不透明な選択行だけが浮いて見えたため）。 書かないときの層の既定（50、30）には合わせない。 薄い塗り（黒 4 %、白 6 %）が、ほぼ見えなくなるため
    - 背景の色の指定は、不透明度を変えない（引き継ぎの段に入れない）。 理由: 色だけを変えて、素材を見せ続けられるようにするため。 不透明に塗るには、不透明度を書く（`background_opacity = 100`）。 色と不透明度を両方書くと、その色が、書いた不透明度で塗られる（例: `[ui.backdrop] background_opacity = 50` のとき、`[ui.list.colors] background` の色も 50 % で塗る）
- 不透明度が使われない警告（要件 13.19）: 実際に使う素材が `None` で、ハイ コントラストでなく、不透明度の 9 つの項目のいずれかが指定されている場合に、`ui.opacity_ignored` を 1 回出す。 判定は、コアの純粋な関数 `opacity_ignored(in_use: Backdrop, high_contrast: bool, user: &UserOpacity) -> bool` に置く。 1 回の判定は、設定の再読み込みで解除する

```rust
pub struct UserOpacity {                          // 設定の値。 項目ごとの Option
    pub window: Option<u8>, pub window_margin: Option<u8>,
    pub input: Option<u8>, pub input_margin: Option<u8>,
    pub list: Option<u8>, pub list_margin: Option<u8>, pub selected: Option<u8>,
    pub status: Option<u8>, pub status_margin: Option<u8>,
}
pub struct AreaOpacity { pub inner: u8, pub margin: u8 }   // %
pub struct Opacities { pub input: AreaOpacity, pub list: AreaOpacity, pub status: AreaOpacity, pub selected: u8 }
pub struct Sections { pub input: Rect, pub list: Rect, pub status: Rect }   // 区画（マージンを含む）
```
- テーマのライトとダークは、従来の `ThemeSetting::is_dark`（設定 `theme` と OS の設定）で決める


### 背景の素材の描き方

背景の素材が `None` 以外の間だけ、描き方を変える。 `None` の間は、従来の描き方のままである。 背景の素材は、`modern` と `classic` の両方で使える。


#### 区画とマージン

- 区画（`sections`）: クライアント領域を、上から入力欄、候補の一覧、状態の行の 3 つの区画に、幅いっぱいで分ける。 区画の境目は、領域の間の隙間（`gap`）の中にあり、隙間の上半分（`gap / 2`。 切り捨て）を上の区画が、残りを下の区画が受け持つ。 入力欄の区画は、上端から、入力ボックスの下の隙間の上半分まで。 状態の行が表示されない場合（要件 9.17）は、一覧の区画が、下端までを受け持つ
- マージン: 区画から領域（入力ボックス、一覧、状態の行の矩形）を除いた部分である。 外周の余白は、それぞれの区画が受け持つ（上の余白は入力欄、下の余白は最後の区画）
- 配置は、不透明度によらず、素材を使わない場合と同じである（要件 13.16）。 区画は、配置を変えずに、塗り分けの範囲だけを決める
- 枠（ウィンドウの枠と、入力ボックスの枠）: 枠の色で、常に不透明に描く。 理由: 透けるのは面だけで、線は文字と同じく不透明にする（要件 13.14）。 枠が透けると、入力ボックスの境目が見えにくくなる。 ウィンドウの枠は区画に含めない
- 状態の行を表示しない場合: `[ui.status]` の不透明度は使わず、下の余白は、一覧の区画の `margin_opacity` で塗る
- タイトルバー（`title_bar = true`）: 素材は Windows が描くため、不透明度の対象外である


#### 塗り方

- フレームの拡張: `DwmExtendFrameIntoClientArea` に、すべての辺を -1 にした `MARGINS` を渡し、クライアント領域の全体を、素材の上に描く。 配置を求め直したときは、使うかどうかが変わるときだけ渡す（全体を広げるため）。 属性の指定の後（タイトルバーの切り替え、再読み込み、`WM_SETTINGCHANGE`）は、渡し直す（タイトルバーの切り替えで拡張が外れるかが未確認のため）。 素材を `None` に戻したときは、0 を渡す
- 二重のバッファ: 背景の素材の間は、`BeginBufferedPaint`（`BPBF_TOPDOWNDIB`、`BPPF_ERASE`。 アルファ 0 で消した 32 ビットの DIB）に描き、`EndBufferedPaint` で転送する。 起動時に `BufferedPaintInit` を 1 回呼び、終了時に `BufferedPaintUnInit` を呼ぶ
- 面: マージンは全体の背景の色（`Style::window_bg`）、領域の中はその領域の背景の色、選択した行は `[ui.list.selection] background` を、それぞれの不透明度で塗る。 画素の色は、不透明度を掛けた値（DWM が求める、アルファを掛けた形）にし、`GetBufferedPaintBits` で得た画素に直接書く。 不透明度 100 の部分は、従来どおり GDI で塗って、`BufferedPaintSetAlpha(buffer, rect, 255)` で不透明にしてもよい（同じ結果になる）
- 文字（一覧、状態、ラベル）: 面の不透明度が 100 未満の部分は、`DrawThemeTextEx`（`DTT_COMPOSITED | DTT_TEXTCOLOR`）で、塗った面の上に重ねる。 PoC-17 で、半透明の面の上に崩れずに重なることを確かめた。 100 の部分は、従来どおり GDI で描く。 テーマのハンドルは、`WM_PAINT` のたびに `OpenThemeData(hwnd, "WINDOW")` で開き、描き終えたら閉じる（Windows のテーマの変更の後に、古いハンドルで描かないため）。 基線の揃えは、矩形の上端を「基線 − その書体の `tmAscent`」にして揃える。 下線（拡張子の強調）は、下線つきのフォントで描く
- アイコン: 行のアイコンは、アルファを持つ画像で描く。 半透明の面の上で、アルファが正しく合成されるかは、実機で未確認である。 正しくない場合は、アルファつきの画素を `AlphaBlend` で描く


#### 入力欄の描き方（win: `ui/edit_paint.rs`）

- 背景の素材の間、入力欄（`EDIT`）をサブクラス化し、`WM_PAINT` を横取りする。 `BeginBufferedPaint` のバッファに、`WM_PRINTCLIENT` で `EDIT` 自身に描かせ、アルファを付けて転送する。 `EDIT` の外の内側の余白（`padding_x`、`padding_y`、ラベル）は、親ウィンドウが、入力欄の `background_opacity` で描く。 入力ボックスの枠は、親ウィンドウが不透明に描く
- サブクラス: 入力欄には、キー割り当てのためのサブクラス（`window.rs` の `edit_proc`）がすでにある。 描画の横取りは、新しいモジュール `edit_paint.rs` に置き、`edit_proc` から呼ぶ（サブクラスを 2 重にしない）
- 不透明度 100（`buffered`）: 入力ボックスの背景で描かせ、`BufferedPaintSetAlpha(255)` で不透明にする
- 不透明度 100 未満（`matte`）: 黒の背景と白の背景で 1 回ずつ描かせ（親の `WM_CTLCOLOREDIT` が、描かせ方に応じて背景の色を返す）、2 枚の差の 3 色の平均から、文字の画素ごとの不透明度を求める。 入力ボックスの背景を指定の不透明度で塗った面の上に、文字を不透明で重ねる。 選択の反転のように、背景によらず同じ色の画素は、不透明になる。 PoC-17 で、描画の時間は 1 回 0.25 ミリ秒以下だった
- 入力のたびの描き直し: `EDIT` は、入力のたびに、`WM_PAINT` を経ずに直接描く。 文字の入力、カーソルの移動、選択、IME の変換、貼り付けなどのメッセージ（PoC-17 の `EDIT_REDRAW_AFTER` の一覧）の後に、`InvalidateRect` と `UpdateWindow` で描き直させる マウスの移動（`WM_MOUSEMOVE`）は、左ボタンを押している間（ドラッグでの選択）だけ描き直す
- カーソル（要件 13.18）: Furler が自分で描くカーソル（以下、自前のカーソル）と、Windows のカーソルを、次の条件で使い分ける
    - 自前のカーソルを使う: 背景の素材を使う間（入力欄の描画を横取りする間。 不透明度によらない）と、`caret` を指定した間
    - Windows のカーソルを使う: 上以外（素材を使わず、`caret` の指定もない）。 従来と同じ表示である
    - 理由: Windows のカーソルは、画面の色を反転して直接描く（XOR）。 半透明の面の上では白く見えて位置が分からず（PoC-17）、色を指定しても、反転の結果の色になり、指定の色にならない。 不透明度 100 の間も自前にするのは、素材を使う間の描き方を 1 つにするため
- 自前のカーソルの描き方: Windows のカーソルを、何も描かない形（中身が 0 の 1 ビットの画像の `CreateCaret`）に置き換え、`EDIT` の描画の後に、`GetCaretPos` の位置へ、書体の高さ（`tmHeight`）と、Windows の設定の幅（`SPI_GETCARETWIDTH` を DPI で拡大）の縦線を、カーソルの色（アルファ 255）で描く。 素材を使う間は、横取りのバッファーの画素に描く。 素材を使わない間は、`EDIT` の元の `WM_PAINT` の後に、入力欄の DC に GDI で描き、入力のたびの描き直し（下記）を、素材を使う間と同じに行う。 点滅は、`GetCaretBlinkTime` の間隔のタイマーで行い、入力のたびに、表示の状態から数え直す。 入力先が入力欄に来たとき（`WM_SETFOCUS`）にタイマーを置き、離れたとき（`WM_KILLFOCUS`）にタイマーを止める。 設定の再読み込みで、使い分けの条件が変わったときは、入力先が入力欄なら、Windows のカーソルの表示と非表示を切り替える
- Windows のカーソルの置き換え: `EDIT` は、入力先を受けたとき、書体を受けたときなどに、カーソルを作り直す。 `HideCaret` の回数で隠す方法は、作り直しのきっかけを塞ぎ切れず、反転したカーソルが重なって薄く見えた（設定の再読み込みの後と、非アクティブから入力欄のクリックで戻した後）。 そこで、`EDIT` の処理のたびに、`GetGUIThreadInfo` でカーソルの幅と高さを確かめ、印（幅 7 画素、高さは `EDIT` のカーソルより 1 画素高い）でなければ置き換える。 何も描かない画像は、画面に反転して重ねても画面を変えないため、表示の状態と点滅によらず見えない。 置き換えた後も、`EDIT` が位置を設定するため、`GetCaretPos` と IME の候補の位置は変わらない。 Furler が描くのをやめるとき（再読み込みで条件が変わったとき）は、通常の形（Windows の設定の幅、書体の高さ）に作り直す。 画像を作れないときは、`HideCaret` で隠す
- 素材を使わず、`caret` の指定もない間: サブクラスは、描画を横取りしない（従来の `EDIT` の描画）


#### 用いなくなる部品

帯の方式の部品を外す: `Layout::band_bottom`、`Metrics::band_pad`、`Spacing::backdrop_band`、`frame_extend_bottom`、`transparent_areas` と `Transparency`（`resolve_opacity` と `Opacities` に置き換える）。 理由: 全領域を同じ規則（区画ごとの不透明度）で描くため、入力欄だけの帯と、帯の下の余白が要らなくなる（要件 13.16）。


### DWM の属性の指定（win: `ui/look.rs`）

- 属性の指定は、新しいモジュール `look.rs` に集める。 タイトルバーのダーク モードの指定（`placement.rs`）も、ここへ移す
- ダーク モード（`DWMWA_USE_IMMERSIVE_DARK_MODE`）: Furler の配色がダークで、ハイ コントラストでない間、タイトルバーの表示の有無によらず、真を渡す。 それ以外は偽を渡す（要件 13.11）。 背景の素材の色合いも、この属性に従う（PoC-16）
- 角: 実際の値が `System` 以外のとき、または前回が `System` 以外で、今回 `System` になったとき（`DWMWCP_DEFAULT` を渡して戻す）に指定する。 `System` のままなら、呼ばない
- 背景の素材: 実際の値が `None` 以外のとき、または前回が `None` 以外で、今回 `None` になったとき（`DWMSBT_NONE` を渡し、フレームの拡張を 0 に戻す）に指定する（要件 13.13）。 `None` のままなら、呼ばない。 理由: 背景の素材に対応しない OS で、使わない利用者に警告を出さないため
- 前回の値は、`App` に持つ（`applied_corner`、`applied_backdrop`）
- 指定の時機: ウィンドウの作成の後、設定の再読み込み、`WM_SETTINGCHANGE`（`ImmersiveColorSet`、`SPI_SETHIGHCONTRAST`）、タイトルバーの表示の切り替えの後
- 失敗の扱い: `DwmSetWindowAttribute` の HRESULT が失敗のとき、背景の素材は `None` として描き（フレームを広げない）、角は指定を使わず、それぞれ 1 回だけ警告する（要件 13.9）。 背景の素材の指定が成功し、`DwmExtendFrameIntoClientArea` が失敗した場合も、背景の素材の失敗と同じに扱う（属性に `DWMSBT_NONE`、拡張に 0 を渡し、不透明に描き、`ui.backdrop_unsupported` を 1 回警告する）。 理由: 拡張のないまま透かして描くと、背景が黒になり、ライトの配色の文字が読めない（PoC-16 の `glass_gdi` で、黒い面を確認した）。 実際に背景の素材を使うかの判定は、コアの純粋な関数 `backdrop_in_use(requested: Backdrop, attribute_ok: bool, extend_ok: bool) -> Backdrop` に置く。 ダーク モードの属性の失敗は、従来どおり警告しない（ライトのタイトルバーのままで、動作に影響しない）。 1 回の判定は、設定の再読み込みで解除する。 背景の素材に対応しない OS（build 22621 未満）で、HRESULT が失敗になるかは、実機で未確認である（PoC-16 の環境は、すべて成功した）
- タイトルバー: 背景の素材は、タイトルバーにも描かれる。 クライアント領域との間に、隙間は出ない（PoC-16 で確認した）
- 非アクティブ: OS の挙動に従い、Furler は何もしない。 Mica は変わらず、Acrylic と Mica Alt は灰色の単色になる（PoC-16）
- 表示の後の指定し直し（`look::refresh_backdrop_while_shown`）: ウィンドウを表示した後と、表示中の属性の指定の後に、背景の素材を、いったん `DWMSBT_NONE` にしてから指定し直す。 理由: 実機（build 26300）で、表示の前に指定した Mica と、隠して表示し直した後の Mica が、壁紙の色合いを持たない単色のままだった。 表示中に値が変わると、色合いが出た。 見え方は、アクティブかどうかでは切り替わらなかった。 この処理は、原因を確かめないまま見え方を直す回避策である（原因は「実機で未確認の事項」）。 開くときのちらつきはなかった


### 診断

| 種類                      | 重さ | 文（画面）                                                                 |
|---------------------------|------|----------------------------------------------------------------------------|
| `ui.backdrop_unsupported` | 警告 | `This version of Windows cannot show the backdrop. It is turned off.`      |
| `ui.corner_unsupported`   | 警告 | `This version of Windows cannot round the window corners.`                 |
| `ui.backdrop_hidden`      | 警告 | `The backdrop is hidden because every part is opaque.`                     |
| `ui.opacity_ignored`      | 警告 | `The area opacity settings have no effect without a translucent backdrop.` |

- `ui.backdrop_hidden`: 背景の素材が `None` 以外で、すべての部分（3 つの区画の中とマージン、選択した行）の不透明度が 100 の場合に出す。 描き方は、指定どおりにする。 画面の文は、表のとおりである（`transparent` でも同じ文を使う）
- 値の誤り（`style`、`corner`、`[ui.backdrop] type` の未知の値、型の誤り、`border_width` の範囲外、`size` の有限でない値と負の値、不透明度の範囲外と小数、`caret` の色の書式の誤り）は、既存の `config.invalid_value` で、その項目だけ引き継ぎ先にして警告する（要件 13.12）
- 画面の文には、内部情報（HRESULT、関数名）を含めない。 HRESULT の値は、ログの詳細（`detail`）にだけ残す


### 異常系

- 設定の値の誤り: 上の「診断」に従う
- OS が属性に対応しない、フレームの拡張の失敗: 上の「DWM の属性の指定」の失敗の扱いに従う。 表示は続ける
- `DrawThemeTextEx` の失敗: その文字を GDI で描き直し、ログに 1 回だけ残す
- `BufferedPaintInit` の失敗: `BeginBufferedPaint` の失敗と同じに扱う
- `size` の有限でない値、負の値: 値の誤りとして、引き継ぎ先を使う
- ハイ コントラスト: 背景の素材を使わず、警告しない。 角と書体と寸法は使う
- `BeginBufferedPaint` の失敗: その回の描画は、従来の描き方（メモリ DC）で行う。 透かす領域は黒で塗られるため、1 回だけ `ui.resource_failed` を警告する
- `OpenThemeData` の失敗: その回の透かす領域の文字も、GDI で描く（読みにくくなる）。 1 回だけ `ui.resource_failed` を警告する
- 入力欄のサブクラス化（`SetWindowLongPtrW` が 0 を返す）の失敗: 従来のコードは、戻り値を確かめていない（失敗すると、キー割り当ても効かない）。 戻り値を確かめ、失敗した場合は、`EDIT` の描画を横取りできず、素材の上で文字が見えなくなる（PoC-16 の `plain`）ため、背景の素材を使わずに描き（`backdrop_in_use` を `None` にする）、1 回だけ `ui.resource_failed` を警告する
- `GetBufferedPaintBits` の失敗: その回の面を、不透明に描く（`BufferedPaintSetAlpha(255)`）。 描画のたびに起きうるため、画面に警告せず、ログに 1 回だけ残す
- `matte` の写し（2 回目の描かせ方の前の画素の複製）のメモリの確保: 入力ボックスの大きさ（数十 KB）で、確保の失敗は Rust の既定（中止）に従う。 対象外とする理由: 失敗する規模でない
- カーソル: `GetCaretPos` の失敗は、その回のカーソルを描かない。 `SetTimer` の失敗は、カーソルを点滅させず、表示したままにする。 どちらも警告しない（入力は続けられる）
- 不透明度の値の誤り: 上の「診断」に従う
- Windows の透明効果が無効: OS の挙動に従う（実機で未確認）
- 再読み込みで `None` に戻す: 属性に `DWMSBT_NONE`、フレームの拡張に 0 を渡し、従来の描き方に戻す（要件 13.13）
- 対象外: DWM の合成の無効（Windows 8 以降は常に有効で、対象 OS は Windows 11）。 タイムアウトと再試行（属性の指定と描画は、画面のスレッドの同期の呼び出しで、待ちが起きない。 失敗は 1 回の処理で決める）。 同時実行（属性の指定と描画は、すべて画面のスレッドで行う）。 ファイルへの書き込み（この機能は書かない）


### 要件との対応

- 13.1（V1）: `UiStyle` の既定と読み取り。 確認: T-uistyle
- 13.2（V1）: `resolve_style`、`resolve_spacing`、`resolve_fonts`、`effective_corner`、`effective_backdrop` の順序。 確認: T-uistyle
- 13.3（V1）: `style_defaults(Classic, _)` が、従来の既定値（`Spacing::default()`、OS のフォント、`resolve_palette`）と一致する。 確認: T-uistyle
- 13.4（V1）: `modern` の書体と大きさ、スタイルの書体がないときに警告しない。 確認: T-uistyle、T-font
- 13.5（V2）: `look.rs` の角の指定。 確認: 実機の表示
- 13.6（V2）: 背景の素材の指定と、不透明度が 100 未満の部分を透かすこと。 確認: 実機の表示、T-uistyle（`resolve_opacity`）
- 13.7（V2）: 入力欄の `buffered`（不透明）の描き方。 確認: 実機の表示（IME、カーソル、選択）
- 13.8（V2）: 透かす領域の文字の描き方、タイトルバーとの組み合わせ。 確認: 実機の表示
- 13.9（V2）: 属性の指定の失敗の処理。 確認: 実機（対応しない OS は用意できないため、HRESULT の失敗を、試験用の差し替えで確かめる）
- 13.10（V1）: `effective_backdrop` のハイ コントラスト。 確認: T-uistyle
- 13.11（V2）: `look.rs` のダーク モードの指定。 確認: 実機の表示
- 13.12（V1）: 設定の読み取りの検証と警告。 確認: T-settings
- 13.13（V2）: 再読み込みでの指定し直しと、`None` への戻し。 確認: 実機の操作
- 13.14（V1）: `resolve_opacity` の引き継ぎの順序と、`sections` の区画の範囲。 確認: T-uistyle、T-layout
- 13.15（V2）: 入力欄の `matte` の描き方。 確認: 実機の表示（文字、選択、IME、カーソル）
- 13.16（V1）: 不透明度と素材によらず、配置が同じであること。 確認: T-layout
- 13.17（V2）: 一覧、状態、マージン、選択した行の半透明の面と、文字の重ね方。 確認: 実機の表示
- 13.18（V2）: 自分で描くカーソルと、カーソルの色。 確認: 実機の表示、T-settings（`caret` の読み取りと引き継ぎ）
- 13.19（V1）: `opacity_ignored` の判定。 確認: T-uistyle


### 試験

- T-uistyle（core: `style.rs` の単体試験）: スタイル × テーマ × 利用者の指定（領域、全体、なし）× ハイ コントラストの組で、色、寸法、書体、角、背景の素材が、引き継ぎの順序どおりに決まること。 `classic` の既定値が、従来の既定値（`Spacing::default()` などの既存の定数）と一致すること。 期待値は、表の値を直接書き、実装と同じ式で求めない。 `resolve_opacity`: 素材 `None` ですべて 100、部分ごとの引き継ぎ（領域、全体、スタイルの既定。 背景の色の指定は、不透明度を変えないこと）、`classic` の層の既定（ライト 50、ダーク 30）、`margin_opacity` の全体の既定がないときの `opacity` の引き継ぎ、`selected_opacity` が全体を引き継がないこと、`selected_follows_list` が真のときだけ、書いた一覧の不透明度に追従すること、すべて 100 のときの `ui.backdrop_hidden`。 `opacity_ignored`（素材 `None` と指定あり、指定なし、ハイ コントラスト）。 `opacity_alpha` の端（0、50、100）。 `backdrop_in_use`（属性と拡張の成否、入力欄のサブクラス化の成否、ハイ コントラスト）。 文字の高さの式が、整数の大きさで従来の `MulDiv` と一致すること
- T-layout（core: `layout.rs` の単体試験）: `sections` が、隙間を上半分と残りに分けること（奇数の隙間、隙間 0）、状態の行を表示しない場合に一覧の区画が下端まで受け持つこと、状態の行の一時の表示がある間の区画（状態の領域を表示しない設定を含む）、3 つの区画がクライアント領域を隙間なく覆うこと。 帯の部品を外した後、配置が素材の有無で変わらないこと
- T-message（core: `status.rs` と `layout.rs` の単体試験）: 「状態の行の一時の表示」の節の優先順と非表示の条件、`compute_layout` の `status_message` と状態の領域の表示の有無の組み合わせ。 実機の確認は、`tests/gui/verify_actions.ps1` と `verify_actions_args.ps1` の判定を、ウィンドウの高さの比較から、状態の行の画像の比較に変える
- T-settings: `style`、`corner`、`[ui.backdrop] type`、`[ui.input] border_width`、小数の `size`、不透明度の 9 つの項目（範囲 0〜100、小数、型の誤り）、`caret`（入力ボックス、書式の誤り、`[ui.colors] caret` の未知のキーの警告）の読み取りと警告。 `size` の `nan`、`inf`、負の値、丸めた後の範囲の境界（5.94、5.96、72.04、72.06）
- 変異試験の対象: `style.rs`、`layout.rs`、`theme.rs`、`settings.rs` の変更した関数。 画素の計算は、OS に依存しない純粋な関数として core（`ui/compose.rs`）に置き（`matte_pixel`、`surface_pixel`、矩形を塗る `fill_rect`、行ごとの合成 `matte_rows`。 画素は `iconscale` と同じ `u32` の `0xAARRGGBB` で、事前乗算の丸めも `premultiply` と同じ四捨五入）、`furler-win` は、バッファを得て呼ぶだけにする。 素材が見えない警告の判定（`backdrop_hidden`）、行の不透明度の選択（`Opacities::row`）も core に置き、単体試験と変異試験の対象にする（文字の画素、背景の画素、選択の反転の画素、不透明度 0 と 100）
- V2（実機）: 手順書 `docs/verification/ui_style_runbook.md` と、撮影の自動化のスクリプト（`tests/gui/verify_ui_style.ps1` の共通の処理を使う）で確かめる。 対象: 入力欄の不透明度 100 と 70、一覧と状態とマージンの不透明度、選択した行の不透明度、カーソルの色と点滅と跡、IME（手作業）、ライトとダーク、Mica と Mica Alt、タイトルバーの有無、再読み込み（不透明度の変更、`none` への戻し）、ハイ コントラスト


### 実機で未確認の事項

- GDI で "Segoe UI Variable Text" を選べるか。 選べない場合は "Segoe UI" を使う（表示は壊れない）
- 背景の素材に対応しない OS で、属性の指定の HRESULT が失敗になるか
- Windows の透明効果を無効にした環境での背景の素材の見え方
- 透かす領域の上のアイコンのアルファ
- 自分で描くカーソルと、IME の変換中の文字（CorvusSKK のインラインの変換で、`GetCaretPos` の位置が変換中の文字の位置に合うか）。 PoC-17 の IME の確認は、Windows のカーソルで行った
- 表示の前と、隠して表示し直した後の Mica が単色になる原因（ウィンドウの種類 `WS_EX_TOOLWINDOW` と `WS_POPUP`、表示の方法 `SWP_NOACTIVATE` と `SetForegroundWindow`、フレームの全体の拡張のいずれによるか）。 回避策（表示の後の指定し直し）が効かない版の Windows が出た場合は、原因を調べる
- 入力欄（`matte`。 ClearType の色の縁が出る）と、一覧（テーマの描画。 グレースケール）の文字の見た目の差。 並べて気になる場合は、半透明の間だけ、入力欄の書体をグレースケール（`ANTIALIASED_QUALITY`）にする
- 素材を使わない間の自前のカーソル（入力欄の DC に直接描く方式。 PoC-17 は、素材を使う間だけを確かめた）
- `modern` の配色と寸法の値（実機で調整する）


## 要件 14: 文字の装飾

候補の行の要素と入力ボックスのラベルに、太字、斜体、下線、取り消し線、色を、条件ごとに指定できる。 core の `ui/decor.rs` が、規則の解釈、文字ごとの装飾の決定、拡張子の補い、表示する色の決定を行い（OS に依存しない純粋な関数）、win の `paint` が、装飾ごとのフォントで描く。 拡張子の強調は、既定の装飾（下線）に加え、規則の結果が拡張子を区別しない場合の補い（要件 14.10）で保つ。 補いをなくすのは、利用者が、設定で明示したときだけである（要件 14.11）。


### 設定

```toml
[ui.list]
default_decoration = true        # 真偽値（既定 true）。 false: 候補の行の既定の装飾（拡張子の下線、選択の記号の色）を使わない
allow_plain_extension = false     # true: 拡張子を区別しない表示を、補わずに許す（要件 4.4、14.11）

[ui.status]
default_decoration = true        # 真偽値（既定 true）。 false: 状態の行の既定の装飾（`notice` の色）を使わない

[[ui.list.line]]
elements = [
  { type = "mark", suffix = " ", italic = true },
  { type = "icon" },
  { type = "name", styles = [
      { match = "ext", underline = false, color = "#2060C0" },
      { match = "regex", pattern = '^\d{8}_', color = "dim" },
      { match = "hit", bold = true },
      { match = "all", italic = true, strike = true, when = { cloud = true } },
  ] },
  { type = "fill" },
  { type = "dir", color = "dim", truncate = "start" },
]

[ui.input.label]                  # ラベルの装飾の共通の指定
italic = true
[ui.input.label.args]             # 引数入力モード（Args: <名前>）。 共通の指定に重ねる
bold = true
[ui.input.label.run]              # 実行モード（Run:）
underline = true
color = "accent"
```

- 要素のキー: 既存の `color`、`bold` に、`italic`、`underline`、`strike`（真偽）を足す。 `mark`、`name`、`dir`、`kind`、`text`、状態の行の要素が持つ。 `icon`、`fill`、`space` は、持たない。 要素の指定は、規則の前の初期値である。 要素の `underline = false` では、既定の拡張子の下線を消せない。 消すには、`ext` の規則で `underline = false` を指定する（既定の拡張子の下線は、規則として、要素の指定の後に入る）
- `styles`: 規則の配列。 候補の行（`[[ui.list.line]]`）の `mark`、`name`、`dir`、`kind`、`text` が持つ。 状態の行は持たない。 1 つの要素で 16 個まで。 そのうち `match = "regex"` は 4 個まで
- 規則のキー: `match`（`"all"`（既定）、`"ext"`、`"stem"`、`"hit"`、`"regex"`）、`pattern`（`match = "regex"` のとき必須。 ほかでは使えない）、`when`、`bold`、`italic`、`underline`、`strike`、`color`
- `match` の対象: `name` と `dir` は、すべての値を使える。 `ext`、`stem` は `name` だけである。 `mark`、`kind`、`text` は、`all` だけである（要件 14.4）
- `when` のキー: `dir`（真偽。 偽はファイル）、`link`、`system`、`cloud`、`pinned`（いずれも真偽）、`index`（文字列。 検索しているインデックスの名前。 大文字小文字を区別しない）。 すべてを満たす項目だけに適用する（要件 14.2）。 隠し属性は、索引に持たない（定義の `hidden` で、索引に入れるかを決める）ため、条件にできない
- 属性の値: 真偽は、指定した値に決める（`false` は、先の指定の解除。 要件 14.5）。 `color` は、`"dim"`、`"accent"`、`"#RRGGBB"`、`"default"`（先の色の指定を解除する）
- `pattern`: `path-rules` の `Pattern`（正規表現。 `regex-lite`）。 大文字小文字は、区別しない（`Pattern` は、常に区別しない構築で、区別を戻す指定 `(?-i)` は、誤りになる。 `search` の照合と同じ）。 装飾の規則では、上限を、`PatternLimits { max_chars: 128, regex_size: 16 KiB, regex_nest: 20 }` にする（検索の既定より小さい。 理由: 描画のたびに評価するため）
- ラベルの表: `[ui.input.label]` に、`bold`、`italic`、`underline`、`strike`、`color`。 `[ui.input.label.args]`、`[ui.input.label.run]` は、共通の指定に重ねる（属性ごとに、後の指定が勝つ）。 `color` がない場合は、`[ui.input.colors] label`（要件 14.12）
- `default_decoration = false` で無効になる既定の装飾は、2 つである: (D1) `name` の拡張子の下線、(D2) `mark` と `notice` の要素の既定の色（記号の色）。 候補の行（`mark`、`name`）は `[ui.list] default_decoration`、状態の行（`notice`）は `[ui.status] default_decoration` に従う（要件 9.5）。 無効の間、D2 の要素の既定の色は、文字の色になる。 可視化した記号（要件 4.1、4.2）の色は、既定の装飾でなく、安全な表示の一部で、変わらない。 `RowOptions::defaults` は、この真偽値を領域別に持つ
- 既存の設定との互換: `[ui.list]` の `default_decoration`、`allow_plain_extension`、`styles`、`[ui.input.label]` がなければ、従来と同じ表示になる（D1、D2 が働く）。 ただし、選択した行の色の扱いは、要件 14.7 に従い、変わる（下の「選択した行と色」）


### 型と依存（core）

- 依存の向き: `textstyle` ← `safe_text` ← `decor` ← `rowfmt`。 `decor` は、`rowfmt` に依存しない
- `ui/textstyle.rs`（新規。 最下層。 型だけ）: `ColorSpec`（`rowfmt` から移す。 `rowfmt` は再公開する）、`Attrs`、`Decor`、`Patch`
- `safe_text::Seg` に `decor: Decor` を足す。 `Style`（`Plain`、`Ext`、`Mark`）は、文字の役割として残す。 `Atom` も `decor` を持ち、併合と結合の判定は、`style` と `decor` の両方が同じ場合だけ行う。 `Seg` と `Atom` の生成箇所（`rowfmt.rs`、`safe_text.rs` とその試験）は、`Decor::default()` を指定するよう、すべて直す

```rust
// textstyle.rs
pub enum ColorSpec { Default, Dim, Accent, Rgb(Rgb) }
pub struct Attrs(u8);                        // 太字 1、斜体 2、下線 4、取り消し線 8 のビット集合。 Default は 0
pub struct Decor { pub attrs: Attrs, pub color: ColorSpec }           // Default あり
pub struct Patch { pub bold: Option<bool>, pub italic: Option<bool>, pub underline: Option<bool>, pub strike: Option<bool>, pub color: Option<ColorSpec> }

// decor.rs
pub struct RegexRule { source: String, pattern: Pattern }             // PartialEq、Eq は、source だけで比べる（Pattern は、比較を持たないため）
pub enum Select { All, Ext, Stem, Hit, Regex(RegexRule) }
pub struct When { pub dir: Option<bool>, pub link: Option<bool>, pub system: Option<bool>, pub cloud: Option<bool>, pub pinned: Option<bool>, pub index: Option<String> }
pub struct StyleRule { pub select: Select, pub when: When, pub patch: Patch }
pub struct RowOptions { pub defaults: bool, pub allow_plain_extension: bool }
pub struct DecorEnv { pub opts: RowOptions, pub palette: Palette, pub high_contrast: bool }
pub struct RowContext<'a> { pub flags: ItemFlags, pub index: &'a str, pub current: bool, pub hits: &'a [Range<usize>] }  // hits: この要素の文字列のバイトの範囲

pub enum Role { Name, Dir, Mark, Kind, Text, Notice }   // Notice: 状態の行の警告
pub fn decorate(text: &str, role: Role, base: Decor, rules: &[StyleRule], ctx: &RowContext, env: &DecorEnv) -> Rendered;     // 規則の適用（拡張子の補いの前。 base は要素の指定）
pub fn ensure_extension_distinct(r: &mut Rendered, base: Decor, ctx: &RowContext, env: &DecorEnv) -> bool; // 補いを働かせたとき真。 truncate の後に呼ぶ
pub fn effective_color(spec: ColorSpec, role: Role, current: bool, env: &DecorEnv) -> Rgb;            // 表示する色
pub struct WarnOnce { .. }                  // 設定の読み込みごとに 1 回だけ警告する判定（fire、reset）。 拡張子の補いとフォントの作成の失敗が使う
pub fn should_warn_ext_restored(restored: bool, current: bool, once: &mut WarnOnce) -> bool;   // 選択していない行で補いが働いた最初の 1 回だけ真
```

- `Role`: 要素の種類（`decor.rs`）。 `decorate` は、`Elem` を受け取らず、要素の指定（`base`）と規則（`rules`）を受け取る（`decor` は `rowfmt` に依存しない）。 `rowfmt` が、`Elem` から取り出して渡す。 `Elem` は、`bold: bool` を `attrs: Attrs` に替え、`styles: Vec<StyleRule>` を足す。 `Elem`、`LineFormat`、`Format` の `PartialEq`、`Eq` は、`RegexRule` の手書きの実装で、そのまま保つ
- `RowData`（`rowfmt.rs`）: `selected` を、`marked`（複数選択の印 `*`）に改名し、`current`（強調表示中の現在の行。 `paint` の `LineStyle.selected`）、`index`（検索しているインデックスの名前）、`hits`（`name` と `dir` の一致した部分）を足す。 「選択した行」（要件 14.7）は、`current` を指す。 `LineSource::value` は、要素（`Elem`）と `DecorEnv` を受け取る。 `Name` と `Dir` と `Mark`、`Kind`、`Text` は、要素の規則で装飾した `Rendered` を返す。 同じ種類の要素が 2 つあっても、要素ごとの規則を使える
- `Measure::width(&self, s: &str, attrs: Attrs) -> i32`（旧署名は `width(&self, s)`）。 呼び出し元は、すべて直す: `build_slots`（`prefix`、`suffix`、空白は、要素の `attrs`。 文字列は、`Seg` ごとの `decor.attrs`）、`Slot::px`、`window.rs` の `label_width`（ラベルの装飾）、試験の `Cols8`


### 規則の適用（core: `ui/decor.rs`）

- 適用の順序（要件 14.3、14.5）:
    1. 元の名前の文字ごとに、要素の指定（`attrs`、`color`）を初期値にする
    2. `defaults` が真なら、既定の規則 D1（`Ext` に `underline = true`。 `name` だけ）を、利用者の規則の前に置く
    3. 規則を書かれた順に見る。 `when` を満たさない規則は、飛ばす。 一致する文字の範囲に、`patch` の指定した属性だけを、上書きする
    4. 可視化した記号（`Style::Mark`）の文字は、規則の対象にしない。 記号の色（`Mark`）で、飾りなしに描く（要件 14.8）
    5. 同じ `Style` と `Decor` が続く文字を、1 つの `Seg` にまとめる（`render_name` の結果の形）
    6. 省略（`safe_text::truncate`）
    7. 拡張子の補い（`ensure_extension_distinct`。 次の項）
- 範囲の決め方: `All` は全体。 `Ext` は、`safe_text` の拡張子の規則（最後の `.` 以降。 先頭の `.` だけは、拡張子なし）と同じ。 `Stem` は、拡張子の前（拡張子がなければ全体）。 `Hit` は、検索語に一致した部分（次の項）。 `Regex` は、空でない一致。 範囲は、元の名前の文字の位置で持つ。 `Hit` と `Regex` の範囲は、`safe_text` が省略で使う、結合文字と ZWJ で連なる絵文字の規則で、前後に広げ、文字のまとまりの途中で、装飾が切り替わらないようにする
- 正規表現の評価: 文字列が 256 文字を超える要素では、`Hit` と `Regex` を評価しない（一致なし）。 `find_iter` は、`regex-lite` の文書で、最悪が `O(m * n^2)` になる（`m` は式の大きさ、`n` は文字列の長さ）。 そのため、`find_at` を繰り返し、1 つの規則につき、一致を 16 個までにする（1 回の探索は `O(m * n)`）
- 省略: `Seg` を分けるときに、`decor` を引き継ぐ。 省略の記号は、残した先頭側の最後の文字（なければ、残した後ろ側の最初の文字、それもなければ、要素の `decor`）の `decor` を使う
- 色と選択した行: 「選択した行と色」に従う


#### 選択した行と色

- `effective_color` が、表示する色を 1 か所で決める（`paint` の `piece_color` と、拡張子の補いの判定が、これを使う）。 順序: 選択した行（`current`）は、選択の文字色。 ハイ コントラストは、`Dim`、`Accent` を OS の色（`palette`）にし、`Rgb` を使わず、文字の色にする。 それ以外は、`Rgb`、`Dim`、`Accent`、`Default`（`Mark`、`notice` の要素は、`defaults`（`default_decoration` の値）が真なら記号の色。 偽なら文字の色）
- 既存の挙動の変更: 従来、`piece_color` は、選択した行でも、`Rgb` の要素の色を使った。 要件 14.7 は、選択した行で、すべての色の指定を使わないと定める。 そのため、要素の `color = "#RRGGBB"` も、選択した行では、選択の文字色になる。 理由: 選択の背景の上で、指定の色が読めなくなることを、規則と要素で同じに防ぐ


#### 拡張子の補い（要件 4.4、14.10、14.11）

- 判定は、省略の後の `Rendered`（表示する `Seg` の並び）に対して行う。 最初の `Style::Ext` の文字を持つ名前だけが対象である。 基準の文字は、拡張子の直前の、可視化した記号でない文字（省略の記号を含む）。 なければ、要素の `decor` を基準にする
- 区別がない: 拡張子の文字のうち、`attrs` と、`effective_color` が、基準の文字と同じものが、1 文字でもある。 `allow_plain_extension` が偽のとき、区別がなければ、補う
- 補い: 拡張子のすべての文字の `underline` を、基準の文字の `underline` の逆にする。 色と、ほかの飾りは、変えない。 理由: 規則の結果によらず、`underline` の 1 つの属性だけで、区別が付く。 利用者の指定への変更は、これだけに限る
- 警告: 選択していない行（`current` が偽）で補いを働かせたとき、`Piece.restored` を真にする。 `paint` は、設定の読み込みごとに 1 回だけ、`ui.ext_plain_restored` を出す。 選択した行は、色を使わず、補いが働きやすいため、警告の対象にしない。 `[ui.list] default_decoration = false` で、規則がなく、拡張子がある名前では、補い（下線）が、拡張子を持つすべての名前で働き、警告は 1 回出る。 利用者の意図が、区別を使わない表示なら、`[ui.list] allow_plain_extension = true` を指定する
- 補いは、既定の装飾を使わない場合も働く。 補いをなくせるのは、`allow_plain_extension = true` だけである。 理由: 要件 4 は、偽装された拡張子にだまされないための要件で、強調を、利用者の指定の見落としで失うことを防ぐ。 明示の指定は、区別を使わない表示を選ぶ意思表示である


#### 検索語に一致した部分（要件 14.6）

- `search::matcher::Matcher` に、`hit_ranges(&self, text: &str) -> Vec<Range<usize>>` を足す。 結果は、`text` のバイトの範囲で、空でなく、並び順で、重なりを併合する
    - 部分一致: 照合は、ASCII の大文字を小文字にした文字列（検索の照合と同じ。 バイトの長さが変わらない）で行い、語ごとのすべての出現を返す
    - 正規表現: `Pattern::find_ranges` を足す。 `find_at` を繰り返し、空でない一致を、16 個まで返す（上の「正規表現の評価」）。 `Pattern` は、常に大文字小文字を区別しない構築のため、検索の照合と同じ結果になる
    - ワイルドカード: 全体に一致するため、一致した部分を持たない。 空を返す
    - 検索語が空、検索語が不正（`Matcher::build` の失敗）: 空を返す
- 検索語の出どころ: `ResultSet` は、検索語を持たない。 保持と照合は、`decor.rs` の `HitSource`（要求の番号と検索語の対応、前回の `Matcher`、モードと検索の対象による空の判定、`hits(name, dir)`）が行う。 win は、検索の要求と結果のとき（`effects.rs`）に `HitSource` を更新し、行を描くとき（`paint.rs`）に `hits` を取り出す。 `HitSource` は、検索の要求を出すときの `Query` を、要求の番号（`seq`）と対にして保持し、結果（`SearchOutcome::Done`）を表示するときに、その `seq` の `Query` から `Matcher` を作る（画面のスレッド。 結果ごとに 1 回）。 不正な検索語では、前回の結果の表示が残る（要件 5.3）ため、前回の `Matcher` を使い続ける。 実行モード、引数入力モードでは、検索語として使わず、一致した部分を持たない（入力欄の文字列は、引数やコマンドである）
- 要素ごとに、その要素の文字列へ、照合し直す。 インデックスの検索の対象が `name` のとき、`dir` には一致した部分を持たない（検索が、名前だけを照合するため）。 `path` のとき、`name` と `dir` の両方に、要素の文字列だけを見て照合する。 理由: 検索の位置を、`search` から受けず、既存の契約を変えない。 要素の文字列だけを見るため、`^` や `$` で始まる正規表現は、パス全体への一致と、結果が異なることがある
- バイトの範囲を、元の名前の文字の位置に直して、文字のまとまりに広げる


### 設定の読み取りと検証（core: `ui/rowfmt.rs`、`ui/settings.rs`）

- 要素のキーの一覧（`allowed_keys`）に、`italic`、`underline`、`strike` を足す。 `styles` は、候補の行の `mark`、`name`、`dir`、`kind`、`text` に足す。 `fill` と `icon` と `space` のキーは、変えない
- 検証（要件 8.6、14.14）: 次を、書式全体の誤りとして扱う（既定の書式にして、`ui.row_invalid` を警告する）: `styles` が配列の表でない、規則が 16 個を超える、`match = "regex"` の規則が 4 個を超える、規則に未知のキー、`match` の未知の値、`match` が使えない要素への指定、`pattern` の欠落と、`regex` 以外への指定、`pattern` の誤り（構文、上限、区別を戻す指定）、`when` に未知のキー、型の誤り、`color` の書式の誤り
- `[ui.list]` と `[ui.status]` の `default_decoration`、`[ui.list] allow_plain_extension` の誤り（型の誤り）は、その項目を既定にして、`config.invalid_value` を警告する。 `[ui.input.label]` とその下の表の誤り（未知のキー、型の誤り、色の書式の誤り）も、その項目だけを既定にして、同じ警告を出す
- 未知の表とキーは、既存の未知のキーの警告に従う
- 規則の `when.index` が、存在しないインデックスの名前でも、誤りにしない（常に一致しない）。 理由: 設定の再読み込みの前後で、インデックスの名前を替える途中の状態が起きる
- 斜体の使用（`uses_italic`）: 設定の読み込みで、要素、規則、ラベルのいずれかが `italic` を指定しているかを、書式（`rowfmt`）とラベル（`settings`）のそれぞれで求め、合成して、再読み込みのたびに win の `FaceSet` へ渡す（次の項。 行の高さに使う）


### 描画（win: `ui/gdi.rs`、`ui/paint.rs`）

- フォント: `FaceSet` は、書体ごとに、飾りの組（`Attrs`。 16 通り）のフォントを持つ。 作成時に、通常と太字（`uses_italic` が真のときは、斜体と、太字の斜体も）を作り、下線と取り消し線を足した組は、使うときに作る（内部可変性。 `RefCell`）。 `CreateFontIndirectW`（`lfWeight` 700 と 400、`lfItalic`、`lfUnderline`、`lfStrikeOut`）。 `FontStyle` は、廃止して、`Attrs` にする（`window.rs` の利用も直す）。 書体の組は、入力ボックスが 1 つ、一覧と状態が英数字と CJK の 2 つで、最大 16 + 32 + 32 = 80 個である。 DPI の変更と再読み込みで、書体の組と一緒に作り直す
- 行の高さ: `tmAscent`、`tmDescent` は、作成した字形のフォント（通常、太字、`uses_italic` が真のときは斜体と太字の斜体）の最大にする（要件 9.13）。 斜体を使わない設定では、従来（通常、太字）と同じ高さである（要件 9.8、11.10）。 下線と取り消し線は、寸法を変えない
- 描画: `Seg` ごとに、`decor.attrs` のフォントと、`effective_color` の色で、`TextOutW` で描く。 `split_runs` の連なりごとに、書体を選ぶ規則は、変えない。 背景の素材の上（`DrawThemeTextEx`）でも、同じフォントを選んだ DC で描く。 下線と取り消し線は、フォントの属性で描かれる
- 幅: `Measure::width` は、装飾（`Attrs`）のフォントで測る。 部品の幅（`Piece.width`）は、`Seg` ごとの幅の和である。 描画は、部品の幅で切り取る。 `max_width` の省略は、従来どおり、桁（`cell_width` の合計）で数える。 太字と斜体で画素の幅が変わっても、はみ出しは、切り取りで防ぐ
- ラベル: `label_text()` は、`Run:` と、`Args:` と名前を、1 つの文字列で返す。 `[ui.input.label]` の指定を、モードごとに解決した `Decor`（`color` がなければ、`[ui.input.colors] label`）で、全体を同じ装飾で描く。 基線は、入力欄の文字と揃える（要件 9.13）。 `label_width` も、同じ装飾で測る
- ハイ コントラスト: `effective_color` に従う（要件 14.16）。 飾りは使う
- 資源の失敗: あるフォントを作れない場合、その飾りの組には、通常のフォントを使い、`ui.resource_failed` を 1 回だけ警告する


### 診断

- `ui.row_invalid`（警告。 既存。 識別子は変えない）: `Invalid result row format. The default format is used.` 詳細のキーは `ui.list.line`。 `styles` の誤りも、これを使う
- `config.invalid_value`（警告。 既存）: `[ui.list]` の `default_decoration`、`allow_plain_extension`、`[ui.status] default_decoration` と、ラベルの指定の誤り
- `ui.ext_plain_restored`（警告。 新規。 `settings.rs` の `UiDiag` に足す）: `The file extension was made distinct because its style matched the rest of the name.`
- `ui.resource_failed`（警告。 既存）: フォントの作成の失敗
- 画面の文には、内部情報（正規表現の誤りの詳細）を含めない。 詳細は、ログの `detail` にだけ残す


### 異常系

- 不正な正規表現、長すぎる正規表現、規則の数の超過: 書式の全体を既定にして、警告する（要件 14.14）
- 正規表現の評価の時間: 上の「正規表現の評価」の上限（式の長さ 128 文字、コンパイル後 16 KiB、規則 4 個、文字列 256 文字、一致 16 個）で、1 つの規則の最悪の費用を抑える。 最悪の描画時間は、実装後に測った。 実装後の測定（`crates/furler-core/perf/decor_perf.rs`。 Linux の最適化ビルド。 50 行、名前と親ディレクトリ、規則 4 個）: 実際に近い長さ（名前 40 文字、親ディレクトリ 100 文字）で、代表的な式の組が 0.58 ミリ秒（名前に近い文字列）と 0.74 ミリ秒（`a` の繰り返し）、最悪を狙う式の組が 1.7 ミリ秒と 5.7 ミリ秒。 上限の長さ（256 文字）では、最悪を狙う式の組が 12 ミリ秒。 基準（1 ミリ秒、10 ミリ秒）に収まるため、結果の保持は導入しない
- 空の一致（`x*` など）: 範囲を作らない
- 検索語が不正（`QueryError`）: 前回の `Matcher` を使う。 前回がなければ、一致した部分は、ない
- 一致の範囲が、文字のまとまり（結合文字、ZWJ の絵文字）の途中にある: 範囲を、前後に広げる
- 可視化した記号と重なる範囲: 記号は、規則の対象外。 記号の前後の文字だけに適用する
- 規則が、拡張子のない名前に `ext` を指定: 一致する文字がない。 `stem` は、名前の全体になる
- 拡張子の直前に、可視化した記号しかない名前（例: 方向制御文字の後の `.exe`）: 基準の文字がなく、要素の `decor` を基準にする
- 省略で、拡張子の直前の文字が消える: 補いは、省略の後の `Rendered` で判定するため、省略の記号を基準にする
- 拡張子の途中で規則の結果が変わる: 拡張子の文字のうち、1 文字でも基準と同じなら、補う（拡張子の全体を、基準と逆の下線にする）
- 選択した行: 色の指定は使われない。 補いの判定の色は、選択した行では、すべて選択の文字色で、飾りの違いだけが区別になる
- フォントの作成の失敗: 通常のフォントで描く
- 再読み込み中の、規則の入れ替え: 描画は、画面のスレッドで、設定の入れ替えと同じスレッドで行われる。 途中の状態を見ない
- 状態の行: `styles` を持たない。 `when` の項目の条件は、候補の行だけである
- 名前の長さ: NTFS の名前は 255 文字（UTF-16）以内で、256 文字の上限を超えない。 `dir` は超え得る。 超える文字列では、`Hit` と `Regex` を評価しない
- 対象外: 描画の時間の上限の強制（タイマーでの打ち切り）。 理由: 上の上限で、描画のたびの費用を抑え、実測で確かめる


### 要件との対応

- 14.1（V2）: `decorate`、`paint` の `Seg` ごとのフォント。 確認: T-decor、実機の表示
- 14.2（V1）: `StyleRule`、`When`、`Select`。 確認: T-decor
- 14.3（V1）: 要素の指定を初期値にすること。 確認: T-decor、T-rowfmt
- 14.4（V1）: 設定の読み取りの、要素ごとの `match` の検証。 確認: T-rowfmt
- 14.5（V1）: 規則の適用の順序と、`Patch` の `Option`、`color = "default"`。 確認: T-decor
- 14.6（V1）: `Matcher::hit_ranges`、`Pattern::find_ranges`、`HitSource`（`Query` の保持）。 確認: T-hit、T-decor
- 14.7（V1、V2）: `effective_color`（選択した行）。 確認: T-decor、実機の表示
- 14.8（V1）: `Style::Mark` の対象外と、`truncate` の `decor` の引き継ぎ。 確認: T-decor、T-safe
- 14.9（V1）: `RowOptions::defaults`（D1、D2）。 確認: T-decor
- 14.10（V1）: `ensure_extension_distinct`。 確認: T-decor
- 14.11（V1）: `allow_plain_extension`。 確認: T-decor
- 14.12（V2）: ラベルの装飾の解決と描画。 確認: T-settings（解決）、実機の表示
- 14.13（V2）: `Measure::width` の `attrs`、`label_width`。 確認: 実機の表示（太字と斜体の幅、切り取り）
- 14.14（V1）: 検証と警告。 確認: T-rowfmt、T-settings
- 14.15（V2）: 再読み込みでの、設定とフォントの入れ替え。 確認: 実機の操作
- 14.16（V1）: `effective_color`（ハイ コントラスト）。 確認: T-decor
- 14.17（V1）: 装飾が、名前を変えない（`Rendered` の文字列の連結が、可視化後の名前と同じ）。 確認: T-decor、T-safe
- 4.4（V2）: 既定の下線（D1）と、補い（14.10）。 確認: 実機の表示、T-decor
- 8.3（V2）: 要素の `italic`、`underline`、`strike`。 確認: 実機の表示、T-rowfmt
- 8.7（V1）: 制御文字の可視化と、拡張子を省略しないこと（書式で無効にできない）。 確認: T-rowfmt（性質試験）


### 試験

- T-decor（core: `decor.rs` の単体試験）: 規則の順序と属性ごとの上書き、`false` と `color = "default"` による解除、`when` の各条件（フォルダー、ファイル、リンク、システム、クラウド、ピン留め、インデックスの名前の大文字小文字）、`match` の各値（`ext`、`stem`、`hit`、`regex`）、拡張子のない名前、先頭の `.` だけの名前、複数の `.`、可視化した記号が規則を受けないこと、文字のまとまりへの範囲の拡張、省略での引き継ぎ（省略の記号の `decor`）、`default_decoration = false`、補い（区別がない、ある、基準が記号、基準が省略の記号、拡張子の途中で変わる、選択した行、下線が両方にある場合の逆転）、`allow_plain_extension`、`effective_color`（選択した行、ハイ コントラスト、`defaults` と D2）、名前の文字列が変わらない（性質試験）、256 文字を超える文字列で `Hit` と `Regex` を評価しないこと
- T-hit（core: `matcher.rs`、`pattern.rs`）: 部分一致（複数の語、重なり、大文字小文字）、正規表現（空の一致、複数、16 個の上限、区別を戻す指定の拒否）、ワイルドカード（空）、検索語が空、検索語が不正、ASCII の大文字を小文字にしても、バイトの長さが変わらないこと（性質試験）
- T-decor の追加（`HitSource`）: `seq` と `Query` の対応、不正な検索語で前回の `Query` を使い続けること、実行モードと引数入力モードで一致した部分がないこと、検索の対象が `name` のインデックスで `dir` に一致した部分がないこと
- T-rowfmt の追加: `italic`、`underline`、`strike`、`styles` の正常、誤り（未知のキー、使えない要素への `match`、`pattern` の欠落と、不要な `pattern`、不正な正規表現、17 個の規則、5 個の正規表現の規則、`when` の型の誤り）が、書式の全体を既定にして、警告すること。 `Elem` の等値の比較（`RegexRule`）
- T-settings の追加: `[ui.list]` と `[ui.status]` の `default_decoration`、`[ui.list] allow_plain_extension`（正常、型の誤り）、`[ui.input.label]` とその下の表（引き継ぎの順序、色の既定、誤り）、`uses_italic`
- 性能の試験（core。 実装時）: 一覧の最大の行数、名前と `dir` の 2 要素、正規表現の規則 4 個で、規則の評価の時間を測る。 代表的な式と、`find_iter` の最悪を狙う式（先の分岐が全体を走査する選択）の両方で測り、結果を、設計の上限の根拠として残す
- 変異試験の対象: `decor.rs`、`textstyle.rs`、`rowfmt.rs`、`settings.rs`、`safe_text.rs`、`matcher.rs`、`pattern.rs` の変更した関数
- V2（実機）: 手順書 `docs/verification/ui_decor_runbook.md` と、撮影の自動化のスクリプト（`tests/gui/verify_ui_decor.ps1`。 試験用のデータは `gui_testdata.ps1`）で確かめる。 自動で判定する項目: 規則の有無で一覧が変わる（`diff`）、補いで拡張子の見た目が変わる、検索語の入力で一致した部分が変わる、`Run:` と `Args:` で、ラベルが変わる。 見て判断する項目: 太字、斜体、取り消し線の字形、桁の揃い、選択した行での色、背景の素材の上での読みやすさ


### 実機で未確認の事項

- 太字と斜体にしたときの、文字の幅の変化と、行の揃い。 日本語の書体に、斜体がない場合の、GDI の合成の見た目。 斜体の右側の張り出しが、部品の幅の切り取りで欠けるか
- 背景の素材の上（`DrawThemeTextEx`）での、取り消し線と下線の描画
- 取り消し線と下線を同時に使ったときの見た目
- 規則の評価の最悪の時間（Linux の最適化ビルドで測定済み。 Windows 実機の PoC-18 でも、実際に近い長さで基準に収まった。 実装後の Windows 実機の測定は未実施）


## 要件 15: Windows の色への追従

選択した行などの色を、Windows のアクセント カラーと、文字の選択色に合わせる。 色の名前の解決、混ぜる計算、文字の色の選択、指標の矩形の計算は、core（`ui/theme.rs`、`ui/layout.rs`）が行い（OS に依存しない純粋な関数）、色の取得と指標の描画は、win（`ui/gdi.rs`、`ui/paint.rs`）が行う。 既定は、Windows の色も指標も使わず、現在の配色を変えない。 設計の根拠は、調査 `docs/research/color_options_and_log_warn.md`（Microsoft の指針、WinUI 3 の既定の値、実機の色の記録）である。


### 方針

- Microsoft の既定（WinUI 3）は、選択した行の背景を、白（ダーク）または黒（ライト）の 2.4〜5.9 % の半透明にし、アクセントを、左端の指標だけに使い、文字の色を変えない。 本設計は、この見た目を、設定で再現でき（`[ui.list.selection]` の `background = "#000000"`、`background_strength = 4`、`indicator = "bar"`）、アクセントで塗る見た目も、選べる形にする
- アクセント カラーの使い方は、次の 3 通りを、組み合わせて選べる（下の「設定の例」）。 （1）薄い塗り（既定の割合 20）、（2）アクセントそのものの塗り（割合 100）、（3）左端の指標
- 色を薄める計算に、Microsoft の指針はない。 混ぜる計算は、WinUI の薄い塗りと同じ種類の演算（半透明の合成）である


### 設定

```toml
[ui.list.selection]
background = "windows_accent"            # "#RRGGBB"、"windows_accent"、"windows_accent_base"、"windows_highlight"
foreground = "auto"                      # "#RRGGBB"、"windows_highlight_text"、"auto"
background_strength = 20                 # 0-100。 選択した行の背景の色を、一覧の背景に混ぜる割合（%）
indicator = "none"                       # "none" または "bar"（選択した行の左端の棒）
indicator_width = 3                      # 1-8（96 DPI の画素）
indicator_color = "windows_accent"       # 棒の色（既定: 一覧の accent）
[ui.colors]
accent = "windows_accent_base"           # 強調の色にも使える
```

- 色の項目の値は、`#RRGGBB`、`windows_accent`、`windows_accent_base`、`windows_highlight`、`windows_highlight_text` のいずれかである。 名前は、大文字と小文字を区別しない。 `auto` は、`[ui.list.selection] foreground` だけが受け付ける。 ほかの項目に書くと、不正な値（15.11）として扱う
- `windows_*` の名前は、色を指定するすべての項目（`[ui.colors]`、`[ui.input.colors]`、`[ui.list.colors]`、`[ui.status.colors]`）が受け付ける。 項目ごとに受け付ける名前を変えると、組み合わせの表が増え、利用者が覚えにくいためである
- 状態の行には選択がないため、選択の色は `[ui.list.selection]` だけに置く。 `[ui.status.colors]` は選択の色を読まず、書かれた場合は、ほかの未知のキーと同じく、`config.unknown_key` の警告になる。 読み取りは、`ColorKeys`（枠、ポインタの下の行の背景のどれを読むか）で、表ごとに範囲を決める
- 文字の装飾の `color`（`dim`、`accent`、`#RRGGBB`）は、変えない。 `accent` は、配色の `accent` を指すため、`accent = "windows_accent"` に追従する
- 選択した行の設定（`background_strength`、`indicator` ほか）は、`[ui.list.selection]` に置く。 選択のある領域は、候補の一覧だけである。 `[ui.list.selection] background_opacity`（背景の素材への透過）と、独立している。 混ぜる計算が色を決め、不透明度が素材への透け方を決める。 棒は、不透明度の対象にしない（不透明に描く）
- `windows_accent` と `windows_accent_base` の違い: `windows_accent` は、Microsoft の塗りの規則（`AccentFillColorDefault`）で、ライトが `AccentDark1`、ダークが `AccentLight2` である。 `windows_accent_base` は、変種にしない `SystemAccentColor` で、Windows 11 の `TextBox` の文字の選択の背景と同じである。 ライトかダークかは、Furler の配色（`theme` と OS のアプリのテーマで決まる）で決め、OS のテーマとは、直接には、関係しない
- `windows_highlight`、`windows_highlight_text` は、Win32 の `COLOR_HIGHLIGHT`、`COLOR_HIGHLIGHTTEXT` である。 この環境（Windows 11 のビルド 26300）では、アクセントを赤に変えても `#0078D4` のままで、連動しなかった（実機の記録）。 README に、この値は、アクセントに連動しないことを書く
- Furler の `accent`（強調の色。 入力ボックスのラベルなど）と、Windows の「アクセント カラー」は、別の概念である。 名前が紛らわしいため、Windows の色を指す名前に `windows_` を付ける


### 設定の例

- アクセントの薄い塗り（割合 20）: `[ui.list.selection] background = "windows_accent"`
- アクセントそのものの塗り: `[ui.list.selection]` の `background = "windows_accent"` と `background_strength = 100`。 文字は、対比が 4.5 未満のため、自動で黒か白になる
- Windows 11 の一覧に近い見た目: `[ui.list.selection]` の `background = "#000000"`、`background_strength = 4`（ダークは `"#FFFFFF"`、6）、`indicator = "bar"`、`indicator_color = "windows_accent"`
- 現在の配色に、アクセントの棒だけを足す: `[ui.list.selection]` の `indicator = "bar"`、`indicator_color = "windows_accent"`


### 型と規則（core: `ui/theme.rs`）

```rust
pub enum WindowsColor { Accent, AccentBase, Highlight, HighlightText }
pub enum ColorValue { Rgb(Rgb), Windows(WindowsColor), Auto }   // Auto は [ui.list.selection] foreground だけ
pub struct SysColors { /* 既存 */ pub accent: Option<AccentShades> }   // 取得できなければ None
pub struct WindowsRefs { /* 項目ごとの Option<WindowsColor> */ }     // 名前で指定した項目（UserColors、InputUserColors が持つ）
pub struct AccentShades { pub base: Rgb, pub dark1: Rgb, pub light2: Rgb }

pub fn parse_color_value(s: &str, allow_auto: bool) -> Result<ColorValue, ColorError>;
pub fn parse_accent_palette(bytes: &[u8]) -> Option<AccentShades>;   // 下の「色の取得と再計算」
pub fn mix(base: Rgb, over: Rgb, percent: u8) -> Rgb;               // percent: over の割合
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64;                       // WCAG の相対輝度の比
pub fn readable_text(bg: Rgb) -> Rgb;                               // 黒か白。 比が大きい方
```

- 設定の読み取りは、`#RRGGBB` の項目を、従来どおり `Option<Rgb>` で持ち、名前で指定した項目は、`refs`（`WindowsRefs`）に名前を持つ（`UserColors` と `InputUserColors` が持つ。 `[ui.list.selection] foreground = "auto"` は `selected_foreground_auto`）。 `resolve_style_full` が、`apply_windows_refs(user, sys, dark)` で、名前を `Rgb` にしてから、`resolve_style` の既存の規則（変えない）に渡す。 理由: `UserColors` の型を変えると、既存の規則と試験の全体に波及するため。 取得できない名前（`SysColors::accent` が `None`）は、その項目を `None`（指定なし）にして、診断の対象に加える（15.9）。 `dark` は、Furler の配色がダークか（`ThemeSetting::is_dark`）で、`windows_accent` の変種を決める
- 割合の適用は、`resolve_style` の候補の一覧の配色を決めた後に行う: `list.sel_bg = mix(list.bg, list.sel_bg, strength)`。 `list.bg` は、領域の指定と全体の指定を重ねた後の、一覧の背景の色である（背景の不透明度が 0 でも、色の値を使う）。 割合は、指定があればその値、なければ、`[ui.list.selection] background` が `windows_` の名前のとき 20、それ以外 100 である。 100 のときは、`mix` を呼ばず、現在の配色と同じ値になる（15.12）
- `mix` は、成分ごとに `(base × (100 − p) + over × p + 50) / 100`（整数）とする。 sRGB の値の、線形補間である。 理由: 計算が単純で、利用者が結果を予測しやすい。 線形光に変換する補間は、暗い背景で、同じ割合でも、選択が目立ちすぎる
- `readable_text` は、`contrast_ratio` が大きい方の、`#000000` または `#FFFFFF` を返す。 比が等しいときは、白を返す
- 文字の色の決定（15.6）: `[ui.list.selection] foreground` が `auto`、または、指定がなく `background` が `windows_highlight_text` 以外の Windows の色の名前なら、既定の選択した行の文字の色 `fg0` を使い、`contrast_ratio(fg0, sel_bg) < 4.5` のときだけ、`readable_text(sel_bg)` にする。 `#RRGGBB` の背景で、`foreground` の指定がないときは、現在の規則（スタイルの既定）のままにする。 現在の挙動を変えないためである（15.12）。 4.5 は、Microsoft が示す通常の文字の基準である
- ハイ コントラストの間は、`resolve_colors` を呼ばず、`resolve_style` の既存の分岐（システムの色だけ）に任せる（15.10）


### 指標（core: `ui/layout.rs`、win: `ui/paint.rs`）

- 矩形の計算（core。 純粋な関数）: `selection_indicator_rect(row: Rect, width_px: i32, dpi: u32) -> Rect`。 幅は `width_px` を DPI に合わせて拡大し（最小 1）、行の幅の 1/4 を上限にする。 高さは、行の高さの 2/3（四捨五入）で、行の上下の中央に置く。 左端は、行の左端である。 寸法は、WinUI の指標を参考にした案であり、実機の見た目で決める（未確認）
- 描画（win）: 選択した行の塗りを描いた後に、`FillRect` で、棒を、不透明に塗る。 背景の素材を透かす領域でも、棒は、不透明度の対象にしない。 文字とアイコンの位置は、変えない
- 色の決定: `[ui.list.selection] indicator_color`（解決後）、なければ、一覧の `accent`。 ハイ コントラストの間は、選択した行の文字の色（`COLOR_HIGHLIGHTTEXT`）。 WinUI の同じ状況の規則（`SystemColorHighlightTextColor`）に合わせた
- 指標が `bar` で、選択した行の塗りが、選択した行の背景の不透明度 0（`[ui.list.selection] background_opacity = 0`）のとき、棒だけが選択を示す。 受け付ける（利用者の指定）


### 色の取得と再計算（win）

- アクセント カラーの取得元は、レジストリ `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent` の `AccentPalette`（`REG_BINARY`）にする。 理由: `UISettings` の値と一致し、Win32 だけで読める。 `DwmGetColorizationColor` は、`UISettings` と一致せず（`#444D52` と `#4A5459`、`#D41020` と `#E81123`）、取得元にしない。 `COLOR_HIGHLIGHT` は、アクセントに連動しない。 レジストリの `DWM\AccentColor`、`ColorizationColor` は、この環境に存在しなかった
- `AccentPalette` は、4 バイト（R、G、B、A）の 8 色である。 並びは、実機の記録（2 つのアクセント。 `#4A5459` と `#E81123`）で、`UISettings` と一致した: `[3]` が `Accent`、`[2]`、`[1]`、`[0]` が `AccentLight1`、`2`、`3`、`[4]`、`[5]`、`[6]` が `AccentDark1`、`2`、`3` である。 `[7]` は、使わない。 `parse_accent_palette` は、長さが 32 バイト未満のとき `None` を返し、`base = [3]`、`dark1 = [4]`、`light2 = [1]` を返す
- 文書のない値のため、次の備えを置く。 値が読めない、長さが足りない、読み取りに失敗した場合は、`accent = None`（15.9 の警告）にする。 形式が変わっても、異常終了せず、既定の色で表示を続ける。 `UISettings`（WinRT）は、COM と WinRT の導入を伴い、`furler-win` が Win32 だけを使う方針に反するため、採らない。 Windows の更新で `AccentPalette` が使えなくなったときは、`UISettings` を検討する（設計の見直し）
- 文字の選択色は、既存の `sys_colors` の `COLOR_HIGHLIGHT`、`COLOR_HIGHLIGHTTEXT` である
- 再計算の契機は、既存の経路に足す: 起動、設定の再読み込み、`WM_SETTINGCHANGE`（`ImmersiveColorSet`、`SPI_SETHIGHCONTRAST`。 要件 7.10 と同じ）、`WM_DWMCOLORIZATIONCOLORCHANGED`。 設定アプリのアクセントの変更が、どの通知で届くかは、実機で未確認である。 実装時に、通知の受信を `Info` の診断（ログだけ）に残し、実機で確かめる。 届いた通知で、`sys_colors` を取り直し、`resolve_style` をやり直して、再描画する


### 診断

- `ui.color_change_received`（`UiDiag::ColorChangeReceived`。 情報。 ログだけ。 詳細は通知の名前）: 色の変更の通知を受けたことを残す。 どの通知で届くかを、実機で確かめるため（15.8）
- `ui.windows_color_unavailable`（`UiDiag::WindowsColorUnavailable`。 警告。 詳細は、設定のキー）: `A Windows color could not be read. The default color is used for this item.` `Detail::Key`（例: `ui.list.selection.background`）。 同じ項目の警告を、再計算のたびに重ねない（`DiagBag` が、同じ識別子を 1 回だけ表示する）
- 未知の名前（`windows_foo`）と、`auto` を受け付けない項目の `auto` は、既存の `ui.color_invalid`（項目名つき）。 割合と幅の範囲外、未知の `[ui.list.selection] indicator`、型の誤りは、既存の `config.invalid_value`（キー名つき）


### 異常系

- アクセント カラーを取得できない（レジストリの値がない、長さの不足）: 該当項目を `None` にして、スタイルとテーマの既定の色にする。 警告は、1 回。 `windows_highlight`、`windows_highlight_text` は、`GetSysColor` が失敗しない（常に値を返す）ため、対象外
- `[ui.list.selection] background_strength = 0`: 選択した行の背景が、一覧の背景と同じになり、選択が見えなくなる。 受け付ける（`background_opacity = 0` と同様に、利用者の指定である）。 範囲（0〜100）の検査だけを行い、見えるかどうかは、検査しない。 指標が `bar` なら、棒が選択を示す
- 文字の色の自動の規則は、選択した行の背景が、一覧の背景と同じ（割合 0）でも、文字を、その背景で読める色にする
- 利用者が `[ui.list.selection] foreground = "windows_highlight_text"` を、`background = "#RRGGBB"` と組み合わせる: 指定どおりにする（読めるかは、利用者の責任）
- 棒の幅が、行の幅の 1/4 を超える: 1/4 に切り詰める（検査はしない）
- 指標の色が、選択した行の背景と同じ: 受け付ける（利用者の指定）


### 要件との対応

- 15.1（V2）: `WindowsColor::Accent`、`parse_accent_palette`、`resolve_colors`。 確認: T-wincolor、実機の表示
- 15.2（V2）: `WindowsColor::AccentBase`。 確認: T-wincolor、実機の表示
- 15.3（V2）: `WindowsColor::Highlight`、`HighlightText`。 確認: T-wincolor、実機の表示
- 15.4（V1）: `[ui.list.selection] background_strength`、既定の割合、`resolve_style` の適用。 確認: T-wincolor
- 15.5（V1）: `mix`。 確認: T-wincolor（0、50、100、端数、成分ごと）
- 15.6（V1）: `readable_text`、`contrast_ratio`、`ColorValue::Auto`、4.5 の境界。 確認: T-wincolor
- 15.7（V2）: `selection_indicator_rect`、`paint.rs` の棒の描画。 確認: T-indicator（矩形）、実機の表示
- 15.8（V2）: `WM_SETTINGCHANGE`、`WM_DWMCOLORIZATIONCOLORCHANGED` の再計算。 確認: 実機の操作（アクセントの変更）
- 15.9（V1）: `SysColors::accent = None` の扱いと診断。 確認: T-wincolor、T-settings
- 15.10（V1）: ハイ コントラストの分岐と、棒の色。 確認: T-wincolor
- 15.11（V1）: `parse_color_value`、割合と幅の範囲、`[ui.list.selection] indicator` の読み取り。 確認: T-settings
- 15.12（V1）: 指定なしの配色が、現在と同じこと。 既定の設定ファイルを読んだ結果が、内蔵の既定値と一致すること。 確認: T-wincolor、`appconfig` の既存の試験


### 試験

- T-wincolor（core: `theme.rs` の単体試験）: `parse_color_value`（4 つの名前、大文字小文字、`auto`、不正な名前、`#RGB`）、`parse_accent_palette`（32 バイト、31 バイト、空、並びの対応。 実機の 2 つの記録の値を使う）、`mix`（0、100、50、1 成分だけ違う値、四捨五入の境界。 255 と 0 の混色）、`contrast_ratio`（黒と白で 21、同色で 1）、`readable_text`（中間の輝度の境界の両側、等しい比で白）、`resolve_colors`（ライトとダークの変種、取得できる、できない、`auto` を受け付けない項目）、`resolve_style`（割合の既定が名前で 20、`#RRGGBB` で 100。 割合 0、100。 ハイ コントラストで無視。 文字の色が、対比 4.5 の境界の両側で、既定の色と黒または白になる。 `#RRGGBB` の背景では自動にならない）
- T-indicator（core: `layout.rs`）: 矩形（幅の DPI 換算、最小 1、行の幅の 1/4 の上限、高さの 2/3、上下の中央。 行が極端に小さい場合）
- T-settings の追加: 色の項目の名前の読み取り、`[ui.list.selection] background_strength`（正常、範囲外、小数、型の誤り）、`indicator`（`none`、`bar`、未知の値）、`indicator_width`、`indicator_color`、診断の識別子と文言
- 既存の試験: 既定の設定ファイルが、診断 0 件で、内蔵の既定値と一致すること（15.12）
- 変異試験の対象: `theme.rs`、`layout.rs`、`settings.rs` の変更した関数
- V2（実機）: 取得元は、`tests/gui/probe_system_colors.ps1` の記録で確定した。 撮影の自動化のスクリプト（`tests/gui/verify_ui_style.ps1` の拡張。 設定は `windows_accent` と、割合 20 と 100、棒）で、選択した行の画素の色が、`mix(list.bg, 変種, 割合)` と一致すること、棒の位置の画素の色が、指標の色と一致することを、固定の規則で判定する（アクセントの値は、同じ実行で取得した記録から求める）。 アクセントを変えた後の追従は、利用者の手作業の手順書に回す（設定アプリの変更を、スクリプトで行わないため）


### 実機で未確認の事項

- アクセント カラーの変更が、`WM_SETTINGCHANGE`、`WM_DWMCOLORIZATIONCOLORCHANGED` のどちらで届くか
- `AccentPalette` の `[7]` の意味。 自動のアクセント（壁紙から選ぶ設定）、Windows の更新後の形式
- ダーク モードでの `windows_accent`（`AccentLight2`）の見た目。 割合 20 の見た目（ライトとダーク、Mica の上）。 既定の割合は、実機の見た目で決める
- 棒の寸法（幅 3、高さ 2/3）が、行の高さと DPI に対して、見た目に合うか。 WinUI の指標の寸法は、取得していない
- `COLOR_HIGHLIGHT` の値が、ハイ コントラストでない通常のテーマで、アクセントに連動しないこと（ビルド 26300 の 1 台の観察）


## 要件 16: Windows 11 のデザイン ガイドに合わせた既定の外観

`modern` の既定値を、Microsoft の Windows 11 のデザイン ガイドと、WinUI の既定値に合わせる。 根拠と、ガイドにない項目の扱いは、`docs/research/win11_design_guideline_review.md` にある。 余白などの値は、既存の設定で、従来どおり、項目ごとに変えられる（既定値だけを変える）。


### 方針

- 既定値の変更は、`modern` だけである。 `classic` の見た目と余白は、変えない
- 利用者の指定は、すべて既定に優先する。 新しい設定は、`[ui.list] hover`、`[ui.input] focus_line`、`[ui.input.colors] focus` の 3 つだけである。 角の半径は、既存の `[ui.window] corner` に従わせ、設定を増やさない
- 描画の変更は、背景の素材を使う描画（画素を直接書く）と、使わない描画（GDI）の両方に入れる


### 既定値の変更

| 項目                                                         | 変更前                 | 変更後                                   | 根拠                                |
|--------------------------------------------------------------|------------------------|------------------------------------------|-------------------------------------|
| ライトの `dim`                                               | `#707070`（対比 4.46） | 背景と文字から求める（対比 4.5 以上）    | 通常の文字は 4.5:1 以上             |
| 選択した行の背景（ライト）                                   | `#CCE4F7`              | 背景に黒を 4 %                           | WinUI の `SubtleFillColorSecondary` |
| 選択した行の背景（ダーク）                                   | `#264F78`              | 背景に白を 6 %                           | 同上                                |
| 選択した行の文字                                             | `#000000`、`#FFFFFF`   | 通常の文字と同じ                         | WinUI は、選択で文字の色を変えない  |
| 左端の棒                                                     | なし                   | あり（色は Windows のアクセント）        | WinUI の `SelectionIndicator`       |
| ポインタの下の行                                             | 塗らない               | 選択の既定と同じ色で塗る                 | WinUI の `PointerOver`              |
| 選択した行、ポインタの下の行、入力ボックスの角               | 直角                   | 半径 4（`corner = "round"`）             | 内側の要素は 4px                    |
| 入力ボックスの下端                                           | 線なし                 | アクセントの線（太さ 2）                 | WinUI の `TextBox` のフォーカス     |
| 素材の上の一覧と状態の背景（`classic` も同じ）               | 0 %（素材だけ）        | ライト 50 %、ダーク 30 %                 | 内容の層は低い不透明度の単色        |
| 余白（`padding`、`gap`、`padding_y`、状態の `line_spacing`） | 10、6、7、6            | 12、8、8、8                              | 4 epx の倍数                        |
| Acrylic の上の `accent` の文字（`classic` は変えない）       | `accent` の色          | 通常の文字の色（利用者の指定がなければ） | アクセント色の文字を勧めない        |


### 型と規則（core）

- `style.rs`: `style_palette`（`modern` の配色。 ライトは OS の色から求める。 要件 16.11）と `style_spacing`（余白）の値を、上の表に変える。 `resolve_opacity` に、層の引数（`Option<bool>`。 `modern` は `Some(配色がダークか)`、`classic` は `None`）を足し、一覧と状態の既定を、`Some(false)` なら 50、`Some(true)` なら 30、`None` なら 0（従来）にする。 `item_corner_radius(corner, dpi)`（`round` 4、`small` 2、`square` と `system` 0。 DPI で拡大、0 でなければ 1 以上）、`text_accent`（Acrylic で、背景の不透明度が 100 未満で、利用者の指定がないとき、`accent` を文字の色にする）を足す
- `theme.rs`: `Style` に `hover`（`hover_color(list.bg, dark)`。 ライトは黒 4 %、ダークは白 6 %）、`InputColors` に `focus` を足す。 `resolve_style_full` は、`modern` で、`windows_accent` の色を、`[ui.list.selection] indicator_color` と `focus` の既定にする（利用者が `accent` を指定している間は、その色。 取得できなければ、配色の `accent`。 警告しない）。 `UserStyle` に、`accent` の指定の判定（`list_accent_set`、`status_accent_set`、`global_accent_set`、`label_set`）を足す
- `settings.rs`: `[ui.list] hover` と `[ui.input] focus_line`（`Option<bool>`）、`[ui.input.colors] focus`（`InputUserColors`、`WindowsRefs`）を読む。 `[ui.list.selection] indicator` を `Option` にし、`indicator_width` が、指定がなければスタイルの既定（`modern` は棒）にする。 `hover_enabled`、`focus_line_enabled`、`item_corner_px(dpi)` を足す。 `[ui.list.colors] hover_background`（`UserColors::hover`、`WindowsRefs::hover`。 一覧だけ。 `ColorKeys::hover`）を読み、`Style::hover` は、指定があればその色、なければ `hover_color` で求めた色にする。 ハイ コントラストでは、指定を使わない。 `common/config_read.rs` に `get_opt_bool` を足す
- `layout.rs`: `row_at`（一覧の中の点の行。 クリックとポインタの下の行が使う）、`focus_line_rect`（入力ボックスの下端の線の矩形）を足す
- `compose.rs`: `rounded_coverage`（角の弧の被覆率。 1 画素を 4 × 4 に分ける）、`mix_pixel`、`fill_rounded_rect` を足す


### 描画（win）

- `paint.rs`: `surface_rounded` が、背景の素材を使う描画では、`fill_rounded_rect` で、弧にかかる画素を下の画素と混ぜ、使わない描画では、GDI の `RoundRect`（`NULL_PEN`）で塗る。 `RoundRect` は、右と下の辺を含まないため、1 画素広げる。 弧の縁は、GDI では平滑化されない
- 選択した行とポインタの下の行は、`surface_rounded` で塗る。 ポインタの下の行は、選択した行の不透明度（既定 100）で塗り、文字を、塗った面の不透明度に合わせて描く。 棒の端は、幅の半分の半径で丸める
- 入力ボックス（`draw_box`）は、半径が 0 より大きいとき、外側を枠の色で、内側を背景の色（枠の太さの分だけ小さい半径）で塗る。 その後、`focus_line_rect` の矩形を、`focus` の色で塗る
- `draw_content` は、Acrylic で領域の背景の不透明度が 100 未満のとき、一覧と状態の `accent` と、入力ボックスのラベルの色を、文字の色にした配色で描き、描画の後に、元の配色に戻す
- ポインタ: `WM_MOUSEMOVE` で、ポインタの位置を `App::pointer` に保持し、`TrackMouseEvent`（`TME_LEAVE`）で、ウィンドウから出る通知（`WM_MOUSELEAVE`。 値 `0x02A3`）を求める。 ポインタの下の行（`App::hovered_row`）が変わったときだけ描き直す。 ウィンドウの表示と非表示で、位置を捨てる。 ハイ コントラストでは、塗らない


### 異常系

- `TrackMouseEvent` が失敗した: 次の移動で、もう一度求める。 塗りが残る場合は、ウィンドウの外へ出たときの描画が遅れるだけで、操作に影響しない
- ポインタの位置が、一覧の外、行のない位置、「No matches」の表示中: 塗らない
- アクセント カラーを取得できない: 棒と線は、配色の `accent`。 警告しない（利用者が名前で指定した場合の警告とは別）
- 素材を使う描画で、画素を得られない: 面を不透明な直角で塗る（既存の扱い）。 角の丸みは、失われる
- 入力ボックスの下端の線と枠の線が重なる: 線は、枠の下辺の上に塗る（枠の太さが 0 でも、塗る）
- 行の高さが小さく、半径が行の高さの半分を超える: `rounded_coverage` が、短い辺の半分に収める


### ダークの背景と文字の取得（要件 16.12）

- 取得元は、実機の記録（`dist/verify/colors/*_dark_apps`。 Windows 11 ビルド 26300）で選んだ。 `GetSysColor` はダークでも同じ値、`UISettings` の `Background` は `#000000`、Immersive 色の `DarkTheme` の背景も `#000000` で、いずれも `#202020` を返さない。 `DarkMode_Explorer::TaskDialog` の `TDLG_SECONDARYPANEL` の塗りだけが `#202020`（モードによらず同じ）、`TDLG_PRIMARYPANEL` の文字が `#FFFFFF` だった。 `ListView`、`Edit`、`Listbox` のダーク用のクラスは、ライトの値（白）を返し、使えない
- 公式の文書がないクラス名で、Windows の更新で値が変わり得る。 `DarkBase::plausible` が、背景が暗く（白との対比 12 以上）、文字との対比が 7 以上のときだけ使い、それ以外は、固定値にする。 失敗は警告しない
- 取得は、設定の再読み込みと、テーマの変更で配色を作り直すたびに行う（起動時と変更時だけ。 描画ごとではない）
- 取得元は、ログの `ui.dark_colors_source`（`[name: os]` または `[name: fixed]`）で確かめる
- 値は、固定値と同じ `#202020` のため、見た目では区別できない。 この取得の利点は、Windows の更新で、ダークの背景が変わったとき、追従することである


### 要件との対応

- 16.1（V1）: `style_palette` の `dim`。 対比の試験（ライトの背景に対して 4.5 以上）
- 16.2（V2）: `style_palette` の選択の色、`[ui.list.selection] indicator_width` の既定。 確認: T-style、T-settings。 `hover_color` と一致すること
- 16.3（V1）: `resolve_style_full` の既定の色。 確認: T-theme（ライト、ダーク、取得できない、`accent` の指定、`classic`、名前）
- 16.4（V2）: `row_at`、`App::hovered_row`、`WM_MOUSEMOVE`、`WM_MOUSELEAVE`、`UserColors::hover`。 確認: T-layout（行の判定）、実機の操作
- 16.5（V2）: `item_corner_radius`、`rounded_coverage`、`mix_pixel`、`fill_rounded_rect`。 確認: T-style、T-compose、実機の表示
- 16.6（V2）: `focus_line_rect`、`draw_box`。 確認: T-layout、実機の表示（`WC-F-FOCUS`）
- 16.7（V2）: `resolve_opacity`。 確認: T-style（ライト、ダーク、`classic`、利用者の指定。 背景の色の指定は、不透明度を変えない）
- 16.8（V2）: `text_accent`、`UserStyle` の判定。 確認: T-style、T-theme
- 16.9（V1）: `style_spacing`。 確認: T-style（4 の倍数、`classic` が従来のまま、利用者の指定が優先）
- 16.10（V1）: `get_opt_bool`、設定の読み取り。 確認: T-settings、T-config-read
- 16.11（V1）: `style_palette`、`derive_dim`、`ensure_contrast`。 確認: T-style（ライトが OS の色に追従、ダークが固定、アクセントなし、淡い色の補正）、T-theme、T-wincolor（割合の下限と最初の割合）。 ライトの配色が、`COLOR_WINDOW` に変わるため、`modern` のライトの背景は、`#F3F3F3` から、OS の値（通常は白）に変わる
- 16.13（V1）: `resolve_opacity` の `selected`。 確認: T-style（`ui_16_13_...`）
- 16.12（V2）: `gdi::dark_base`（`OpenThemeData`、`GetThemeColor`）、`DarkBase::plausible`、`style_palette` の `dark_base`、`UiDiag::DarkColorsSource`。 確認: T-theme（妥当性の境界）、T-style（取れた値を使う。 取れなければ固定値）、実機のログ（`ui.dark_colors_source`）


### 試験

- T-style: `modern` の配色と余白、`resolve_opacity` のライトとダーク、`item_corner_radius`、`text_accent`
- T-theme: `hover_color`、`focus`、`indicator_color` の既定の色（ライト、ダーク、取得できない、`accent` の指定、`classic`）、`accent` の指定の判定
- T-settings: `hover`、`focus_line`、`focus`、`[ui.list.selection] indicator` の既定のスタイル依存、`item_corner_px`
- T-layout: `row_at`、`focus_line_rect`
- T-compose: `rounded_coverage`（弧の被覆率の独立した値、4 つの角、半径の丸め）、`mix_pixel`、`fill_rounded_rect`（内側の置き換え、弧の混合、バッファの外）
- T-config-read: `get_opt_bool`
- 変異試験の対象: `style.rs`、`theme.rs`、`settings.rs`、`layout.rs`、`compose.rs`、`config_read.rs` の変更した関数
- V2（実機）: `tests/gui/verify_ui_wincolor.ps1` のケース e と f（`WC-E-ROW`、`WC-E-BAR`、`WC-F-FOCUS`）と、手順書の M7〜M14


### 実機で未確認の事項

- 丸い角の見た目: GDI の `RoundRect` の弧は、平滑化されない。 半径 4 で、縁のぎざぎざが目立つかは、実機で確かめる。 目立つ場合は、背景の素材を使わない描画も、画素を直接書く方式にする案がある
- Mica と Acrylic の上の、一覧の文字の読みやすさ（層 50 % と 30 %）。 壁紙の色が強い場合
- `TrackMouseEvent` の `WM_MOUSELEAVE` が、入力欄（子ウィンドウ）へポインタが移ったときに届くか。 届かない場合、ポインタが一覧の外へ出る移動の通知が、ウィンドウの余白の移動で補われる（高速の移動では、塗りが残り得る）
- ライトの背景が `COLOR_WINDOW`（通常は白）になった見た目。 入力ボックスの背景も同じ色で、枠（背景に文字を 18 %）で区別する
- `DarkMode_Explorer::TaskDialog` が、Windows の更新の後も、ダークの背景を返すか（返さなければ、固定値にする）
- ウィンドウの影と 1 px の枠（Windows が `WS_POPUP` に描くか）
- 余白（12、8、8、8）の見た目


## 要件 17: ウィンドウの透過

デスクトップ（後ろのウィンドウと壁紙）が透けて見える表示を、2 つの方式で足す。 実機の比較（PoC-20、`docs/poc/poc20_window_transparency.md`。 Windows 11 ビルド 26300）の結果と根拠は、`docs/research/window_transparency.md` にある。


### 方針

- 設定の形は、`[ui.backdrop] type` の新しい値 2 つ（`transparent`、`layered`）と、`layered` 用の `[ui.backdrop] window_opacity` 1 つである。 `[ui.backdrop] type` の既定（`none`）は変えない
- `transparent`（方式 A）: 既存の「素材の上の半透明」（要件 13.14）の仕組みを、そのまま使う。 違いは、Windows の素材（`DWMWA_SYSTEMBACKDROP_TYPE`）を `DWMSBT_NONE` にすることだけである。 フレームの拡張（全辺 -1）、画素を直接書く描画、入力欄の描き方（要件 13.15）、領域ごとの不透明度は、素材ありと同じである
- `layered`（方式 B）: `WS_EX_LAYERED` と `SetLayeredWindowAttributes`（`LWA_ALPHA`）で、ウィンドウの全体に一様なアルファを掛ける。 描画は、素材なしと同じ（GDI）。 領域ごとの不透明度は使わない（文字も同じ割合で薄くなるため）
- 主は `transparent` とする。 `layered` は、実装が小さく、確実に動く代わりに、文字も薄くなる簡易の選択肢である。 README に、この違いを書く
- `[ui.backdrop] type` の 1 つの値で、どちらか 1 つを選ぶ。 `layered` と Mica の併用はしない（PoC-20 で、`layered` に Mica を指定しても、素材が見えなかった）


### 既定値

| 項目                                 | 値                                                                                        | 根拠                                                                              |
|--------------------------------------|-------------------------------------------------------------------------------------------|-----------------------------------------------------------------------------------|
| `transparent` の領域の不透明度の既定 | ライト 50 %、ダーク 30 %（素材の上の層の既定と同じ。 スタイルによらない）                 | 0 % では、文字が、壁紙の上に直接並び、読めない。 素材のぼかしがないため、層は必須 |
| `transparent` の選択した行           | 一覧の指定（なければ全体の指定）を書いたとき、その値（要件 16.13）。 書かなければ、不透明 | 既存の規則（要件 16.13）を、そのまま使う                                          |
| `layered` の `window_opacity`        | 80 %（範囲 10〜100）                                                                      | 100 では、効果がない。 10 未満は、ほぼ見えず、ウィンドウを見失う                  |


### 型と規則（core）

- `style.rs`: `Backdrop` に `Transparent`、`Layered` を足す。 `from_name` の表に `"transparent"`、`"layered"` を足す（大文字小文字を区別しない。 既存の規則）。 `backdrop_in_use` は変えない
    - `Backdrop::alpha_buffer()`（`Mica`、`Acrylic`、`MicaAlt`、`Transparent`。 フレームを広げ、画素ごとのアルファで描く方式）と `Backdrop::uses_material()`（`Mica`、`Acrylic`、`MicaAlt`。 Windows の素材）の判定を足す。 呼び出し側の分岐を、名前の比較ではなく、判定で書く
    - `resolve_opacity`: `alpha_buffer` でない値（`None`、`Layered`）は、すべての部分を不透明にする（全体のアルファは OS が掛ける）。 `Transparent` は、素材と同じ規則で決める
    - `backdrop_hidden` は `alpha_buffer` の値だけ、`opacity_ignored` は `alpha_buffer` でない値（`Layered` を含む）で、判定する（要件 17.4）
- `settings.rs`:
    - `WindowSettings` に `window_opacity: Option<u8>`（10〜100）を足し、`UiSettings::window_alpha(backdrop)` が、`Layered` のときの値（既定 80）を返す。 範囲外、小数、型の誤りは、既存の不透明度と同じ規則（`config.invalid_value` 系の診断）で、その項目だけ既定にする
    - `UiSettings::layer_dark(os_dark)` は、配色がダークかを返す（一覧と状態の層の選択。 スタイルによらない。 要件 16.7）。 要件 16.13 の「選択した行が、一覧の不透明度に合わせる」条件は、別の判定 `UiSettings::selected_follows_list(backdrop)`（`modern`、または `transparent`）で決め、`transparent` では `classic` に及ぶ
    - 診断 `ui.opacity_ignored` の文は、`The area opacity settings have no effect without a translucent backdrop.` である。 素材と `transparent` がない間と、`layered` の間の両方で、同じ文を使う
- ハイ コントラスト: 既存の `effective_backdrop` が、すべての値を `None` にする（要件 13.10）。 新しい値も、同じ規則に従う


### 描画（win）

- `look.rs`:
    - `backdrop_value`: `Transparent` と `Layered` は `DWMSBT_NONE`
    - `sync_attributes`: `Transparent` は、既存の素材と同じ流れ（属性の指定、フレームの拡張）。 `Layered` は、フレームを拡張せず（`extend_frame(false)`）、`apply_layered` を呼ぶ
    - `apply_layered(hwnd, alpha: Option<u8>)`: `Some(a)` なら、`GWL_EXSTYLE` に `WS_EX_LAYERED` を足し、`SetLayeredWindowAttributes(hwnd, 0, a, LWA_ALPHA)` を呼ぶ。 `None` なら、`WS_EX_LAYERED` を外す。 再読み込みで `Layered` を外れたときも、`None` で呼ぶ（要件 17.10）。 失敗したら（戻り値 0）、`WS_EX_LAYERED` を外し、`None` として、`ui.backdrop_unsupported` を警告する（OS のエラー番号は、ログにだけ残す。 既存の `warn`）
    - `sync_backdrop`: 先に `sync_layered`（前回と同じなら何もしない）を呼ぶ。 `want`（フレームを広げるか）は、`requested.alpha_buffer()` のとき。 `Layered` は、広げず、`in_use` を `None` として扱う（描画は GDI、`opacity_ignored` が真になる）
    - `refresh_backdrop_while_shown`: `uses_material()` のときだけ行う（`Transparent` と `Layered` は、素材の見え方の切り替えが不要）
- `paint.rs`: 変えない。 画素を直接書く描画に入る条件は `in_use != None` のままで、`Transparent` は入り、`Layered` は `in_use` が `None` のため GDI の描画になる
- `edit_plan`（入力欄の描き方）: `Transparent` は、素材と同じ（要件 13.15）。 `Layered` は、素材なしと同じ
- 入力した文字の IME、カーソルは、変えない（`Layered` は、OS が全体に掛けるため、`EDIT` の文字も薄くなる）


### 異常系

- フレームの拡張が失敗した（`Transparent`）: 既存の扱い（`None` にして、`ui.backdrop_unsupported`。 設計の異常系 M1）
- `SetLayeredWindowAttributes` が失敗した（`Layered`）: `WS_EX_LAYERED` を外し、`None` で表示する。 警告する
- `Layered` から戻す: `WS_EX_LAYERED` を外す。 外さないと、以後の `UpdateLayeredWindow` 系が失敗する、および、全体が透けたままになる
- `window_opacity` が 10 未満: 値の誤りとして、既定の 80 % にする（ウィンドウを見失う値を、受け付けない）
- 透明効果（`EnableTransparency`）が無効: 2 つの方式とも、有効のときと同じ表示だった（PoC-20）。 特別な処理をしない
- タイトルバーの表示との併用: `WS_CAPTION` の有無を切り替えても、`WS_EX_LAYERED` と拡張を渡し直す（既存の `sync_attributes` の流れ）。 実機で確かめる
- `transparent` で、不透明度がすべて 100 %: `ui.backdrop_hidden`（素材が見えない警告）と同じ扱いで、警告する。 画面の文も同じである


### 要件との対応

- 17.1（V2）: `Backdrop::Transparent`、`backdrop_value`、`sync_backdrop`。 確認: T-style、実機（`verify_ui_transparency.ps1` の `TR-A-*`）
- 17.2（V1）: `resolve_opacity`、`layer_dark`、`selected_follows_list`。 確認: T-style（ライト、ダーク、`classic`、設定の優先）
- 17.3（V2）: `Backdrop::Layered`、`window_alpha`、`apply_layered`。 確認: T-settings、実機（`TR-B-*`）
- 17.4（V1）: `resolve_opacity`（`Layered`）、`opacity_ignored`。 確認: T-style、T-settings
- 17.5（V1）: `window_opacity` の読み取り。 確認: T-settings（範囲、小数、型、`layered` 以外）
- 17.6（V2）: `sync_attributes`。 確認: 実機（`TR-C-*`: 角、タイトルバー、ダーク）
- 17.7（V2）: クリックの届き先。 確認: PoC-20 で確認済み。 実機（`TR-A-CLICK`）
- 17.8（V1）: `effective_backdrop`。 確認: T-style
- 17.9（V2）: `apply_layered` の失敗、フレームの拡張の失敗。 確認: 失敗を差し替えられないため、コードの読解（V3）と、警告の文の試験（V1）
- 17.10（V2）: `apply_layered(None)`。 確認: 実機（`TR-R-*`: 値の切り替え）
- 17.11（V1）: 既定の設定。 確認: T-settings、`default_config.toml` の試験


### 試験

- T-style: `Backdrop::from_name`、`uses_material`、`resolve_opacity`（`Transparent` のライトとダーク、`classic`、設定の優先、選択した行。 `Layered` はすべて不透明）、`backdrop_hidden`（`Layered` は偽）、`opacity_ignored`（`Layered` で真）
- T-settings: `window_opacity`（範囲、小数、型、10 未満、`layered` 以外で使わない）、`layer_dark`（スタイルによらず、配色に従う）、`selected_follows_list`（`modern`、または `transparent`）、`window_alpha`（既定 80、`Layered` 以外で `None`）、`ui.opacity_ignored` の発生条件
- 変異試験の対象: `style.rs`、`settings.rs` の変更した関数
- V2（実機）: `tests/gui/verify_ui_transparency.ps1` を新設する。 PowerShell で、色の縞の補助のウィンドウ（Windows フォーム）を、Furler の後ろに置き、撮影の画素で判定する
    - `TR-A-SEE`（`transparent`、不透明度 0 %）: Furler の背景の面の位置で、縞の色が見える（縞の色の画素が、しきい値以上）
    - `TR-A-LAYER`（`transparent`、既定の層）: 縞の色が、層の分だけ混ざった色で見える（計算した色の画素）。 文字の色は、不透明
    - `TR-B-SEE`（`layered`、`window_opacity = 50`）: 縞の色が混ざった色で見え、選択した行と入力ボックスの色も混ざる
    - `TR-C-*`: 角丸の指定の反映、ダーク、タイトルバー
    - `TR-R-*`: `layered` から `none` に戻したとき、縞の色が見えない
    - `TR-A-CLICK`: 透けた部分のクリックが、Furler に届く（補助のウィンドウの受信数が増えない）。 補助のウィンドウは、クリックの数をログに出さず、スクリプトが、`WM_LBUTTONDOWN` の受信を数える
    - 手作業: 壁紙の上での読みやすさ（`modern` の層の既定）、IME（`layered`）、薄い文字の読みやすさ


### 実機で未確認の事項

- `layered` のタイトルバーの併用と、`transparent` の素材ありからの切り替え
- 壁紙が明るいときの、`modern` の層（ダーク 30 %）での文字の読みやすさ
- 複数モニターで、モニターをまたぐときの、`layered` の見え方


## Data Models

本仕様の永続するデータは、ウィンドウの位置（`window_pos.toml`。 要件 10）と、縮小した画像の保存（`icons.bin`。 要件 12）である。 実行中の状態は、`ListModel`、`NoticeCenter`、`ImeState`、アイコンの組（最大 30）、ブラシとフォントである。


## Error Handling

### Error Strategy

- 設定の誤り（色、大きさ、書式、テーマ、余白、枠の太さ）: 項目、または書式の単位で、既定にして警告する。 外観の項目は、引き継ぎ先の値にする。 画面が、読めなくなる状態にならないよう、既定の書式と配色が、常に使える
- 前面化の失敗: ウィンドウを表示したまま、点滅で知らせる（動作を止めない）
- 描画の資源（ブラシ、フォント、ビットマップ）の作成の失敗: 以前のものを使い続け、`ui.resource_failed` を 1 回、警告する
- 通知領域: 追加の失敗（`NIM_ADD`）は、`TaskbarCreated` を待って再試行する。 アイコンがなくても、呼び出しキーで動作する
- 実行の失敗: `actions` の `LaunchReport` を、ウィンドウに示す（閉じない）。 昇格の取り消しは、示さない


### Error Categories and Responses

- 利用者への表示: 警告は、状態の領域に最新と総数。 検索のエラーは、状態の行に、`QueryError` の定型文（英語）。 実行の失敗は、`LaunchError` の定型文と件数。 パスと内部の情報を含めない
- ログの場所は、通知領域のメニューの「Open data folder」（`MenuCommand::OpenData`）から辿れる（要件 5.6。 状態の領域の警告は、クリックを受け付けない）。 ログは、`%LOCALAPPDATA%\Furler\furler.log`
- 履歴の消去の確認は、`MessageBoxW`（Yes と No。 既定は No。 英語）で行う。 表示の間は、`close_on_blur` を無視する


## Testing Strategy

試験の関数名かコメントに、要件の ID（例: `ui/4.2`）を含める。


### Unit Tests（V1）

- T-safe（4.1、4.2、4.5〜4.7）: PoC-04 の 31 事例（攻撃 16、正当 15。 RLO、LRE、ZWSP、BOM、制御文字、絵文字の ZWJ、ペルシャ語の ZWNJ など）、拡張子の判定（`.gitignore`、`a.tar.gz`、`a.`、`.`、末尾の記号、可視化した記号が拡張子の中）、省略（160 通りの、事例 × 幅。 拡張子の喪失 0 件、結合文字と絵文字の ZWJ 列の途中での切断 0 件）、孤立したサロゲート、`cell_width`、変換が入力を変更しないこと、可視化した結果に、元の対象文字が残らないこと
- T-rowfmt（8.6、8.7）: 既定の書式、正常、未知の要素、使えないキー（`ext_style`）、型の誤り、`max_width` が 0、`fill` が 2 つ、行が 0、複数行、配置（幅が足りない場合の削り方、`fill`、`prefix` と `suffix` が値のないときに出ないこと）、どの書式でも、`name` の拡張子が残り、制御文字が可視化されること（性質試験）
- T-theme（7.1、7.4、7.5、7.8、7.9）: 組み合わせの全組（テーマ 3 種 × OS のダークの有無 × ハイ コントラストの有無 × 利用者の色の有無）、色の解析（`#RRGGBB`、大文字小文字、`#RGB` は不正、空、`#` が引用符の中にある場合）、不正な色が項目だけ既定になること
- T-font（7.3、7.6、9.10）: 先頭がある、先頭がない、すべてない、空の配列、大きさの範囲外と非数値、`face` と `cjk_face` の別々の解決、`cjk_face` の省略、領域の名前を含む警告、`same_as_input`（入力ボックスの指定がある、ない、入力ボックスの書体がすべてない、一覧に別の指定がある、`cjk_face` は対象外、真偽値でない値）
- T-settings（3.4、7.5、9.9）: `rows` の 0、1、30、31、型の誤り、`theme` の未知の値、既定値。 外観の各キーの下限、上限、上限 + 1、負、型の誤り、色の誤り、`[ui.input.font]` の `cjk_face`（未知の項目の警告）、`[ui.status]` の書式と外観の共存（未知の項目の警告が出ないこと）
- T-list（3.5）: 移動（端で止まる）、スクロールの最小量、ページ移動、結果の入れ替えと古い `seq` の破棄、0 件
- T-status（3.8）: 総数が 1,000 以下、ちょうど 1,000、1,001 以上の表示
- T-ime（2.2）: 変換中の `EN_CHANGE` を無視、確定後の更新、`ime_live`、開始なしの終了、連続する変換
- T-style（9.1、9.5、9.6）: 領域の指定、全体の指定、テーマの引き継ぎの順序（項目ごと）、入力ボックスの背景が一覧の背景と別、ハイ コントラストで利用者の色を使わないこと、既定でテーマの色と同じ
- T-script（9.2、9.3）: 範囲の境界の文字（各範囲の最初、最後、直前、直後）、サロゲート ペア（U+20000）、全角の英数字、半角カタカナ、`→`、絵文字、空文字列、連なりの分割（交互、先頭と末尾、バイトの範囲が文字の境界）
- T-metrics（9.17）: `status_visible` が偽のとき、状態の高さと間隔が 0 で、ウィンドウの高さが、真のときより `status_h + gap` だけ低いこと。 真のとき、従来と同じであること。
- T-metrics（9.8、9.12、9.13、9.16）: ラベルがあるとき、入力欄の左端が `label_gap` だけ右へ寄ること（DPI 96、120、144、192）、ラベルがない（`label_w` = 0）とき、従来の配置と同じであること、極端な幅（0、1、ラベルの幅より狭い、`i32::MAX`）でも、入力欄の幅が 1 以上で、範囲を超えないこと。  既定の設定で、従来の寸法（余白 8、入力ボックスの高さ + 14、行の余白 3、行間 6）と一致すること、DPI 96、144、192、極端な値（0 と上限）、枠の太さが余白より大きい場合、行数と状態の行数、2 つの書体の上下の最大
- T-settings-win（10.1）: `remember_position` と `title_bar` の既定（偽）、真、型の誤り（その項目だけ既定にして警告）、`[ui.window]` の寸法の項目に影響しないこと
- T-winpos（10.7〜10.9）: `to_saved` と `to_placement` の往復（DPI 96、120、144、192）、作業領域の左上が負のモニター（左や上に置いたモニター）、作業領域に収まらない保存位置の補正（右、下、左、上にはみ出す。 作業領域より大きいウィンドウ）、モニターの接続の変更（別のモニターの項目を保持する。 32 件を超えたときに、最後に使っていない項目から捨てる）、読み取り（正常、識別子なし、整数でない、範囲外、未知の項目、構文の誤り、64 KiB 超）、`to_text` の往復、識別子の `'` と改行を含む項目を書かないこと
- T-notice（5.1、5.2）: 追加、総数、非表示の間の警告の、次の表示での未表示
- T-place（1.3）: 作業領域とウィンドウの大きさから、位置を求める純粋な関数（水平方向の中央、上端 20%、作業領域をはみ出す場合の補正）


### 実機の確認（V2）

利用者が、`tests/gui/verify_ui_*.ps1`（`poc/tests/manual_quick.ps1` を基にする）で、チェックリストにより、`dist/verify/` に記録する。

- 1: 表示の位置（複数モニター、DPI が異なる環境）、前面化、Alt+Tab とタスクバー、`close_on_blur`、実行の成功と失敗、2 つ目のプロセスの起動
- 2: 日本語入力（CorvusSKK。 Microsoft IME は、利用者の環境で無効のため、未確認）、変換中の Enter、貼り付けと取り消し
- 3、4.3、4.4、4.8: 表示の見た目（アイコン、複数選択、総数、状態、クリック）、偽装された名前（`invoice<RLO>txt.exe`、`pay<ZWSP>pal.exe`）の識別、日本語のファイル名
- 5、6: 警告、エラー、確認、通知領域のアイコンとメニュー
- 7、8: フォント、色、テーマの切り替え（OS の設定の変更中）、ハイ コントラスト、DPI の変更、書式の変更と再読み込み
- 10: 枠、余白、部品の間のドラッグでの移動と、部品の領域のドラッグが移動にならないこと。 位置の保存の有無での、表示と再起動の後の位置。 2 枚のモニターでの、モニターごとの保存。 モニターの識別子（`EnumDisplayDevicesW` の `DeviceID`）が、再起動の後も同じか。 タイトルバーの表示、閉じるボタン、内容の寸法が変わらないこと。 ダークのテーマでの、タイトルバーの色（Windows 11 26300.9711 で、属性が効くか）。 再読み込みでの切り替え。 DPI の異なるモニターへの移動の最中の大きさ
- 9: 既定の設定で、入力ボックス、一覧、状態の見た目が、変更の前と同じであること（変更の前に、画面を撮影しておく）。 入力ボックスの余白、枠、背景の色。 一覧と状態で、英数字と CJK が別の書体で描かれ、基線が揃うこと。 領域ごとの大きさと色。 文字を大きくしても `g`、`y` が切れないこと。 再読み込みで、再起動せずに反映され、ウィンドウの大きさが変わること。 異なる DPI の 2 枚のモニターでの、余白と書体の拡大。 ハイ コントラストで、色の指定が使われないこと。 IME の変換中の表示位置が、入力ボックスの内側にあること。 入力欄で、書体にない文字が表示されること


### 文書とコードの照合（V3）

- 8.2: 要素の種類と TOML の表記が、本設計に定められていること


## Security Considerations

- ファイル名とパスは、外部入力である。 候補の表示は、すべて `safe_text` を通る。 制御文字の可視化と、拡張子を省略しないことは、書式で、迂回できない（要素の種類にも、キーにも、無効にする手段がない）。 拡張子の強調は、規則の結果が区別を失う場合に補い、補いをなくせるのは、利用者が `[ui.list] allow_plain_extension = true` を明示したときだけである（要件 14.10、14.11）。 装飾の規則は、可視化した記号に適用しない（要件 14.8）。 正規表現は、`regex-lite`（バックトラックしない）で、式の長さと大きさの上限、文字列の長さの上限（256 文字）、一致の個数の上限（16 個）を持つ。 最悪の評価時間は、実装で測る（要件 14 の節の「異常系」）
- 位置のファイル（`window_pos.toml`）は、モニターの識別子（ハードウェアの ID）を含み、ローカル用フォルダーにだけ置く。 外部へ送らず、ログにも、識別子の内容を出さない
- 通知領域のメニューの `Open settings file` は、利用者の設定ファイルのパスだけを開く（利用者の入力から、パスを作らない）
- 単一インスタンスの通知は、同じセッションの同じ名前のウィンドウだけに送る。 通知の内容は、表示の要求だけで、データを渡さない


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- Microsoft IME での、変換中の通知と、`EN_CHANGE` の有無（利用者の環境で、無効）
- `AppsUseLightTheme` による、アプリのテーマの判定と、`WM_SETTINGCHANGE`（`ImmersiveColorSet`）による切り替えの検知（PoC のモックは、ライト モードで確認。 ダーク モードは、未確認）
- システムの色が、ダーク モードに追従するか（本設計は、追従しない前提で、組み込みの配色を持つ）
- 単一インスタンスで、後から起動したプロセスの `AllowSetForegroundWindow` による前面化
- 入力欄への、改行を含む文字列の貼り付けの挙動
- 既定のダークの配色の値（背景 `#202020` など）。 実機で確認して、調整する
- 複数のモニターで、DPI が異なる場合の、表示の遷移と、フォントの再作成
- 入力欄の書体にない文字と、一覧と状態で、どちらの書体にも字形がない文字が、OS のフォント リンクで表示されるか
- `DrawTextW` から `TextOutW` に替えた後の、方向制御文字（要件 4.3）と Unicode（要件 4.8）の表示。 実機（Windows 11 26300.9711）で、英数字の字形が変わることを確認した: `DrawTextW` は、Segoe UI の `fl` を合字にして描くが、`TextOutW` は、`f` と `l` を別々に描く。 `GetTextExtentPoint32W` の幅は、合字にしない幅であるため、`TextOutW` に替えた後は、測った幅と描いた幅が一致する（右寄せのパスの右端が、状態の件数の右端に揃う）。 複合文字（アラビア文字、タイ文字、結合文字）と、可視化した方向制御文字の字形は、未確認


## Supporting References

- `docs/specs/ui/research.md`: 調査の記録と設計判断
