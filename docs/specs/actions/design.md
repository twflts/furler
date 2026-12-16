# Design Document

## Overview

本設計は、`actions` の要件（要件 1〜6）を実現する、選択した対象の実行、外部アプリケーションへの受け渡し、実行モード、引数つきの実行、フルパスの取得を定める。 実行は、すべて `ShellExecuteExW` で行う。 実行の計画（何を、どの引数で、どのディレクトリで実行するか）は、OS に依存しない関数として `furler-core` に置き、V1 の自動テストで確認する。 OS の呼び出しは、`furler-win` の短命なスレッドが行う。
利用者は、検索結果の 1 件または複数件を、OS の関連付け、外部アプリケーション、引数つきで実行でき、実行モードで任意の文字列を実行できる。 引数は、1 つのパスが 1 つの引数として渡るように引用され、`cmd.exe` を経由する組み立てをしない。


### Goals

- 実行の組み立てを、純粋な関数にして、PoC の 39 事例の引用を含めて、V1 で網羅する
- 対象が存在しない、昇格の確認の取り消し、実行の失敗を、利用者に分かる言葉で示し、内部情報を含めない
- 実行に成功した対象だけを、履歴に通知する


### Non-Goals

- 管理者としての実行（要件 2.8）、履歴の保存と順位（`history-ranking`）
- 実行や選択のキー操作（`keybindings-modes`）、エラーの表示、選択の表示、ウィンドウの動作（`ui`）
- `cmd.exe` の特殊文字を含む引数を、`.bat` と `.cmd` へ渡すこと（引数入力の対象にするが、特殊文字を含む場合は、実行せずに拒否する。 要件 3.8、6.10）


## Boundary Commitments

### This Spec Owns

- 対象と対象リストの型、選択の状態、実行の計画（`LaunchPlan`）、実行の結果（`LaunchReport`）
- 引数の引用、`cmd.exe` のメタ文字の判定、コマンド ラインの長さの検査
- 外部アプリケーションの定義（`[[launch.apps]]`）と検証
- 引数つきの起動の方法の定義（`[[launch.extensions]]`）と検証、拡張子ごとの方法の照合
- 実行モードの入力の解釈、引数入力モードの実行、フルパスの文字列の組み立て
- `ShellExecuteExW` の呼び出し、クリップボードへの設定、対象の存在の確認の実装（`furler-win`）
- 履歴への通知と、存在しない項目の削除の要求（索引への `Removed` イベント）


### Out of Boundary

- 検索結果の項目（`search`）、インデックスの更新の実装（`index`）、履歴の記録（`history-ranking`）
- キー割り当て、モードの切り替え、引数入力モードの入力欄の表示（`keybindings-modes`、`ui`）
- 設定ファイルの共通の規則（`nfr`）、パスの正準化（`path-rules`。 実行する対象は、索引にあるパスであり、正準である）


### Allowed Dependencies

- `nfr` の `common`（`Section`、`Diag`、`expand_env`）、`index::event`（`ChangeEvent`）、`history-ranking` の `HistorySink`（trait）
- `furler-win`: `windows-sys`（`Win32_UI_Shell`、`Win32_System_Com`、`Win32_System_DataExchange`、`Win32_System_Memory`、`Win32_Storage_FileSystem`）。 `furler-core` は、OS に依存せず、`unsafe` を使わない


### Revalidation Triggers

- `HistorySink` の契約の変更（`history-ranking`）
- `ChangeEvent::Removed` の扱いの変更（`index`）
- 外部アプリケーションの設定キーの変更（既定の設定ファイル）
- 選択の状態の型の変更（`ui`、`keybindings-modes`）


## Architecture

### Existing Architecture Analysis

実装はない。 PoC-08 の結果が入力である。 引数の引用は、`Command::arg`、自前の引用、`ShellExecuteExW`、`.bat` の 4 経路で、39 事例のすべてが一致した。 `cmd /c` 経由は、8 件が不一致だった（`& ^ % | < >` と引用符を含む事例）。 関連付けの実行は、txt、html、png、pdf、lnk、フォルダーの 6 件で成功した。 昇格の確認の取り消しは、`hInstApp` が 5、エラーが 1223 だった。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Ui[ui and keybindings]
    Sel[Selection]
    Plan[plan]
    Quote[quote]
    Run[runmode]
    Ext[external]
    Launch[launch thread]
    Fs[Fs probe]
    Hist[HistorySink]
    Index[index worker]
    Ui --> Sel
    Ui --> Plan
    Plan --> Quote
    Plan --> Run
    Plan --> Ext
    Plan --> Fs
    Plan -->|LaunchPlan| Launch
    Launch -->|LaunchReport| Ui
    Launch --> Hist
    Launch -->|Removed| Index
```

- Selected pattern: 計画（純粋）と実行（OS）を分ける。 実行は、1 回の操作ごとに、短命のスレッドを作り、完了を結果として返す
- Domain/feature boundaries: 引用と判定は `furler-core`、`ShellExecuteExW`、クリップボード、存在の確認は `furler-win` に置く
- Steering compliance: `cmd.exe` を経由しない。 絶対パスだけを OS に渡す。 管理者権限を要求しない


### Technology Stack

- 実行: `ShellExecuteExW`（動詞は指定せず、既定の動詞）。 実行ファイルも、関連付けも、フォルダーも、同じ関数で開く。 昇格を要求する実行ファイルでは、OS が確認を出し、取り消されると `ERROR_CANCELLED`（1223）が返る（公式文書のエラー一覧）
- クリップボード: `OpenClipboard`、`SetClipboardData`（`CF_UNICODETEXT`）
- 依存の追加なし


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/actions/
├── mod.rs        # 公開の再エクスポート
├── target.rs     # AbsPath、Target、Selection
├── lnk.rs        # .lnk の LinkInfo から、ローカルのリンク先を読む（local_target。 OS の API を使わない）
├── quote.rs      # argv_quote、join_args、cmd_meta_in、split_typed_args、COMMAND_LINE_MAX
├── external.rs   # ExternalApp、[[launch.apps]] の読み取り、診断の種類
├── args_policy.rs # ArgsPolicy、ArgsMethod、[[launch.extensions]] の読み取り、診断の種類
├── runmode.rs    # parse_run_input
├── plan.rs       # LaunchPlan、LaunchStep、PlanError、plan_open、plan_external、plan_args、plan_run
├── report.rs     # LaunchReport、LaunchError、実行結果の整理、履歴への通知
└── clip.rs       # フルパスの文字列の組み立て
crates/furler-win/src/actions/
├── mod.rs        # ActionService（実行のスレッド、結果の通知）
├── shell.rs      # ShellExecuteExW の呼び出し
├── fs_probe.rs   # Fs の実装（GetFileAttributesW）
└── clipboard.rs  # クリップボードへの設定
crates/furler-win/examples/echoargs.rs   # V2 の確認用。 受け取った引数を、ファイルに書く（配布しない）
```


### Modified Files

- `docs/specs/nfr/design.md`: `env_expand` に `expand_env_lenient`（未定義の変数を、そのまま残す）を持たせる。 `known_folders` に `profile_dir` を持たせる

> 依存の向きは、`target`・`quote` ← `external`・`args_policy`・`runmode` ← `plan` ← `report` である。 逆向きに参照しない。


## System Flows

### 実行の流れ

```mermaid
sequenceDiagram
    participant U as ui
    participant P as plan
    participant T as launch thread
    participant H as history
    U->>P: plan with targets and kind
    P-->>U: PlanError or LaunchPlan
    U->>T: run plan
    T->>T: check each target exists
    T->>T: ShellExecuteExW per step
    T-->>U: LaunchReport
    T->>H: executed targets succeeded only
```

- 計画の失敗（件数の超過、複数の対象を受け取れない、引数が長すぎる、メタ文字）は、実行の前に、`PlanError` として返る。 何も実行しない
- 実行は、1 件ずつ順に行う。 1 件の失敗が、残りの実行を止めない（要件 2.7）。 履歴への通知は、成功した対象だけに、実行の後で行う


## Requirements Traceability

- 1.1（V2）: `plan_open` が 1 件を対象にする。 確認: 実機の操作
- 1.2（V2）: `plan_open` が対象リスト全体を対象にする。 確認: 実機の操作
- 1.3（V1）: `Selection` が検索語の変化で解除されず、実行とウィンドウの終了で解除される。 確認: T-selection
- 2.1（V2）: `ShellExecuteExW` の既定の動詞。 確認: 実機の操作
- 2.2（V2）: 実行ファイルを、そのまま起動する。 確認: 実機の操作
- 2.3（V2）: フォルダーを、エクスプローラーで開く。 確認: 実機の操作
- 2.4（V2）: `LaunchStep::dir` が、対象の親ディレクトリである。 確認: 実機の操作、T-plan
- 2.5（V2）: `plan_open` が、対象ごとに 1 つの step を作る。 確認: 実機の操作
- 2.6（V1）: `PlanError::TooManyTargets`（10 件を超える）。 確認: T-plan
- 2.7（V2）: 1 件の失敗の後も続け、件数と原因を返す。 確認: 実機の操作、T-report
- 2.8（V3）: 動詞 `runas` を使わないこと。 確認: コードの照合
- 3.1（V1）: `ExternalApp` の定義。 確認: T-external
- 3.2（V1）: `{path}` の差し込み。 確認: T-plan
- 3.3（V1）: `{paths}` の展開。 確認: T-plan
- 3.4（V1）: `PlanError::MultipleNotAccepted`。 確認: T-plan
- 3.5（V1）: `argv_quote`。 確認: T-quote
- 3.6（V1）: `PlanError::CommandLineTooLong`。 確認: T-plan、T-quote
- 3.7（V2）: 作業ディレクトリが、最初の対象の親である。 確認: 実機の操作、T-plan
- 3.8（V1）: `PlanError::CmdMeta`。 確認: T-quote、T-plan
- 3.9（V1）: 名前の未指定、重複、実行ファイルの未指定を、設定の誤りにする。 確認: T-external
- 3.10（V2）: 起動時の存在の確認と、実行時の `ExternalMissing`。 確認: 実機の操作、T-external
- 3.11（V1）: `resolve_bare_exe`（名前だけの `exe` の解決）と、`plan_external` の未解決の名前の扱い。 確認: T-external、T-plan
- 3.12、3.13（V1）: `kinds` と `PlanError::KindNotAccepted`。 確認: 「要件 3.12、3.13」の試験
- 3.14（V1）: 要素の一部に書いた `{paths}`、`{args}`、`{N}`、`{N:raw}` の警告と、`{N:quote}` を書いた定義の無効化。 確認: T-external（`has_partial_placeholder`、`uses_quote_placeholder`）
- 3.15（V1）: 予約名の `[[launch.apps]]` の警告。 確認: T-external（`NameReserved`）
- 4.1（V2）: `plan_run` が、`ShellExecuteExW` に、対象と引数を渡す。 確認: 実機の操作
- 4.2（V1）: `expand_env_lenient`。 確認: T-runmode
- 4.3（V1）: 入力の全体が、存在する絶対パスのとき、全体を対象にする（相対の文字列は、存在を確かめない）。 確認: T-runmode
- 4.4（V1）: 引用符で囲まれた先頭、または先頭の語。 確認: T-runmode
- 4.5（V2）: 実行モードの作業ディレクトリが、プロファイル フォルダーである。 確認: 実機の操作
- 4.6（V1）: 空の入力で、何も実行しない。 確認: T-runmode
- 5.1（V1）: `AbsPath` の検証。 確認: T-target
- 5.2（V2）: 存在しない対象で、実行せずに示す。 確認: 実機の操作
- 5.3（V1）: `LaunchReport::remove_from_index`。 確認: T-report
- 5.9（V2）: リンク先のない `.lnk` を、OS の画面を許して実行する。 確認: T-report（`wants_shell_ui` の判定）、T-lnk（形式）、実機の操作
- 5.4（V3）: コマンド ラインを組み立てる箇所が、`cmd.exe` を使わないこと。 確認: コードの照合
- 5.5（V2）: `LaunchError` の英語の定型文。 確認: 実機の表示、T-report
- 5.6（V1）: 成功した対象だけを通知する。 確認: T-report
- 5.7（V1）: 失敗した対象を通知しない。 確認: T-report
- 5.8（V2）: 1223 を、取り消しとして扱い、表示も通知もしない。 確認: 実機の操作、T-report
- 6.1（V2）: 引数入力モードの開始（`ui` が、`ArgsPolicy::methods_of` が空でないことを使う）。 確認: 実機の操作
- 6.2（V2）: `plan_args` が引数を渡し、作業ディレクトリが対象の親である。 確認: 実機の操作、T-plan
- 6.3（V1）: 引数を、そのまま `lpParameters` に渡す。 確認: T-plan
- 6.4（V2）: 方法がない拡張子で、`PlanError::ArgsNotSupported`。 確認: 実機の操作、T-plan、T-args-policy
- 6.9（V1）: `[[launch.extensions]]` の読み込み、既定の上書きと、方法ごとの計画。 確認: T-args-policy、T-plan
- 6.10（V1）: `cmd` の特殊文字の拒否（`PlanError::CmdMeta`）。 確認: T-plan
- 6.11（V1）: `[[launch.apps]]` の方法の書式と、`exe` の不存在（`ExternalMissing`）。 確認: T-plan
- 6.12（V1）: 既定の方法（最初の内蔵の方法。 なければ先頭）を使い、2 件目以降も検査する。 確認: T-args-policy、T-plan
- 6.17〜6.22（V1、V2）: 方法の一覧、確定、取り消し、選んだ方法の範囲、効果なしの条件、再読み込み。 確認: T-args-policy（`pick`、`list_row`）、T-list（`with_count`）、T-controller（遷移）、実機の表示と操作
- 6.25（V1、V2）: `methods` の `open`、`cmd`（内蔵の方法）の混在。 確認: T-args-policy（`resolve_methods`）、実機の操作
- 6.13（V1）: 設定の誤りの警告。 確認: T-args-policy
- 6.14（V1）: `methods = []`。 確認: T-args-policy
- 6.15（V1）: `{args}` と、末尾への既定の連結。 確認: T-plan、T-quote
- 6.16（V1）: `{N}`、`{N:raw}`、入力の分割。 確認: T-plan、T-quote
- 6.5（V2）: 引数入力の取り消し（`ui`）。 確認: 実機の操作
- 6.6（V1）: 引数を除いて通知する。 確認: T-report
- 6.7（V2）: `path_text` と `clipboard.rs`。 確認: 実機の操作、T-clip
- 6.8（V2）: `LaunchError::ClipboardFailed`。 確認: 実機の操作


## Components and Interfaces

- `target`（core）: 対象の型と選択。 要件: 1.3、5.1。 依存: なし。 契約: State
- `quote`（core）: 引用とメタ文字、入力の分割（`split_typed_args`）。 要件: 3.5、3.6、3.8、6.16。 依存: なし。 契約: Service
- `args_policy`（core）: 引数つきの起動の方法の定義と、拡張子の照合。 要件: 6.1、6.4、6.9、6.12〜6.14。 依存: `common::config_read`（P0）、`external`（P0。 方法の定義）。 契約: Service
- `external`（core）: 外部アプリケーションの定義。 要件: 3.1、3.9〜3.11。 依存: `common::config_read`（P0）。 契約: Service
- `runmode`（core）: 実行モードの解釈。 要件: 4.2〜4.4、4.6。 依存: `common::env_expand`（P0）。 契約: Service
- `plan`（core）: 実行の計画。 要件: 2.4〜2.6、3.2〜3.8、6.2〜6.4、6.10、6.11、6.15、6.16。 依存: `target`、`quote`、`external`、`args_policy`、`runmode`（P0）。 契約: Service
- `report`（core）: 結果と履歴への通知。 要件: 2.7、5.3、5.5〜5.8、6.6。 依存: `plan`（P0）、`HistorySink`（P0）。 契約: Service
- `shell`（win）: `ShellExecuteExW`。 要件: 2.1〜2.3、4.1、4.5。 依存: `windows-sys`（P0）。 契約: Service
- `clipboard`（win）: クリップボード。 要件: 6.7、6.8。 依存: `windows-sys`（P0）。 契約: Service


### core

#### target

```rust
pub struct AbsPath(String);                                    // ドライブ文字、または UNC で始まる。 それ以外は拒否
impl AbsPath { pub fn new(s: &str) -> Result<AbsPath, TargetError>; pub fn as_str(&self) -> &str; pub fn parent(&self) -> Option<&str>; pub fn extension(&self) -> Option<&str>; }
pub struct Target { pub path: AbsPath, pub exact: Option<Box<[u16]>> }   // 孤立したサロゲートの元の UTF-16

pub struct Selection { /* 順序つきの集合。 キーはパス */ }
impl Selection { pub fn toggle(&mut self, t: Target); pub fn contains(&self, p: &str) -> bool; pub fn clear(&mut self); pub fn targets(&self) -> &[Target]; pub fn len(&self) -> usize; }
```

- `AbsPath::new` は、`C:\...` または `\\server\share\...` の形だけを受け付ける。 相対パス、名前だけ、先頭が `\` のパスは `TargetError::NotAbsolute` にする（要件 5.1）
- 選択は、項目の番号でなく、パスで持つ（インデックスの更新で、番号が変わるため）。 検索語の変化では解除しない。 実行の後と、ウィンドウを閉じたときに、`clear` を呼ぶのは `ui` である（要件 1.3）
- 孤立したサロゲートを含む名前の対象は、`exact` を `ShellExecuteExW` に渡す（`index` の側表から得る）


#### quote

```rust
pub fn argv_quote(arg: &str, force: bool) -> String;
pub fn join_args(args: &[String], force: bool) -> String;
pub fn cmd_meta_in(path: &str) -> Option<char>;     // 最初に見つかった、cmd.exe のメタ文字
pub const COMMAND_LINE_MAX_UNITS: usize = 32_766;   // 終端の NUL を除く
```

- 引用は、Microsoft の C ランタイムの引数の分割の規則に従う。 空の引数、空白、タブ、二重引用符を含む引数は、二重引用符で囲む。 二重引用符の直前の連続する `\` は 2 倍にし、`\` を足して `"` をエスケープする。 末尾の連続する `\` は、閉じの引用符の前で 2 倍にする。 規則の原文: 「偶数個の `\` の後の `"` は、`\` の半分を引数に入れ、区切りとして解釈する。 奇数個の `\` の後の `"` は、`\` の半分を引数に入れ、リテラルの `"` とする」（Microsoft Learn、Parsing C command-line arguments）。 PoC の 39 事例で、一致を確認した
- `force = true` のとき、メタ文字を含まなくても、すべての引数を二重引用符で囲む（`.bat` と `.cmd` の外部アプリケーションの引数。 `,` `;` `=` が、引用なしでは区切りになるため）
- `cmd_meta_in` は、次の文字を検出する: `& | < > ^ ( ) % ! @ "`。 根拠は、`cmd` の公式文書の「`&`、`|`、`( )` は、`^` か引用符が要る」「引用符を残す条件に、`& < > ( ) @ ^ |` を含まない」と、変数展開の `%`（バッチの引数の展開）、遅延展開の `!`、引用符の対応を壊す `"` である。 `[ ] { } = ; ' + , \` ~` は、公式文書が「引用符で囲む」特殊文字として挙げる。 常に引用符で囲むため（`force`）、拒否の対象にしない
- コマンド ラインの長さの上限は、`CreateProcess` の `lpCommandLine` の上限（32,767 文字。 終端の NUL を含む）に合わせる。 `ShellExecuteExW` の `lpParameters` の上限は、公式文書に記述がない（不明）。 実行ファイルのパスを含む合計が、`COMMAND_LINE_MAX_UNITS` を超えたら、実行しない


#### external

```toml
[[launch.apps]]
name = "Editor"                        # 必須。 重複は設定の誤り
exe  = '%ProgramFiles%\Notepad++\notepad++.exe'   # 必須。 環境変数を展開する
args = ["-multiInst", "{path}"]        # 引数の書式。 要素ごとに、1 つの引数になる。 省略時は、空
dir  = ''                              # 作業ディレクトリ。 省略時は、最初の対象の親
```

```rust
pub struct ExternalApp { pub name: String, pub exe: String, pub args: Vec<String>, pub dir: Option<String>, pub accepts: Accepts }
pub enum Accepts { None, One, Many }       // args に {path}、{paths} のどちらがあるか
pub fn read_externals(doc: &ConfigDoc, lookup: &dyn Fn(&str) -> Option<String>, fs: &dyn Fs, bag: &mut DiagBag) -> Vec<ExternalApp>;
pub fn resolve_bare_exe(name: &str, lookup: &dyn Fn(&str) -> Option<String>, fs: &dyn Fs) -> Option<String>;
pub trait Fs { fn exists(&self, path: &str) -> bool; fn is_dir(&self, path: &str) -> bool; fn exists_exact(&self, parent: &str, name: &[u16]) -> bool; }
```

- 引数の書式は、文字列の配列とする。 配列の要素が、1 つの引数になる。 要素の中の `{path}` は、対象のフルパスに置き換える。 `{paths}` は、要素の全体がこれだけのとき、対象リストの全件を、それぞれ 1 つの引数として、その位置に展開する。 要素の一部にある `{paths}`、`{args}`、`{N}`、`{N:raw}` は、展開せず、書いた文字のまま渡し、`launch.placeholder_partial` で警告する（定義は有効のまま。 要件 3.14）。 廃止した `{N:quote}` は、要素のどこにあっても、`launch.placeholder_quote` で警告し、その定義を無効にする（`uses_quote_placeholder`。 要件 3.14）。 未知の `{...}` は、通常の文字として扱う（警告しない）
- 名前の未指定、重複、`exe` の未指定は、その定義を無効にして警告する（要件 3.9）。 `exe` が存在しない定義は、有効のまま警告する（起動時）。 実行されたときは、再度確認して、`PlanError::ExternalMissing` にする（要件 3.10）
- 名前だけの `exe`（パスの区切りがない）は、読み込みのときに `resolve_bare_exe` で絶対パスにして、`ExternalApp::exe` に持つ（要件 3.11）。 探す場所は、`PATH` の絶対パスの項目（順序どおり）、`%SystemRoot%\System32`、`%SystemRoot%` である。 カレント ディレクトリと、`PATH` の相対の項目は探さない（`ShellExecuteExW` は、パスのない `lpFile` に、カレント ディレクトリを仮定するため。 Furler のカレント ディレクトリは、利用者が起動した場所であり、第三者がファイルを置けるフォルダーでありうる）。 拡張子は、環境変数 `PATHEXT`（未定義なら `.com;.exe;.bat;.cmd`）の順に補う。 解決後の拡張子で、`.bat`、`.cmd` の判定（要件 3.8）を行う。 `PATH` の変更は、設定の再読み込みで反映する。 見つからない名前（`App Paths` で解決される名前など）は、名前のまま持つ。 実行ファイルの検索を、`SearchPathW` に委ねない（`lpPath` が `NULL` のとき、探す順序がレジストリの値 `SafeProcessSearchMode` に依存し、カレント ディレクトリが先になりうるため）
- `Accepts` は、`{paths}` があれば `Many`、`{path}` だけなら `One`、どちらもなければ `None`（対象を受け取らず、書式の引数だけで起動する）である


#### runmode

```rust
pub struct RunInput { pub target: String, pub params: String }
pub fn parse_run_input(input: &str, lookup: &dyn Fn(&str) -> Option<String>, fs: &dyn Fs) -> Option<RunInput>;
```

- 手順（要件 4.2〜4.6）: 入力の前後の空白を除く。 空なら `None`。 環境変数を、`expand_env_lenient` で展開する（未定義は、そのまま残す）。 全体が、存在するファイルまたはフォルダーなら、全体を対象にする。 そうでなければ、先頭が `"` なら、対応する `"` までを対象（引用符を除く）、その後を引数にする。 それ以外は、最初の空白までを対象、残りを引数にする。 引数は、前の空白を除くだけで、入力のままである
- 対象の形（パス、コマンド名、URL）は、判定しない。 `ShellExecuteExW` に渡す


#### plan

```rust
pub struct LaunchStep { pub file: String, pub params: Option<String>, pub dir: String, pub notify: Vec<AbsPath>, pub exact: Option<Box<[u16]>> }
pub struct LaunchPlan { pub steps: Vec<LaunchStep> }
pub enum PlanError { TooManyTargets { max: usize }, MultipleNotAccepted, CommandLineTooLong, CmdMeta(char), ArgsNotSupported, ExternalMissing, NothingToRun, UnrepresentableName, KindNotAccepted { accepts: AcceptedKinds }, TypedArgInvalid }

pub const MAX_TARGETS: usize = 10;
pub fn plan_open(targets: &[Target]) -> Result<LaunchPlan, PlanError>;
pub fn plan_external(app: &ExternalApp, targets: &[Target], fs: &dyn Fs) -> Result<LaunchPlan, PlanError>;
pub fn plan_external_with_args(app: &ExternalApp, targets: &[Target], typed_text: &str, fs: &dyn Fs) -> Result<LaunchPlan, PlanError>;
pub fn plan_run(input: &RunInput, profile_dir: &str) -> LaunchPlan;
pub fn plan_args(method: &ArgsMethod, target: &Target, args: &str, fs: &dyn Fs) -> Result<LaunchPlan, PlanError>;
```

- `plan_open`: 件数が 10 を超えたら `TooManyTargets`（要件 2.6）。 対象ごとに、`file` = パス、`params` なし、`dir` = 親のディレクトリ、`notify` = そのパスの step を作る。 親がない（ドライブの根）の場合は、`dir` をパスの根にする
- `plan_external`: `exe` の存在を確認する（`ExternalMissing`）。 孤立したサロゲートを含む名前の対象（`Target.exact` が `Some`）は、置換済みのパスが別の名前になるため、`UnrepresentableName` で拒否する（全体レビュー A2）。 `Accepts::One` で対象が複数なら `MultipleNotAccepted`（要件 3.4）。 `exe` が `.bat`、`.cmd`、`cmd.exe`（名前だけの `cmd` を含む。 大文字小文字を区別しない）、または、絶対パスに解決できなかった名前だけの指定（`.exe` と `.com` を明示したものを除く）のとき、対象のパスに `cmd_meta_in` が見つかれば `CmdMeta`（要件 3.8）。 引数を、書式から作り、`join_args` で連結する（`.bat` と `.cmd` だけ `force`。 `cmd.exe` では、`/c` が引用符で囲まれてスイッチとして解釈されなくなるため、`force` にしない）。 `exe` のパスと合計した長さが上限を超えたら `CommandLineTooLong`（要件 3.6）。 `dir` は、定義の値、なければ最初の対象の親（要件 3.7）。 `notify` は、渡した対象のすべてである。 step は 1 つである
- `plan_args`: 方法ごとの計画は、「要件 6.9〜6.25: 引数つきの起動の方法」に書く。 `params` は、入力のままである（`launch` では、書式の引数の後ろに続ける）。 `file` と `params` は別の引数で渡るため、対象のパスの引用は要らない（要件 6.3）。 `dir` は、対象の親（要件 6.2）。 `notify` は、対象だけである（引数を含めない。 要件 6.6）
- `plan_run`: `file` = 対象、`params` = 引数（空なら `None`）、`dir` = `profile_dir`（要件 4.5）、`notify` は空である（実行モードの入力は、索引の項目ではなく、履歴に通知しない）
- 引数入力モードに入れる対象は、`ArgsPolicy::methods_of(target)` が空でないもの。 内蔵の既定は、`.exe`、`.com`、`.lnk`、`.bat`、`.cmd`（要件 6.4）。 その他の拡張子は、設定（`[[launch.extensions]]`）で足す


#### report

```rust
pub enum LaunchError { NotFound, NoAssociation, AccessDenied, SharingViolation, DllNotFound, Other(u32), ClipboardFailed }
pub struct LaunchReport { pub succeeded: Vec<AbsPath>, pub failed: Vec<(AbsPath, LaunchError)>, pub cancelled: u32, pub remove_from_index: Vec<AbsPath> }
pub trait HistorySink { fn executed(&self, path: &AbsPath); }
pub fn finish(report: &LaunchReport, history: &dyn HistorySink);
pub fn classify_shell_error(code: u32) -> Option<LaunchError>;   // 1223 は None（取り消し）
```

- 成功した対象のパスだけを、`HistorySink::executed` に渡す（要件 5.6、6.6）。 失敗した対象と、取り消された対象は、渡さない（要件 5.7、5.8）。 引数は、履歴に渡す型に含まれない
- `ShellExecuteExW` のエラーの分類（公式文書の `GetLastError` の一覧）: `ERROR_FILE_NOT_FOUND`、`ERROR_PATH_NOT_FOUND` → `NotFound`、`ERROR_NO_ASSOCIATION` → `NoAssociation`、`ERROR_ACCESS_DENIED` → `AccessDenied`、`ERROR_SHARING_VIOLATION` → `SharingViolation`、`ERROR_DLL_NOT_FOUND` → `DllNotFound`、`ERROR_CANCELLED`（1223）→ 取り消し（`cancelled` を増やし、エラーにしない。 要件 5.8）、それ以外 → `Other(code)`
- 対象の存在の確認は、実行の直前に、`Fs::exists` で行う。 存在しない対象は、実行せず `NotFound` にし、`remove_from_index` に入れる（要件 5.2、5.3）。 索引からの削除は、バイナリが `ChangeEvent::Removed` を `index` のワーカーへ送る。 `step.exact` があるときは、`Fs::exists_exact(親, 元の UTF-16)` で確かめる（`file` は U+FFFD に置換済みで、`exists` では存在しないと誤る。 全体レビュー A2）。 実行の失敗のエラー（`ShellExecuteExW` が返す 2、3）でも、`NotFound` にして、同じ扱いにする。 ただし、対象を開く段階で、`Fs::exists` が存在を返すときは、削除せず `Other(code)` にする（関連付けの実行ファイルや `.lnk` のリンク先がない場合も 2、3 になるため。 全体レビュー A5）
- `.lnk` のリンク先の確認（要件 5.9）: 実行は、既定で `SEE_MASK_FLAG_NO_UI` を付ける。 この指定では、`ShellExecuteExW` は、リンク先のない `.lnk` で、何も示さずに成功を返す（実機で確認: 2026-11-16）。 そこで、`.lnk` を開く段階だけ、`report::wants_shell_ui` で、ファイルに書かれたリンク先を確認する。 `Fs::read_prefix` で先頭の 128 KiB を読み、`lnk::local_target` でリンク先を得る。 リンク先が `Fs::on_fixed_drive`（固定ドライブ）にあり、`Fs::exists` が偽なら、その段階だけ `SEE_MASK_FLAG_NO_UI` を付けずに実行する（`shell::execute_step` の `allow_ui`）。 OS が、リンクの追跡（移動したリンク先の検索）を行い、見つからなければ、OS の画面で利用者に示す
    - 実行を止めない理由: シェルは、環境変数、既知のフォルダー、ボリュームのシリアル番号、リンクの追跡で、`LocalBasePath` と別のリンク先を見つけることがある。 Furler は、それらを再現しない。 実行を止める方式では、リンク先がある `.lnk` を、誤って止める。 画面を許す方式では、判定の誤りは、画面が出ないか、出るだけである
    - 却下した案: 実行を止めて、Furler の警告を出す（誤判定で、実行できるはずの `.lnk` を止める）。 `IShellLink`（COM）でリンクを解決する（`windows-sys` に定義がなく、追跡でネットワークに触れうる）。 `.lnk` の実行すべてで `NO_UI` を外す（関連付けの確認などの画面が増える）
    - 判定しない場合（従来どおり、画面を許さずに実行する）: `LinkInfo` がない、または無視される（`ForceNoLinkInfo`）。 `HasDarwinID`、`PreferEnvironmentPath`。 `CommonPathSuffix` が空でない。 システムの既定のコード ページの文字列で、ASCII 以外を含む（Unicode の `LocalBasePathUnicode` があれば、それを使う）。 ドライブ文字の絶対パスでない。 固定ドライブでない（ネットワーク、リムーバブル、存在しないドライブは、確認で待たされるため）
    - 既知の制限: `LinkInfo` のない `.lnk`（IDList だけ。 存在しないパスを指定して作った `.lnk` など）は、判定できず、リンク先がなくても、無反応になりうる。 `.lnk` を開く間、OS の画面が出ていれば、実行のスレッド（`furler-launch`）は、利用者が閉じるまで待つ。 実行の完了の報告も、その間は遅れる
    - 実行中の表示: OS の処理は、リンク先のない `.lnk` で、約 10 秒かかることが、実機で確認された（2026-11-16）。 そのため、実行の開始のたびに、入力欄の近くの行（`error` の行）へ `Starting...` を、描画まで済ませて示す（`effects::launch`）。 完了（`on_launched`）が、失敗の表示に置き換えるか、取り消しだけなら消す。 成功なら、ウィンドウを閉じる
- 利用者への表示は、`LaunchError` ごとの英語の定型文（`Diag`）と、`Detail::Count`（失敗の件数）、`Detail::OsError` だけである。 OS のメッセージ、パス、スタックトレースを含めない（要件 5.5）。 ログには、種別と番号だけを残す


#### clip

```rust
pub fn path_text(paths: &[AbsPath]) -> String;     // 1 件ごとに \r\n で区切る。 末尾に区切りを付けない
```


### win

#### shell

**Contracts**: Service

- `ActionService::run(plan, on_done)` が、短命のスレッドを 1 本作る。 スレッドは、`CoInitializeEx(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)` を呼び、step ごとに `ShellExecuteExW` を呼び、`CoUninitialize` して終わる。 `ShellExecuteExW` は、シェル拡張（COM）に処理を渡し得るため、COM を初期化する（公式文書の「COM を初期化すべき」。 `SEE_MASK_NOASYNC` の要否は、公式文書にない。 実装時に、PoC の呼び出しと同じ指定で確認する）
- `SHELLEXECUTEINFOW` の指定: `fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC`、`lpVerb = NULL`（既定の動詞）、`lpFile` = step の `file`、`lpParameters` = step の `params`、`lpDirectory` = step の `dir`、`nShow = SW_SHOWNORMAL`、`hwnd = NULL`
- 昇格の確認を伴う実行ファイルは、OS が確認を出す。 `runas` は使わない（要件 2.8）
- 260 文字を超えるパスの実行（`nfr/7.3`）: まず、そのままのパスで呼ぶ。 `ERROR_FILE_NOT_FOUND`、`ERROR_PATH_NOT_FOUND`、`ERROR_FILENAME_EXCED_RANGE`（206）で失敗し、パスが 260 文字以上のときだけ、`\\?\` を付けて、もう 1 度呼ぶ（`ShellExecuteExW` が長いパスを扱えるかは、公式文書で確認できていない）。 それでも失敗する場合は、`LaunchError::Other` として示す。 結果は V2 で確認し、扱えない場合は、`nfr/7.3` の「実行」を要件から外す案を、利用者に確認する


#### clipboard

- `OpenClipboard(NULL)`、`EmptyClipboard`、`GlobalAlloc`（移動可能）、UTF-16 の文字列を書き、`SetClipboardData(CF_UNICODETEXT, h)`、`CloseClipboard` の順に呼ぶ。 どの呼び出しが失敗しても、確保したメモリを解放して、`ClipboardFailed` を返す（要件 6.8）。 `OpenClipboard` は、他のプロセスが開いていると失敗するため、20 ms 間隔で、3 回まで再試行する


## 要件 3.12、3.13: 外部アプリケーションが受け付ける種類

- 警告（要件 3.14）: `args` の要素の一部に、`{paths}`、`{args}`、`{N}`、`{N:raw}` が文字として入っているとき、読み込みで `launch.placeholder_partial`（定義の名前つき）を 1 度警告する。 定義は、有効のまま、文字のまま渡す。 `{N:quote}` は、要素の全体でも一部でも、`launch.placeholder_quote`（定義の名前つき）を警告し、その定義を無効にする。 理由: 外部アプリケーションへ `{1:quote}` の文字をそのまま渡すと、誤った引数の起動になるため。 `{path}` は、一部でも展開するため、対象外。 一部への展開は、行わない（引用と分割の規則が、要素の全体を単位にしているため）
- 設定: `[[launch.apps]] kinds`（`"any"`、`"files"`、`"folders"`。 既定 `"any"`）。 それ以外の値と型の誤りは、その定義の値を既定にして警告する
- 対象（`Target`）に、種類（`TargetKind { File, Folder, Unknown }`）を加える。 候補から選んだ対象は、インデックスの印（`index` の要件 9。 フォルダーのビット）から決める。 実行モードで入力したパスは、既存の確認の処理（`FsProbe::is_dir`）で決め、確認に失敗すれば `Unknown` にする
- 判定（`actions/plan.rs`）: 起動の計画を作る前に、すべての対象の種類を検査する。 1 件でも受け付けない種類があれば、`PlanError::KindNotAccepted { accepts }` を返し、起動しない（一部だけを渡すと、利用者の意図と異なる起動になるため）。 `Unknown` は、`any` の定義だけが受け付ける
- 表示: 既存の実行の失敗の表示（要件 5）で示す。 文言は "This application does not accept folders."（`files` の定義）、"This application accepts only folders."（`folders` の定義）
- 対象を受け取らない定義（`Accepts::None`）は、種類を検査しない
- 試験（V1）: 3 つの設定と、ファイル、フォルダー、混在、`Unknown` の組み合わせ。 受け付けない場合に、起動の計画が作られないこと。 設定の誤り
- Mutation Testing: `actions/plan.rs`、`actions/external.rs`、`actions/target.rs` の変更した範囲


## 要件 6.9〜6.25: 引数つきの起動の方法

利用者が、拡張子ごとに、引数つきの起動の方法を指定できる。 実機の結果（PoC-19。 `docs/poc/poc19_assoc_args.md`）: `ShellExecuteExW` の `lpParameters` は、`.exe`、`.bat`、`.cmd`、`.vbs`、`.lnk` で実行先へ渡り、空白を含む引数の分割も保たれる。 `.lnk` 自身の引数があれば、渡した引数は、その後ろに追記される。 `.bat` だけが、引数の `&` の後ろを、別のコマンドとして実行した。 方法の定義は、`[[launch.apps]]` を使う。


### 設定

起動の方法の定義は、`[[launch.apps]]`（`name`、`exe`、`args`、`dir`）をそのまま使う。 `[keys.apps]` に割り当てなくてもよい。 拡張子との対応だけを、`[[launch.extensions]]` に書く。

- `ext`: 拡張子（必須）。 文字列、または文字列の配列。 ドットなし、大文字と小文字を区別しない。 ファイル名の最後の拡張子と照合する（`a.tar.gz` は `gz`）。 フォルダーと、拡張子のないファイルは、対象外
- `methods`: 方法の配列（必須）。 要素は、内蔵の方法の名前 `open`、`cmd`、または `[[launch.apps]]` の `name`（大文字と小文字、前後の空白を区別しない）。 `open` は、関連付けで、引数つきで実行する。 `.exe`、`.com`、`.lnk`、`.vbs`、`.py` など、関連付けの実行コマンドが引数を受け取る種類向け。 `cmd` は、`open` と同じ。 ただし、`cmd.exe` が解釈する種類（`.bat`、`.cmd`）向けに、特殊文字を含む引数と対象のパスを、実行せずに拒否する。 配列の最初の内蔵の方法が、既定の方法。 内蔵の方法がなければ、先頭が既定。 内蔵の方法と `[[launch.apps]]` の名前は、同じ一覧に、書いた順で混ぜられる（要件 6.25）。 `[[launch.apps]]` の定義は、`args` に `{path}` を持ち、`kinds` が `folders` でないものだけが使える（引数入力モードの対象は、フォルダーでないファイル）。 空の配列（`methods = []`）は、その拡張子の引数入力を無効にする（要件 6.14）。 内蔵の既定の無効化にも使う


#### 内蔵の既定と上書き

次の定義が、設定ファイルの前に書かれているものとして扱う（README に記載する）。

```toml
[[launch.extensions]]
ext = ["exe", "com", "lnk"]
methods = ["open"]

[[launch.extensions]]
ext = ["bat", "cmd"]
methods = ["cmd"]
```

設定ファイルの `[[launch.extensions]]` は、記述の順に適用する。 同じ拡張子は、後の定義が、その拡張子の定義の全体（`methods`）を置き換える。 `methods` を書いた拡張子は、書いた方法だけを使い、内蔵の既定の方法を残さない。 既定から変えない拡張子は、そのまま残る。

```toml
[[launch.extensions]]   # lnk を、引数入力のモードに入れない
ext = "lnk"
methods = []

[[launch.extensions]]   # bat を、cmd でなく、外部アプリケーション（PowerShell など）で実行する
ext = "bat"
methods = ["MyBatchRunner"]
```


#### 外部アプリケーションの引数への埋め込み

`[[launch.apps]]` の `args` に、入力された引数（引数入力のモードで入力した文字列）を埋め込む指定を足す。 入力は、`CommandLineToArgvW` と同じ規則で、空白で区切り、引用符（`"`）で囲んだ部分を 1 つにまとめる（引用符は取り除く。 `\"` は、引用符の文字）。

- `{args}`: 入力の全体を、入力のまま、その位置に差し込む（分割も引用もしない）
- `{1}`〜`{9}`: 入力の N 番目を、1 つの引数として、必要なときだけ引用符で囲んで、差し込む（入力が `"vim: mode"` なら、`"vim: mode"`）。 空白を含む値は、分割されない。 値が空の文字列のときは、空の引数（`""`）を渡す。 実行ファイルが `.bat`、`.cmd`、`cmd.exe` のとき、値に `"` を含むと、実行しない
- `{1:raw}`〜`{9:raw}`: 入力の N 番目を、引用符を付けずに、差し込む。 値に空白があれば、起動されたプログラムが、複数の引数に分ける（入力が `"vim: mode"` なら、`vim: mode` が差し込まれる）。 値に `"` を含むときは、実行しない。 値が空の文字列のときは、その要素を省く
- `{1:quote}`〜`{9:quote}` は、廃止した指定で、要素のどこに書いても、その定義を無効にして、`launch.placeholder_quote` で警告する（要件 3.14）
- `{args}`、`{N}`、`{N:raw}` は、要素の全体が指定だけのときに限る（`{paths}` と同じ）。 要素の一部に書いたときは、展開せず、書いた文字のまま渡し、`launch.placeholder_partial` で警告する（要件 3.14。 定義は有効のまま）
- 該当する入力がない（N 番目がない、入力が空、引数入力のモードを使わない実行）要素は、省く
- `args` に、これらのどれもないときは、末尾に `{args}` があるものとして扱う（入力が、`args` の後ろに続く）

```toml
[[launch.apps]]
name = "Vim"
exe  = 'vim.exe'
args = ["{1:raw}", "{path}", "{2}"]   # 入力 `-R "a b"` → vim -R <パス> "a b"
```


#### 設定の例

```toml
[[launch.apps]]
name = "Notepad"
exe  = 'notepad.exe'
args = ["{path}"]

[[launch.apps]]
name = "Vim"
exe  = 'vim.exe'
args = ["{path}"]

[[launch.apps]]
name = "Emacs"
exe  = 'emacs.exe'
args = ["{path}"]

[[launch.apps]]
name = "PowerShell"
exe  = 'powershell.exe'
args = ["-File", "{path}"]

[[launch.extensions]]
ext = "ps1"
methods = ["PowerShell"]               # 1 つでも、配列で書く

[[launch.extensions]]
ext = ["txt", "log"]
methods = ["Notepad", "Vim"]           # 複数なら、並べる。 先頭が既定（内蔵の方法がないとき）

[[launch.extensions]]
ext = "md"
methods = ["Notepad", "Vim", "Emacs"]  # 拡張子ごとに、組み合わせと順序を変えられる
```

- 拡張子に、ドット、ファイル名に使えない文字（`\ / : * ? " < > |`）、空白、制御文字を含むもの、空の文字列、17 文字以上のものは、無視して警告する


### 挙動

- 引数入力のモードに入れる条件: 選択が 1 件で、フォルダーでなく、拡張子の定義の `methods` に、1 件以上の方法がある。 なければ、入らずに、引数を渡せないことを示す
- 使う方法: 引数入力のモードに入った時点は、既定の方法（`methods` の最初の内蔵の方法。 なければ先頭。 `ArgsPolicy::default_method`）。 利用者が方法を選んだときは、選んだ方法（下の「方法の選択」）。 2 件目以降も、名前の解決と検証を行い、診断を出す（設定の誤りを、選ぶ操作の前に見つけるため）
- `open`: `file` = 対象のパス、`params` = 入力のまま（空なら NULL）、`dir` = 対象の親。 コマンド ラインは、32,766 文字まで（`CommandLineTooLong`）
- `cmd`: 入力された引数に `& | < > ^ % !` のいずれかがある（引用符の中も）とき、`PlanError::CmdMeta` を返して実行しない。 対象のパスにも、`cmd_meta_in` の検査を行う。 コマンド ラインは、8,191 文字までとする（外部アプリケーションと同じ）
- `[[launch.apps]]` の定義: `plan_external` と同じ計画（`exe` の存在の確認、`kinds`、`cmd.exe` の特殊文字の検査、長さの上限）を作る。 `args` の中の、入力の埋め込み（`{args}`、`{N}`、`{N:raw}`）を展開する。 `exe` が `.bat`、`.cmd`、`cmd.exe` のときは、入力された引数の全体に、`cmd` と同じ検査を行う。 `{N:raw}` の値に `"` があるとき、または `exe` が `.bat`、`.cmd`、`cmd.exe` で `{N}` の値に `"` があるときは、`PlanError::TypedArgInvalid` を返す
- 履歴: どの方法でも、対象を、引数を除いて `history-ranking` に通知する（要件 6.6 のまま）
- 再読み込み: `[[launch.apps]]` と同時に、`ArgsPolicy` を作り直す。 引数入力のモードの途中で、対象の方法がなくなったときは、引数入力のモードを終了する


### 型

```rust
pub enum ArgsMethod { Open, Cmd, External(ExternalApp) }          // ExternalApp は既存
pub struct ArgsPolicy { /* 拡張子（小文字）→ Vec<ArgsMethod>（methods = [] は、含めない） */ }
impl ArgsPolicy {
    pub fn builtin() -> Self;                                     // 内蔵の既定（exe、com、lnk の Open。 bat、cmd の Cmd）
    pub fn methods_of(&self, target: &Target) -> &[ArgsMethod];   // 該当なし、フォルダー、methods = [] は空
}
pub fn read_args_policy(doc: &ConfigDoc, externals: &[ExternalApp], bag: &mut DiagBag) -> ArgsPolicy;   // [[launch.extensions]]
pub fn plan_args(method: &ArgsMethod, target: &Target, args: &str, fs: &dyn Fs) -> Result<LaunchPlan, PlanError>;
pub fn split_typed_args(text: &str) -> Vec<String>;               // quote.rs。 CommandLineToArgvW と同じ規則
```

`ExternalApp` の `args`（書式）は、文字列の配列のままで、解釈（`{args}`、`{N}`、`{N:raw}`）を、`plan` の展開に足す。 `can_take_args` は、`!methods_of(..).is_empty()` に置き換える。 `plan_args` は、方法を引数に取る。 方法を選ぶ操作（下の「方法の選択」）は、呼び出し側が、選んだ方法を渡すだけで、`plan_args` と設定の形を変えない。 `furler-core` の純粋なロジックだけで構成し、Win32 の呼び出しは、変えない（`shell.rs` の `ShellExecuteExW` を、そのまま使う）。


### 内蔵の方法を一覧に混ぜる

要件 3.15、6.25。 `methods` の要素が、`open` または `cmd`（大文字と小文字、前後の空白を区別しない）のとき、`[[launch.apps]]` の定義ではなく、内蔵の方法（`ArgsMethod::Open`、`ArgsMethod::Cmd`）にする。

- 解決（`args_policy::resolve_methods`）: 要素ごとに、内蔵の名前を先に調べ、一致すれば、その方法を、一覧の現在の位置に加える（同じ方法がすでにあれば、加えない）。 それ以外は、`[[launch.apps]]` の定義を探す（見つからない名前は `launch.ext_method_unknown`、`{path}` を 1 件受け取らない定義とフォルダー専用の定義は `launch.ext_method_unusable` で警告して除く）
- 予約名（`external::RESERVED_METHOD_NAMES`）: `[[launch.apps]]` の `name` が `open`、`cmd` のとき、`launch.name_reserved` を警告し、その定義を無効にする。 理由は、`methods` と `[keys.apps]` が、名前で定義を引くため、同じ名前が、内蔵の方法と定義の両方を指すと、曖昧になるため。 `pick` が、名前で方法を探すときも、`open`、`cmd` は、内蔵の方法だけを指す
- 一覧の表示: `open`、`cmd` の行は、実行ファイルのパスが空で、アイコンも出さない
- 試験（V1）: 混在の順序、重複、大文字と小文字、`cmd` の解決、混在の診断（見つからない名前だけを除く）、`methods = []`、予約名の警告。 実機（V2）: 混在した一覧の順序（`open` を先頭、外部アプリを 2 番目にして、2 番目で実行）


### 方法の選択

要件 6.17〜6.22。 設定の形と `plan_args` の形は、変えない。 呼び出し側（`ui`）が、選んだ方法を渡す。

- 選んだ方法の持ち方: `App` に `args_method: Option<String>`（選んだ方法の名前。 `None` は既定の方法）を持つ。 添字でなく名前で持つ理由は、設定の再読み込みで方法の並びが変わっても、名前で対応づけるためである（要件 6.22）
- 方法の名前: `ArgsMethod::name()`（`Open` は `"open"`、`Cmd` は `"cmd"`、`External` は `[[launch.apps]]` の `name`）。 照合は、大文字と小文字を区別しない
- 選択: `ArgsPolicy::pick(&self, target: &Target, name: Option<&str>) -> Option<&ArgsMethod>`。 `name` に一致する方法、なければ既定の方法（`default_method`）、方法がなければ `None`。 `default_method` は、一覧の最初の内蔵の方法（`Open`、`Cmd`）、なければ先頭。 `ExecuteArgs` が、`methods_of(..).first()` に代えて使う。 理由: 外部アプリケーションの設定が、内蔵の方法より前にあっても、Tab は外部アプリケーションに関係しない引数入力モードに入るため（利用者の要望、2026-12-15）
- 一覧の行: `ArgsMethod::list_row(&self) -> (String, String)`（名前、実行ファイルのパス。 `Open` と `Cmd` は、実行ファイルを持たないため、パスは空）。 `ui` は、これを `ItemInfo { id: 行の番号, name, path, flags: 空, exact: None }` にして、候補の行と同じ書式で描く。 パスの親ディレクトリが `dir`、実行ファイルのアイコンが `icon` になる
- 一覧の状態: `App` に `method_choice: Option<MethodChoice>`（`rows: Vec<ItemInfo>`、`list: ListModel`、`target`（方法を選ぶ対象）、`query_at_start`（通常のモードから入ったときの検索語））。 `ListModel` に、総数だけで作る `ListModel::with_count(rows, total, current)` を足す（移動、ページ、スクロールの実装を共有するため）。 現在の行の初期値は、現在の方法の位置
- 効果の処理（`ui`）: `EnterMethodChoice` は、`App::launcher_target`（引数入力モードでは `args_target`、通常のモードでは、引数を渡せる選択の 1 件）の方法から `method_choice` を作る。 `ConfirmMethodChoice` は、`args_method` を、現在の行の名前にして、`method_choice` を捨てる。 `ExecuteMethodChoice`（通常のモードから入った場合の確定）は、現在の行の名前で `pick` した方法を、引数なし（空の文字列）で `plan_args` に渡して実行し、`args_method` は変えない。 `CancelMethodChoice` は、`method_choice` を捨て、通常のモードから入っていて検索語が変わっていれば、検索し直す。 `Move` は、`method_choice` があるとき、その `list` を動かす
- 初期化: `LeaveArgsMode`、ウィンドウの表示、設定の再読み込みで、`args_method` と `method_choice` を捨てる（`App::clear_args_method`）。 対象を替えても、`args_method` は保つ。 新しい対象に同じ名前の方法がなければ、`pick` が先頭にする（要件 6.20）
- 再読み込み: 既存の規則（通常のモード以外は、通常のモードに戻して、検索語を戻す）に従い、`args_method` と `method_choice` も捨てる（要件 6.22）
- 異常系: 対象に方法がないとき（引数を渡せる 1 件が選択されていない、拡張子に方法がない）は、効果なし。 `Controller` が `ctx.args_method_count` で判定し、`ui` が理由を示す（`ui` 5.9）。 `exe` が存在しない方法も、一覧に出す（選んだ後、実行のときに、存在しないことを示す。 要件 6.11）。 方法が表示する行数より多いときは、スクロールする。 マウスのクリックとダブルクリックは、方法の一覧の間、無視する（キーだけで操作する）
- 試験（V1）: `pick`（名前の一致、大文字小文字、一致なしは既定の方法、方法なしは `None`）、`default_method`（最初の内蔵の方法、内蔵がなければ先頭）、`list_row`、`ListModel::with_count`（移動とスクロール）、`Controller` の遷移（`keybindings-modes`）。 実機（V2）: 一覧の表示、確定、取り消し、方法ごとの起動


### 拡張の余地

- 内蔵の方法を足すときは、`methods` に書ける予約名を足すだけで、既存の設定を変えない。 足した名前は、`[[launch.apps]]` の `name` に使えなくなる
- `[[launch.extensions]]` に、`default`（既定の方法の名前）などのキーを、後から足せる
- 入力の埋め込みを、要素の一部（`--opt={1}`）にも書けるようにする


### 決定と理由

- 起動の方法の定義に、`[[launch.apps]]` を使う。 `name`、`exe`、`args`、`dir`、`kinds` が、すでに揃っており、新しい書式と、読み込みと診断を、増やさずに済む。 同じ定義を、拡張子が違っても、名前で共有できる
- 方法の指定を、`methods`（名前の配列）の 1 つのキーにする。 内蔵の方法（`open`、`cmd`）と外部アプリケーションの名前を、同じ配列に、書いた順で混ぜられ、順序を自由に決められる（外部アプリケーションを既定にして、`open` を 2 番目にもできる）。 方法の種類と名前を別のキーにすると、複数のキーの組み合わせによる無効な設定が生じるため、置かない（`config-redesign` の要件 7）。 内蔵の方法の名前 `open`、`cmd` は予約し、`[[launch.apps]]` の `name` に使えない
- 引数入力を無効にする方法を、空の配列（`methods = []`）の 1 つにする。 無効化の方法を 1 つに保つため、別の無効化のキーや値は置かない
- `ext` と `methods` を、同じテーブルに並べる。 どの拡張子に、どの方法がかかるかが、1 か所で読める。 同じ設定の拡張子は、`ext` の配列にまとめる。 `ext` は、1 つのときは、文字列で書ける。 `methods` は、1 つのときも、配列で書く
- 同じ拡張子の後の定義は、定義の全体を置き換える。 足し合わせると、内蔵の既定や、上の定義の方法を、消せなくなる。 上書きは、同じ拡張子を、`[[launch.extensions]]` に書くだけでできる
- 内蔵の既定は、`exe`、`com`、`lnk` の `open` と、`bat`、`cmd` の `cmd` とする（利用者の指定）。 `lnk` は、PoC-19 で、引数が渡ることを確認した。 `bat` と `cmd` は、`cmd` の検査で、特殊文字の実行を防ぐ
- `cmd` を別の種類にする。 PoC-19 で、`.bat` だけが、引数の `&` を実行した。 `open` と書いても、`.bat` を危険な形で許してしまわないよう、拡張子と種類の対応を、明示する形にする。 自動で決めると、`.py` を `cmd.exe` に関連付けた環境などで、検査が外れる
- 入力の埋め込みは、`{args}`（全体を、そのまま）、`{N}`（N 番目を、1 つの引数として）、`{N:raw}`（N 番目を、引用符なし）にする（`config-redesign` の要件 8）。 空白を含む入力が、既定で、意図せず分割されないようにするため、`{N}` を安全な側にする。 位置ごとに別の引数として入れられ、プログラムが引数を分けるか、1 つとして受け取るかを、選べる。 要素の全体だけに書けるとする規則は、`{paths}` と同じで、引用の規則を単純に保つ
- `{N:raw}` の値に `"` があるとき、実行しない。 引用符なしで差し込むと、引数の区切りが壊れるため。 `{N}` も、`cmd.exe` が解釈する実行ファイル（`.bat`、`.cmd`、`cmd.exe`）では、値の `"` を拒否する。 `cmd.exe` は、C ランタイムの `\"` を解釈せず、`"` で引用符の開閉を切り替えるため
- 入力の分割は、`CommandLineToArgvW` と同じ規則とする。 起動されたプログラムが、引数を同じ規則で分けるため、挙動が一致する
- PowerShell の実行ポリシーは、変えない（`-ExecutionPolicy Bypass` を、例に書かない）。 `.ps1` の既定の関連付けはエディターで、`open` では、引数が実行されないため、`[[launch.apps]]` の定義で、`powershell.exe -File` を使う
- `cmd` の拒否する文字は、`& | < > ^ % !`（位置を問わない）とする。 実機（PoC-19 の `--cmdchars`）で、`& | < >` は解釈され、`%` は引用符の中でも展開され、`^` は引用符の外で消えた。 `( ) @ , ; =` と、対にならない `"` は、そのまま渡るため、拒否しない。 `!` は、既定では解釈されないが、遅延展開を有効にした環境があるため、拒否する
- `open` の `.lnk` は、入力に `cmd.exe` の特殊文字があるときだけ、実行先を読む（`actions/lnk.rs` の `local_target`）。 実行先が `.bat`、`.cmd`、`cmd.exe` のとき、または特定できないとき（固定ドライブでないものを含む）は、拒否する。 実機（PoC-19 の `--lnkbat`）で、実行先が `.bat` と `cmd.exe` のショートカットは、引数の `&` の後ろを実行した。 `.lnk` を一律に拒否しないのは、ブラウザーのショートカットに `&` を含む URL を渡す使い方を残すためである。 実行先が PowerShell などの別の解釈系の場合は、検査しない


### 異常系

- `ext` または `methods` がない（`launch.ext_entry_invalid`）、`ext` の型が文字列でも文字列の配列でもない、`methods` の型が文字列の配列でない（`config.invalid_value`）: その定義を無効にして警告する。 ほかの定義は、有効のまま続ける
- `ext` の要素が不正（空、ドット、ファイル名に使えない文字、空白、制御文字、17 文字以上）: その拡張子を無視して、`launch.ext_invalid` で警告する。 すべて無視されたら、その定義は、何も変えない
- `methods` の名前が、`open`、`cmd`、`[[launch.apps]]` のいずれでもない: その名前を無視して、`launch.ext_method_unknown` で警告する。 有効な方法が 0 件になった定義は、その拡張子を、引数入力のモードに入れない（誤りのまま、既定の方法に戻さない）
- `methods` の名前が、`{path}` を持たない（`{paths}` だけ、または対象を受け取らない）`[[launch.apps]]`、またはフォルダー専用の定義: その名前を無視して、`launch.ext_method_unusable` で警告する
- `methods` の中の名前の重複: 後の名前を無視する（警告しない）
- 同じ拡張子が複数の定義にある: 後の定義が勝つ（警告しない。 内蔵の既定を上書きする用途のため）
- `[[launch.apps]]` の `exe` がない定義は、既存の規則で無効になり、`methods` から参照すると、「名前が不明」の警告になる。 `exe` が存在しない定義は、有効のままで、実行のときに、`ExternalMissing` を示す
- 入力の引数: 引用符が閉じていない入力は、`CommandLineToArgvW` と同じく、残りの全体を 1 つの引数にする。 `{N}`、`{N:raw}` の N 番目がない、入力が空の場合は、その要素を省く。 `{N:raw}` の値に `"` がある場合（`{N}` は、`cmd.exe` が解釈する実行ファイルのとき）は、`PlanError::TypedArgInvalid`。 入力は、最大でも、コマンド ラインの長さの上限（既存の検査）に収まる
- 関連付けが引数を受け取らない種類を、`open` に指定した: Furler は、検出できない（引数が無視される）。 README に、確認の方法と、`[[launch.apps]]` の例を書く
- エラーの文言は、内部のパスと引数の内容を含めない。 引数は、ログに書かない（要件 6.6 のまま）


### 試験

- V1（`furler-core`）: 拡張子の照合（大文字小文字、最後の拡張子、拡張子なし、フォルダー）。 設定の読み込み（内蔵の既定、既定の上書きと無効化、`methods = []`、`ext` の文字列と配列の両方、`ext` の複数、拡張子ごとに別の `methods`、既定の方法（最初の内蔵の方法。 なければ先頭）、後の定義による置き換え、予約名（`open`、`cmd`）の `[[launch.apps]]` の警告と無効化、各異常、名前の解決）。 `plan_args` の方法ごとの `file`、`params`、`dir`、`notify`（`open`、`cmd`、`[[launch.apps]]` の定義）。 `cmd` の拒否（各特殊文字、引用符の中の特殊文字、対にならない引用符の許可、対象のパス、長さの上限）。 入力の分割（空白、引用符、`\"`、閉じない引用符、空）。 埋め込み（`{args}`、`{N}`、`{N:raw}`、`{N:quote}` を書いた定義の無効化、省略、末尾への既定の連結、要素の一部に書いた場合、`{N:raw}` の `"`、`.bat` の `exe` での `{N}` の `"`、検査）
- 変異テスト: `ArgsPolicy`、`plan_args`、入力の分割、設定の読み込みを対象にする。 サンドボックスで実行し、生存は 2 周まで
- V2（実機）: `Tab` で、既定と設定の拡張子だけが引数入力のモードに入り、`methods = []` の拡張子が入らないこと。 試験用の設定で、`.txt` を、`echoargs.exe` の `[[launch.apps]]` で、`{1:raw}` と `{2}` を使って起動し、受け取った引数を確かめる（GUI の試験データの方針: Enter を送ってよいのは、`echoargs.exe` などに限られる設定）。 `open` の引数の渡り方は、PoC-19 の結果で確認済み


## Data Models

本仕様は、永続するデータを持たない。 `Selection` は、実行の間の状態で、最大でも、利用者が選んだ件数（要件 2.6 により、実行できるのは 10 件まで）である。


## Error Handling

### Error Strategy

- 計画の失敗（`PlanError`）: 実行せず、利用者に示す。 部分的な実行をしない（対象リストの件数の超過、外部アプリケーションの制約、長さの超過は、すべて、実行の前に判定する）
- 実行の失敗（`ShellExecuteExW` の失敗）: 対象ごとに記録して、残りの実行を続ける。 失敗の件数と、最初の原因を示す（要件 2.7）。 昇格の確認の取り消しは、失敗として数えない（要件 5.8）
- 対象の消失: 実行しない。 索引から削除する（要件 5.3）。 存在の確認から実行までの間の競合は、`ShellExecuteExW` のエラー（`ERROR_FILE_NOT_FOUND`）で、同じ扱いにする
- クリップボードの失敗: 示すだけで、他の状態を変えない


### Error Categories and Responses

- 利用者への表示: `LaunchError` の定型文と、件数、OS のエラー番号。 パスとファイル名を含めない（`nfr/6.3` の方針に合わせる。 エラー表示の中の項目の名前は、`ui` が、選択の表示で示す）
- 再試行: 実行は、再試行しない（副作用があるため）。 クリップボードの `OpenClipboard` だけ、3 回まで再試行する（副作用がない）
- 資源: 実行のスレッドは、完了で終わる。 実行が長くかかる場合（`ShellExecuteExW` がブロックする）も、UI は影響を受けない


## Testing Strategy

試験の関数名かコメントに、要件の ID（例: `actions/3.5`）を含める。


### Unit Tests（V1）

- T-target（5.1）: `C:\a`、`\\srv\share\a`、相対、名前だけ、`\a`、`C:a`、空、孤立したサロゲートの名前
- T-selection（1.3）: 追加、解除、重複、順序、検索語の変更と無関係であること
- T-quote（3.5、3.6、3.8、6.16）: 入力の分割（空白、引用符、`\"`、閉じない引用符、空）。  PoC の 39 事例（`plain.txt`、空白、連続した空白、`& ^ % ! = ; ,`、全角空白、`-rf.txt`、`{path}`、`"quoted"`、`a"b`、末尾の `\`、UNC、空文字列、日本語、サロゲート ペア、結合文字、`a|b`、`a<b`、`a>b`、`x" & calc & "` など）を、Microsoft の規則の分割関数（試験用に実装）で戻して、元と一致すること。 `force` の動作。 `cmd_meta_in` の各文字。 長さの上限ちょうどと、1 文字超
- T-external（3.1、3.9〜3.11）: 名前なし、重複、`exe` なし、環境変数が未定義、`args` の型の誤り、`{path}`、`{paths}`、未知の `{x}`、`{N:quote}` を書いた定義の無効化、`Accepts` の判定、`exe` が存在しない場合の警告。 名前だけの `exe` の解決（`PATH` の順序、相対の項目とカレント ディレクトリの除外、`PATHEXT` の順、`.cmd` への解決、解決できない名前）
- T-runmode（4.2〜4.4、4.6）: 空、空白だけ、環境変数（定義済み、未定義）、全体が存在するパス（空白を含む）、引用符の先頭、引用符が閉じない、先頭の語、URL、引数の空白の保存
- T-plan（2.4〜2.6、3.2〜3.8、6.2〜6.4、6.10、6.11、6.15、6.16）: 件数 10 と 11、親のないパス、`{path}` に複数の対象、`{paths}`、`.bat` とメタ文字、`.cmd`、長さの超過、作業ディレクトリの既定、`plan_args` の方法ごとの `file`、`params`、`dir`、`notify`（`open`、`cmd`、`[[launch.apps]]` の定義）、`cmd` の拒否（各特殊文字、引用符の中の特殊文字、対にならない引用符の許可、対象のパス、長さ）、`[[launch.apps]]` の入力の埋め込み（`{args}`、`{N}`、`{N:raw}`、省略、末尾への連結）と `exe` の不存在
- T-args-policy（6.1、6.4、6.9、6.12〜6.14）: 拡張子の照合（大文字小文字、最後の拡張子、拡張子なし、フォルダー）、内蔵の既定、既定の上書きと無効化（`methods = []`）、`ext` の文字列と配列、拡張子ごとに別の一覧（`txt` と `md`）、既定の方法（最初の内蔵の方法。 なければ先頭）、後の定義による置き換え、予約名（`open`、`cmd`）の `[[launch.apps]]` の警告と無効化、各設定の誤り、引数が入力のままであること
- T-lnk（5.9）: 公式の実例と同じ配置、Unicode の優先、`LinkInfo` なし、`ForceNoLinkInfo`・`HasDarwinID`・`PreferEnvironmentPath`、非 ASCII・UNC・環境変数、壊れた入力で異常終了しないこと。
- T-report（2.7、5.3、5.5〜5.8、6.6）: 成功と失敗の混在、1223、存在しない対象、履歴への通知が成功だけであること、引数が履歴に渡らないこと、エラーの分類
- T-clip（6.7）: 1 件、複数件、区切りと末尾、サロゲート ペアの名前


### 実機の確認（V2）

利用者が、`tests/gui/verify_actions.ps1` を実行する（`echoargs.exe` の複製だけを起動し、引数、作業ディレクトリ、実行ファイル名で自動で判定する）。 次のうち、スクリプトが扱わない項目（フォルダー、関連付けの各種の拡張子、昇格、長いパス、URL）は、手作業で確かめ、`dist/verify/` に記録する。

- 1、2: 1 件と複数件、実行ファイル、フォルダー、txt、html、png、pdf、lnk の関連付け、10 件と 11 件、失敗が混在する対象リスト
- 3.7、3.10、4、6: `echoargs.rs` を外部アプリケーションにして、受け取った引数が、特殊な名前（空白、`&`、`%`、全角、引用符、末尾の `\`）で一致すること。 存在しない外部アプリケーション。 実行モード（パス、コマンド、URL、引数つき）。 引数入力モード（実行ファイルと、`.txt`）
- 5: 存在しない対象（索引から消えること）、昇格が必要な実行ファイルで「いいえ」を選んだとき（エラーなし、履歴なし）
- 長いパス（`nfr/7.3`）: 260 文字を超えるパスの実行ファイルと文書の実行


### 文書とコードの照合（V3）

- 2.8: `runas` を、コードに含まないこと。 5.4: コマンド ラインの組み立てが、`cmd.exe` と `/c` を含まないこと（`scripts/check_win_api.py` で、文字列 `cmd.exe` と `ComSpec` の使用を検出する。 `scripts/check_actions_safety.py` は、設定された `exe` が `cmd.exe` かを判定する比較 `eq_ignore_ascii_case("cmd.exe")` だけを、起動ではないため、例外にする）


## Security Considerations

- 実行の対象は、索引の項目（ファイル名は、外部入力）と、実行モードの入力（利用者の入力）である。 索引の項目は、絶対パスで、`ShellExecuteExW` の `lpFile` に渡し、引数と別にする。 パスが引数に混ざる外部アプリケーションは、1 つのパスが 1 つの引数になるように引用する。 `cmd.exe` を経由して解釈されるスクリプトと、`cmd.exe` 自体を `exe` に指定した定義は、メタ文字を含むパスを拒否する
- `lpFile` に絶対パスを渡すことで、相対パスや名前だけの検索（カレント ディレクトリや `PATH` の探索）による、意図しない実行を避ける（実行モードの入力は、利用者の意図により、この限りでない）
- 昇格は、OS の確認に任せる。 Furler は、昇格を要求しない


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- 260 文字を超えるパスの `ShellExecuteExW` での実行（`\\?\` の可否）。 扱えない場合は、`nfr/7.3` を修正する案を、利用者に確認する
- `ShellExecuteExW` の `lpParameters` の長さの上限
- `SEE_MASK_NOASYNC` の要否（PoC の指定と同じにする）
- 利用者の目視で、実行したアプリが最前面に出たこと（PoC-08: 6 件すべて）。 他の PC での再確認


## Supporting References

- `docs/specs/actions/research.md`: 調査の記録と設計判断
