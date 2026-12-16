# Design Document

## Overview

本設計は、`config.toml` のスキーマを 0.2.0 で置き換える。 キーの名前と配置を、7 つの最上位セクション（`indexes`、`search`、`history`、`hotkey`、`keys`、`launch`、`ui`）に整理し、旧キーを読まずに診断で案内し、旧設定を新しい構文へ変換するコマンドを足す。

**Purpose**: 設定ファイルを書く利用者が、書く位置と暗黙の上書きに左右されない構造で設定できるようにする。 実装の保守者が、領域ごとに異なる解析の規約と、二重の解析を持たないようにする。
**Users**: 設定を編集する利用者、0.1.x から更新する利用者、設定の読み込みを保守する開発者。
**Impact**: 設定の読み込み（`furler-core` の 8 領域）、診断、`furler-inspect`、既定の設定ファイル、README、実機の確認の設定 136 ファイルを変える。 設定を使う側（検索、索引、描画）の挙動は、要件 6、8、10 が定める 4 点を除き変えない。


### Goals

- 要件 1〜12 の受け入れ基準を満たす
- 領域ごとの読み取りを、新しいキーの名前へ書き換え、旧キーの検出を 1 か所に集める
- 旧設定の変換を、純粋な関数（文字列から文字列）にして、V1 で試験できるようにする
- 設定の全文の解析を 1 回にする


### Non-Goals

- 旧キーの読み込みの互換（要件の範囲外）
- 定義ごとの `watch`、`allow_missing`、インデックス単位の除外、`launcher` ラベル、フォルダーと拡張子なしへの引数入力
- 設定を使う側の挙動の変更（要件 6.5〜6.7、8.1〜8.3、10.1〜10.5 が定める点を除く）
- 変換コマンドでの旧設定のコメントの保持。 変換の出力は、構造から作り直すため、コメントを引き継がない


## Boundary Commitments

### This Spec Owns

- 設定のキーの名前、配置、値の語彙（要件 1、4〜11）
- 旧キーの検出と、診断 `config.migrated_key`（要件 2）
- 旧設定の変換（`furler-inspect --migrate-config`。 要件 3）
- 設定の解析の共通の規約（`Section::get_enum` など。 要件 11）
- 既定の設定ファイルの内容、README の設定の説明、CHANGELOG の 0.2.0 の項（要件 12）
- 診断の ID の接頭辞の変更（`external.*` から `launch.*`）


### Out of Boundary

- 各機能の挙動（索引、検索、実行、描画）。 ただし、要件 6.5〜6.7（`block`、`passthrough`）、8（`{N}` の引用）、10（不透明度の既定）の 3 点は、本設計が変える
- 設定ファイルの共通の規則（`nfr` の要件 5）。 本設計は、旧キーの検出を足す
- 新機能（要件の範囲外の一覧）


### Allowed Dependencies

- `furler-core` の `common`（`config_read`、`diag`、`limits`）。 `furler-core` は、`unsafe` を使わず、OS の API を呼ばない
- `furler-tools` の変換は、`furler-core` の読み取りと `LEGACY_KEYS` に依存する。 `furler` は `furler-tools` に依存しない
- `toml` クレート（`parse` の機能だけ。 `display` と `preserve_order` を有効にしない。 理由: `furler.exe` の大きさの上限 2 MB（`nfr` の要件 3.1）と、ワークスペース全体のビルドでの機能の統合を避けるため）


### Revalidation Triggers

- キーのパスの変更（`furler-tools/src/report.rs`、`redact.rs`、`tests/gui/` の設定とスクリプト、README の例を読む試験が参照する）
- 診断の ID と説明文の変更（`nfr_1_5_*` の試験が、説明文の一意性と ASCII を検査する）
- 指紋の変更（`Definition::canonical()` の形式を変えると、スナップショットが再構築される。 本設計は変えない）
- `Action` の名前の変更（`block`。 `furler-win/src/key_input.rs` が参照する）


## Architecture

### Existing Architecture Analysis

- 設定は、`startup::run` が `config_read::load` で読み、`appconfig::read_all`（70 行）が領域ごとの読み取りを順に呼び、最後に `ConfigDoc::report_unknown` が、読まれなかったキーを警告する
- 読み取りは、`Section` の `get_*`、`subsection`、`items` が、読んだキーのパスを `used` に記録する。 `report_unknown` は、`used` と `skipped` にないキーを `config.unknown_key` にする
- `[index.<名前>]` の書かれた順を得るために、全文を 2 回解析する（`key_order_of`）。 新しい構文では、順序が配列の順で決まるため、不要になる
- 診断の詳細は閉じた列挙型 `Detail`（`diag.rs`）で、設定ファイル由来の文字列は `SafeText` だけで受ける
- 詳しくは、`.claude/memo/issue/T20261216-1_config_redesign_review/inventory_core.md`、`inventory_ui.md`


### Architecture Pattern & Boundary Map

```mermaid
flowchart TD
    Load[config_read load / parse] --> Doc[ConfigDoc]
    Doc --> Legacy[config_legacy report_legacy]
    Legacy --> Readers[領域ごとの読み取り]
    Readers --> Unknown[report_unknown]
    Legacy -. LEGACY_KEYS .-> Migrate[furler-tools migrate]
    Readers --> Settings[AppSettings]
    Migrate --> Inspect[furler-inspect migrate-config]
```

- **Selected pattern**: 旧キーの表（`LEGACY_KEYS`）を 1 か所に置き、読み取りの前に検出する。 領域ごとの読み取りは、新しいキーだけを読む。 変換は、同じ表を共有する
- **Boundary**: 検出（`furler-core`。 読み取り専用）と変換（`furler-tools`。 文字列から文字列）を分ける。 変換のために `toml` の `display` を、`furler-core` に足さない
- **Preserved patterns**: `Section` と `ConfigDoc` の読み済みの印、診断の列挙型、診断 ID の維持
- **Dependency direction**: `furler-tools` → `furler-core`（`config_legacy`、`appconfig`）。 `furler-core` は `furler-tools` を知らない


### Technology Stack

| Layer      | Choice / Version                        | Role in Feature             | Notes                                                    |
|------------|-----------------------------------------|-----------------------------|----------------------------------------------------------|
| 設定の解析 | `toml` 1.2.1（`std`、`serde`、`parse`） | 読み取りと変換の入力        | `display` が無効なため、変換の出力は自前の書き出しで作る |
| 診断       | `furler-core::common::diag`             | `config.migrated_key` ほか  | `Detail::Moved` を足す                                   |
| CLI        | `furler-tools::inspect`                 | `--migrate-config`、`--out` | 手書きの引数解析に足す                                   |
| 試験       | `cargo test`（V1）、PowerShell（V2）    | 受け入れ基準の検証          | 旧設定の fixture を試験データとして残す                  |


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/
├── common/
│   ├── config_read.rs      # 変更: key_order と named_tables を削除、get_enum を追加
│   └── config_legacy.rs    # 新規: LEGACY_KEYS（旧キーの表）、report_legacy
├── index/config.rs         # 変更: [indexes] と [[indexes.index]] を読む
├── rules/config.rs         # 変更: indexes.exclude、match_target、[[indexes.index.definition]]
├── search/{config,query,engine}.rs   # 変更: regex_and の 3 値
├── keys/{config,action,keymap}.rs    # 変更: bindings、block、passthrough、apps
├── actions/{external,args_policy,plan}.rs  # 変更: launch.*、{N} の引用
├── ui/                     # 変更: 3 章の対応表のとおり
└── appconfig.rs            # 変更: read_all の順序、README の例を読む試験
crates/furler-tools/src/
├── migrate.rs              # 新規: 旧設定の変換と、新しい構文の書き出し
├── inspect.rs              # 変更: --migrate-config の解析
└── bin/furler_inspect.rs   # 変更: 実行と出力先の検査
```


### Modified Files

- `crates/furler-core/res/default_config.toml` — 新しいスキーマで書き直す
- `crates/furler-core/src/common/diag.rs` — `Detail::Moved`、`CommonDiag::ConfigMigratedKey`
- `crates/furler-tools/src/report.rs`、`redact.rs` — 参照するキーのパスを更新する
- `crates/furler-win/src/ui/` — `decor_env` を領域別にする（`default_decoration`）、`Action::None` の参照を `Block` へ
- `README.md`、`README_ja.md`、`CHANGELOG.md`、`Cargo.toml`（版 0.2.0）
- `docs/specs/{index,path-rules,search,keybindings-modes,actions,ui,nfr}/requirements.md` と `design.md` — キーのパスを本仕様に合わせる（改訂の一覧は、「他の仕様の改訂」の節）
- `tests/gui/configs/*.toml`（136 ファイル）、`tests/gui/verify_*.ps1` の設定の書き込み — 新しいスキーマへ変換する


## System Flows

### 設定の読み込みと旧キーの検出

1. `read_all` は、`report_legacy(doc, bag)` を、領域の読み取りの前に呼ぶ。 `report_legacy` は、`LEGACY_KEYS` の各項目のパスが、`doc` にあるかを調べる。 あれば、診断を 1 件出し、そのパスを `skip_all` で読み済みにする
2. 領域の読み取りは、新しいキーのパスだけを読む。 旧キーと新しいキーのパスが重なる表（`[keys]`、`[ui.list]`、`[ui.window]`）は、旧キーを `LEGACY_KEYS` が先に読み済みにするため、読み取りは影響を受けない
3. `report_unknown` は、旧キーを読み済みとして扱い、その配下に `config.unknown_key` を出さない（要件 2.5）
4. 新しいインデックスの定義がなければ、`index.none_valid` が出て、インデックスは 0 件になる（要件 2.6。 既定の設定への置き換えをしない）


### 旧設定の変換

1. `furler-inspect --migrate-config <旧ファイル> [--out <出力先>]` は、旧ファイルを、`CONFIG_MAX_BYTES`（1 MiB）までだけ読む
2. `migrate::convert(text)` は、`toml` の `Table` と、`[index.<名前>]` の書かれた順（`DeTable` の `span`）から、新しい構文の文字列と、`# TODO:` の一覧を作る。 構文の誤りは、行を示す誤りにする
3. `--out` がなければ、標準出力へ書く。 `--out` があれば、出力先が存在しないことを確かめ、`create_new` で開いて書く。 書き込みに失敗したら、出力先を削除する


## Requirements Traceability

要件ごとの担当の構成要素を示す。 各基準の要約は、`requirements.md` が正本である。

要件 1 の担当: config_read（二重の解析の削除）、appconfig（`read_all`）、README と既定の設定

- 1.1: Furler は、設定のキーを、最上位のセクション [indexes]、[search]、[…
- 1.2: 利用者が、各セクションを、ファイルの中のどの順序に書いても、Furler は、同じ設定として…
- 1.3: 最上位のセクションの外に、キーを書いた場合、Furler は、そのキーを無視して警告する
- 1.4: Furler は、設定の各キーの名前を、README の設定の説明と、既定の設定ファイルのコ…

要件 2 の担当: config_legacy（`LEGACY_KEYS`、`report_legacy`）、diag（`Detail::Moved`）、index（0 件の起動）

- 2.1: 旧い設定のキーまたはテーブルが、設定ファイルにある場合、Furler は、そのキーを読まず、…
- 2.2: 旧キーの対象は、キーの名前または配置が変わったすべてのキーである。 主なものは、defaul…
- 2.3: 診断は、旧キーの名前と、移行先のキーの名前を、ログに 1 件ずつ出す
- 2.4: 旧キーを見つけた場合、Furler は、状態の行に、旧い設定が見つかったことと、ログを参照す…
- 2.5: 旧い表（テーブル）を見つけた場合、Furler は、その表の配下のキーに、未知のキーの警告（…
- 2.6: 旧い設定だけを持ち、新しいインデックスの定義がない場合、Furler は、インデックスを 0…
- 2.7: 旧い設定と新しい設定のキーが同じファイルに混在する場合、Furler は、新しいキーだけを読…
- 2.8: Furler は、旧い設定ファイルを、自動で書き換えない

要件 3 の担当: migrate（`convert`、`emit`）、inspect（`--migrate-config`、`--out`）

- 3.1: 利用者が furler-inspect --migrate-config <旧ファイル> を…
- 3.2: 利用者が --out <出力先> を付けたとき、Furler は、変換した設定を、指定した出…
- 3.3: Furler は、旧ファイルを書き換えない
- 3.4: 変換できない設定、または、利用者の確認が要る設定がある場合、Furler は、その箇所に #…
- 3.5: 引数のテンプレートは、{N}（無クォート）を {N:raw} に、{N:quote} を {…
- 3.6: none のキー割り当ては、block に変換する
- 3.7: 旧設定を変換した結果は、Furler が、診断なしで読める
- 3.8: 旧ファイルが、設定として読めない場合（構文の誤り）、Furler は、誤りの行を示して、終了…
- 3.9: 旧ファイルの大きさが上限（1 MiB）を超える場合、または旧ファイルが存在しない場合、Fur…
- 3.10: 変換の途中で失敗した場合、Furler は、--out の出力先に、不完全なファイルを残さな…

要件 4 の担当: index/config、rules/config、config_read（`get_enum`）

- 4.1: Furler は、[indexes] に、既定のインデックスの名前（default）と、全体…
- 4.2: Furler は、インデックスを、[[indexes.index]] の表配列で定義する。 …
- 4.3: [[indexes.index]] の要素は、paths（ディレクトリ、ファイルのパス、ワイ…
- 4.4: 利用者が、[[indexes.index]] を、[indexes] の前または後に書いたと…
- 4.5: 定義の照合の対象の指定は、match_target とする。 値は、name または pat…
- 4.6: [[indexes.index]] の exclude を、要素のキーとして書いた場合、Fu…
- 4.7: 全体の除外（[indexes] exclude）の型が不正な場合、Furler は、警告し、…
- 4.8: 既定のインデックスの名前が、定義されたインデックスのいずれにも一致しない場合、Furler …
- 4.9: インデックスの名前の比較は、ASCII の大文字と小文字を区別しない。 Furler は、名…
- 4.10: 新しい構文で定義したインデックスと、現行の構文で定義した同じ内容のインデックスは、同じ指紋に…
- 4.11: [[indexes.index]] と [indexes.index]（表）を混在させた場合…

要件 5 の担当: search/config、query、engine

- 5.1: Furler は、検索の AND の動作を、[search] の regex_and で選ぶ…
- 5.2: 正規表現の AND の項の最大数は、[search] の regex_and_max_ter…
- 5.3: Furler は、検索語の最大の長さ（max_query_chars）の範囲を、現行の 1〜…
- 5.4: Furler は、履歴の設定（[history] の enabled）の名前と挙動を、現行の…
- 5.5: 検索モードの配列（modes）と、種類の並び（kind_order）の名前と値は、現行のまま…

要件 6 の担当: keys/config、action、keymap、`[hotkey]`（変更なし）

- 6.1: Furler は、呼び出しキーの設定（keys、hook_keys、win_tap_guar…
- 6.2: Furler は、キー割り当てを、[keys.bindings] に置く。 キーの表記を左辺…
- 6.3: Furler は、既定の割り当ての範囲（defaults）を、[keys] 直下に置く。 値…
- 6.4: [keys] 直下に、defaults 以外のキー（キーの表記の誤記を含む）を書いた場合、F…
- 6.5: [keys.bindings] の右辺に block を書いたとき、Furler は、そのキ…
- 6.6: [keys.bindings] の右辺に passthrough を書いたとき、Furler…
- 6.7: [keys.bindings] の右辺に none を書いた場合、Furler は、その指定…
- 6.8: block と passthrough の指定が、IME で変換中の間の挙動、文字を入力する…
- 6.9: Furler は、外部アプリケーションを呼び出すキー割り当てを、[keys.apps] に置…
- 6.10: [keys.apps] の右辺の none は、アプリケーションの名前として扱う。 Furl…
- 6.11: 呼び出しキーの keys と hook_keys の両方が空の場合、Furler は、現行ど…

要件 7 の担当: actions/external、args_policy、diag の ID

- 7.1: Furler は、外部アプリケーションを、[[launch.apps]] の表配列で定義する…
- 7.2: Furler は、拡張子ごとの引数入力の方法を、[[launch.extensions]] …
- 7.3: methods の要素は、内蔵の方法（open、cmd）、または [[launch.apps…
- 7.4: methods を書いた拡張子では、Furler は、書いた方法だけを使い、内蔵の既定の方法…
- 7.5: 同じ拡張子の定義が複数ある場合、Furler は、後の定義が、前の定義を置き換える。 拡張子…
- 7.6: 拡張子の指定が不正な場合（.txt の先頭のピリオド、*.txt のワイルドカードなど）、F…
- 7.7: Tab を押したときの既定の方法は、methods の中の最初の内蔵の方法とし、内蔵の方法が…
- 7.8: 方法が 1 つだけの拡張子でも、Furler は、External Launcher のモー…
- 7.9: 内蔵の既定（exe、com、lnk は open。 bat、cmd は cmd）は、[[la…
- 7.10: 外部アプリケーションの診断の ID の接頭辞は、launch. とする。 診断の詳細は、新し…
- 7.11: methods に、open、cmd、[[launch.apps]] の name のいずれ…

要件 8 の担当: actions/plan、external（`TypedRef`）

- 8.1: args の要素に、{N}（N は入力の番号）を書いたとき、Furler は、その値を、必要…
- 8.2: args の要素に、{N:raw} を書いたとき、Furler は、その値を、引用せずに差し…
- 8.3: {N:quote} を書いた場合、Furler は、その要素を無効な指定として警告し、旧い書…
- 8.4: cmd.exe で解釈される実行ファイル（.bat、.cmd）に渡す引数は、{N} を含めて…
- 8.5: 引数の要素の一部に、{paths}、{args}、{N}、{N:raw} を書いた場合、Fu…
- 8.6: {path}、{paths}、{args} の挙動は、現行のまま維持する

要件 9 の担当: ui/settings、rowfmt、theme、decor、furler-win の `decor_env`

- 9.1: Furler は、アイコンの設定を、[ui.icons] に置く（現行の icon_* の接…
- 9.2: Furler は、読めない対象の警告の設定を、[ui.warnings] に置く
- 9.3: Furler は、候補の行数（rows）を、[ui.list] に置く
- 9.4: Furler は、候補の行の書式と装飾の既定（旧 [ui.row]）を、[ui.list] …
- 9.5: Furler は、既定の装飾（旧 [ui.row] defaults）を、候補の行（[ui.…
- 9.6: Furler は、背景の素材と透過の設定（旧 [ui.window] の backdrop、…
- 9.7: Furler は、領域ごとの不透明度（[ui.input]、[ui.list]、[ui.st…
- 9.8: Furler は、選択行の設定（旧 selected_*、selection_*、[ui.l…
- 9.9: 色の設定のキー hover（旧 [ui.list.colors] hover）は、hover…
- 9.10: Furler は、ここに挙げた以外の UI のキー（フォント、色、ウィンドウの位置と枠、入力…
- 9.11: 旧 UI の全キーに、新しい配置または「変更なし」を割り当てた対応表を、設計に載せる。 対応…

要件 10 の担当: ui/style（`resolve_opacity`、`resolve_spacing`）、theme、settings

- 10.1: 領域の背景色（または全体の背景色）が指定され、その領域の不透明度が指定されていない場合、Fu…
- 10.2: 領域の不透明度が指定されている場合、Furler は、指定した値を使う（現行と同じ）
- 10.3: classic スタイルの一覧と状態の行の既定の不透明度は、modern と同じに、ライトで…
- 10.4: classic スタイルで、背景の素材を使わない場合、一覧と状態の行の見た目は、不透明度の既…
- 10.5: [ui.window] border_width が指定されていて、[ui.input] b…
- 10.6: 不透明度の指定が、背景の素材または透過を使っていないために効かない場合、Furler は、現…

要件 11 の担当: config_read（`get_enum`、`get_auto_or_int`、`get_str_or_array`）、ui の列挙値の読み取り

実装での差異（タスク 6.6、6.7）: UI の列挙値（スタイル、角、背景の種類、テーマ、アイコンの縮小、選択の指標、要素の `type`、省略位置、規則の `match`、色の名前と `auto`）は、各型の `from_name`（または同等の関数）が、前後の空白の除去と ASCII の大文字小文字の無視を行い、`get_enum` を経由しない。 未知の値の警告の ID は、領域ごとの既存の ID（`ui.color_invalid`、`ui.row_invalid` など）のままである。 挙動（受理する語、警告する語）は、要件 11 と同じで、`appconfig.rs` の試験が全領域で固定する

- 11.1: 固定の語彙の列挙値（theme、style、corner、backdrop の種類、icon…
- 11.2: 自由な文字列（フォントの名前、パス、索引の名前、正規表現、prefix、suffix、tex…
- 11.3: 色の値は、#RRGGBB の 16 進の大文字と小文字を区別せず、色の名前（dim、acce…
- 11.4: フォントの名前（face、cjk_face）は、単一の文字列、または文字列の配列で書ける。 …
- 11.5: 未知の列挙値の場合、Furler は、その項目だけを既定値にして警告する（nfr の要件 5…

要件 12 の担当: default_config.toml、README、CHANGELOG、`Cargo.toml`、`tests/gui/`

- 12.1: 既定の設定ファイル（初回に作成するファイル）は、新しいスキーマで書く。 既定の内容を読んだ結…
- 12.2: 既定の設定ファイルの内蔵の文字列は、診断なしで読める
- 12.3: README（英語と日本語）の設定の説明、設定の例、キーの表は、新しいスキーマで書く。 RE…
- 12.4: README は、0.1.x からの移行の手順（旧キーの診断、--migrate-confi…
- 12.5: CHANGELOG は、0.2.0 の破壊的な変更を、移行の手順とともに記載する
- 12.6: 既定の設定ファイルのコメントに書かれた値の範囲は、実装の範囲と一致する
- 12.7: Furler は、版を 0.2.0 とする
- 12.8: 実機の確認（tests/gui/configs/ の設定を含む）で使う設定は、新しいスキーマ…


## Components and Interfaces

### core

#### config_legacy（`common/config_legacy.rs`）

旧キーの表と、検出を持つ。 OS に依存しない。

```rust
pub struct LegacyKey {
    /// 旧キーまたは旧い表のパス（`.` 区切り。 例: `ui.window.backdrop`）。
    pub old: &'static str,
    /// 移行先の案内（例: `ui.backdrop.type`）。 診断の詳細に出す。
    pub new: &'static str,
    /// 旧キーとみなす値の型。 新しいスキーマが、同じパスを別の型で使う場合だけ限る。
    pub when: LegacyWhen,
}

pub enum LegacyWhen {
    /// 値の型によらず、旧キーである。
    Always,
    /// 値が真偽値のときだけ、旧キーである（`search.regex_and`、`ui.icons`）。
    Bool,
}

pub static LEGACY_KEYS: &[LegacyKey];

/// 旧キーを検出して、診断を出し、読み済みにする。
pub fn report_legacy(doc: &ConfigDoc, bag: &mut DiagBag);
```

- 同じパスの型の衝突: `search.regex_and`（旧は真偽値、新は文字列）と `ui.icons`（旧は真偽値、新は表）は、値が真偽値のときだけ旧キーとして診断する（`LegacyWhen::Bool`）。 そうしないと、旧設定が、移行の案内でなく、型の誤り（`config.invalid_value`）になる
- 粒度: 表（`index`、`external`、`args_ext`、`keys.external`、`ui.row`）は、表全体で 1 件の診断にする。 子のキーを個別に報告しない。 表の中のキーが移るもの（`ui` の `icon_*`、`ui.window` の 4 キー、`ui.list` の選択のキー、`ui.colors` の選択の色）は、キーごとに 1 件にする
- `[keys]` 直下: `defaults`、`bindings`、`apps` 以外のキーのうち、`parse_chord` が成功するキーは、旧い割り当てとして、キーごとに 1 件の診断（`new` は `keys.bindings`）を出す。 成功しないキーは、旧キーでなく、通常の未知のキーとして、`report_unknown` が扱う
- 診断: `CommonDiag::ConfigMigratedKey`（ID `config.migrated_key`、`Warn`）。 詳細は `Detail::Moved { old: SafeText, new: &'static str }`。 画面は、同じ ID を 1 回だけ表示する（`DiagKind::id` の既存の規則）。 ログは、1 件ずつ書く（要件 2.3、2.4）
- 前提: 呼び出しは、`read_all` の先頭 1 回だけである。 `report_legacy` は、新しいキーを読まず、旧キーの存在だけを調べる


#### config_read（`common/config_read.rs`）

- 削除: `key_order`、`key_order_of`、`named_tables`、`is_table("index")` の経路（二重の解析。 要件 1 の目的）。 `is_table` は `ui/settings.rs` の移行後に不要になれば削除する
- 追加: `Section::get_enum<T: Copy>(&self, key: &str, names: &[(&str, T)], bag) -> Option<T>`。 値を `trim` し、ASCII の大文字と小文字を区別せずに、`names` と照合する。 一致しない文字列は、`config.invalid_value` にして、`None` を返す。 文字列でない値も、`config.invalid_value` にする（要件 11.1、11.5）
- 変更: `get_auto_or_int` は、`auto` を、`trim` と大文字と小文字の区別なしで読む。 `get_str_or_array` を、`face` と `cjk_face` の読み取りに使う（要件 11.4）。 空の文字列は、`config.invalid_value` にする


#### インデックスと除外（`index/config.rs`、`rules/config.rs`）

- `read_indexes` は、`doc.section("indexes")` の `default` と、`[[indexes.index]]` を読む。 `index/config.rs:54` の `top.get_opt_str("default_index")` は、`indexes.default` に変える
- `read_global_exclude` は、`indexes.exclude` を読む。 診断の詳細のキーの名前は、`indexes.exclude[i]` にする。 型が不正な場合は、`config.invalid_value` を出し、空の除外を使う（要件 4.7。 現行の挙動）
- 要素は、`name`、`search_target`、`paths`、`[[indexes.index.definition]]` を読む。 要素の `exclude` は読まない。 読まれないため、`report_unknown` が未知のキーとして警告する（要件 4.6）。 `[[indexes.index]]` の後ろに書いた `[indexes] exclude` が、要素のキーになる事故も、同じ警告で検出する
- 定義は、`match` の代わりに `match_target` を読む。 ほかのキー（`dir`、`include`、`exclude`、`recurse`、`hidden`、`system`、`follow_links`、`include_dirs`）は、名前も挙動も変えない
- 指紋: `Definition::canonical()` の形式は変えない。 キー名は、指紋に入らない（要件 4.9、4.10）
- `[[indexes.index]]` と `[indexes.index]`（表）の混在は、TOML の構文の誤りであり、`config.syntax`（`nfr` の要件 5.4）になる（要件 4.11）


#### 検索（`search/config.rs`、`query.rs`、`engine.rs`）

- `SearchConfig` の `regex_and: bool` と `regex_and_bracket: bool` を、列挙型 `RegexAnd { Off, Space, BracketAware }` の 1 つにする。 読み取りは `get_enum`（値 `off`、`space`、`bracket_aware`）。 既定は `Off`
- `regex_and_max_terms` は、名前と範囲（1〜1000）を維持する。 `Off` のときに書かれていたら、`search.regex_and_unused`（`Warn`）を出す（要件 5.2）
- `parse_query`（`query.rs:107-128`）と `engine.rs` の比較は、`RegexAnd` で判定する。 `BracketAware` は、現行の `regex_and_bracket = true` と同じ動作である
- `max_query_chars`、`modes`、`kind_order`、`[history] enabled` は、名前と挙動を変えない（要件 5.3〜5.5）。 `default_config.toml` のコメント `(1-1000000)` は、`(1-1024)` に直す


#### キー（`keys/config.rs`、`action.rs`、`keymap.rs`）

- `read_keys` は、`[keys]` の `defaults` と、`[keys.bindings]`、`[keys.apps]` を読む。 `[keys]` 直下の `defaults` 以外のキーは、読まない（要件 6.4）。 `read_hotkey_settings` と `[hotkey]` は、変更しない（要件 6.1、6.11）
- `Action::None` を `Action::Block` に改名する。 `Action::name()` は `"block"` を返す。 `[keys.bindings]` の値の語彙は、機能名、`block`、`passthrough` である
- `passthrough`: `build_keymap` で、ユーザーの `passthrough` のキーを、既定の割り当てから除く。 割り当てのないキーは、現行どおり、入力欄に渡る（要件 6.6）。 `block` は、キーマップに `Block` として残り、遮断する（要件 6.5）
- `none`: `[keys.bindings]` の値が `none` のとき、その指定を無効にして、`keys.none_removed`（`Warn`。 説明文は「`block` または `passthrough` を使う」）を出す（要件 6.7）
- 修飾キーのない文字入力のキー、IME の変換中、重複の判定（`keys.printable_only`、`keys.duplicate`）は、`block` と `passthrough` に、現行の `none` と同じ規則を適用する（要件 6.8）。 重複は、`block` と `passthrough` が同じキーに現れたら、値が異なるため、そのキーの指定を無効にして警告する
- `[keys.apps]`: 現行の `[keys.external]` の読み取り（`read_binding`）と、名前の照合を、パスだけ変えて使う（要件 6.9）。 値の `none` は、アプリの名前として照合する（要件 6.10）


#### 外部起動と引数入力（`actions/external.rs`、`args_policy.rs`、`plan.rs`）

- `read_externals` は、`[[launch.apps]]` を読む。 キー（`name`、`exe`、`args`、`dir`、`kinds`）は変えない。 診断の ID の接頭辞を、`external.` から `launch.` にする（`launch.name_invalid`、`launch.name_reserved`、`launch.exe_missing`、`launch.exe_not_found`、`launch.placeholder_partial`）。 診断の詳細のキーは、`launch.apps[i]` にする（要件 7.1、7.10）
- `read_args_policy` は、`[[launch.extensions]]` を読む。 要素は `ext`（文字列または配列。 `get_str_or_array`）と `methods`（文字列の配列）。 `use`、`external_name`、`args_input` は、読まない。 診断の ID の接頭辞を、`args_ext.` から `launch.ext_` にする（要件 7.2、7.10）
- `methods` の各要素は、`open`、`cmd`（内蔵）、または `[[launch.apps]]` の `name`（現行の `external_name` の照合規則）。 解決できない要素は、その要素だけ無視して、`launch.ext_method_unknown`（`Warn`）を出す（要件 7.11）。 空の配列は、その拡張子の引数入力を無効にする（要件 7.3）
- 既定の方法: `methods` の最初の内蔵の方法、なければ先頭（`args_policy.rs:103-110`。 要件 7.7）。 内蔵の既定（`exe`、`com`、`lnk` は `open`、`bat`、`cmd` は `cmd`）は、書かれていない拡張子に使う。 書かれた拡張子は、書かれた `methods` だけを使い、既定を残さない（要件 7.4、7.9）
- 重複: 後の定義が、前の定義を置き換える。 拡張子の比較は、ASCII の大文字と小文字を区別しない（要件 7.5。 `[[launch.extensions]]` は配列のため、書かれた順が保たれる）
- 拡張子の誤り（先頭の `.`、`*`、空）は、その定義だけを無効にして、`launch.ext_invalid` を出す（要件 7.6）
- 方法が 1 つの拡張子でも、External Launcher のモードに入れる（現行の挙動。 `app.rs` の `single_runnable`。 変更しない。 要件 7.8）


#### 引数のテンプレート（`actions/plan.rs`、`external.rs`）

- `TypedRef` の `quote: bool` を `raw: bool` に反転する。 `{N}` は `Piece::Arg`（必要なときだけ引用し、1 つの引数として渡す）、`{N:raw}` は `Piece::Raw`（引用せず差し込む。 値に `"` があれば実行しない。 空の値は要素を省く）にする（要件 8.1、8.2）
- `{N:quote}` は、未知の指定のため、`has_partial_placeholder` と同じ走査で検出し、その `[[launch.apps]]` の定義を無効にして、`launch.placeholder_quote`（`Warn`。 説明文は「`{N:quote}` is no longer supported; use `{N}`」）を出す。 理由: 外部アプリケーションへ、`{1:quote}` の文字をそのまま渡すのは、誤った引数の起動になるため（要件 8.3）
- 要素の一部に、`{paths}`、`{args}`、`{N}`、`{N:raw}` を書いたときは、現行と同じく、展開せず、`launch.placeholder_partial` を出す。 定義は有効のまま残す（要件 8.5）
- `.bat`、`.cmd` の特殊文字の検査、`cmd.exe` で解釈される実行ファイルでの `"` の拒否、`cmd.exe` を経由しない起動は、変えない（要件 8.4、8.6）。 `argv_quote(arg, script)` の引用は、`{path}` と同じ規則である


#### UI（`ui/`）

旧キーと新しい配置の対応は、「UI のキーの対応表」の節に置く。 変更する読み取りは、`settings.rs` の `read_ui`、`read_window`、`read_list`、`read_status`、`read_row_options`、`rowfmt.rs` の `read_format`、`theme.rs` と `wincolor.rs` の色の読み取りである。

- アイコン: `read_ui` の `icons`、`icon_*` を、`[ui.icons]` から読む（`enabled`、`size`、`min_size`、`scaling`、`cache_entries`、`cache_dir`）。 警告: `[ui.warnings]` の `unreadable`、`unreadable_seconds`。 `UiSettings` のフィールドの名前は、変えない（呼び出し元の変更を避ける）
- 一覧: `rows`、`default_decoration`、`allow_plain_extension`、`[[ui.list.line]]` を、`[ui.list]` から読む。 `read_row_options` の表の名前 `"row"` を `"list"` に変え、`read_format` の節の名前を `"list"`（診断のキーは `ui.list.line`）にする。 `default_decoration` は、`[ui.list]` と `[ui.status]` に、真偽値で置く。 `RowOptions` を領域別に持ち、`paint.rs` の `decor_env` が、候補の行には一覧の値、状態の行には状態の値を渡す（要件 9.5）
- 背景: `[ui.backdrop]` の `type`、`background_opacity`、`margin_opacity`、`window_opacity` を、`read_window` から切り出して読む。 `WindowSettings` の対応するフィールドは、そのまま使う。 領域別の不透明度は、`[ui.input]`、`[ui.list]`、`[ui.status]` に残す（要件 9.6、9.7）
- 選択: `[ui.list.selection]` の `background`、`foreground`、`background_opacity`、`background_strength`、`indicator`、`indicator_width`、`indicator_color`。 `[ui.colors]` の `selected_*` は、`[ui.list.selection]` に統合する（選択を持つ領域は一覧だけ）。 `ColorKeys::selection` を削除する。 色のキー `hover` は `hover_background` にする（要件 9.8、9.9）
- 変更しないキー: `ui.font`、`ui.colors`（選択を除く）、`ui.window` の `padding`、`border_width`、`gap`、`corner`、`remember_position`、`title_bar`、`ui.input`、`ui.input.label`、要素の規則、`ui.status` の `visible`、`row_padding`、`line_spacing`（要件 9.10）


#### UI の不透明度（`ui/style.rs`、`theme.rs`、`settings.rs`）

- `resolve_opacity` の引数 `colors: &UserStyle` を削除し、`global_bg`、`by_color` を削除する。 `UserColors::has_background`（`theme.rs`）と `InputUserColors::has_background` は、使われなくなるため削除する（要件 10.1、10.2）
- `layer_dark: Option<bool>` は、2 つの役を持つ。 役 1: 一覧と状態の既定の層（ライト 50、ダーク 30）の選択。 役 2: 選択行が一覧の不透明度に追従するか（`modern` または `transparent` のときだけ）。 役 1 は、`classic` でも常に値を持つ（要件 10.3）。 役 2 は、`classic` の素材を使うときに追従させない現行の挙動（要件 `ui/16.13`）を保つため、別の入力 `selected_follows_list: bool`（`style == Modern || backdrop == Transparent`）にする。 `UiSettings::layer_dark` は、役 1 だけを返す
- `classic` の一覧と状態の既定の不透明度は、層の既定（50、ダーク 30）にする。 素材がないときは、現行どおり、すべて 100 である（要件 10.4。 `resolve_opacity` の先頭の分岐）
- `resolve_spacing` の `input_border` は、`user.input_border.unwrap_or(d.input_border)` にする。 `window_border` は、入力の枠へ波及しない（要件 10.5）
- 不透明度の指定が、素材または透過を使っていないために効かない場合の警告（`ui.opacity_ignored`）は、変えない（要件 10.6）


### tools

#### migrate（`furler-tools/src/migrate.rs`）

```rust
pub struct Converted {
    pub text: String,            // 新しい構文の設定
    pub todos: Vec<String>,      // `# TODO:` の本文（出力にも書く）
}

pub enum ConvertError {
    Syntax { line: u32 },        // 構文の誤り（行番号つき）
    TooLarge,                    // 1 MiB を超える
}

pub fn convert(old_text: &str) -> Result<Converted, ConvertError>;
```

- 変換は、`toml` の `Table`（値）を新しい配置の木に組み替えて、自前の書き出し（`emit`）で文字列にする。 文字列は、バックスラッシュを含み、`'` と制御文字を含まないとき、リテラル文字列（`'...'`）で書く。 そうでなければ、基本文字列（`"..."`）で書く。 配列の表は `[[...]]`、表は `[...]` で書く。 出力の順序は、固定する（`indexes`、`search`、`history`、`hotkey`、`keys`、`launch`、`ui`）。 表の中のキーの順序は、辞書順である。 `[index.<名前>]` の順序は、`DeTable` の `span` で得て、配列の順にする
- 変換の規則（旧キーごと）は、「設定の対応表」の節に置く。 規則を持たない旧キー（表にあるが、変換が定義されないもの）は、0 件にする。 試験が、`LEGACY_KEYS` の全項目を検査する
- `# TODO:` を付ける場合: `use = "external"` で `external_name` がない `[[args_ext]]`（無効な旧設定）、背景色の指定で不透明化を保つために足した不透明度（素材を使わない構成では、警告になり得る旨）、旧設定の構文の誤りのキー
- 旧設定が読めない（構文の誤り）場合は、`ConvertError::Syntax` を返す。 `furler-inspect` は、行を示して、終了コード 1 で終了する（要件 3.8）


#### inspect（`inspect.rs`、`bin/furler_inspect.rs`）

- `Options` に `migrate_config: Option<PathBuf>` を足す。 `--migrate-config <旧ファイル>` は、ほかの対象（スナップショット、履歴）と同時に指定できない（使い方の誤りとして、終了コード 2）
- `--out <出力先>` は、`--migrate-config` のとき、出力先が存在すれば、書かずに、エラー（終了コード 1）にする。 存在しなければ、`OpenOptions::create_new(true)` で開き、全文を書く。 書き込みに失敗したら、`remove_file` で削除する（要件 3.2、3.10）。 `--out` を持たないほかの用途（現行の `--out`。 既存ファイルを上書きする）は、変えない
- 旧ファイルの読み込みは、`CONFIG_MAX_BYTES + 1` バイトまでにして、超えれば、終了コード 1 で終了する。 存在しない場合も、終了コード 1 にする（要件 3.9）
- 旧ファイルを書き換えない（開くのは、読み取りだけ。 要件 3.3）


## 設定の対応表

「旧 → 新」の完全な表である。 UI 以外（44 キー）は 1 節、UI（105 キー）は 2 節に置く。


### 1. UI 以外

- `default_index` → `indexes.default`
- `index_exclude`（要素の形は同じ） → `indexes.exclude`
- `[[index]]` と `[index.<名前>]` → `[[indexes.index]]`。 `[index.<名前>]` の `<名前>` は `name` にする。 書かれた順を保つ
- `index.name`、`index.search_target`、`index.paths` → 同名（`indexes.index.*`）
- `[[index.definition]]` → `[[indexes.index.definition]]`。 `match` → `match_target`。 ほかのキーは同名
- `search.regex_and`（真偽）と `search.regex_and_bracket`（真偽） → `search.regex_and`（`off`、`space`、`bracket_aware`）。 `false` は `off`、`true` と `bracket` なしは `space`、`true` と `bracket` ありは `bracket_aware`。 `regex_and = false` で `regex_and_bracket = true` のときは、`off`（現行は効かない）
- `search.regex_and_max_terms` → 同名
- `search.modes`、`search.max_query_chars`、`search.kind_order`、`history.enabled` → 同名
- `hotkey.*` → 同名（変更なし）
- `keys.defaults` → 同名
- `keys."<キー>" = <機能名>` → `keys.bindings."<キー>"`。 `none` → `block`
- `keys.external."<キー>"` → `keys.apps."<キー>"`
- `[[external]]` → `[[launch.apps]]`。 `args` の中の `{N}` → `{N:raw}`、`{N:quote}` → `{N}`
- `[[args_ext]]` → `[[launch.extensions]]`。 `ext` は同じ。 `methods` は、次の規則で作る。 `args_input = false` は `[]`。 `use = "open"` は `["open"]`。 `use = "cmd"` は `["cmd"]`。 `use = "external"` は `external_name`（文字列は 1 要素の配列にする）。 `use` がなく `args_input` が真のとき、または `use = "external"` で `external_name` がないときは、`# TODO:` を付けて出力しない


### 2. UI

旧キー 105 のうち、次の 26 キーが移る。 ほかの 79 キーは、名前と配置を変えない（要件 9.10）。

- `ui.icons` → `ui.icons.enabled`。 `ui.icon_size`、`icon_min_size`、`icon_scaling`、`icon_cache_entries`、`icon_cache_dir` → `ui.icons.size`、`min_size`、`scaling`、`cache_entries`、`cache_dir`
- `ui.unreadable_warning`、`unreadable_warning_seconds` → `ui.warnings.unreadable`、`unreadable_seconds`
- `ui.rows` → `ui.list.rows`
- `ui.window.backdrop`、`background_opacity`、`margin_opacity`、`window_opacity` → `ui.backdrop.type`、`background_opacity`、`margin_opacity`、`window_opacity`
- `ui.row.defaults`（`all`、`none`） → `ui.list.default_decoration` と `ui.status.default_decoration`（`all` は真、`none` は偽）。 `ui.row.allow_plain_extension` → `ui.list.allow_plain_extension`。 `[[ui.row.line]]` → `[[ui.list.line]]`
- `ui.colors.selected_background`、`selected_foreground`、`ui.list.colors.selected_background`、`selected_foreground` → `ui.list.selection.background`、`foreground`。 両方が書かれていれば、一覧の指定を使う（現行の優先順位）
- `ui.list.colors.indicator` → `ui.list.selection.indicator_color`
- `ui.list.selected_background_opacity`、`selected_background_strength`、`selection_indicator`、`selection_indicator_width` → `ui.list.selection.background_opacity`、`background_strength`、`indicator`、`indicator_width`
- `ui.list.colors.hover` → `ui.list.colors.hover_background`

背景色の指定による不透明化（旧）を保つ変換: 旧設定が、背景の素材または透過（`ui.window.backdrop` が `mica`、`acrylic`、`mica_alt`、`transparent`）を書き、領域（入力、一覧、状態）または全体の背景色を書き、その領域の不透明度を書いていないとき、変換は、その領域の `background_opacity = 100` を足し、`# TODO:` を付ける。 全体の背景色が書かれ、全体のマージンの不透明度が書かれていないときは、`ui.backdrop.margin_opacity = 100` を足す。 旧設定の見た目を保つためである。 背景の種類を書いていない旧設定（既定の素材は、スタイルと OS の対応で決まる）では、不透明度を足さず、背景色の不透明化が失われること、必要なら不透明度を書くことを、`# TODO:` に書く。 そうすることで、素材を使わない構成の変換結果が、`ui.opacity_ignored` の警告にならない


## 診断

### 新しい診断

- `config.migrated_key`（`Warn`）: 旧キーを検出した。 詳細は、旧キーと移行先。 画面は 1 回だけ、ログは 1 件ずつ
- `keys.none_removed`（`Warn`）: `[keys.bindings]` の `none`
- `search.regex_and_unused`（`Warn`）: `regex_and = "off"` のときの `regex_and_max_terms`
- `launch.placeholder_quote`（`Warn`）: `{N:quote}`
- `launch.ext_method_unknown`（`Warn`）: `methods` の解決できない要素


### 名前を変える診断

- `external.*` → `launch.*`（5 件）。 `args_ext.*` → `launch.ext_entry_invalid`、`launch.ext_invalid`、`launch.ext_method_unknown`、`launch.ext_method_unusable`（`external_name_ignored` は、`external_name` が廃止されるため、削除する）。 `keys.defaults_invalid` と `hotkey.win_tap_invalid` は、共通の `get_enum` の `config.invalid_value` に置き換わり、削除する
- 詳細に含まれるキーの名前（`index[i].name`、`index_exclude[i]`、`hotkey.*`、`keys.external`、`external[i]`、`args_ext[i]`）は、新しいキーの名前にする。 `hotkey.*` の ID は変えない
- `NO_CALL_KEY_HINT`（`keys/config.rs:102`）の文は、`[hotkey]` を維持するため、変えない


### 画面の表示

旧設定でインデックスが 0 件の場合は、`index.none_valid` と `config.migrated_key` が、状態の行に出る。 説明文は、移行の手順（`furler-inspect --migrate-config`）を示す。 既存の 1 回だけ表示する規則により、2 件が並ぶ


## Error Handling

### Error Strategy

- 旧キーの検出は、診断を出すだけで、動作を止めない。 検出の失敗は、起こり得ない（表の照合だけ）
- 変換は、失敗時に、出力先を残さない。 部分的な出力を、標準出力へも書かない（変換の全体が終わってから書く）


### Error Categories and Responses

- 入力: 旧ファイルがない、大きすぎる、UTF-8 でない、構文の誤り → 理由を標準エラー出力に書き、終了コード 1
- 使い方の誤り（引数の組合せ）→ 使い方を示し、終了コード 2
- 出力先: 存在する、書けない → 書かず、終了コード 1。 書き込みの途中の失敗 → 削除して、終了コード 1
- 変換できない旧設定 → `# TODO:` を出力に付けて、変換は続ける
- 変換の入力が、ディレクトリ、または通常のファイルでない場合は、読めないとして、終了コード 1 にする。 出力先の親ディレクトリがない場合は、書けないとして、終了コード 1 にする。 出力先が入力と同じファイルの場合は、出力先が存在するため、書かない
- 利用者へ見せる文に、内部の情報（絶対パス以外の内部の状態）を含めない。 パスは、利用者が指定した引数をそのまま示す


## Testing Strategy

### Unit Tests（V1）

- 旧キーの検出（要件 2）: `LEGACY_KEYS` の全項目について、旧キーを含む設定を読み、`config.migrated_key` が 1 件出て、`config.unknown_key` が出ないこと。 旧い表の配下の子が、警告を出さないこと。 新旧の混在で、新しいキーだけが読まれること。 旧設定だけでは、インデックスが 0 件であること
- 変換（要件 3）: 旧設定の fixture（現行の既定の設定、`tests/gui/configs/` の代表 12 ファイル、README の旧い例）を `convert` し、出力が、診断なしで読めること。 `LEGACY_KEYS` の全項目が、変換の規則を持つこと。 `{N}` と `{N:quote}` の変換、`none` の変換、`args_ext` の `methods` の変換、背景色の不透明化の保持
- 変換の入力の誤り: 構文の誤り（行番号）、1 MiB の超過、存在しない入力。 出力先が既存のとき書かないこと。 書き込みの失敗で出力先が残らないこと（書き込めない出力先を使う）
- インデックス（要件 4）: `[indexes]` の位置の自由（前後）、`name` の大文字と小文字の重複、既定の名前の不一致、要素の `exclude` の警告、全体の除外の型の誤り、`paths` の挙動、指紋が旧構文と同じこと（旧構文の fixture と、新構文の fixture で、同じ `Definition::canonical()`）
- 検索（要件 5）: `regex_and` の 3 値と、`off` での `regex_and_max_terms` の警告、`max_query_chars` の範囲
- キー（要件 6）: `[keys]` 直下の誤記が未知のキー、`block` と `passthrough` の挙動（キーマップの結果）、`none` の拒否、重複の規則、IME の変換中の規則、`[keys.apps]` の名前の照合
- 外部起動（要件 7、8）: `methods` の全組合せ（現行の `use` × `external_name` × `args_input` の試験を、新しい構文に移す）、拡張子の誤りが設定全体を巻き込まないこと、`{N}` と `{N:raw}` の引用の結果、`{N:quote}` の無効化、要素の一部の警告
- UI（要件 9、10、11）: 26 キーの移行先の読み取り、対応表の完全性（旧 105 キーのすべてが「移る」か「変更なし」に分類され、重複と欠落が 0）、背景色の指定が不透明度を変えないこと、`classic` の既定の層（素材があるとき）、選択行の追従が `modern` と `transparent` に限られること、`border_width` が入力の枠へ波及しないこと、`get_enum` の `trim` と大文字と小文字の規約（列挙値ごとの 1 試験）、`face` の空の文字列
- 要件 12: 既定の設定の内蔵の文字列が診断なしで読める（既存の試験を新しいスキーマで通す）。 README の設定の例を読む試験（`appconfig.rs` の `readmes()`）が、新しい見出しと例で通る。 既定の設定を読んだ結果が、旧い既定の設定を変換して読んだ結果と同じこと（`furler-tools` の試験。 旧い既定の設定の読み取り結果は、旧い読み取りが残る時点で、期待値の fixture として保存する）


### 変異テスト

純粋なロジック（`report_legacy`、`convert`、`emit`、`get_enum`、`RegexAnd` の判定、`resolve_opacity`、`passthrough` の除去）に、`scripts/mutants.py` で、生存 0 を確認する。 `furler-core` が対象。 `furler-tools` は、`.cargo/mutants.toml` の対象の追加を、実装のタスクで判断する


### 実機の確認（V2）

- 旧設定で起動したとき、状態の行に警告が出て、インデックスが 0 件であること。 `--migrate-config` で変換した設定で、正常に起動すること
- `block` で遮断、`passthrough` で解除したキーが、入力欄で、意図どおりに働くこと（`C-z` の例）
- `classic` で背景の素材を使ったときの見た目（一覧と状態の層）。 `modern` が変わっていないこと
- `tests/gui/` の自動確認が、変換した設定で、以前と同じ結果になること（`verify_*.ps1` の全区分）


## Security Considerations

- 変換は、旧ファイルの内容を、診断とログへ書かない。 書くのは、旧キーの名前（`SafeText`。 制御文字を除き、64 文字まで）と、移行先だけである
- 変換の出力先は、利用者の指定だけを使い、既存のファイルを上書きしない（`create_new`）。 旧ファイルは、書き換えない
- 引数の既定の引用（要件 8）は、`cmd.exe` を経由しない方針と、`.bat`、`.cmd` の特殊文字の拒否を、変えない
- `toml` の機能を最小に保つ（`display` を足さない）ことで、依存と大きさを増やさない


## 設計で確認する事項

### 未決事項

なし。 ただし、次の 2 点は、要件の文言を、設計で具体化した。 利用者の確認の対象にする。

- 要件 8.3 の「その要素を無効な指定として警告し」は、`{N:quote}` を含む `[[launch.apps]]` の定義を、無効にする（理由は、「引数のテンプレート」の節）
- 要件 10.6（旧）は、削除した。 審査の指摘「`classic` と `transparent` で選択行が一覧に追従するのは不具合」は、`ui/16.13` と `17.2` に基づく意図した挙動（`style.rs` の試験が固定している）のため、根拠がなかった


### 実機で未確認の事項

- 0.1 のタグが、背景色による不透明化（旧）を含むか（git の履歴を未確認。 変換は、旧設定の見た目を保つ方針のため、結果に影響しない）
- `classic` の既定の層（50、ダーク 30）を、素材を使うときに適用した見た目（V2 で確認し、悪ければ、`classic` の既定を 0 に戻す）


### 他の仕様の改訂

実装のタスクで、次の受け入れ基準のキーのパスと用語を、本仕様に合わせて改訂する。 受け入れ基準の意味は、要件 6.5〜6.7、8、10 の変更を除き、変えない。

- `index`: 要件 1（インデックスの定義の構文）
- `path-rules`: 要件 10、11（`index_exclude`、`paths`）、`match`
- `search`: 要件 3、6（`regex_and*`）
- `keybindings-modes`: 要件 2（`none`）、4（設定の再読み込み。 キー割り当ての表記）、6
- `actions`: 要件 3（`[[external]]`）、6（`[[args_ext]]`、`{N}` の引用）
- `ui`: 要件 9、13、14、15、16、17（旧 UI キーのパス。 `docs/specs/ui/design.md` に、旧キーの出現が多数ある）
- `nfr`: 要件 5（旧キーの検出）


## Supporting References

- 審査: `.claude/memo/issue/T20261216-1_config_redesign_review/`（`memo.md`、`review_*.md`、`inventory_*.md`）
- 元の提案: `bug_reports/20261212/03_config_design.md`（案 B）
