# Design Document

## Overview

本設計は、`keybindings-modes` の要件（要件 1〜6）を実現する、呼び出しキーの登録（`RegisterHotKey` と、低レベル キーボード フックによる受け取り）、キー割り当て、モードとインデックスの切り替え、設定の再読み込み、終了を定める。 キーの表記、割り当ての検証、既定の割り当て、モードの状態遷移は、OS に依存しない関数として `furler-core` に置き、V1 の自動テストで確認する。 フックで受け取る呼び出しキーの判定（`hookmatch`）と、Win の単独押しの再送への対処（`wintap`）も、OS に依存しない状態機械として `furler-core` に置く。 呼び出しキーの登録、フックの設置、キー入力の取り込みは、`furler-win` に置く。
利用者は、キーごとに機能を割り当て、既定の割り当ての範囲を選び、個別のキーを無効にし、キーボードのフォーカスを入力欄に置いたまま、文字の入力、カーソルの移動、候補の選択、モードの切り替えを続けられる。 設定の再読み込みで、再起動せずに、設定を反映できる。


### Goals

- キーの表記の解析と、割り当ての検証（不正な表記、未知の機能名、衝突）を、V1 で網羅する
- モードの状態を、遷移の表として定義し、各操作の結果が、状態だけで決まるようにする
- 入力欄の文字入力を妨げない（割り当てのないキーは、入力欄の標準の動作に任せる）
- 設定の再読み込みで、失敗したときは現在の設定を維持し、成功したときは、変わったものだけを反映する


### Non-Goals

- 各機能の挙動（`search`、`actions`、`index`、`history-ranking`）、モードとインデックスの表示、入力欄の編集、IME の変換中の扱い（`ui`）
- 候補の移動とカーソルの移動の実装（`ui` が、入力欄と一覧に対して行う。 本設計は、機能の識別と、キーとの対応を定める）
- CapsLock を呼び出しキーにすること（調べていない。 キー名に含めない）
- フックによる、呼び出しキー以外のキー入力の記録、変更、集計（フックは、呼び出しキーの判定にだけ使う）
- 管理者として実行しているウィンドウが前面のときの、フックによる呼び出し（OS の制約。 要件 6 の注記）


## Boundary Commitments

### This Spec Owns

- キーの表記（`KeyChord`）、キー名の一覧、解析と正規化
- 機能の一覧（`Action`）と、設定の機能名、既定の割り当て
- キー割り当ての設定（`[keys]`、`[keys.bindings]`、`[keys.apps]`、`[hotkey]`）の読み取りと検証
- 画面のモード（通常、実行、引数入力）の状態遷移と、検索モードとインデックスの切り替えの状態
- 呼び出しキーの登録と解除（`furler-win`）、キー入力から機能への変換と、入力欄への文字の抑止
- 設定の再読み込みの手順（失敗時の維持、変更の差分の判定）


### Out of Boundary

- 候補の移動、カーソルの移動、選択の表示の実装（`ui`）。 実行、引数入力の実行、パスの取得の実装（`actions`）
- 検索モードの配列とその検証（`search`）、インデックスの定義と作り直し（`index`）
- 入力欄のサブクラス化と、IME の変換の状態の取得（`ui`。 本設計は、その結果を受け取る）
- 設定ファイルの共通の規則（`nfr`）


### Allowed Dependencies

- `search`（`ModeState`、`Mode`）、`index`（`IndexConfigSet`、`fingerprint`）、`actions`（`ExternalApp` の名前）、`nfr` の `common`（`Section`、`Diag`）
- `furler-win`: `windows-sys`（`Win32_UI_Input_KeyboardAndMouse`、`Win32_UI_WindowsAndMessaging`）。 `furler-core` は、OS に依存せず、`unsafe` を使わない


### Revalidation Triggers

- `Action` の一覧の変更（既定の設定ファイル、`ui` の機能の実装）
- `Effect` の一覧の変更（`ui`、バイナリ）
- キー名の一覧と正規化の変更（既存の設定の解釈が変わる）
- 設定の再読み込みの手順の変更（各仕様の読み取り関数の呼び出し順）
- `ModeState`、`IndexConfigSet` の変更（`search`、`index`）


## Architecture

### Existing Architecture Analysis

実装はない。 PoC-05 のキー表記の解析（56 事例）と、割り当ての検証（7 シナリオ）、PoC-06 の呼び出しキーの登録、PoC-09 のモックの入力欄のサブクラス化（フォーカスを移さずに、Ctrl+A、B、E、F のカーソル移動と Ctrl+N、P の候補の移動が動く。 IME の変換中は `VK_PROCESSKEY` になり、キーが届かない）が入力である。 モックのキー（F2: 検索モード、F3: インデックス、F4: 実行モード、F5: 再読み込み）は、利用者が評価した（快適）。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Win[key input win]
    Hot[hotkey service win]
    Router[KeyRouter]
    Map[KeyMap]
    Ctl[Controller]
    Eff[Effect]
    Ui[ui and binary]
    Rel[reload plan]
    Hot -->|WM_HOTKEY| Ui
    Win -->|KeyChord| Router
    Router --> Map
    Router --> Ctl
    Ctl -->|Effect list| Eff
    Eff --> Ui
    Ui --> Rel
```

- Selected pattern: キーの入力 → 機能（`KeyMap`）→ 状態遷移（`Controller`）→ 効果（`Effect`）の一方向の流れにする。 `Controller` は、状態と機能から、効果の列を返す純粋な関数である
- Domain/feature boundaries: 効果の実行（候補の移動、実行、再構築など）は、`ui` とバイナリが行う。 本仕様は、何を行うかを決め、行い方を持たない
- Steering compliance: 文字の正規化をしない。 割り当てのないキーは、OS の入力欄の動作に任せる


### Technology Stack

- 呼び出しキー: `RegisterHotKey`、`UnregisterHotKey`（`MOD_NOREPEAT` を併用）。 登録の失敗は `GetLastError`（他のアプリケーションが使用中なら 1409）
- キー入力: 入力欄のサブクラスの `WM_KEYDOWN` と `WM_SYSKEYDOWN`、修飾キーは `GetKeyState`（PoC-09 と同じ方式）
- フックで受け取る呼び出しキー: `SetWindowsHookExW(WH_KEYBOARD_LL)`、`UnhookWindowsHookEx`、`SendInput`（スタート メニューを開かせないための、マスク キーの入力）。 フックは、専用のスレッドに置く（下の `hook`）。 修飾キーの状態は、`GetAsyncKeyState`
- 依存の追加なし


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/keys/
├── mod.rs          # 公開の再エクスポート
├── chord.rs        # KeyChord、Mods、Key、解析と正規化
├── action.rs       # Action、設定の機能名
├── keymap.rs       # KeyMap、既定の割り当て、検証、衝突の検出
├── hookmatch.rs    # HookMatcher、ModTracker、ResendDetector（フックで受け取る呼び出しキーの判定）
├── wintap.rs       # WinTapGuard（Win の単独押しの再送への対処）
├── controller.rs   # UiMode、Controller、Effect、遷移
├── reload.rs       # ReloadPlan、plan_reload
└── config.rs       # [hotkey] と [keys]（defaults、bindings、apps）の読み取り、診断の種類
crates/furler-win/src/
├── hotkey.rs       # HotkeyService（登録、解除、差分の適用、結果）
├── hook.rs         # HookService、WinHookApi（低レベル キーボード フックの設置と解除、フックの手続き）
├── hooktrace.rs    # フックの診断ログ（機能 hook-trace の診断用ビルドだけ。 配布するビルドには含めない）
└── key_input.rs    # VK と Key の対応、KeyChord の構築、文字の抑止の規則
```


### Modified Files

- `docs/specs/search/design.md`: `ModeState` は、`Controller` が保持する。 切り替えの操作（`next`）を、本設計が呼ぶ

> 依存の向きは、`chord` ← `action` ← `keymap` ← `controller` ← `reload` である。 逆向きに参照しない。


## System Flows

### キーが押されたとき

```mermaid
sequenceDiagram
    participant E as edit subclass
    participant K as key_input
    participant R as KeyRouter
    participant C as Controller
    participant U as ui
    E->>K: WM_KEYDOWN vk
    K->>K: ignore if IME processing
    K->>R: KeyChord
    R-->>K: Action or unassigned
    K-->>E: swallow char or pass to edit
    R->>C: dispatch action
    C-->>U: Effect list
```

- IME が処理中（`VK_PROCESSKEY`、または `ui` が示す変換中の印）のキーは、変換せずに、IME に任せる（要件 2.14）
- 割り当てが `Action::Block`（設定の `block`）のキーは、機能を実行せず、入力欄にも渡さない。 設定の `passthrough` は、キーマップに残さず、そのキーの既定の割り当てを外す（`Action::Passthrough`）。 割り当てがない（`unassigned`）キーは、`passthrough` を指定したキーを含め、入力欄に渡す（要件 2.4、2.11）
- 割り当てられたキーを処理した場合は、続く `WM_CHAR`（Ctrl との組み合わせの制御文字、Enter、Esc、Tab の文字）を 1 回だけ捨てる。 割り当てのないキーは、入力欄の標準の処理に渡す（要件 2.11）


### 画面のモードの遷移

```mermaid
stateDiagram-v2
    state "Args with method list" as ArgsKeepingList
    [*] --> Normal : show window
    Normal --> Run : toggle_run_mode
    Run --> Normal : toggle_run_mode or close_window
    Normal --> Args : start_args_input one runnable target
    Args --> Normal : close_window or execute done
    Args --> ExternalLauncher : start_external_launcher methods 1 or more
    Normal --> ExternalLauncher : start_external_launcher methods 1 or more
    ExternalLauncher --> Args : close_window or execute or start_args_input when entered from Args
    ExternalLauncher --> Normal : close_window or execute run when entered from Normal
    ExternalLauncher --> ArgsKeepingList : start_args_input when entered from Normal
    ExternalLauncher --> Normal : start_external_launcher when entered from Normal
    ExternalLauncher --> Args : start_external_launcher when entered from Args
    ArgsKeepingList --> Normal : close_window or start_external_launcher
    Normal --> [*] : close_window hides window
```

- ウィンドウを表示するたびに、`Normal`、検索モードの先頭、既定のインデックスに戻す（要件 3.1）
- `Run` の間、検索モードの切り替え、インデックスの切り替え、引数入力の開始は、何も変えない（要件 3.6）
- `ExternalLauncher`（External Launcher モード。 要件 3.10）は、`Normal` または `Args` の間に、External Launcher モードを開始する機能（`start_external_launcher`）で入る。 入ったモードを `launcher_from_args` に持ち、戻り先と、`execute` の意味を決める。 方法の一覧の間、候補の移動と、カーソルの移動を受け付ける。 `Args` から入った場合: `execute` で確定、`close_window` で取り消して、`Args` に戻る。 `start_args_input` は確定して `Args` に戻る。 `Normal` から入った場合: `execute` で、選んだ方法を、引数なしで、すぐ実行（`ExecuteMethodChoice`）、`close_window` で取り消して、`Normal` に戻る。 `start_args_input` は、方法の一覧を捨てず、`Args` に入り、`args_keeps_launcher_list` を立てる（`EnterArgsMode` だけを返す）。 どちらも、`start_external_launcher` をもう一度実行すると、入る前のモードに戻る（`CancelMethodChoice`）。 ウィンドウは閉じない
- `args_keeps_launcher_list` が立っている `Args`（図の `ArgsKeepingList`）では、候補の移動が方法の強調を動かし（`ui` が、方法の一覧を動かす）、`execute` が強調中の方法と引数で実行する（`ExecuteArgs`）。 `start_args_input` は何も返さない（対象を替えられない）。 `close_window` と `start_external_launcher` は、`Normal` に遷移し、`LeaveArgsMode`（フラグを下ろす。 `ui` は、検索結果の一覧に触れていないため、検索し直さない）
- `Args` の間、候補の移動（上、下、先頭、末尾、1 ページ上、1 ページ下）と、引数入力の開始を受け付ける。 引数入力の開始は、現在の対象が引数を受け取れる 1 件（`ctx.single_runnable_selected`）のときだけ、`EnterArgsMode` を返す（モードは `Args` のまま）。 `ui` が、対象が変わったときだけ、入力を空にして、ラベルを更新する。 同じ候補なら、入力を保つ（要件 3.8。 実機で、別の行に替えられないことが判明した: 2026-11-17）。 他の機能（検索モード、インデックス、実行モード、選択、パスの取得）は、無視する


## Requirements Traceability

- 1.1（V1）: `read_hotkeys` が複数のキーを受け付ける。 確認: T-config
- 1.2（V2）: 既定の呼び出しキーが `Win+Ctrl+I` である。 確認: 実機の操作
- 1.3（V2）: `WM_HOTKEY` で、表示と非表示を切り替える。 確認: 実機の操作
- 1.4（V1）: 不正な書式で、既定にして警告する。 確認: T-config
- 1.5（V2）: 登録の失敗で、警告し、ウィンドウを表示して、設定を示す。 確認: 実機の操作
- 2.1（V1）: `KeyMap` が、キーから機能への対応と、機能ごとの複数のキーを持つ。 確認: T-keymap
- 2.2（V1）: `Action` の一覧。 確認: T-action
- 2.3（V1）: `parse_chord`（Emacs 風、`vk:`、記号の文字）。 確認: T-chord
- 2.4（V1、V2）: `block` が、割り当てを外し、キーを入力欄に渡さない（`Action::Block`）。 `passthrough` が、既定の割り当てを外し、キーを入力欄に渡す（キーマップに何も残らない）。 `none` は、指定を無効にして警告する（`keys.none_removed`）。 確認: T-keymap、実機の操作
- 2.5（V1）: `defaults`（`all`、`basic`、`none`）と、利用者の指定による、同じキーの上書き。 確認: T-keymap
- 2.6（V1）: 既定の割り当てが、衝突しない。 確認: T-keymap
- 2.7（V2）: 既定の割り当ての一覧。 確認: 実機の操作、T-keymap
- 2.8（V1）: 不正な表記、未知の機能名、不正な値を、その指定だけ無効にして警告する。 確認: T-keymap
- 2.9（V1）: 同じキーの重複を、値が同じなら 1 つにまとめ、異なるなら、そのキーだけ無効にして警告する。 割り当て全体は戻さない。 確認: T-keymap
- 2.10（V2）: `key_input` が、割り当てられた機能を実行する。 確認: 実機の操作
- 2.11（V2）: 割り当てのないキーを、入力欄に渡す。 確認: 実機の操作
- 2.12（V1）: すべての機能にキーを割り当てられる。 確認: T-keymap
- 2.13（V2）: フォーカスを入力欄に置いたまま、機能を実行する。 確認: 実機の操作
- 2.14（V2）: IME の処理中は、機能を実行しない。 確認: 実機の操作
- 3.1（V2）: `Controller::reset`。 確認: 実機の操作、T-controller
- 3.2（V1）: `Controller` の次の検索モード。 確認: T-controller
- 3.3（V1）: `Controller` の次と前のインデックス。 確認: T-controller
- 3.4（V1）: 要素が 1 つのとき、変えない。 確認: T-controller
- 3.5（V1）: 実行モードの切り替え。 確認: T-controller
- 3.6（V1）: 実行モードで、切り替えを無視する。 確認: T-controller
- 3.7（V1）: ウィンドウを閉じる機能の、モードごとの動作。 確認: T-controller
- 3.9（V1）: `cycle_kind_filter`（既定 `F6`）。 確認: 「要件 3.9」の試験
- 2.16（V1）: `[keys.apps]` の、キーから外部アプリケーションの名前への対応（大文字小文字を区別しない）。 確認: T-config（`keybindings_modes_2_16_*`）
- 2.17（V1）: 文字入力だけのキーへの指定を、無効にして警告する。 確認: T-keymap
- 2.18（V1）: `execute` にキーがないとき、警告する。 確認: T-keymap
- 2.15（V2）: 押し続けの繰り返し。 確認: T-key_input（`keybindings_modes_2_15_*`）、実機の操作
- 4.1（V2）: 設定の再読み込み。 確認: 実機の操作
- 4.5（V2）: 再読み込みの要求のまとめ。 確認: 実機で、F5 の長押しと連打
- 4.2（V1）: 構文の誤りと大きさの超過で、現在の設定を維持する。 確認: T-reload
- 4.3（V1）: `plan_reload` が、定義の変わったインデックスだけを作り直す。 確認: T-reload
- 4.4（V2）: `HotkeyService::apply` が、差分を登録と解除する。 確認: 実機の操作、T-reload
- 5.1（V2）: `Effect::Quit`。 確認: 実機の操作
- 6.1（V1）: `read_hook_hotkeys` が複数のキーを受け付け、既定が空。 確認: T-config
- 6.2（V1）: 書式の誤り、修飾キーなしで、全体を空にして警告する。 確認: T-config
- 6.3（V1）: `keys` と重なるキーを、`hook_keys` に寄せて警告する。 確認: T-config
- 6.4（V2）: `HookService` は、キーがない間、フックを設置しない。 確認: 実機の操作
- 6.5（V2）: `HookService` が、専用のスレッドにフックを設置し、判定が成立したとき、ウィンドウへ通知を投稿する。 確認: 実機の操作
- 6.6（V2）: 判定が成立したキーの押下と離しを、フックが飲み込む。 確認: 実機で、`Win+A` の入力
- 6.7（V2）: マスク キーの入力。 確認: 実機で、`Win` を離したときのスタート メニュー
- 6.8（V1）: `HookMatcher` の判定。 確認: T-hook
- 6.9（V1）: `HookApi::install` の失敗の結果を、警告にする。 確認: T-hook
- 6.10（V2）: `HookService::apply` の差分。 確認: 実機の操作
- 6.11（V1）: `all_failed` に、フックの結果を含める。 確認: T-hook
- 6.12（V1）: `ModTracker` が、フックの入力から修飾キーを求め、OS の状態に足す。 確認: T-hook
- 6.13（V1）: `WinTapGuard` が、再送の検出と対処の判定を行い、設定 `win_tap_guard` を読む。 確認: T-hook、T-config
- 6.14（V1）: `ResendDetector`（`hookmatch.rs`）、`hook.rs` の `handle_key` と `judge_key`。 確認: T-hook（再送の形、時間窓の境界、拡張情報つき、修飾キー、周回）、実機（Furler の起動の後に Emacs を起動）


## Components and Interfaces

- `chord`（core）: キーの表記。 要件: 2.3。 依存: なし。 契約: Service
- `action`（core）: 機能の一覧。 要件: 2.2。 依存: なし。 契約: Service
- `keymap`（core）: 割り当てと検証。 要件: 2.1、2.4〜2.9、2.12。 依存: `chord`、`action`（P0）。 契約: Service
- `controller`（core）: 状態遷移。 要件: 3.1〜3.7、5.1。 依存: `search::ModeState`（P0）、`keymap`（P0）。 契約: State
- `reload`（core）: 再読み込みの計画。 要件: 4.2〜4.4。 依存: `index`（P0）。 契約: Service
- `config`（core）: 設定の読み取り。 要件: 1.1、1.4、2.8。 依存: `common::config_read`（P0）。 契約: Service
- `hotkey`（win）: 呼び出しキーの登録。 要件: 1.2、1.3、1.5、4.4。 依存: `windows-sys`（P0）。 契約: Service
- `hookmatch`（core）: フックの入力から、呼び出しキーの判定を求める。 要件: 6.8、6.11。 依存: `chord`（P0）。 契約: Service
- `hook`（win）: 低レベル キーボード フックの設置と解除。 要件: 6.4〜6.7、6.9、6.10。 依存: `windows-sys`（P0）、`hookmatch`（P0）。 契約: Service
- `key_input`（win）: キー入力の取り込み。 要件: 2.10、2.11、2.13、2.14。 依存: `windows-sys`（P0）、`KeyMap`（P0）。 契約: Service


### core

#### chord

```rust
pub struct Mods(u8);                                 // CTRL、ALT、SHIFT、WIN
pub enum Key { Vk(u8) /* 名前のないキーの仮想キーコード */, Letter(u8), Digit(u8), F(u8), Enter, Esc, Space, Tab, Backspace, Delete, Insert, Home, End, PageUp, PageDown, Up, Down, Left, Right, Plus, Minus, Comma, Period, Slash, Backslash, Semicolon, Quote, Backquote, LBracket, RBracket }
pub struct KeyChord { pub mods: Mods, pub key: Key }
pub enum ChordError { Empty, MissingKey, UnknownKey(String), DuplicateModifier(String), InvalidVk(String) }

pub fn parse_chord(s: &str) -> Result<KeyChord, ChordError>;
impl KeyChord { pub fn canonical(&self) -> String; pub fn is_printable_only(&self) -> bool; }
```

- 呼び出しキー（`[hotkey] keys`）は、`Ctrl`、`Alt`、`Win` のいずれかを含む組み合わせだけを受け付ける。 書式の誤り、修飾キーなし、空の配列は、全体を既定（`Win+Ctrl+I`）にして警告する（要件 1.4）
- 表記は、Emacs 風だけである。 呼び出しキー（`[hotkey]`）と、キー割り当て（`[keys.bindings]`、`[keys.apps]`）が、同じ解析器（`parse_chord`）を使う。 `Ctrl+A` のように `+` でつなぐ表記は、受け付けない（`UnknownKey`）
    - 修飾キー: 先頭に、`-` で区切った接頭辞を、0 個以上書く。 `C-`（Ctrl）、`S-`（Shift）、`A-`（Alt）、`W-`（Win）。 接頭辞は大文字だけで、順序は問わない。 同じ接頭辞の重複は `DuplicateModifier`。 例は `C-a`、`C-S-a`、`A-x`、`W-C-i`、`C--`（Ctrl と `-` のキー）、`C-S--`
    - 接頭辞の取り除き: 前後の空白を取り除いた文字列の先頭が `[CSAW]-` の間、接頭辞として取り除く。 残りがキー名である。 残りが空（`C-`、`C-S-A-`）は `MissingKey`（`C--` は、`C-` を取り除いた残りが `-` で、`Minus` のキー）。 小文字の接頭辞（`c-a`）と、未知の接頭辞（`M-x`、`s-a`）は、接頭辞でなく、全体が 1 つのキー名として扱われ、`UnknownKey` になる。 接頭辞とキー名の間の空白（`C- a`）は、キー名の一部となり、`UnknownKey` になる
    - キー名: 大文字小文字を区別しない（`C-A` は `C-a`。 Emacs と異なり、Shift は `S-` だけで指定する）。 英数字 1 文字、`F1`〜`F24`、`Enter`（`Return`、`RET`）、`Esc`（`Escape`）、`Space`（`SPC`）、`Tab`（`TAB`）、`Backspace`（`BS`）、`Delete`（`Del`、`DEL`）、`Insert`（`Ins`）、`Home`、`End`、`PageUp`（`PgUp`）、`PageDown`（`PgDn`）、`Up`、`Down`、`Left`、`Right`、`Plus`（`Equal`）、`Minus`、`Comma`、`Period`、`Slash`、`Backslash`、`Semicolon`、`Quote`、`Backquote`、`LBracket`、`RBracket`。 `=` と `+` と `Equal` と `Plus` は、同じ仮想キー（`VK_OEM_PLUS`）のため、すべて `Plus` と同じキーになる（重複の判定を、仮想キーで行うため）。 名前は `<` と `>` で囲んでもよい（`C-<f5>`）。 記号のキーは、文字そのもの（`\`、`/`、`;`、`,`、`.`、`'`、`` ` ``、`[`、`]`、`=`、`-`、`+`）でも書ける。 文字そのものの `-` と `+` は、`C--`、`C-+` のほか、`C-Minus`、`C-Plus`、`C-vk:0xBD`（`-`）、`C-vk:0xBB`（`+`）でも書ける。 利用者向けの文書（README）には、`-` を `C--` または `C-Minus` と書くことを、注意として書く。 Emacs の `DEL` は Backspace だが、Furler では `Del` と同じ Delete である（誤解を避けるため、文書に書く）
    - 仮想キーコード: キー名に `vk:0xE2` または `vk:226` を書く（`C-vk:0xE2`）。 値は 1〜254 で、修飾キー（0x10〜0x12、0x5B、0x5C、0xA0〜0xA5）、マウスのボタン（0x01〜0x06）、`VK_PROCESSKEY`（0xE5）は不正（`InvalidVk`）。 名前のあるキーのコードは、そのキーに正規化する（`vk:0x41` は `a`。 `vk:0xBB` は `Plus`）。 名前のないコードは `Key::Vk(n)`
- 正規の表記は、接頭辞を `C-`、`A-`、`S-`、`W-` の順に固定し、キー名は、英字を小文字にする（`C-A-S-W-k`。 `Key::Vk(n)` は `vk:0xNN`）。 同じキーの別の表記（接頭辞の順序、大文字小文字、`vk:`、記号の文字、`<>`）は、同じ `KeyChord` になる（重複の判定のため）
- `is_printable_only` は、`Ctrl`、`Alt`、`Win` を持たず、文字を入力するキー（英数字、`Space`、記号のキー、仮想キーコードが 0xBA〜0xC0、0xDB〜0xDF、0xE2 の `Key::Vk`）の組み合わせで真になる。 `Shift` だけの組み合わせを含む。 文字入力を妨げるため、画面内の割り当て（`block`、`passthrough` を含む）として不正である


#### action

```rust
pub enum Action {
    Execute, ToggleSelect, ClearSelection,
    MoveUp, MoveDown, MoveFirst, MoveLast, PageUp, PageDown,
    CaretLeft, CaretRight, CaretHome, CaretEnd,
    CloseWindow, NextIndex, PrevIndex, Index(u8 /*1..=9*/),
    NextSearchMode, CycleKindFilter, ToggleRunMode, StartArgsInput, StartExternalLauncher, CopyPath,
    RebuildIndex, SaveSnapshot, ClearHistory, ReloadConfig, Quit,
    External(String),
    Block,                      // 設定の `block`。 何も実行せず、キーを入力欄に渡さない
    Passthrough,               // 設定の `passthrough`。 `build_keymap` が、そのキーの既定の割り当てを外し、キーマップには残さない
}
```

設定の機能名は、`execute`、`toggle_select`、`clear_selection`、`move_up`、`move_down`、`move_first`、`move_last`、`page_up`、`page_down`、`caret_left`、`caret_right`、`caret_home`、`caret_end`、`close_window`、`next_index`、`prev_index`、`index_1`〜`index_9`、`next_search_mode`、`cycle_kind_filter`、`toggle_run_mode`、`start_args_input`、`start_external_launcher`、`copy_path`、`rebuild_index`、`save_snapshot`、`clear_history`、`reload_config`、`quit` である。 `[keys.bindings]` の値は、機能名のほかに、特別な値 `block`（割り当てを外し、キーを入力欄に渡さない。 `Action::Block`）と `passthrough`（既定の割り当てを外し、キーを入力欄に渡す。 `Action::Passthrough`）を受け付ける。 値 `none` は受け付けず、指定を無効にして警告する（`keys.none_removed`。 `block` または `passthrough` を案内する）。 外部アプリケーションは、`[keys.apps]` の表で、キーに、外部アプリケーションの名前（`[[launch.apps]]` の `name`）を指定する。 この表の右辺は、機能名や `block`、`passthrough` とは別の語彙で、`block` と `none` も名前として扱う


#### keymap

```toml
[hotkey]
keys = ["W-C-i"]                       # 呼び出しキー（Win+Ctrl+I）。 複数可。 修飾キーに C、A、W のいずれかが要る。 キーの表記は `[keys.bindings]` と同じ
hook_keys = []                        # フックで受け取る呼び出しキー（既定は空）。 "W-a"（Win+A）など、keys で登録できないキー。 同じ規則

[keys]
defaults = "basic"                    # 既定の割り当ての範囲。 "all"（既定）、"basic"、"none"。 この表の直下に書けるキーは、defaults、bindings、apps だけ

[keys.bindings]
"C-n" = "move_down"                   # キー = 機能名。 キーは TOML の引用符つきのキーで書く
"C-S-k" = "clear_history"             # Ctrl+Shift+K
"vk:0xE2" = "move_up"                 # 仮想キーコード（日本語配列の `\`（ろ）のキーなど）
"C-z" = "block"                       # 割り当てを外し、入力欄にも渡さない
"C-a" = "passthrough"                 # 既定の割り当て（caret_home）を外し、入力欄に渡す

[keys.apps]
"C-A-e" = "Editor"                    # キー = 外部アプリケーション（[[launch.apps]]）の名前（Ctrl+Alt+E）
```

```rust
pub enum DefaultSet { All, Basic, None }
pub struct KeyMap { /* KeyChord から Action への対応 */ }
pub fn default_chords(set: DefaultSet) -> Vec<(KeyChord, Action)>;
pub fn build_keymap(set: DefaultSet, user: Vec<(KeyChord, Action)>) -> KeyMap;   // 既定に、利用者の指定をキー単位で重ねる
pub fn default_keymap() -> KeyMap;                                                // build_keymap(All, [])
pub fn read_keys(doc: &ConfigDoc, externals: &[String], bag: &mut DiagBag) -> KeyMap;   // config.rs に置く
impl KeyMap {
    pub fn from_bindings(b: impl IntoIterator<Item = (KeyChord, Action)>) -> KeyMap;   // 同じキーは、後のものが上書きする
    pub fn lookup(&self, c: &KeyChord) -> Option<&Action>;
    pub fn chords_of(&self, a: &Action) -> Vec<KeyChord>;   // キーの順
}
```

既定の割り当て（要件 2.7、2.6）は、次のとおりである。

- `defaults = "basic"` の集合: 実行 `Enter`、ウィンドウを閉じる `Esc`、候補の移動 `Up`、`Down`、`PageUp`、`PageDown`、入力欄のカーソル `Left`、`Right`（8 つのキー。 `all` の割り当てのうち、移動、実行、閉じるに使う、修飾キーなしのもの）。 `defaults = "none"` は空。 `all` は、次のとおり
- 実行: `Enter`。 ウィンドウを閉じる: `Esc`。 引数入力モードの開始: `Tab`。 External Launcher モードの開始: `C-Tab`
- 候補の移動: 上は `Up`、`Ctrl+P`、下は `Down`、`Ctrl+N`、`PageUp`、`PageDown`、先頭は `Ctrl+Home`、末尾は `Ctrl+End`
- 入力欄のカーソル: 左は `Left`、`Ctrl+B`、右は `Right`、`Ctrl+F`、先頭は `Ctrl+A`、末尾は `Ctrl+E`
- 番号指定のインデックス: `Alt+1`〜`Alt+9`。 次のインデックスは `F3`、前のインデックスは `Shift+F3`
- 押し続けの繰り返し（要件 2.15）: `WM_KEYDOWN` の `lParam` のビット 30（直前も押されていた）を、`KeyInput::on_key_event` に渡す。 割り当てた機能が `Action::repeats_while_held`（移動とカーソルの操作だけ真）でなければ、`KeyOutcome::Ignored` を返し、実行せず、入力欄にも渡さない（直後の `WM_CHAR` は捨てる）。 理由: F5 の長押しで、1 回が重い再読み込み（走査スレッドの停止とサービスの再起動）が、キーリピートの数だけ溜まり、離した後も固まる（実機で判明: 2026-11-17）
- 再読み込みの要求のまとめ（要件 4.5）: `Effect::ReloadConfig` は、すぐに実行せず、`WM_APP_RELOAD` を投稿する（`effects::request_reload`）。 未処理の要求があれば（`App.reload_pending`）、投稿しない。 処理の開始時に、印を下ろしてから実行する。 処理の間に溜まった要求は、その後の 1 回になる。 連打でも、キーリピートの外の経路（通知領域のメニュー）でも同じ
- 次の検索モード: `F2`。 種類の絞り込みの切り替え: `F6`（要件 3.9）。 実行モードの切り替え: `F4`。 設定の再読み込み: `F5`（PoC-09 のモックで、利用者が評価した割り当て）
- 選択の切り替え: `Insert`。 選択の解除: `Ctrl+D`。 対象のフルパスの取得: `Ctrl+Shift+C`。 インデックスの再構築: `Ctrl+F5`。 スナップショットの保存: `Ctrl+S`。 履歴の消去: `Ctrl+Shift+Delete`。 終了: `Ctrl+Q`
- 外部アプリケーションは、既定の割り当てを持たない。 `Space`、`Home`、`End`、`Backspace`、`Delete`、`Ctrl+Left`、`Ctrl+Right`、`Ctrl+C`、`Ctrl+V`、`Ctrl+X`、`Ctrl+Z` は、割り当てず、入力欄の標準の編集に使う（`Ctrl+A` は、すべて選択でなく、先頭への移動になる。 選択は、`Shift` と方向キーで行う）

検証の規則は、次のとおりである。

1. `defaults` を読む（`get_enum`。 前後の空白を除き、大文字と小文字を区別しない）。 `all`、`basic`、`none` 以外の値は、文字列でない値も、`all` にして、共通の警告（`config.invalid_value`）にする
2. `[keys.bindings]` のエントリを、キーの表記（`parse_chord`）と値（機能名、`block`、`passthrough`）の組として読む。 表記が不正（`ChordError`）、`Win` を含む（画面内の割り当てに不可）、機能名が未知の組は、その組だけを捨てて警告する（`keys.chord_invalid`、`keys.action_unknown`）。 値が文字列でない組は、その組だけを捨てて、共通の警告（`config.invalid_value`）にする。 `[keys.bindings]` の中のキーは、文字コード順に読む。 `is_printable_only` が真のキーは、その組を捨てて警告する（`keys.printable_only`。 `block`、`passthrough` を含む）。 値 `block`、`passthrough` は、機能名の一覧（`builtin_actions`）に含めず、値の読み取りで特別に扱う。 値 `none` は、その組を捨てて警告する（`keys.none_removed`。 `block` または `passthrough` を使うことを案内する。 既定の割り当ては残る）。 `[keys]` 直下の `defaults`、`bindings`、`apps` 以外のキーは、割り当てとして読まない（未知のキーとして警告する）。 旧書式の機能名（`move_down = [...]`）を `[keys.bindings]` に書いた場合は、表記として不正なため、同じ警告になる（互換の専用の処理は持たない）
3. 同じ `KeyChord` になる組が 2 つ以上ある場合（表記の違いだけの重複）、値が同じなら 1 つにまとめる（警告しない）。 値が異なるなら、そのキーの組をすべて捨てて警告する（`keys.duplicate`）。 既定の割り当ては、そのキーに残る。 割り当て全体は戻さない。 理由: `"C-z" = "block"` と `"C-Z" = "block"` の両方を捨てると、遮断したいキーが入力欄に渡り、意図と逆になるため
4. 実効の割り当ては、`default_chords(defaults)` に、残った利用者の組を、キー単位で重ねて作る（同じキーは、利用者の組が上書きする。 上書きされた機能は、そのキーを失う）。 `passthrough` は、`build_keymap` で、そのキーの、それまでの割り当て（既定を含む）を外し、キーマップに残さない。 外部アプリケーションは、`[keys.apps]` の組を同様に読み、名前を、定義済みの外部アプリケーションの名前と、完全一致を優先して、大文字小文字を区別せずに対応させる。 対応しない名前の組は、捨てて警告する（`keys.action_unknown`）
5. 実行（`execute`）にキーが 1 つもない場合は、警告する（`keys.no_execute`）。 割り当ては、そのまま使う
6. 警告は、キーの表記と、機能名（設定ファイル由来の文字列だけ）を示す
7. 利用者が、既定のキーを残したまま、同じ機能に別のキーを足せる。 機能の既定のキーを、置き換える指定は、`defaults` を選ぶか、既定のキーを `block` または `passthrough` で外して行う


#### controller

```rust
pub enum UiMode { Normal, Run, Args, ExternalLauncher }
pub enum Effect {
    ToggleWindow, HideWindow, Research,                          // 検索のやり直し（モードまたはインデックスの変更後）
    ExecuteSelection, ExecuteRun, ExecuteArgs, EnterArgsMode, LeaveArgsMode,
    EnterMethodChoice, ConfirmMethodChoice, CancelMethodChoice, ExecuteMethodChoice,   // External Launcher（要件 3.10）
    ToggleSelect, ClearSelection,
    Move(MoveKind), Caret(CaretKind),
    CopyPath, RebuildIndex(usize), SaveSnapshot, RequestClearHistory, ReloadConfig, Quit,
    RunExternal(String),
    SwitchedSearchMode(Mode), SwitchedKindFilter(KindFilter), SwitchedIndex(usize), EnteredRunMode, LeftRunMode,   // 表示の更新用
}
pub struct Controller { /* UiMode、ModeState、現在のインデックス、有効なインデックスの数 */ }
impl Controller {
    pub fn new(modes: ModeState, index_count: usize, default_index: usize) -> Controller;
    pub fn reset(&mut self);                                          // ウィンドウの表示のたびに呼ぶ
    pub fn dispatch(&mut self, a: &Action, ctx: &Ctx) -> Vec<Effect>;
    pub fn mode(&self) -> UiMode; pub fn index(&self) -> usize; pub fn search_mode(&self) -> Mode;
}
pub struct Ctx { pub single_runnable_selected: bool, pub args_method_count: usize }            // 引数入力の開始の可否（`ArgsPolicy::methods_of` が空でないこと）。 args_method_count: External Launcher の対象（引数入力モードでは args_target、それ以外では引数を渡せる 1 件）の方法の数
```

遷移の表（現在のモード × 機能 → 効果）は、次のとおりである。 表にない組み合わせは、効果なし（無視）である。

- `Normal` × `ToggleRunMode`: `Run` に遷移し、`EnteredRunMode`、`Research`
- `Run` × `ToggleRunMode`: `Normal` に遷移し、`LeftRunMode`、`Research`
- `Normal` × `NextSearchMode`: モードが 2 つ以上なら、次のモード（末尾の次は先頭）に切り替え、`SwitchedSearchMode`、`Research`。 1 つなら、効果なし（要件 3.2、3.4）
- `Normal` × `NextIndex`、`PrevIndex`、`Index(n)`: 有効なインデックスが 2 つ以上のとき、順に（端の次は反対の端）、または `n` 番目に切り替え（`n` が範囲外なら無視）、`SwitchedIndex`、`Research`。 1 つなら、効果なし（要件 3.3、3.4）
- `Normal` × `CycleKindFilter`: `kind_filter` を、`All`、`Files`、`Folders` の順に切り替え、`SwitchedKindFilter`、`Research`（要件 3.9）。 `Run`、`Args`、`ExternalLauncher` では、効果なし
- `Run` × `NextSearchMode`、`NextIndex`、`PrevIndex`、`Index(n)`、`StartArgsInput`: 効果なし（要件 3.6）
- `Normal`、`Args` × `StartExternalLauncher`: `ctx.args_method_count >= 1` なら `ExternalLauncher` に遷移し（入った元を `launcher_from_args` に持つ）、`EnterMethodChoice`。 それ以外は効果なし（要件 3.10、3.11）
- `ExternalLauncher` × `Move`: `Move` を返す（`ui` が、方法の一覧を動かす）。 `Execute`: `Args` から入った場合は `Args` に遷移して `ConfirmMethodChoice`、`Normal` から入った場合は `Normal` に遷移して `ExecuteMethodChoice`。 `CloseWindow`、`StartExternalLauncher`: 入ったモードに遷移し、`CancelMethodChoice`。 `StartArgsInput`: `Args` から入った場合は、`Args` に遷移して `ConfirmMethodChoice`。 `Normal` から入った場合は、`Args` に遷移し、`args_keeps_launcher_list` を立て、`EnterArgsMode`（方法の一覧は、捨てない）。 `Caret`: `Caret`。 そのほか（`ToggleSelect`、`NextSearchMode` など）は、効果なし
- `Args`（`args_keeps_launcher_list` が立っていないもの）: `Move` は `Move`、`Execute` は `ExecuteArgs`、`StartArgsInput` は `ctx.single_runnable_selected` が真なら `EnterArgsMode`（モードは `Args` のまま。 対象と入力の扱いは `ui`。 要件 3.8）で、偽なら効果なし。 `CloseWindow` は `Normal` に遷移して `LeaveArgsMode`
- `Args`（`args_keeps_launcher_list` が立っているもの）: `Move` は `Move`、`Execute` は `ExecuteArgs`、`StartArgsInput` は効果なし、`CloseWindow` と `StartExternalLauncher` は、`Normal` に遷移して `LeaveArgsMode`（フラグを下ろす）。 `reset` でも、フラグを下ろす
- `Run` × `StartExternalLauncher`: 効果なし（要件 3.11）
- `Normal` × `StartArgsInput`: `ctx.single_runnable_selected` が真なら `Args` に遷移し、`EnterArgsMode`。 偽なら、`EnterArgsMode` を出さず、`ui` が、引数を渡せないことを示す（要件 `actions/6.4`。 `Controller` は、可否を `Ctx` で受け取るだけである）
- `Normal` × `CloseWindow`: `HideWindow`。 `Run` × `CloseWindow`: `Normal` に遷移し、`LeftRunMode`、`Research`。 `Args` × `CloseWindow`: `Normal` に遷移し、`LeaveArgsMode`（要件 3.7、`actions/6.5`）
- `Normal` × `Execute`: `ExecuteSelection`。 `Run` × `Execute`: `ExecuteRun`。 `Args` × `Execute`: `ExecuteArgs`（実行の後の遷移は、`ui` の「実行後のウィンドウの動作」に従う。 `ui` が `reset` を呼ぶ）
- `ToggleSelect`、`ClearSelection`、`Move`、`Caret`、`CopyPath`、`RunExternal`: `Normal` で、対応する効果を返す。 `Run` では、`Caret` だけを返す（実行モードは、候補を持たない）。 `Args` では、`Caret` と `Move` を返し、`ToggleSelect`、`ClearSelection`、`CopyPath`、`RunExternal` は効果なしである（要件 3.8）
- `RebuildIndex`、`SaveSnapshot`、`RequestClearHistory`、`ReloadConfig`、`Quit`: すべてのモードで、対応する効果を返す。 `ToggleWindow` は、呼び出しキーの `WM_HOTKEY` が、`Controller` を経由せず、直接 `ui` に渡す（要件 1.3）
- `reset` は、`Normal`、検索モードの配列の先頭、既定のインデックスに戻す（要件 3.1）。 `ModeState` は、`search` の型を使う


#### reload

```rust
pub struct ReloadPlan { pub rebuild: Vec<String>, pub keep: Vec<String>, pub drop: Vec<String>, pub add_hotkeys: Vec<KeyChord>, pub remove_hotkeys: Vec<KeyChord> }
pub enum ReloadDecision { Apply(ReloadPlan), Keep { reason: ReloadKeep } }
pub enum ReloadKeep { Syntax, TooLarge, NotUtf8, Unreadable }
pub fn plan_reload(load: &ConfigLoad, old: &AppliedState, new: &IndexConfigSet, new_hotkeys: &[KeyChord]) -> ReloadDecision;
pub struct AppliedState { pub indexes: Vec<(String, u64 /*fingerprint*/)>, pub hotkeys: Vec<KeyChord> }
```

- 手順: バイナリが、設定ファイルを `load` する。 結果が `Defaulted` で、原因が構文の誤り、大きさの超過、UTF-8 でない、読めない場合は、`Keep` を返し、現在の設定をすべて維持して、警告する（要件 4.2）。 設定ファイルがない（`Missing`）場合は、内蔵の既定値を、新しい設定として扱う（起動時と同じ。 既定の設定ファイルは、再読み込みでは作成しない）
- `Apply` のとき、バイナリは、各仕様の読み取りを呼び、新しい設定を作り、`plan_reload` の結果で、反映する。 インデックスは、名前と指紋（`index` の `fingerprint`）が同じなら `keep`（データとスナップショットを維持）、違う、または新しいなら `rebuild`（`index/6.4` により、スナップショットを使わず作り直す）、なくなったなら `drop`（`cleanup_orphans` で、スナップショットを削除する）。 呼び出しキーは、古いものと新しいものの差分で、解除と登録を行う（要件 4.4）
- `keep` のインデックスは、メモリのデータを引き継ぐ（`Services::restart`）。 サービス（検索のワーカー、監視と走査）を止め、新しい `IndexSet` を作り、`IndexSet::adopt` で、名前が同じインデックスのデータを移す（件数の計数と、未保存の変更の印も移す）。 引き継いだインデックスは、スナップショットの保存と復元、差分走査をしない（`StartMode::Keep`）。 `rebuild` のインデックスは、従来どおり、スナップショットの復元を試み、できなければ作成する。 理由: 変更のないインデックス（数十万件）の、保存、復元、差分走査が、再読み込みのたびに起きるのを避けるため。 引き継ぎの条件と制約は、次のとおりである
    - 前の走査が動いていた（`ScanActivity` が `Idle` でない）場合、または、前の監視に、自動反映が止まっている対象（再試行の待ち、対象の消失、停止、開始の失敗。 `WatchRuntime::is_degraded`）があった場合は、データが不完全な可能性がある（中断した作成は、置き換えに使わない）。 その場合は、引き継いでも、差分走査をする（`StartMode::Diff`）
    - 前の監視を止めてから、新しい監視を始めるまでの間（最大 2 秒の停止の待ちと、変わったインデックスの復元）の変更は、引き継いだインデックスに入らない。 この間は、新しい監視の開始を早めるため、孤立したデータの削除（`cleanup_orphans`）を、監視の開始の後に行う。 残る空白は、制限とする（要件 4.3 は、引き継いだインデックスの差分走査をしないことを求めるため）
    - 合計の上限（100 万件）を超えて引き継げない場合は、引き継がずに、復元か作成にする
    - 監視を止めてから、始め直すまでの間（数十ミリ秒）の変更は、拾えない。 次の差分走査、または再構築（`rebuild_index`）で、反映される
- 反映の順序: キー割り当て、検索の設定、履歴の設定、外部アプリケーション、`ui` の設定、呼び出しキー、インデックス。 どの段階も、失敗しても、他の段階を止めない（失敗した項目は、`Diag` で警告し、内蔵の既定値または以前の値を使う）


#### hookmatch

```rust
pub struct HookKey { pub vk: u32, pub mods: Mods }
pub struct KeyEvent { pub vk: u32, pub down: bool, pub injected: bool }
pub struct HookDecision { pub swallow: bool, pub fire: Option<usize>, pub mask: bool }
pub struct HookMatcher { /* 指定のキー、飲み込み中の vk */ }
impl HookMatcher { pub fn new(keys: &[HookKey]) -> Self; pub fn set_keys(&mut self, keys: &[HookKey]); pub fn watches(&self, vk: u32) -> bool; pub fn on_event(&mut self, ev: KeyEvent, mods: Mods) -> HookDecision; }
```

- 純粋な関数と状態だけで作る（OS を呼ばない）。 仮想キー コードは、呼び出し側（`furler-win`）が、`vk_of` で求めて `HookKey` にする。 修飾キーの状態 `mods` は、呼び出し側が、`GetAsyncKeyState`（Ctrl、Alt、Shift、左右の Win）と、`ModTracker`（要件 6.12）の和集合から求めて渡す。 左右は区別しない。 `watches` は、呼び出しキーの仮想キーか、飲み込み中のキーのときだけ真で、呼び出し側は、真のときだけ `mods` を求める（キー入力のたびに OS へ問い合わせない）
- 修飾キーの記録（要件 6.12）: `furler-win` のフックの手続きは、1 つの入力の判定の後に、`ModTracker::on_input` で、記録を更新する。 修飾キー（Shift、Ctrl、Alt、Win。 左右を含む）の押下と離しは、覚える（注入された入力も数える）。 修飾キーでない、実際の入力（注入でない）の押下は、呼び出しキーとして成立しなかった場合に限り、記録を捨てる（`on_input` の `fired`。 成立した押下で捨てると、Win を押したまま `A` を続けて押したとき、2 回目の判定に Win がなく、`A` が Emacs へ渡り、Emacs が Win+A を注入して、Windows のコントロール センターが開く。 実機のログ E1 で確認）。 判定は、その入力より前の記録で行い、`HookMatcher::complete` が、OS の状態に、記録のうち、呼び出しキーが必要とする修飾キーだけを足す（足して、呼び出しキーと一致する場合に限る）。 記録は、押下の時刻（`KBDLLHOOKSTRUCT::time`）から 3 秒で、期限切れになる。 呼び出しキーが成立した押下では、記録の時刻を、その押下の時刻に更新する（Win を押したまま、間をあけて `A` を続けて押す操作で、Win の押下から 3 秒を過ぎても成立させる。 実機のログ E5_2 で、3 秒を過ぎた 4 回目の `A` が不成立になり、Emacs が Win+A を注入して、コントロール センターが開いた）。 欠点: 離しを取り逃がした後の `A` が、3 秒以内の間隔で続くと、成立し続ける。 修飾キーでない、成立しない実際の押下で、記録を捨てる 設置と解除のとき、記録を捨てる。 理由: Emacs のキーボード フックが、Win の押下を飲み込み、`GetAsyncKeyState` が Win を返さないため、1 回目の `A` が成立しなかった（診断ログ `hook_trace.log`、2026-11-24。 Win から `A` までは 0.2〜1.3 秒）。 欠点と対策: 離しを取り逃がす（画面のロック、昇格したウィンドウへの移動）と、記録が残る。 その間の `A` だけの押下で、成立し得るため、期限を 3 秒にし、次の実際のキーで捨てる。 残った Shift などが、`Win+A` の完全一致を妨げないよう、必要な分だけ補う。 当初は、期限を 10 秒、全修飾キーを足す設計にしたが、他の入力への影響の懸念を受け、見直した（2026-11-24）
- Win の単独押しの再送への対処（要件 6.13）: Emacs は、前面のとき、Win の押下を飲み込み（`w32fns.c` の `funhook`）、Win を押して離すまでの間に、他のキーが Emacs へ届かないと、離した直後に、Win の押下と離しを `SendInput` で再送する（`w32-pass-lwindow-to-system` が既定の `t` のとき。 スタート メニューを開くため）。 Furler が呼び出しキーを飲み込むと、Emacs へキーが届かず、この再送が起きる（実機のログ E4、E5。 再送は、実際の Win の離しと同じミリ秒に届いた）。 `WinTapGuard`（core。 OS を呼ばない状態機械）は、Win を押している間に呼び出しキーが成立したとき、実際の Win の離しから `win_tap_window_ms`（既定 200 ミリ秒。 10〜2000。 `WinTapGuard::configure` で設定する）以内に届く、注入された Win の押下を、再送とみなす。 `swallow` は、その押下と、対応する離しを、フックの手続きの戻り値で飲み込む（Furler のフックは、Emacs のフックより先に呼ばれるため、システムに届かない）。 `mask` は、その押下のときに、マスク キーを注入する。 `mask` は、注入の順序が、再送の離しの前になる保証がない（AutoHotkey のマスクは、再送の離しの 3 ミリ秒後で、間に合わなかった）ため、実験的とする。 既定は `off`。 理由: 他のプログラムが注入した Win を、誤って飲み込む可能性があるため、利用者が選ぶ設定にした。 却下した案: 常に有効にする（Emacs 以外の注入を飲み込む危険がある）。 Emacs の設定 `w32-pass-lwindow-to-system` を `nil` にする方法が、Furler の外で、最も影響が少ない（README に書く）。 設定は、起動時と、再読み込みで、適用する
- 他のフックが注入し直した呼び出しキー（要件 6.14）: Windows は、後に設置したフックを先に呼ぶ。 Emacs が Furler より後に起動すると、Emacs のフックが先に呼ばれ、実際の Win の押下を飲み込み、キーが届くと、Win とそのキーを注入し直して、元のキーを飲み込む。 Furler には、注入された Win の押下と、注入されたキーだけが届き、注入された入力は判定しない規則（`HookMatcher::on_event`。 Furler のマスク キーに反応しないため）で、成立しない（実機のログ。 2026-12-11。 注入は、Win の押下の 1 ミリ秒後にキー、拡張情報は 0）。 `ResendDetector`（core。 OS を呼ばない状態機械）が、拡張情報が 0 の、注入された Win の押下から 50 ミリ秒以内に届く、拡張情報が 0 の、注入された修飾キー以外の押下を、再送とみなし、対応する注入された離しも、再送とみなす。 フックの手続きは、再送とみなした入力を、`injected = false` として `HookMatcher` に渡す（修飾キーの記録 `ModTracker` と、`WinTapGuard` には、実際の `injected` を渡す）。 拡張情報に値を持つ注入（AutoHotkey は、固定の値を付ける）は、再送とみなさず、利用者の意図した入力かを区別できないため、判定しない。 Furler 自身のマスク キー（`vkE8`。 呼び出しキーに指定されない限り、照合の対象でない）は、判定の結果に影響しない。 回避の設定はない。 起動の順序によらず動くため。 Emacs 以外の再送は、実機で、問題がないことを確認した（利用者。 2026-12-11）。 Windows 10 は、対象外
- AutoHotkey の実装との比較（2026-11-24。 v1.1 のソース `hook.cpp`、`keyboard_mouse.cpp`、`globaldata.cpp` で確認）: AutoHotkey のフックも、修飾キーを、受け取った入力ごとに自前で記録する（`g_modifiersLR_logical`。 `UpdateKeybdState`）。 判定の直前に、OS の状態（`GetAsyncKeyState`）と照合し、フックが押下中とし、OS が離しとしたキーを、記録から落とす（`GetModifierLRState(true)`）。 ただし、直近に押した修飾キーは、20 ミリ秒、落とさない（OS の状態の更新が、フックの呼び出しに遅れるため）。 照合は、ユーザー インターフェイス特権の分離（UIPI）で、離しを取り逃がした場合の残留を直すためである。 採用しなかった点: この照合は、他のフックが Win の押下を飲み込む場合（Emacs）に、記録の Win を落とし、要件 6.12 の目的に反するため、採用しない。 代わりに、期限（3 秒）と、実際の入力の押下で捨てる規則を使う。 採用した点: フックのスレッドの優先度を、最高にする（`THREAD_PRIORITY_TIME_CRITICAL`。 AutoHotkey の `AddRemoveHooks`）。 フックの手続きの遅れによる、OS の時間切れを避けるため。 マスク キーは、AutoHotkey の既定が Ctrl で、文書が推奨する変更先が `vkE8`（Furler が使う値）である。 AutoHotkey は、Win の離しのときに、マスクを送る（`sDisguiseNextMenu`）。 Furler は、呼び出しキーの成立のときに、送る。 Emacs の前面での違いは、実機で確認する
- 押下（`down`）で、`vk` が指定のキーと同じで、`mods` が指定の修飾キーと完全に一致するとき、`fire` に指定の番号を返し、`swallow` を真にし、飲み込み中の `vk` を記録する。 `mask` は、`mods` に Win を含むときだけ真（スタート メニューを開かせないため。 要件 6.7）。 `Win+A` は、`Win+Shift+A` では成立しない（要件 6.8）
- 飲み込み中の `vk` の繰り返しの押下は、`swallow` だけを真にし、`fire` を返さない（`MOD_NOREPEAT` と同じ）。 離しは、`swallow` を真にして、記録を消す。 飲み込んだ押下に対応しない離しは、渡す
- `injected` が真の入力（マスク キーなど、Furler が注入したもの）は、判定せず、渡す
- 指定のキーでない入力は、`swallow` を偽にする。 修飾キーの単独の押下と離しも、渡す
- 修飾キーが違う押下は、渡し、同じ仮想キーの飲み込み中の記録があれば捨てる（離しを取りこぼして残った記録が、後の入力を飲み込まないため。 取りこぼした後の、次の呼び出しキーの押下は、繰り返しとみなされ、成立しない。 その離しで、記録が消える）
- `set_keys` は、キーの表を替え、飲み込み中の記録を捨てる


### win

#### hotkey

```rust
pub struct HotkeyResult { pub chord: KeyChord, pub status: HotkeyStatus }
pub enum HotkeyStatus { Registered, Failed(u32) }
pub trait HotkeyApi { fn register(&mut self, id: i32, modifiers: u32, vk: u32) -> Result<(), u32>; fn unregister(&mut self, id: i32); }   // Windows は WinHotkeyApi（hwnd を持つ）
pub struct HotkeyService<A: HotkeyApi> { /* 登録済みの KeyChord と ID */ }
impl<A: HotkeyApi> HotkeyService<A> { pub fn apply(&mut self, desired: &[KeyChord]) -> Vec<HotkeyResult>; pub fn owns(&self, id: i32) -> bool; }
```

- `apply` は、現在の登録との差分を求める。 不要なものを `UnregisterHotKey` し、新しいものを `RegisterHotKey(hwnd, id, mods | MOD_NOREPEAT, vk)` で登録する。 共通のものは、登録のままにする。 結果は、キーごとに返す
- 登録の結果が、すべて `Failed` のとき（登録できた呼び出しキーが 1 つもない）、バイナリは、警告を表示し、ウィンドウを表示して、呼び出しキーの設定を変更するよう示す（要件 1.5）。 一部だけ失敗した場合は、警告だけで、ウィンドウは表示しない（登録できたキーで、呼び出せるため）
- `Win+Ctrl+I` は、PoC で登録できた。 `Win+Space`（エラー 1409）と `Alt+Space`（通知が届かない）は使えなかった。 別の PC での登録は、V2 で確認する


#### hook

```rust
pub trait HookApi { fn install(&mut self, keys: &[HookKey]) -> Result<(), u32>; fn uninstall(&mut self); }   // Windows は WinHookApi（専用のスレッドと、通知を投稿するウィンドウ）。 設置済みの install は、キーの表だけを替える
pub struct HookService<A: HookApi> { /* 設置済みの KeyChord */ }
impl<A: HookApi> HookService<A> { pub fn apply(&mut self, desired: &[KeyChord]) -> HookResult; pub fn reset(&mut self); }
pub enum HookResult { NotNeeded, Installed, Failed(u32) }
pub fn no_call_key(results: &[HotkeyResult], hook: HookResult) -> bool;
```

- 専用のスレッドで、メッセージ ループを回し、フックを設置する。 理由: 低レベル フックの手続きは、設置したスレッドで実行され、`LowLevelHooksTimeout`（Windows 10 1709 以降は最大 1,000 ミリ秒）を超えると、システムが、通知なしにフックを外す。 画面のスレッドが止まっても、システム全体のキー入力を遅らせないため
- フックの手続きは、`HookMatcher::on_event` の呼び出し、必要なら `SendInput`（マスク キー。 `VK_E8` の押下と離し。 `dwExtraInfo` に Furler の印を付け、`injected` で無視する）、`PostMessageW`（画面のウィンドウへ。 `WM_APP` の番号。 `wparam` に指定の番号）だけを行う。 画面の状態（`App`）に触れない。 キーの内容を、記録も保持もしない
- 画面のウィンドウは、通知（`WM_APP + 8`。 `wparam` は、受け取るキーの番号）を受け取ると、`WM_HOTKEY` と同じ処理（要件 1.3）を行う
- `apply` は、`desired` が空なら、フックを解除し（`NotNeeded`）、空でないなら、設置済みのキーと差があるときだけ、キーの表をスレッドに渡す（差がなければ、何もしない）。 設置に失敗したとき（`SetWindowsHookExW` が 0）、`Failed(OS のエラー番号)` を返し、バイナリが警告（`hotkey.hook_failed`）にする
- `no_call_key(results, hook)` が、要件 1.5 の表示の要否を求める。 `keys` の結果が空でなく、またはフックが必要（`NotNeeded` でない）で、`keys` の登録が 1 つもなく、フックも `Installed` でないとき、真。 `HookResult::Installed` は、登録できた呼び出しキーとして数える（要件 6.11）。 `Win+A` だけを指定してフックの設置に失敗したとき（`keys` が空）も、真になり、ウィンドウを表示して設定の変更を促す
- 真の間、バイナリは、入力欄の近くの 1 行に `No call key is available. Change [hotkey] keys in the settings file.`（`NO_CALL_KEY_HINT`）を示す。 状態の行の警告は 1 文目だけを示すため、設定の変更の案内を、別の行にする。 実行の表示と検索語のエラーがあるときは、そちらを優先する。 値は、起動と、設定の再読み込みの結果で更新する
- 再読み込みの反映の順序は、呼び出しキーの直後に、フック（要件 6.10）。 `reset` で解除してから `apply` する（システムが時間切れでフックを外した場合に備える）
- 管理者として実行しているウィンドウが前面のとき、フックは呼ばれない場合がある（UIPI）。 その間、フックで受け取る呼び出しキーは、働かない。 利用者向けの文書に書く（Furler を管理者として実行すれば、働く）


#### key_input

- 仮想キーコードの表（`vk_of`、`keys_of_vk`）は、`parse_chord` が `vk:` の正規化に使うため、`furler-core` の `chord.rs`（`Key::vk_code`、`Key::from_vk`）に置く。 `furler-core` は `furler-win` に依存しないため、`furler-win` が、これを呼び出す。 値は Microsoft の「Virtual-Key Codes」の表による。 表と状態機械（`KeyInput`）は OS に依存せず、Linux で試験する。 `Key::Vk(n)` の `vk_of` は `n`。 `keys_of_vk` は、名前のないコードに `Key::Vk(vk)` を返す（修飾キー、マウスのボタン、`VK_PROCESSKEY` を除く）。 押下のキーは、`Key::from_vk` で 1 つの `KeyChord` にする（`Plus` と `Equal` は、同じキー）。 `GetKeyState` の呼び出し（`current_mods`）だけが Windows 専用である。 入力欄のサブクラスの登録は、`ui` の結線で行う
- 入力欄のサブクラスの `WM_KEYDOWN`、`WM_SYSKEYDOWN` で、`wParam` の仮想キーコードと、`GetKeyState` の修飾キーの状態から、`KeyChord` を作る。 `wParam` が `VK_PROCESSKEY`（0xE5）のとき、または `ui` が変換中を示すとき、何もせず、IME に任せる（要件 2.14）
- `KeyMap::lookup` が `Action::Block` に当たったら、何も実行せず、そのキーを処理済みにする（`KeyOutcome::Ignored` と同じ。 続く `WM_CHAR` も捨てる）。 入力欄の標準の編集のキー（`Ctrl+Z` など）も、入力欄に渡らない。 IME の変換中は、遮断しない（要件 2.14）。 `KeyMap::lookup` に当たったそれ以外の `Action` は、`Controller::dispatch` に渡し、そのキーを処理済みとして、`WM_KEYDOWN` の結果を `0` にする。 続く `WM_CHAR`（Ctrl との組み合わせの制御文字 0x01〜0x1A、Enter の 0x0D、Esc の 0x1B、Tab の 0x09）と `WM_SYSCHAR` を、1 回だけ捨てる。 当たらなかったキーは、入力欄の標準の処理（`DefSubclassProc`）に渡す（要件 2.11）
- フォーカスは、入力欄に置いたままである。 一覧は、フォーカスを受け取らず、選択の移動と描画は、`ui` が、効果（`Move`）で行う（要件 2.13）
- `Caret` の効果の実行（`EM_GETSEL`、`EM_SETSEL`）は、`ui` が行う（PoC-09 の `move_edit_caret` と同じ方式）


## 要件 3.9: 種類の絞り込みの切り替え

- 機能の名前: `cycle_kind_filter`（`Action::CycleKindFilter`）。 既定のキーは `F6`（既定の割り当てで未使用）
- 状態: モードの状態に `kind_filter: KindFilter`（`search` の要件 6）を加える。 ウィンドウを表示するたびに `All` にする（3.1 と同じ初期化）
- 遷移: `All` → `Files` → `Folders` → `All`。 実行モードの間は、何も変えない（3.6 と同じ）。 引数入力モードの間も、何も変えない（引数入力の対象を変えないため）
- 切り替えた後は、検索の要求を出し直す（`search` の要件 6.3）
- 試験（V1）: 切り替えの順、実行モードと引数入力モードでの無視、表示のたびの初期化、既定のキーの割り当て


## Data Models

本仕様は、永続するデータを持たない。 状態は、`Controller`（モード、検索モードの位置、インデックスの位置）、`KeyMap`、`HotkeyService` の登録の表である。


## Error Handling

### Error Strategy

- 設定の誤り: 割り当て 1 件（表記、機能名、値、重複）は、その 1 件だけを捨て、`defaults` は不正な値を `all` に、呼び出しキーは全体（書式）を既定に戻して、警告する。 異常終了しない
- 呼び出しキーの登録の失敗: 警告し、すべて失敗した場合は、ウィンドウを表示して、設定の変更を促す。 Furler は、動作を続ける（通知領域のアイコンなど、別の手段は、`ui`）
- 再読み込みの失敗: 現在の設定を維持し、警告する。 部分的な反映をしない（`Keep`）
- 不正な状態の操作: 範囲外のインデックスの番号、効果のない機能は、無視する


### Error Categories and Responses

- 利用者への警告: `hotkey.hook_invalid`（`hook_keys` の書式。 全体を空にする）、`hotkey.hook_duplicate`（`keys` と `hook_keys` の重なり）、`keys.chord_invalid`、`keys.action_unknown`、`keys.duplicate`、`keys.printable_only`、`keys.none_removed`、`keys.no_execute`、`hotkey.invalid`、`hotkey.register_failed`（`Detail::Key`、`Detail::OsError`）、`reload.kept`（`Detail::Key` に原因の種類）。 設定ファイル由来の文字列（キーの表記、機能名）だけを `SafeText` で示す
- 再試行: 呼び出しキーの登録は、再試行しない。 利用者が設定を直して、再読み込みする
- フックの設置の失敗: `hotkey.hook_failed`（`Detail::Key` に `hook_keys (error N)`）。 `keys` の呼び出しキーは使える。 システムが、時間切れでフックを外した場合は、検出できない。 利用者が、再読み込み（`reset` と `apply` が、設置を作り直す）で復旧する。 実機で頻度を観察する


## Testing Strategy

試験の関数名かコメントに、要件の ID（例: `keybindings-modes/2.9`）を含める。


### Unit Tests（V1）

- T-chord（2.3）: PoC-05 の 56 事例を、Emacs 風の表記に書き換えて移す。 `Plus` と `Minus`、`C--`、`C-+`、`C-S--`、接頭辞の順序の違いが同じ `KeyChord` になること、正規の表記への往復、`is_printable_only`。 `RET`、`SPC`、`TAB`、`DEL`、`<f5>`、記号の文字（`C-\\`、`C-;`）、`vk:` の正常（10 進、16 進、名前のあるキーへの正規化、`vk:0xBB`）。 **誤った指定は、エラーを返す**。 `Empty`: 空、空白だけ。 `MissingKey`: `C-`、`S-`、`A-`、`W-`、`C-S-`、`C-S-A-`、`C-S-A-W-`。 `DuplicateModifier`: `C-C-a`、`C-S-C-a`、`S-S-`（残りが空でも、重複を先に検出する）。 `UnknownKey`: `c-a`、`s-S-a`、`M-x`、`s-a`、`Ctrl+A`（`+` 形式）、`C-Ctrl`、`C-aa`、`C-foo`、`C-F0`、`C-F25`、`C-<f5`（閉じていない `<`）、`C-<>`、`C---`、`C- a`、`a-`、`C-S-A-x-`。 `InvalidVk`: `vk:`、`vk:0x`、`vk:0`、`vk:255`、`vk:256`、`vk:-1`、`vk:abc`、`vk:0x10`（修飾キー）、`vk:0x5B`、`vk:0xE5`（`VK_PROCESSKEY`）、`vk:0x01`（マウス）。 `[keys.bindings]` に誤った表記があるとき、その 1 件だけが警告になり、ほかの指定は有効なままであること（T-keymap）。 呼び出しキー（`[hotkey]`）に誤った表記があるとき、全体が既定になること（T-config）
- T-action（2.2）: 設定の機能名と `Action` の往復、一覧の網羅（要件 2.2 の列挙との照合）、`index_0` と `index_10` が未知であること
- T-keymap（2.1、2.4〜2.9、2.12、2.17、2.18）: `all` の割り当てが、すべての機能に 1 つ以上あり、衝突しないこと（`Action::External` を除く）。 `basic` が 8 つのキーだけであること、`defaults = "none"` が空であること。 複数のキー、`block`（`Action::Block` の対応）、`passthrough`（既定の割り当てを外し、キーマップに何も残さないこと）、`none` の拒否（`keys.none_removed`。 既定の割り当てが残ること）、利用者の指定が既定を上書きすること（上書きされた機能がキーを失う）、不正な表記（その組だけ捨てる）、未知の機能名、不正な値、`Win` を含む、`is_printable_only`（`block`、`passthrough` を含む）、表記の違いの重複（`C-n` と `C-N`、`C-=` と `C-+`）。 値が同じなら 1 つになり（警告なし）、異なるなら、そのキーの組を捨てて警告し、既定が残る。 `"C-z" = "block"` の重複が、遮断のまま残ること、外部アプリケーションの割り当て（未知の名前を含む）、`defaults` の不正な値（`config.invalid_value`）、`execute` にキーがない場合の警告、`[keys.bindings]` の旧書式（`move_down = [...]`）と `+` 形式（`Ctrl+A`）が、不正な表記の警告になること
- T-controller（3.1〜3.7、5.1）: 遷移の表の全組（モード × 機能）。 検索モードの循環、インデックスの循環、1 つのとき、`Index(n)` の範囲、実行モードでの無視、閉じる機能のモードごとの動作、`reset`
- T-config（1.1、1.4）: 呼び出しキーの複数、不正な書式、修飾キーなし、`Shift` だけ、空の配列（既定）
- T-hook（6.13）: `WinTapGuard`。 3 つの値の読み取り、`swallow` が再送の押下と離しを 1 回だけ飲み込むこと、`mask` が押下で注入を要求し、押下と離しを渡すこと、`off` と Win 以外のキーで作用しないこと、成立がない Win の離しの後の再送を妨げないこと、200 ミリ秒の境界、待ちが 1 回で解けること、時刻の 1 周、`set_mode` による初期化、再送された離しが届かない場合に次の押下へ持ち越さないこと。 T-config: `win_tap_guard` の既定、3 つの値、未知の値の警告。
- T-hook（6.12）: `ModTracker` と `HookMatcher::complete`。 OS の状態が空でも、受け取った Win の押下で `Win+A` が成立すること、離しで外れること、左右の同時押し、3 秒の期限（ちょうどと 1 ミリ秒後）、繰り返しの押下で時刻が更新されること、修飾キーでない実際の押下で捨てること（注入、離し、別の修飾キーでは捨てない）、残った Shift を足さないこと、実際に押された Shift との組み合わせで成立しないこと、時刻の 1 周、`clear`。
- T-hook（6.8、6.9、6.11）: `HookMatcher` の事象の表（`Win+A` の押下と離し、繰り返し、`Win+Shift+A`、`Ctrl+A`、修飾キーの単独、注入された入力、2 つの指定のキー、飲み込み中の別のキー、`Win` なしの指定）。 `HookService` の差分（空、同じ、変更、失敗）を、偽の `HookApi` で確かめる
- T-reload（4.2〜4.4）: 構文の誤り、大きさの超過、UTF-8 でない、読めない、ファイルなし。 インデックスの維持、作り直し、削除、追加。 呼び出しキーの差分


### 実機の確認（V2）

利用者が、実機で確認し、`dist/verify/` に記録する。

- 1.2、1.3、1.5: `Win+Ctrl+I` の登録と、押下による表示と非表示。 他のアプリケーションが使用中のキーを指定したときの警告と、ウィンドウの表示
- 2.7、2.10、2.11、2.13、2.14: 既定の割り当ての一覧のすべてを押す。 入力欄の文字入力（割り当てのないキー）、フォーカスの維持、IME の変換中のキー（Microsoft IME は未確認。 CorvusSKK は、PoC で確認済み）
- 6.4〜6.7、6.10: `hook_keys = ["W-a"]`（Win+A）で、`Win+A` による表示と非表示、クイック設定が起動しないこと、`Win` を離してもスタート メニューが開かないこと、`Win+Shift+A` が従来どおり動くこと、設定を空にして再読み込みしたときの、フックの解除（`Win+A` が、Windows の既定に戻る）。 管理者として実行しているウィンドウが前面のときの挙動。 入力の遅れ（キーを連続で入力して、体感の遅れがないこと）
- 3.1、4.1、4.4、5.1: 表示のたびの初期状態、設定の再読み込み（呼び出しキーの変更を含む）、終了と、スナップショットの保存


## Security Considerations

- キー割り当てで、文字を入力するキーを、修飾キーなしで割り当てられない（入力の乗っ取りを避ける）。 `Win` を含む割り当ては、画面内では受け付けない
- 呼び出しキーは、グローバルな登録であり、他のアプリケーションのキーを奪い得る。 既定の `Win+Ctrl+I` は、PoC で、競合がなかった。 設定を変更するときの責任は、利用者にある
- フック（要件 6）は、システム全体のキー入力が通る。 既定は、設置しない。 設置したときも、判定は、キーの番号と修飾キーの状態だけで行い、入力した文字を、保持、記録、送信しない（ログにも、キーの内容を出さない）。 セキュリティ ソフトが、キー入力を監視する挙動として検知する可能性がある（実機と文書で、利用者に知らせる）


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- Microsoft IME での、変換中のキーの動作（`VK_PROCESSKEY`）。 利用者の環境で、無効
- `Win+Ctrl+I` の、他の PC での登録
- 日本語配列（106 キー）のキーボード 1 台（`probe_keys.ps1` の記録。 Windows 11 build 26300.9974）で、押したキーの仮想キーコードは、次のとおりだった。 押したキーの名前は記録に残らないため、スキャン コードから、日本語配列の標準の配置に対応づけた（推定）。 `¥`（スキャン 0x7D）は 0xDC（`Backslash`）、`;`（0x27）は 0xBB（`Plus`）、`:`（0x28）は 0xBA（`Semicolon`）、`^`（0x0D）は 0xDE（`Quote`）、`@`（0x1A）は 0xC0（`Backquote`）、`[`（0x1B）は 0xDB（`LBracket`）、`]`（0x2B）は 0xDD（`RBracket`）、無変換（0x7B）は 0x1D、変換（0x79）は 0x1C、半角/全角（0x29）は 0xF3 と 0xF4 が交互。 つまり、名前（`Semicolon`、`Quote`、`Backquote` など）と記号の文字は、米国配列の位置に対応し、日本語配列の `:`、`^`、`@` のキーは、`C-;`、`C-'`、``C-` `` で指定する（`C-:`、`C-^`、`C-@` は指定できない）。 `ろ`（0x73）は 0xE2（`VK_OEM_102`）、`-`（0x0C）は 0xBD（`Minus`）、ひらがな（0x70）は 0xF0 と 0xF2（押下ごとに、一方の離しと、他方の押下が届く）。 CapsLock は、このキーボードにないため、未確認
- 記録したのは、IME がオフの状態の小さなウィンドウで、`VK_PROCESSKEY`（0xE5）は出ていない。 IME がオンの Furler の入力欄で、変換、無変換、半角/全角が届くかは、未確認
- `Convert`（変換）、`NonConvert`（無変換）、`Kanji`（半角/全角）、`CapsLock` を、`vk:` 形式（0x1C、0x1D、0x19、0x14）で指定したとき、IME が有効な状態で、`WM_KEYDOWN` が入力欄に届くか（Microsoft IME は未確認）


## Supporting References

- `docs/specs/keybindings-modes/research.md`: 調査の記録と設計判断
- `docs/poc/poc_manual_quick.md`（PoC-05、06、09）
