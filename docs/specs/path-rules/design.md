# Design Document

## Overview

本設計は、`path-rules` の要件（要件 1〜11）を実現する、インデックスに入れるファイルを定義する規則の読み取り、照合、判定、パスの正準化、すべてのインデックスに共通の除外リスト（要件 10）、パスによる登録（要件 11）を定める。 規則は、`Definition`（対象ディレクトリ、含めるパターン、除外するパターン、オプション）として表し、`index` と `watcher-scanner` が同じ `judge` 関数で判定する。 パターンは、自前のワイルドカードと `regex-lite` の正規表現で、どちらも同じ `Pattern` 型で扱う。
利用者は、設定ファイルで、ディレクトリとパターンを書いて対象を定義し、誤りがあっても、他の定義を使い続けられる。 検索モードの照合（`search`）も、同じ `Pattern` を使う。


### Goals

- 作成時と変更の反映時で、同じパスと同じ定義に、同じ判定結果を返す（要件 3.6）
- どのような正規表現でも、1 件の照合の時間を、パターンの長さと対象の長さの積に比例する範囲に収める（要件 8.1）
- パスの表記の違い（区切り、`.`、`..`、重複、末尾）で、除外が回避されない（要件 6.1、6.2）
- 設定の誤りを、定義の単位で隔離し、原因と定義を警告に示す（要件 7）


### Non-Goals

- インデックスの保持と更新（`index`）、列挙と監視（`watcher-scanner`）、検索の走査と順位（`search`）
- 実行時のパスの扱い（`actions`）


## Boundary Commitments

### This Spec Owns

- `[[indexes.index.definition]]` の設定キーと、その読み取り（`Definition` の構築）
- `Pattern`（ワイルドカードと正規表現）の構文、コンパイル、照合、上限
- `Definition::judge`、`is_pruned`、`path_sensitive`、`canonical`
- パスの正準化（`canonicalize_path`）と、対象ディレクトリの検証（存在、ネットワーク、短い名前の展開）
- 規則に関する診断の種類


### Out of Boundary

- インデックスの定義の外側のキー（`name`、`search_target`、`[indexes] default`）は `index` が持つ
- 同じパスの重複の排除、複数の定義のまとめ方（`index`）
- 検索語の分割、AND、モード、検索の上限（`search`）。 ただし、`Pattern` の構文と制約は、本設計に従う
- ディレクトリの列挙と属性の取得の実装（`watcher-scanner` の `Lister`、`Probe`）


### Allowed Dependencies

- `nfr` の `common`（`Section`、`Diag`、`DiagBag`、`env_expand`）、`index::event`（`EntryKind`、`Attrs`）
- 外部の crate: `regex-lite` 0.1.9（MIT OR Apache-2.0）。 `furler-core` は、OS に依存せず、`unsafe` を使わない
- `furler-win` が、`RootProbe` を実装する（`GetLongPathNameW`、`GetDriveTypeW`）


### Revalidation Triggers

- `Definition` の公開の関数（`judge` の戻り値、`is_pruned`、`path_sensitive`、`canonical`）の変更: `index`、`watcher-scanner`
- `Pattern` の構文、上限、`thread_local_clone` の変更: `search`
- 設定キーの変更: 既定の設定ファイル（`nfr`）
- 正準化の規則の変更: スナップショットの指紋（`index`。 定義の `canonical` が変わるため、作り直しになる）


## Architecture

### Existing Architecture Analysis

実装はない。 PoC-03 の結果が入力である。 78 事例の意味の確認で不一致 0 件（`\p{L}` は不正、`\d`・`\s`・`\w` は ASCII のみ、Unicode の大文字小文字は区別、`.` は 1 コードポイント、全角と半角・ひらがなとカタカナは別の文字）。 病的な正規表現は、入力の長さに線形だった。 1 つの正規表現を全スレッドで共有しても速くならず、スレッドごとにコンパイルし直すと、8 スレッドで 146〜225 ms（500 万件）だった。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Cfg[config reader]
    Canon[canonicalize path]
    Pat[Pattern]
    Wild[wildcard matcher]
    Rx[regex-lite]
    Def[Definition]
    Root[RootProbe]
    Index[index]
    Watch[watcher-scanner]
    Search[search]
    Cfg --> Def
    Cfg --> Canon
    Cfg --> Root
    Def --> Pat
    Pat --> Wild
    Pat --> Rx
    Index --> Def
    Watch --> Def
    Search --> Pat
```

- Selected pattern: 判定を、状態のない関数（`judge`）にし、同じ定義とパスに、同じ結果を返す。 入力に、ディレクトリの列挙の状態や時刻を含めない
- Domain/feature boundaries: 属性（隠し、システム、リンク）は、呼び出し側が `Attrs` として渡す。 `path-rules` は、ファイル システムに触れない（対象ディレクトリの検証だけが `RootProbe` を経由する）
- Steering compliance: 照合は、文字を正規化せず、ASCII の大文字小文字だけを区別しない（`tech.md`）


### Technology Stack

- 正規表現: `regex-lite` 0.1.9。 `RegexBuilder` の `case_insensitive(true)`、`size_limit(256 KiB)`、`nest_limit(50)`
- ワイルドカード: 自前の照合（依存なし）。 PoC の `wildcard.rs` の方式を基にする。 照合の対象がパス（`match_target = "path"`）のワイルドカードは、読み込みのときに、`/` を `\` にし、末尾の `\` を除く（ドライブの根 `C:\` は残す）。 正準形のパスには、`/` も末尾の `\` もないため（全体レビュー S9）。 正規表現と、名前対象のパターンは、変えない。 正規表現の `(?-i)` の検出は、文字クラス（`[` から対応する `]`。 内側の POSIX 文字クラス `[:alpha:]` は、1 つの要素として飛ばす）の内側を飛ばす（全体レビュー S22、IDX-11）。 空白と `#` のコメントを解釈する `x` フラグ（`(?x)`、`(?ix:..)`）は、字面の走査で追えないため、`Invalid` にする（`(?-x)` は受け付ける）
- 検証した性質（PoC-03）: 構文の誤り、`\p{..}` の拒否、`size_limit` による巨大な繰り返しの拒否


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/rules/
├── mod.rs          # 公開の再エクスポート
├── canon.rs        # canonicalize_path、PathError
├── wildcard.rs     # Wildcard（コンパイルと照合）
├── pattern.rs      # Pattern、PatternKind、PatternError、上限、thread_local_clone
├── definition.rs   # Definition、Options、Judge、judge、is_pruned、path_sensitive、canonical
├── config.rs       # read_definition（Section から Definition を構築）、診断の種類
└── root.rs         # RootProbe、RootStatus
crates/furler-win/src/root_probe.rs   # RootProbe の実装
```


### Modified Files

- `docs/specs/index/design.md`: `Probe` を `index::event` に持たせ、`apply_batch` に渡す（親ディレクトリの属性の確認）
- `docs/specs/watcher-scanner/design.md`: `Probe` の定義を、`index::event` の参照に変える

> 依存の向きは、`canon`・`wildcard` ← `pattern` ← `definition` ← `config` である。 逆向きに参照しない。


## System Flows

### 設定の読み取りから判定まで

```mermaid
flowchart TD
    A[definition section] --> B[read keys]
    B -->|bad type or unknown| W[warn and invalid]
    B --> C[expand env and canonicalize dir]
    C -->|relative or bad| W
    C --> D[RootProbe status]
    D -->|not found or network| W
    D --> E[compile patterns]
    E -->|syntax or limit| W
    E --> F[Definition]
    F --> G[judge used by index and scanner]
```

- どの段階の失敗も、その定義だけを無効にし、警告して、他の定義を処理する（要件 7.1、5.3、5.5）。 すべての定義が無効な場合の扱いは `index` が定める（要件 7.6）


## Requirements Traceability

- 1.1（V1）: `Pattern` の種別の省略値がワイルドカードである。 確認: T-pattern
- 1.2（V1）: `Wildcard` の `*`。 確認: T-wildcard
- 1.3（V1）: `Wildcard` の `?`（1 文字 = 1 コードポイント）。 確認: T-wildcard
- 1.4（V1）: `Wildcard` の通常の文字。 確認: T-wildcard
- 1.5（V1）: `Wildcard` は全体に一致する。 確認: T-wildcard
- 1.6（V1）: 正規表現は部分一致（`is_match`）である。 確認: T-pattern
- 1.7（V1）: `regex-lite` の `\d`、`\s`、`\w`（ASCII のみ）。 確認: T-pattern
- 1.8（V1）: `\p{..}` を `PatternError::Invalid` にする。 確認: T-pattern
- 1.9（V1）: 照合は ASCII の大文字小文字を区別しない。 確認: T-wildcard、T-pattern
- 1.10（V1）: 文字の正規化をしない。 確認: T-wildcard、T-pattern
- 2.1（V1）: `Definition` の `target`（`name` または `path`）。 確認: T-definition
- 2.2（V1）: 名前の照合は、拡張子を含む名前の全体に対して行う。 確認: T-definition
- 2.3（V1）: パスの照合は、正準化した絶対パスの全体に対して行う。 確認: T-definition
- 3.1（V1）: `judge` の含めるパターン（いずれか）。 確認: T-definition
- 3.2（V1）: 含めるパターンが空のときの全件。 確認: T-definition
- 3.3（V1）: 除外パターン（いずれか）。 確認: T-definition
- 3.4（V1）: 除外が含めるに優先する。 確認: T-definition
- 3.5（V1）: ディレクトリへの除外が `SkipSubtree` になる。 確認: T-definition
- 3.6（V1）: `judge` が状態を持たない。 確認: T-definition（性質試験）
- 4.1（V1）: `Options::recurse`。 確認: T-definition
- 4.2（V2）: `Options::hidden`。 確認: 実機の操作、T-definition
- 4.3（V2）: `Options::system`。 確認: 実機の操作、T-definition
- 4.4（V2）: `Options::follow_links`。 確認: 実機の操作、T-definition
- 4.5（V2）: 循環の検出（`watcher-scanner` の識別子の集合）と警告。 確認: 実機の操作
- 4.6（V1）: `Options::include_dirs`。 確認: T-definition
- 5.1（V1）: `canonicalize_path` が絶対パスを受け付ける。 確認: T-canon
- 5.2（V1）: 相対パスを `PathError::NotAbsolute` にして、定義を無効にする。 確認: T-canon、T-config
- 5.3（V2）: `RootProbe` が `NotFound` を返す。 確認: 実機の操作
- 5.4（V1）: `canonicalize_path` が区切りと末尾の区切りをそろえる。 確認: T-canon
- 5.5（V2）: `RootProbe` が `Network` を返す。 確認: 実機の操作
- 6.1（V1）: `canonicalize_path`。 確認: T-canon
- 6.2（V1）: 正準化した後に判定する。 確認: T-canon、T-definition
- 6.3（V2）: `RootProbe` が `GetLongPathNameW` で長い名前に展開する。 確認: 実機の操作
- 7.1（V1）: 構文の誤りで、その定義を無効にして警告する。 確認: T-config
- 7.2（V1）: 種別が未知の値を設定の誤りにする。 確認: T-config
- 7.3（V1）: 1,024 文字を超えるパターンを設定の誤りにする。 確認: T-pattern、T-config
- 7.4（V1）: 正規表現の `size_limit` と `nest_limit`。 確認: T-pattern
- 7.5（V1）: 診断に、定義の識別（`Detail::Key`）と、原因（診断の `id`）を含める。 確認: T-config
- 7.6（V1）: 全定義が無効な場合の扱いは `index`。 本設計は、有効な定義の空のリストを返す。 確認: T-config
- 8.1（V1）: ワイルドカードの照合の計算量、`regex-lite` の計算量。 確認: T-wildcard、T-pattern
- 10.1（V1）: `read_global_exclude`（`indexes.exclude`）。 確認: T-global-exclude
- 10.2（V1）: `judge` の 1a。 `target` によらず、フルパスで照合する。 確認: T-global-exclude
- 10.3（V1）: `judge` の 1a が、含めるパターンに優先する。 確認: T-global-exclude
- 10.4（V1）: ディレクトリの `SkipSubtree` と、`is_pruned`。 確認: T-global-exclude
- 10.5（V1）: `Definition::root_excluded`。 確認: T-global-exclude
- 10.6（V1）: 文字列の要素の環境変数の展開。 確認: T-global-exclude
- 10.7（V1）: `/` と末尾の `\` の正規化。 確認: T-global-exclude
- 10.8（V1）: 要素ごとの診断。 確認: T-global-exclude
- 10.9（V1）: `canonical()` と指紋。 確認: T-global-exclude、T-reload
- 10.10（V1）: `judge` が状態を持たない。 確認: T-definition（性質試験）
- 11.1（V1）: `read_paths`。 確認: T-paths
- 11.2（V1）: ディレクトリの要素。 確認: T-paths
- 11.3（V1）: ファイルの要素。 確認: T-paths
- 11.4（V1）: ワイルドカードの根の決め方。 確認: T-paths
- 11.5（V1）: 照合の対象 `Path`。 確認: T-paths
- 11.6（V1）: 環境変数と正規化。 確認: T-paths
- 11.7（V1）: 正規表現の拒否。 確認: T-paths
- 11.8（V1）: 要素ごとの診断。 確認: T-paths
- 11.9（V1）: `with_global_exclude` の適用。 確認: T-paths
- 11.10（V1）: 上限。 確認: T-paths
- 11.11（V1）: 指紋。 確認: T-paths
- 9.1（V3）: `search` が `Pattern` を使うこと。 確認: コードの照合


## Components and Interfaces

- `canon`（core）: パスの正準化。 要件: 5.1、5.2、5.4、6.1、6.2。 依存: なし。 契約: Service
- `wildcard`（core）: ワイルドカードの照合。 要件: 1.2〜1.5、1.9、8.1。 依存: なし。 契約: Service
- `pattern`（core）: パターンの共通の型。 要件: 1.1、1.6〜1.10、7.3、7.4、8.1、9.1。 依存: `wildcard`（P0）、`regex-lite`（P0）。 契約: Service
- `definition`（core）: 定義と判定。 要件: 2、3、4。 依存: `pattern`（P0）、`canon`（P0）。 契約: Service
- `config`（core）: 設定の読み取り。 要件: 5.2、7。 依存: `definition`（P0）、`common::config_read`（P0）、`root`（P0）。 契約: Service
- `root_probe`（win）: 対象ディレクトリの検証。 要件: 5.3、5.5、6.3。 依存: `windows-sys`（P0）、`fs_path`（P1）。 契約: Service


### canon

```rust
pub enum PathError { NotAbsolute, Network, Device, InvalidChar, AboveRoot, Empty }
pub fn canonicalize_path(input: &str) -> Result<String, PathError>;
```

規則は、次のとおりである（辞書的な処理だけで、ファイル システムに触れない）。

- 区切りの `/` を `\` にそろえる。 連続する区切りを 1 つにする。 `.` の成分を除く。 `..` は、直前の成分を除く。 ドライブの根より上に出る場合は `AboveRoot` にする
- 末尾の区切りを除く（根の `C:\` だけは残す）。 ドライブ文字は、大文字にする
- 絶対パスは、ドライブ文字とコロンと区切り（`C:\`）で始まるものだけを受け付ける。 `C:` だけ（ドライブの相対）と、先頭に区切りがないパスは、`NotAbsolute` にする
- `\\?\C:\...` は、接頭辞を除いて、通常の形に扱う。 `\\?\UNC\...` と `\\server\share` は `Network` にする。 `\\.\` は `Device` にする
- 成分に `<`、`>`、`"`、`|`、`?`、`*` と制御文字（U+0000〜U+001F）がある場合は `InvalidChar` にする。 成分のコロンも `InvalidChar` にする（代替データ ストリームを指す表記を、受け付けない）
- 成分の末尾のピリオドと空白は、Win32 が除く扱いに合わせて除く。 全体が空になる成分は `InvalidChar` にする
- 大文字小文字は、ドライブ文字以外で変更しない（照合が ASCII の大文字小文字を区別しないため）。 ディスク上の綴りは、`RootProbe` が `GetLongPathNameW` で得る


### wildcard

```rust
pub struct Wildcard { /* ASCII を小文字にしたパターンの記号列 */ }
impl Wildcard { pub fn new(pattern: &str) -> Wildcard; pub fn is_match(&self, text: &str) -> bool; }
```

- `*` は、`\` を含む 0 文字以上、`?` は、1 コードポイントに一致する（サロゲート ペアで表される文字も 1 文字。 UTF-8 の `char` で数える）。 それ以外の文字は、ASCII の大文字小文字を区別せず、同じ文字に一致する
- 照合は、2 つの位置と、直前の `*` の位置 1 つだけを持つ反復で行う。 再帰を使わない。 計算量は、最悪でも、パターンの長さと対象の長さの積に比例する（要件 8.1）。 連続する `*` は、1 つにまとめる
- `[` や `{` などは、通常の文字である（括弧や文字クラスの構文を持たない）


### pattern

```rust
pub enum PatternKind { Wildcard, Regex }
pub struct Pattern { /* kind, source, compiled */ }
pub enum PatternError { TooLong, Invalid, UnknownKind }
pub struct PatternLimits { pub max_chars: usize /*1,024*/, pub regex_size: usize /*256 KiB*/, pub regex_nest: u32 /*50*/ }
impl PatternLimits { pub const fn decor_rule() -> PatternLimits; }   // ui/14 の装飾の規則用（128 文字、16 KiB、入れ子 20）

impl Pattern {
    pub fn compile(kind: PatternKind, source: &str, limits: &PatternLimits) -> Result<Pattern, PatternError>;
    pub fn is_match(&self, text: &str) -> bool;        // ワイルドカードは全体、正規表現は一部に一致
    pub fn find_ranges(&self, text: &str) -> Vec<Range<usize>>;   // 一致した部分（空でない。 最大 16 個。 ワイルドカードは空。 ui/14.6 が使う）
    pub fn thread_local_clone(&self) -> Pattern;       // 正規表現を、スレッドごとに作り直す（search が使う）
    pub fn source(&self) -> &str;
}
```

- 照合は、ASCII だけ小文字にしたテキストに対しても同じ結果になる（`search` が、小文字化した名前の領域を走査するため）。 そのため、ソースが、インライン フラグで大文字小文字の区別を戻す指定（`(?-i)`、`(?i-i)` など、`i` を無効にするフラグ群）を含む場合は、`Invalid` にする（構文の字面による検出。 `\(?-i` のようにエスケープされた場合は、検出しない）
- 正規表現は、`RegexBuilder::new(source).case_insensitive(true).size_limit(..).nest_limit(..).build()` で作る。 `regex-lite` の構築のエラー（構文の誤り、`\p{..}`、大きさと入れ子の上限）は、すべて `Invalid` にする。 診断の `id` は 1 つ（`rules.pattern_invalid`）で、原因の細分は、利用者向けの警告に含めない（エラーの文言に、パターンの内容が含まれ得るため）
- `thread_local_clone` は、`regex-lite` の `Regex` が共有しても速くならない（PoC-03）ため、ソースから作り直す。 ワイルドカードは、状態を持たないため、複製だけである
- パターンの文字数は、`char` の数で数える。 上限を超える場合は `TooLong` にする
- 正規表現の `.` は、`\` に一致する。 名前の照合では、名前に `\` がないため、影響しない


### definition

```rust
pub enum MatchTarget { Name, Path }
pub struct Options { pub recurse: bool, pub hidden: bool, pub system: bool, pub follow_links: bool, pub include_dirs: bool }
pub enum Judge { Include, Skip, SkipSubtree, IncludeNoDescend }
impl Judge { pub fn registers(self) -> bool; pub fn descends(self) -> bool }

pub struct Definition { /* root, target, include, exclude, options, label */ }
impl Definition {
    pub fn root(&self) -> &str;
    pub fn options(&self) -> &Options;
    pub fn judge(&self, path: &str, kind: EntryKind, attrs: Attrs) -> Judge;
    pub fn is_pruned(&self, path: &str) -> bool;        // 属性を使わない。 祖先のディレクトリが除外パターンに一致するか
    pub fn path_sensitive(&self) -> bool;
    pub fn canonical(&self) -> String;                  // 指紋用の、決まった文字列表現
}
```

`judge` の規則は、次の順序である（`path` は正準化した絶対パスで、`root` の配下である）。

1. 対象ディレクトリの配下でなければ `Skip` にする。 `recurse = false` のとき、`root` の直下より深いパスは、`Skip`（ファイル）または `SkipSubtree`（ディレクトリ）にする
2. ディレクトリで、リンク（`attrs.reparse`）かつ `follow_links = false` のとき、配下を辿らない。 リンク自体を登録するかは、3〜6 の規則で決め、登録するなら `IncludeNoDescend`、しないなら `SkipSubtree` にする（ジャンクションを、`ui` の種類の要素 `\@` で示すため。 `ui/8.10`）。 走査（`index` の `build`、`apply`）は、配下を辿るかを `Judge::descends`、登録するかを `Judge::registers` で決め、判定の値を直接比べない
3. `attrs.hidden` かつ `hidden = false`、または `attrs.system` かつ `system = false` のとき、ディレクトリは `SkipSubtree`、ファイルは `Skip` にする
4. 照合する文字列を決める。 `target = Name` なら、パスの最後の成分（拡張子を含む）、`Path` ならパスの全体（ドライブ文字から）である
5. 除外パターンのいずれかに一致したら、ディレクトリは `SkipSubtree`、ファイルは `Skip` にする（含めるパターンに優先する。 要件 3.4）
6. ファイルは、含めるパターンが空、またはいずれかに一致すれば `Include`、そうでなければ `Skip` にする。 ディレクトリは、`include_dirs = true` で、含めるパターンが空またはいずれかに一致すれば `Include`（登録し、辿る）、そうでなければ `Skip`（登録せず、辿る）にする

- `is_pruned(path)` は、`root` の配下の祖先のディレクトリを、成分ごとに、除外パターンで照合する（属性は使わない）。 `watcher-scanner` が、除外対象の通知を捨てるために使う。 `judge` の 5 と一致する（属性による枝刈りは、通知の段階では行わない）
- `path_sensitive()` は、`target = Path`、または除外パターンがある定義で真である。 フォルダーの名前変更と移動で、再判定が要るためである（`index` の要件 4.4、4.9）
- `canonical()` は、`root`、`target`、含めるパターンと除外パターン（種別とソース）、オプションの、決まった順序の文字列である。 `index` のスナップショットの指紋に使う


### config

```toml
[[indexes.index.definition]]
dir          = '%USERPROFILE%\Documents'     # 必須。 絶対パス。 環境変数を展開する
include      = ["*.docx", { type = "regex", pattern = '^report_\d+\.pdf$' }]
exclude      = ["~$*", { type = "regex", pattern = '(?i)\\node_modules$' }]
match_target = "name"                        # "name"（既定）または "path"
recurse      = true                          # 既定 true
hidden       = true                          # 既定 true
system       = false                         # 既定 false
follow_links = false                         # 既定 false
include_dirs = false                         # 既定 false
```

- `include` と `exclude` の要素は、文字列（ワイルドカード）、または `type`（`"wildcard"` または `"regex"`）と `pattern` を持つ表である。 `type` の省略は、ワイルドカードである（要件 1.1）。 未知の `type`、`pattern` のない表は、設定の誤りで、その定義を無効にする（要件 7.2）
- 1 つの定義が持つパターンは、含めると除外の合計で 64 個までである。 上限を超える定義は、設定の誤りにする（正規表現のコンパイルの大きさが、パターンの数に比例して増えるため。 要件にない、設計の上限である）
- 読み取りの順序: キーを `Section` で読む → `dir` を `expand_env` し、`canonicalize_path` する → `RootProbe` で、存在、ネットワーク、長い名前を確認する → パターンをコンパイルする。 どこで失敗しても、`Diag` を発行して、`None` を返す
- 診断の種類（`RulesDiag`）: `rules.dir_invalid`（相対、不正な文字、`..` が根を越える）、`rules.dir_missing`、`rules.dir_network`、`rules.type_unknown`、`rules.pattern_too_long`、`rules.pattern_invalid`（構文、`\p{..}`、複雑さ）、`rules.too_many_patterns`、`rules.key_invalid`（型の誤り）。 診断の詳細は、`Detail::Key`（`<インデックスの名前> definition <番号> <キー名>`。 利用者が書いた名前と番号だけ）を使い、パターンの内容を入れない（利用者が書いた文字列であり、ログの規則と整合させるため）

```rust
pub fn read_definition(sec: &mut Section, ctx: &DefCtx, bag: &mut DiagBag) -> Option<Definition>;
pub struct DefCtx<'a> { pub label: &'a str, pub lookup: &'a dyn Fn(&str) -> Option<String>, pub root: &'a dyn RootProbe }
```


#### グローバルの除外リスト

```toml
[indexes]
exclude = [                                               # すべてのインデックスの、すべての定義に適用する。 フルパスに照合する
  '%USERPROFILE%\Downloads',                              # ディレクトリ（または、フルパスのファイル）。 そのパスと、配下のすべて
  'C:\Windows\Temp\*',                                   # ワイルドカード
  { type = "regex", pattern = '(?i)\\node_modules(\\|$)' },  # 正規表現
]
```

- `[indexes]` のキー `exclude`（配列）。 要素は、`exclude` と同じ形（文字列はワイルドカード、または `type` と `pattern` を持つ表）。 パターンの種別、構文、一致の範囲、大文字小文字の扱いは、要件 1 と同じ（`Pattern` を使う）
- 文字列の要素（と、種別がワイルドカードの表）は、パターンにする前に、`expand_env` で `%名前%` を展開し、`/` を `\` にし、末尾の `\` を取り除く（ドライブのルート `C:\` は、`C:` にしない。 定義の `match_target = "path"` のワイルドカードと同じ `normalize_path_wildcard`）。 正規表現の要素は、展開も置換もしない
- 上限は、1 つのリストで 64 個（定義の上限と同じ理由）。 超える要素は、使わず、`rules.exclude_too_many` を 1 回出す。 未定義の環境変数を含む要素は、使わず、`rules.exclude_env_undefined`。 そのほかの誤り（未知の `type`、`pattern` のない表、長すぎる、構文、`\p{..}`、複雑さ、要素の型の誤り）は、その要素だけ使わず、`rules.exclude_invalid`。 診断の詳細は、キーの名前（`indexes.exclude[i]`）だけで、パターンの内容を含まない。 定義の診断（`rules.*`）と別にしたのは、定義の診断の文が「この定義を無視する」であり、要素の誤りに合わないため。 `indexes.exclude` が配列でないときは、共通の設定の診断（`config.invalid_value`）を出し、リストを空にする
- `read_global_exclude(top, lookup, bag)` が、`[indexes]` の `exclude` を読む。 `read_indexes` が、定義を読む前に 1 回だけ呼び、`read_definitions` の結果の各定義に、`Definition::with_global_exclude` で複製を持たせる（`read_definition` の引数は変えない）
- `judge` は、手順 1（対象ディレクトリの配下か）の後に、手順 1a を加える: `path` の全体（ドライブ文字から）を、`global_exclude` のいずれかと照合し、一致したら、ディレクトリは `SkipSubtree`、ファイルは `Skip`（含めるパターンと属性の判定に優先する。 要件 10.3、10.4）。 `target` が `Name` の定義でも、全体のパスで照合する（要件 10.2）
- `is_pruned` は、`root` の配下の祖先のディレクトリを、`global_exclude` でも成分ごとに照合する（要件 10.4。 `judge` の 1a と一致する）
- 定義の作成時に、`root` 自身と、`root` の祖先のディレクトリを、`global_exclude` と照合し、一致するとき、定義を「除外済み」にする（`Definition::root_excluded`）。 `judge` は、除外済みの定義で、常に `Skip`（ディレクトリは `SkipSubtree`）を返し、`is_pruned` は真を返す（要件 10.5）。 警告は出さない（利用者が明示した設定のため）。 ログにも、記録しない
- `canonical()` に、`global_exclude` の種別とソースを、並べ替えて、加える（要素の順序は、結果に影響しない）。 これにより、`index` のスナップショットの指紋が変わり、リストの変更で、すべてのインデックスが作り直される（要件 10.9。 `keybindings-modes` の `plan_reload` が、定義の指紋の変わったインデックスを作り直す）。 `path_sensitive()` は、`global_exclude` があるとき、真（フォルダーの名前変更と移動で、再判定が要る）


#### paths

```toml
[[indexes.index]]
name = "Work"                                   # インデックスの名前（`index` の要件 1.8）
paths = [                                      # 除外リスト（indexes.exclude）と同じ書式
  '%USERPROFILE%\Documents',                   # ディレクトリ: 配下のすべてのファイル
  'C:\Tools\setup.exe',                         # ファイル: そのファイルだけ
  'C:\Tools\*.exe',                             # ワイルドカード: C:\Tools を根にし、フルパスが一致するファイル
]

[[indexes.index.definition]]                   # 定義とも併用できる。 直前の [[indexes.index]] の要素に属する
dir = 'D:\Projects'
include = ["*.md"]

[[indexes.index]]
name = "My Docs"                                # 空白や日本語を含む名前も、そのまま書ける
search_target = "path"
paths = ['%USERPROFILE%\Documents']
```

- `paths`（配列）は、インデックスの設定（`[[indexes.index]]`）のキー。 要素は、文字列、または `type`（`"wildcard"`）と `pattern` を持つ表（`type = "regex"` は、使えない。 要件 11.7）。 `paths` から作る定義は、`[[indexes.index.definition]]` から作る定義の後ろに並べる。 定義の識別（診断用）は、`<インデックスの名前> paths <番号>`（1 から数える）
- 要素の前処理は、`indexes.exclude`（要件 10）と同じ: `expand_env`、`/` の置換、末尾の `\` の除去（`normalize_path_wildcard`）
- 要素の判別: `*` または `?` を含めば、ワイルドカード。 含まなければ、`canonicalize_path` した後、`RootProbe::probe` で判別する。 `Ok` はディレクトリ、`NotDirectory` はファイル、`NotFound`・`Error` は存在しない、`Network` はネットワーク
- ディレクトリ: 定義の `dir` と同じ（`resolve_root`）。 `Definition::new(root, Path, 空, 空, 既定のオプション, 識別)`
- ファイル: 親ディレクトリを根にし、含めるパターンに、正準化したファイルのパス（ワイルドカードとして）を 1 つ持つ定義。 `recurse = false`、照合の対象は `Path`。 Windows のファイル名には `*` と `?` を使えないため、パスをそのままワイルドカードにしてよい
- ワイルドカード: 最初の `*` または `?` より前の文字列を、最後の `\` で切り、手前を根の候補にする（`C:\Tools\*.exe` は `C:\Tools`、`C:\a\b?\c` は `C:\a`、`C:\*\x` は `C:\`）。 `C:` で終わるときは `C:\` にする。 `\` がない、または根の候補が空（`*.exe`、`C:*.txt`）なときは、使わず、警告する。 根の候補は、`dir` と同じ検証（正準化、存在、ネットワーク）を行う。 含めるパターンは、ワイルドカード全体（`normalize_path_wildcard` の後）を 1 つ持ち、照合の対象は `Path`
- 上限は、1 つのインデックスで 64 個（`indexes.exclude` と同じ理由）。 超える要素は、使わず、`rules.paths_too_many` を 1 回出す
- 短い名前（8.3 形式）は、対象外とする。 ディレクトリの要素は、`RootProbe` が長い名前を返し、根に使う。 ファイルのフルパスとワイルドカードは、パターンを、書かれたままの文字列で作るため、短い名前を含むと、一致しない。 利用者には、長い名前で書くよう、README に記載する（利用者の判断。 2026-11-24）
- 診断（`RulesDiag`）: `rules.paths_invalid`（相対、書式、正規表現、根を決められない、ディレクトリを根にできないファイル）、`rules.paths_missing`（存在しない）、`rules.paths_network`、`rules.paths_env_undefined`、`rules.paths_too_many`。 文は、「この要素を使わない」。 詳細は、キーの名前（`index[i].paths[j]`）だけで、パスの内容を含まない
- `read_paths(sec, label_prefix, lookup, root, bag) -> Vec<Definition>` を、`rules::config` に置き、`read_indexes` が、`read_definitions` の結果の後ろに、並べる。 その後、すべてに `with_global_exclude` を適用する（要件 11.9）
- 同じファイルが複数の要素で登録されるときは、`index` の既存の規則（同じパスは 1 回だけ。 `index` の要件 2.2）に従う
- 指紋は、定義の `canonical()` から作るため、`paths` の変更で、そのインデックスの指紋だけが変わり、そのインデックスだけが作り直される（要件 11.11）


### root

```rust
pub enum RootStatus { Ok { long_path: String }, NotFound, NotDirectory, Network, Error(u32) }
pub trait RootProbe { fn probe(&self, canonical: &str) -> RootStatus; }
```

- `furler-win` の実装は、`GetLongPathNameW`（`\\?\` を付けて呼ぶ）で、短い名前（8.3）を、長い名前にする。 公式文書は、「長い形に変換する」「ファイルが存在しない場合などは、0 を返す」「存在するが長いパスが見つからない場合は、入力をそのまま返して成功する」と記す（Microsoft Learn、`GetLongPathNameW`）。 呼び出しには、親のディレクトリに対する列挙と読み取りの権限が要る。 存在は `GetFileAttributesW` で先に確認する（存在しなければ `NotFound`、ディレクトリでなければ `NotDirectory`）。 `GetLongPathNameW` だけが失敗した場合は、展開せずに、正準化したパスをそのまま使う（親のディレクトリの権限がない場合に、存在する対象を無効にしないため）
- ネットワーク上の判定は、辞書的に `Network`（`\\` で始まる）と判定済みである。 ドライブ文字が割り当てられたネットワーク ドライブは、`GetDriveTypeW` が `DRIVE_REMOTE` を返すかで `Network` にする
- 対象が、ファイルである場合は `NotDirectory` で、`rules.dir_invalid` にする


## Data Models

本仕様は、永続するデータを持たない。 `Definition` は、設定の読み込みごとに作る不変の値である。 メモリは、コンパイルした正規表現（1 つあたり、`size_limit` の 256 KiB が上限）と、パターンのソースである。


## Error Handling

### Error Strategy

- 設定の誤り: 定義の単位で隔離する。 無効な定義は、`Definition` にならず、他の定義は使われる（要件 7.1）
- 実行時の照合: 失敗しない（`is_match` は `bool` を返す）。 ワイルドカードも、正規表現も、入力の長さに比例した時間で終わる
- 正準化: 失敗は `PathError` で返し、定義の誤りにする。 `judge` に渡すパスは、正準化済みを前提にする。 呼び出し側（`index`、`watcher-scanner`）は、通知と列挙から得たパスを、`root` との連結で作るため、正準である。 `judge` の中では、再度正準化しない


### Error Categories and Responses

- 利用者への警告: 診断の `id`、インデックスの名前、定義の番号、キーの名前。 パターンの内容と、ディレクトリのパスを、警告とログに入れない
- 資源: 正規表現のコンパイルの大きさの上限（256 KiB × パターンの数 64 = 16 MiB が上限）。 設定の読み込みの間だけ、すべてを保持する


## Testing Strategy

試験の関数名かコメントに、要件の ID（例: `path-rules/3.4`）を含める。


### Unit Tests（V1）

- T-wildcard（1.2〜1.5、1.9、1.10、8.1）: `*`（`\` を含む、0 文字）、`?`（BMP の文字、サロゲート ペア、結合文字）、全体の一致、ASCII の大文字小文字、全角と半角の別、ひらがなとカタカナの別。 病的なパターン（`*a*a*a*a*b` と長い `a` の列）の時間が、長さの積に収まること
- T-pattern（1.1、1.6〜1.8、7.3、7.4）: 種別の省略、正規表現の部分一致、`\d`、`\s`、`\w` が ASCII のみ、`\p{L}` が不正、`(a*)*b` などの病的な式が線形、`size_limit` を超える式（`(a{100}){100}`）、入れ子の上限（51 段）、`[a-z]{500}` が受理されること、1,024 文字ちょうどと 1,025 文字、`thread_local_clone` の結果が同じであること。 PoC-03 の 78 事例を、そのまま試験に移す
- T-canon（5.1、5.2、5.4、6.1、6.2）: `/` と `\`、`.`、`..`、重複、末尾、大文字と小文字のドライブ文字、`\\?\C:\`、`\\server\share`、`\\.\`、`C:` のみ、相対、不正な文字、成分のコロン、末尾のピリオドと空白、根を越える `..`、空、長いパス（32,767 符号単位）。 性質試験: 同じ場所を指す表記の組が、同じ正準形になること
- T-definition（2〜4、6.2）: 名前とパスの対象、含めるパターンの有無、除外、ディレクトリの除外、除外と含めるの両方に一致する場合、各オプション、`recurse = false`、`is_pruned` と `judge` の一致、`path_sensitive`、`canonical` の安定性。 性質試験: 乱数のパスとパターンで、同じ入力が常に同じ結果を返すこと
- T-global-exclude（10.1〜10.10）: フルパス、ディレクトリ、ワイルドカード、正規表現の各要素と、`target = Name` の定義でも一致すること。 ディレクトリの配下、含めるパターンへの優先、`root` 自身と祖先の一致、`%名前%`（未定義の要素だけが使われない）、`/` と末尾の `\`、`C:\` の扱い、65 個目、未知の `type`、`pattern` のない表、型の誤り、要素の順序が指紋に影響しないこと、要素の追加と削除で、すべての定義の指紋が変わること
- T-paths（11.1〜11.11）: ディレクトリ、ファイル、ワイルドカードの各要素（偽の `RootProbe` で、パスごとに、ディレクトリ、ファイル、存在しない、ネットワークを返す）。 ワイルドカードの根（`C:\Tools\*.exe`、`C:\a\b?\c`、`C:\*\x`、`*.exe`、`C:*.txt`、`C:\Tools\sub\*`）、照合の対象が `Path` であること（`search_target` が `name` でも）、一致するファイルだけが入ること（`*` が `\` を含む）、正規表現の表、相対パス、存在しない、ネットワーク、未定義の環境変数、`/` と末尾の `\`、65 個目、`[[indexes.index.definition]]` との併用（順序と識別）、`indexes.exclude` の適用（根の除外を含む）、`paths` の変更で、そのインデックスの指紋だけが変わること
- T-config（5.2、7.1〜7.3、7.5、7.6）: 正常、相対の `dir`、未知の `type`、`pattern` のない表、型の誤り、1,025 文字、正規表現の構文、巨大な式、65 個のパターン、環境変数が未定義、`RootProbe` が `NotFound`、`Network`、`NotDirectory` を返す場合、診断の `id` と `Detail`、すべて無効


### 実機の確認（V2）

- 4.2、4.3: 隠し属性とシステム属性のファイルとディレクトリを用意し、各オプションの組で、検索結果が期待と一致する
- 4.4、4.5: ジャンクションとシンボリック リンク（循環するものを含む）を用意し、辿る設定と、辿らない設定の結果、循環の警告
- 5.3、5.5: 存在しないディレクトリと、ネットワーク ドライブ、UNC パスの定義が、警告つきで無効になり、他の定義が使われる
- 6.3: 短い名前（`dir /x` で得られる 8.3 形式）で指定した定義が、長い名前に展開されて、検索できる。 8.3 名が無効なボリュームでは、同じ設定で、そのまま動く


### 文書とコードの照合（V3）

- 9.1: `search` の設計が、ワイルドカードと正規表現の照合に `Pattern` を使い、独自の構文を持たない


## Security Considerations

- パターンは、利用者が書く外部入力である（検索語は、`search` でさらに入力される）。 長さ、複雑さ、パターンの数に上限を設け、計算量が入力の長さの積に収まる方式だけを使う（要件 8.1）
- パスの正準化は、除外の回避（`..`、区切りの違い、末尾のピリオドと空白、代替データ ストリーム）を防ぐ。 文字の正規化（NFC など）はしない（利用者の指示。 `tech.md`）。 見た目の同じ別の文字による回避は、除外が文字としての照合である前提で、利用者が意図して書く範囲とする
- 警告とログに、パターンの内容とパスを入れない（`nfr/6.3`）


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- 短い名前（8.3）の展開: 公式文書で、`GetLongPathNameW` が長い形に変換することを確認した（要件 6.3 は満たせる）。 実機の動作と、8.3 名が無効なボリュームでの動作は、V2 で確認する
- `DRIVE_REMOTE` によるネットワーク ドライブの判定（`GetDriveTypeW`）の実機の確認
- 隠し属性のディレクトリを `SkipSubtree` にする挙動の使い勝手（例: ユーザ フォルダーの `AppData`）。 利用者が、隠しファイルを含める既定（`hidden = true`）の場合は、影響しない


## Supporting References

- `docs/specs/path-rules/research.md`: 調査の記録と設計判断
