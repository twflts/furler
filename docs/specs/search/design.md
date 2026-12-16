# Design Document

## Overview

本設計は、`search` の要件（要件 1〜6）を実現する、検索語の解釈、3 つの検索モード、インデックスの走査、結果の順位付け、種類の絞り込みを定める。 検索は、専用のワーカー（1 本のスレッド）が実行し、入力が進んだら古い要求を捨てる。 走査は、`index` の `IndexView` を共有ロックで読み、小文字化した名前の領域（ASCII の大文字を小文字にした列）を、`memchr` で直接走査する。
利用者は、入力のたびに、現在のインデックスの項目を、部分一致、ワイルドカード、正規表現で絞り込める。 結果は、一致の総数と、順位の上位 1,000 件である。


### Goals

- 部分一致とワイルドカードは、50 万件で 10 ms 以内（1 スレッド、p95）、100 万件で 40 ms 以内で結果を出す（`nfr/3.5` の予算の配分）
- 入力が進んだとき、古い検索の結果が、新しい検索の結果より後に出ない（要件 5.2）
- 絞り込みの結果が、同じ検索語での全体の検索の結果と一致する（要件 5.1）
- 不正な検索語で、前回の結果を維持し、エラーを返す（要件 1.7、2.8）


### Non-Goals

- 履歴の順位の計算式（`history-ranking`）、モードを切り替えるキー（`keybindings-modes`）、候補の表示（`ui`）
- インデックスの保持と更新（`index`）、パターンの構文と上限（`path-rules`）
- 全角と半角、かな・カナの正規化、Migemo（`tech.md` により、行わない）


## Boundary Commitments

### This Spec Owns

- 検索語の解釈（半角スペースの区切り、空の語、長さの上限）、モードの配列、モードの状態（`ModeState`）
- 検索の設定キー（`[search]`）
- 3 つのモードの照合の実行、走査、並列化、絞り込み、中断、古い要求の破棄
- 結果の構成（総数、上位 1,000 件）と、順位付けの規則（履歴の順位、名前の昇順、パスの昇順）
- 検索のワーカー（`SearchEngine`）の契約


### Out of Boundary

- ワイルドカードと正規表現の構文、上限、コンパイル（`path-rules` の `Pattern`）
- インデックスの項目と版（`index` の `IndexView`）
- 履歴の順位の値（`history-ranking` の `HistoryRanks`）。 本設計は、値を受け取って並べるだけである
- モードとインデックスを切り替えるキー操作、起動時にモードを先頭に戻す動作（`keybindings-modes`）
- 候補とエラーの表示、IME の変換中の扱い（`ui`）


### Allowed Dependencies

- `index`（`IndexSet`、`IndexView`、`Version`、`find`）、`path-rules`（`Pattern`、`Wildcard`）、`nfr` の `common`（`Section`、`Diag`）
- 外部の crate: `memchr`（MIT OR Unlicense。 部分一致の走査）。 `std::thread::scope`（並列の走査）
- `history-ranking` の `HistoryRanks`（trait）。 `furler-core` は、OS に依存せず、`unsafe` を使わない


### Revalidation Triggers

- `IndexView` の版の意味と、`NameArena` の形（`index`）
- `Pattern` の契約（`thread_local_clone`、上限）
- `HistoryRanks` の契約
- `SearchRequest`、`SearchOutcome` の形（`ui`、`keybindings-modes`）
- 並列の走査の方針（`nfr/3.5` の予算）


## Architecture

### Existing Architecture Analysis

実装はない。 PoC-01、PoC-03 の結果が入力である。 50 万件の部分一致の走査は、1 スレッドで p95 10 ms 以下（最も遅い「e」で 10.0 ms）。 100 万件の入力から表示までは、17.8 ms 以下だった。 正規表現は、部分一致の専用実装の約 85 倍の時間がかかり、スレッドごとにコンパイルし直した 8 スレッドで 146〜225 ms（500 万件）だった。 パスを含める検索（P2）は、1 スレッドで 58〜102 ms（`C:\Windows` 型の 50 万件）で、名前のみの 5〜100 倍だった。 結果の上位 1,000 件の整列が、1 文字の検索で支配的だった。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Ui[ui and keybindings]
    Engine[SearchEngine worker]
    Query[query parser]
    Matcher[matcher]
    Scan[scan]
    Rank[rank]
    Index[IndexSet]
    Rules[path-rules Pattern]
    Hist[HistoryRanks]
    Ui -->|SearchRequest| Engine
    Engine --> Query
    Query --> Matcher
    Matcher --> Rules
    Engine --> Scan
    Scan --> Index
    Scan --> Rank
    Rank --> Hist
    Engine -->|SearchOutcome| Ui
```

- Selected pattern: 要求は、最新の 1 件だけを実行する。 実行中の走査は、一定の件数ごとに、中断の印を確認する。 走査は、共有ロックの下で、`IndexView` を読むだけである
- Domain/feature boundaries: 照合の構文は `path-rules`、データは `index`、順位の値は `history-ranking` が持つ。 `search` は、それらを組み合わせて、結果を作る
- Steering compliance: 照合は、ASCII の大文字小文字だけを区別しない。 文字を正規化しない。 検索のワーカーは 1 本で、走査の並列は、必要なときだけ、短命のスレッドで行う


### Technology Stack

- 部分一致: `memchr::memmem::Finder`（PoC-01 と同じ）。 小文字化した名前の領域を走査する
- ワイルドカード、正規表現: `path-rules` の `Pattern`（`regex-lite`）
- 並列: `std::thread::scope`。 スレッドは、走査のたびに作り、終わると消える（待機中のスレッドを持たない）


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/search/
├── mod.rs        # 公開の再エクスポート
├── config.rs     # SearchConfig（[search] の読み取り）、診断の種類
├── mode.rs       # Mode、ModeState（配列、切り替え）
├── query.rs      # Query、split_terms（括弧つきの分割を含む）、QueryError
├── matcher.rs    # Matcher（モード別の照合）、thread_local_clone
├── scan.rs       # 走査（名前の領域、パスを含む対象、並列、中断）
├── rank.rs       # TopK、履歴の統合、並べ替えの規則
└── engine.rs     # SearchEngine、SearchRequest、SearchOutcome、ResultSet
```


### Modified Files

- `docs/specs/index/design.md`: `IndexView` に `find`（パスから項目の番号）を持たせる
- `docs/specs/nfr/design.md`: `Section` に配列の取得（`get_array`、`get_str_array`）を持たせる

> 依存の向きは、`config`・`mode`・`query` ← `matcher` ← `scan` ← `rank` ← `engine` である。 逆向きに参照しない。


## System Flows

### 要求の実行

```mermaid
sequenceDiagram
    participant U as ui
    participant E as engine worker
    participant I as IndexSet
    U->>E: submit request seq 5
    U->>E: submit request seq 6
    Note over E: seq 5 is dropped before start
    E->>E: parse query and build matcher
    E->>I: read lock
    E->>E: scan and rank top 1000
    E-->>U: outcome seq 6
```

- 要求は、番号つきで、最新の 1 件だけを保持する。 ワーカーは、実行の開始時に、最新の要求を取り出す。 実行中に新しい要求が来たら、中断の印を立て、走査は、4,096 件ごとに確認して、途中で終わる。 中断した結果は、返さない
- 結果は、要求の番号を持つ。 受け取る側（`ui`）は、最新の番号の結果だけを表示する（要件 5.2）


## Requirements Traceability

- 1.1（V1）: `split_terms` が半角スペースで語に区切り、`Matcher` がすべての語に一致する項目を返す。 確認: T-query、T-scan
- 1.2（V1）: `split_terms` が空の語を作らない。 確認: T-query
- 1.3（V1）: 全角スペースを通常の文字として比較する。 確認: T-query
- 1.4（V1）: 語がないとき、すべての項目に一致する。 確認: T-scan
- 1.5（V1）: 小文字化した名前の領域と、小文字化した語で比較する。 確認: T-scan
- 1.6（V1）: 正規化をしない。 確認: T-scan
- 1.7（V1）: `QueryError::TooLong` と、前回の結果の維持。 確認: T-query、T-engine
- 2.1（V1）: `Mode` の 3 種。 確認: T-mode
- 2.2（V1）: 部分一致の語を、`*` と `?` も通常の文字として照合する。 確認: T-scan
- 2.3（V1）: ワイルドカードの語を、対象の文字列の全体に照合する。 確認: T-matcher
- 2.4（V1）: 正規表現の AND が無効なとき、全体を 1 つの正規表現にする。 確認: T-matcher
- 2.5（V1）: 正規表現の AND が有効なとき、語ごとの正規表現にする。 確認: T-matcher
- 2.6（V1）: `search.regex_and`（`off`、`space`、`bracket_aware`。 既定は `off`）。 確認: T-config
- 2.7（V1）: `QueryError::TooManyTerms`。 確認: T-query
- 2.8（V1）: 不正な検索語で `SearchOutcome::Invalid` を返し、前回の結果を維持する。 確認: T-engine
- 2.9（V3）: `Matcher` が `Pattern` だけを使うこと。 確認: コードの照合
- 2.10（V1）: `search.regex_and = "bracket_aware"`。 確認: T-query
- 3.1（V1）: `ModeState` の配列。 確認: T-mode
- 3.2（V1）: 1〜3 要素で、順序と部分集合が自由であること。 確認: T-mode
- 3.3（V1）: 空、未知、重複の配列を、警告して既定にする。 確認: T-config
- 3.4（V1）: 要素が 1 つのとき、固定する。 確認: T-mode
- 3.5（V1）: `ModeState::set` が、検索語を保持し、新しいモードで再実行する。 確認: T-engine
- 4.1（V1）: `SearchRequest::index` の 1 つを走査する。 確認: T-scan
- 4.2（V1）: 名前の対象で、名前の領域を走査する。 確認: T-scan
- 4.3（V1）: パスの対象で、ディレクトリのパスと名前を組み合わせる。 確認: T-scan
- 4.4（V1）: インデックスが変わったとき、同じ検索語で再実行する。 確認: T-engine
- 5.1（V1）: 絞り込みの規則と、全体の走査の一致。 確認: T-refine
- 5.2（V1）: 要求の番号と、古い要求の破棄。 確認: T-engine
- 5.3（V1）: `ResultSet::total`。 確認: T-scan
- 5.4（V1）: `TopK` の上位 1,000 件。 確認: T-rank
- 5.5（V1）: 履歴の順位、名前の昇順、パスの昇順。 確認: T-rank
- 5.6（V1）: 側表のある項目も、置換した名前で照合する。 確認: T-scan
- 6.1〜6.4（V1）: `KindFilter` と、走査の印の検査、絞り込みの検索の条件。 5.5 の種類の並びは `kind_order`。 確認: 「要件 6 と 5.5」の試験


## Components and Interfaces

- `config`（core）: `[search]` の読み取り。 要件: 1.7、2.6、2.7、2.10、3.3。 依存: `common::config_read`（P0）。 契約: Service
- `mode`（core）: モードの配列と状態。 要件: 2.1、3.1〜3.5。 依存: なし。 契約: State
- `query`（core）: 検索語の解釈。 要件: 1.1〜1.4、1.7、2.7、2.10。 依存: `config`（P0）。 契約: Service
- `matcher`（core）: モード別の照合。 要件: 1.5、1.6、2.2〜2.5、2.8、2.9。 依存: `Pattern`（P0）、`memchr`（P0）。 契約: Service
- `scan`（core）: 走査。 要件: 4.1〜4.3、5.3、5.6。 依存: `IndexView`（P0）、`matcher`（P0）。 契約: Batch
- `rank`（core）: 上位 1,000 件の選択と並べ替え。 要件: 5.4、5.5。 依存: `HistoryRanks`（P1）。 契約: Service
- `engine`（core）: ワーカーと要求の管理。 要件: 1.7、2.8、3.5、4.4、5.1、5.2。 依存: すべて。 契約: Service、State


### config、mode

```toml
[search]
modes = ["substring", "wildcard", "regex"]   # 1〜3 要素。 先頭が既定。 順序と部分集合は自由
max_query_chars = 1024                       # 検索語の上限
regex_and = "off"                            # 正規表現のモードの AND。 "off"（既定。 AND にしない）、"space"（半角スペースで区切る）、"bracket_aware"（"space" に加え、[ ] の内側の半角スペースを区切りにしない）
regex_and_max_terms = 8                      # regex_and が "off" でないときの、語の数の上限
```

```rust
pub enum Mode { Substring, Wildcard, Regex }
pub enum RegexAnd { Off, Space, BracketAware }
pub struct SearchConfig { pub modes: Vec<Mode>, pub max_query_chars: usize, pub regex_and: RegexAnd, pub regex_and_max_terms: usize }
pub fn read_search(doc: &ConfigDoc, bag: &mut DiagBag) -> SearchConfig;

pub struct ModeState { /* modes, pos */ }
impl ModeState {
    pub fn new(modes: &[Mode]) -> ModeState;       // 先頭が現在のモード
    pub fn current(&self) -> Mode;
    pub fn advance(&mut self) -> Mode;             // 次のモード（循環）。 要素が 1 つなら変わらない
    pub fn set(&mut self, m: Mode) -> bool;        // 配列にないモードは false
}
```

- `modes` が、空、未知の名前を含む、重複する場合は、`search.modes_invalid` を警告し、既定の配列（部分一致、ワイルドカード、正規表現）にする（要件 3.3）。 数値の設定が範囲外の場合（`max_query_chars` が 0 以下、または 1,024 を超える、`regex_and_max_terms` が 1 未満、または 1,000 を超える）は、その項目だけ既定値にして警告する（`nfr/5.6`）。 `regex_and` が、未知の値のときも、同様に既定値（`off`）にして警告する。 `regex_and` が `off` のときに `regex_and_max_terms` が書かれていれば、`search.regex_and_unused` を警告する（`config-redesign` の要件 5.2）
- 起動時にモードを先頭に戻す動作と、切り替えのキーは、`keybindings-modes` が持つ。 `ModeState` は、状態の保持と切り替えの操作だけを提供する


### query

```rust
pub enum QueryError { TooLong, TooManyTerms, InvalidPattern }
pub struct Query { pub raw: String, pub terms: Vec<String>, pub mode: Mode }
pub fn parse_query(raw: &str, mode: Mode, cfg: &SearchConfig) -> Result<Query, QueryError>;
```

- 部分一致とワイルドカードは、半角スペース（U+0020）だけで区切り、連続、先頭、末尾のスペースから空の語を作らない。 同じ語の繰り返しは、最初の 1 語にする（AND の結果が変わらないため）。  全角スペースは区切らない（要件 1.2、1.3）
- パスを対象にした照合で組み立てるパス（小文字）は、`IndexView::item_full_path` と同じ規則にする。 ディレクトリのパスが `\` で終わる（ドライブの根）ときは、区切りを足さない。 区切りを含む語が複数あっても、項目ごとに 1 回だけ組み立てる
- 検索のスレッドを作れなかったとき、`SearchEngine::is_running` が偽になる。 呼び出し側（`Services::start`）は、`search.engine_not_started`（エラー）の診断を出す。 要求は、実行されない
- 正規表現で `regex_and = "off"` のとき、`terms` は、検索語の全体 1 つである。 空の文字列だけが「語なし」になる。 `regex_and = "space"` のときは、半角スペースで区切る。 `regex_and = "bracket_aware"` のときは、半角スペースで区切り、文字クラス（`[` から対応する `]`）の内側の半角スペースを区切りにしない。 `\` の次の 1 文字は、区切りにも括弧にもならない。 `[` の直後の `]`（`^` があれば、その後）は、文字クラスの一部とする
- 検索語の文字数（`char` の数）が `max_query_chars` を超えたら `TooLong` にする（要件 1.7）。 語の数が `regex_and_max_terms` を超えたら `TooManyTerms` にする（要件 2.7）
- `InvalidPattern` は、`matcher` の構築の失敗が起こす（要件 2.8）


### matcher

```rust
pub enum Target { Name, Path }
pub struct Matcher { /* mode ごとの照合器 */ }
impl Matcher {
    pub fn build(q: &Query) -> Result<Matcher, QueryError>;
    pub fn is_empty(&self) -> bool;                        // 語がない
    pub fn thread_local_clone(&self) -> Matcher;           // 正規表現を作り直す
    pub fn matches_text(&self, text: &str) -> bool;        // 全体の文字列に対する照合（名前、またはパス）
    pub fn hit_ranges(&self, text: &str) -> Vec<Range<usize>>;   // 検索語に一致した部分（バイトの範囲。 併合済み。 ワイルドカードは空。 ui/14.6 が使う）
}
```

- 部分一致: 各語を、ASCII だけ小文字にした UTF-8 の列にして、`memmem::Finder` を作る。 名前の照合は、小文字化した名前の領域の上で行う
- ワイルドカード: 各語を、`path-rules` の `Pattern`（ワイルドカード）にし、対象の文字列の全体に照合する。 すべての語に一致した項目が、一致である
- 正規表現: 各語を、`Pattern`（正規表現）にし、対象の文字列の一部に照合する。 `path-rules` の上限（1,024 文字、256 KiB、入れ子 50）に従い、超えた場合や構文の誤りは、`InvalidPattern` にする（要件 2.8）
- 部分一致の語に `*` と `?` が含まれても、通常の文字として照合する（要件 2.2）
- 照合は、小文字化した名前（ASCII だけ）に対して行う。 正規表現のインライン フラグで、大文字小文字の区別を戻す指定（`(?-i)`）は、`path-rules` が不正にする（要件 1.9）


### scan

```rust
pub fn scan_all(view: &IndexView, m: &Matcher, target: SearchTarget, cancel: &AtomicBool) -> Option<Vec<u32>>;   // 一致した項目の番号（昇順）。 中断で None
pub fn scan_candidates(view: &IndexView, m: &Matcher, target: SearchTarget, cancel: &AtomicBool, candidates: impl IntoIterator<Item = u32>) -> Option<Vec<u32>>;   // 絞り込み
```

- 名前の対象（部分一致）: 最も長い語を主の語にして、名前の領域（小文字化済み）の全体に `Finder` で走査する。 ヒットごとに、項目の境界を、開始位置の表から前方へ進めながら求める。 ヒットが、項目の境界をまたぐ場合は、その項目の一致としない（領域は NUL で区切らないため）。 ヒットの次の位置から走査を続ける。 項目が生存していて、他の語がその項目の範囲にあれば、一致である
- 名前の対象（ワイルドカード、正規表現）: 項目ごとに `matches_text(name)` を呼ぶ。 生存していない項目は、飛ばす
- パスを含む対象: 項目の文字列は、ディレクトリのパス、`\`、名前である。 `\` を含まない語は、ディレクトリのパスか名前のどちらかに収まるため、ディレクトリごとの結果（語 × ディレクトリのビット配列。 走査の間だけ持つ）と、名前の照合を組み合わせる。 `\` を含む語、およびワイルドカードと正規表現は、項目ごとに、組み立てたパスに照合する
- 並列: 名前の部分一致は、1 スレッドで走査する（100 万件で 20 ms 未満）。 パスを含む対象、ワイルドカード、正規表現は、項目が 10 万件以上のとき、`min(利用できる論理 CPU の数, 4)` 本のスレッドで、番号の範囲を分けて走査する。 各スレッドは、`Matcher::thread_local_clone` を持ち、結果の合計と上位 1,000 件を、スレッドごとに作ってから、統合する
- 中断: 4,096 件ごとに `cancel` を確認し、真なら `None` を返す
- 側表のある項目（孤立したサロゲートを含む名前）は、置換した名前で照合する（要件 5.6）


### rank

```rust
pub struct HistoryRank { pub id: u32, pub score: u64 }          // 履歴にある項目（現在のインデックスの番号）
pub trait HistoryRanks { fn generation(&self) -> u64; fn entries(&self) -> Vec<(String, u64)>; }   // (パス, 順位の値。 大きいほど上位)
pub struct ResolvedHistory { /* index, generation, index version, Vec<HistoryRank> */ }

pub fn select_top(view: &IndexView, matches: &[u32], history: &ResolvedHistory, limit: usize) -> Vec<u32>;   // 履歴の項目、その後に、残りの上位
```

- 並べ替えの規則（要件 5.5）: 履歴の値が大きい項目が先。 同じ値、および履歴にない項目は、名前の昇順、パスの昇順である。 昇順は、ASCII の大文字小文字を区別せず、文字の値（UTF-8 のバイトの順は、コードポイントの順と一致する）の順である
- 履歴にある項目は、履歴のパスを `IndexView::find` で、現在のインデックスの番号にして、`ResolvedHistory` として持つ（インデックスの番号、履歴の世代、またはインデックスの版が変わったとき（版は、別のインデックスと同じ値になりうるため、番号も比べる）、および前回から 1 時間を超えたとき（順位の値が、時間とともに変わるため）だけ作り直す。 履歴は最大 10,000 件）。 履歴の項目は、検索語に一致するかを、個別に照合する。 走査は、履歴の項目を除いた項目を、`TopK` に入れる。 最終の結果は、一致した履歴の項目（値の降順）の後に、`TopK` の項目を並べ、1,000 件に切る
- 上位の選択は、一致した項目の番号の列（絞り込みにも使う）から、`select_nth_unstable_by` で上位 1,000 件を切り出し、整列する。 比較は、小文字化済みの名前（`memcmp`）、同じなら、パスである。 比較の費用は、候補が 1 文字の検索で 28 万件のとき、数 ms と見積もる（実測は実装の完了時）
- 履歴が無効の場合は、`ResolvedHistory` が空である。 `search` は、履歴の有効と無効を知らない（`history-ranking` が、空の `entries` を返す）


### engine

```rust
pub struct SearchRequest { pub seq: u64, pub index: usize, pub mode: Mode, pub raw: String }
pub struct ResultSet { pub seq: u64, pub index: usize, pub version: Version, pub total: u64, pub ids: Vec<u32> }
pub enum SearchOutcome { Done(ResultSet), Invalid { seq: u64, error: QueryError }, Cancelled }

impl SearchEngine {
    pub fn start(set: Arc<IndexSet>, history: Arc<dyn HistoryRanks + Send + Sync>, cfg: SearchConfig, on_outcome: Box<dyn Fn(SearchOutcome) + Send>) -> SearchEngine;
    pub fn submit(&self, req: SearchRequest);
    pub fn refresh(&self);                              // 直前の要求を再実行する（表示する行を、結果の版で組み立てられないとき）
    pub fn describe(set: &IndexSet, rs: &ResultSet, rows: Range<usize>) -> Vec<Option<ItemInfo>>;   // 表示用の名前とパスを、共有ロックの下で組み立てる
}
```

- 結果は、項目の番号と版だけを持つ（1,000 件の名前とパスの文字列を、入力のたびに作らない）。 表示の直前に、`describe` が、表示する行だけの名前とパスを作る。 版（`epoch`）が結果と異なる場合、`describe` は、`None` の項目を返し、`ui` は、`refresh` を呼ぶ
- ファイルの追加、削除、名前の変更をインデックスに反映しただけでは、表示中の結果を再実行しない。 次の入力から、変更後の内容を返す
- 不正な検索語（`TooLong`、`TooManyTerms`、`InvalidPattern`）は `Invalid` を返す。 `ui` は、前回の結果を維持して、エラーを示す（要件 1.7、2.8。 表示は `ui`）。 `engine` は、前回の結果を保持しない
- 絞り込み（要件 5.1）: 前回と今回で、モードとインデックスと、インデックスの版の `epoch` と `dir_gen` が同じとき、次の場合に限り、前回の結果の項目と、前回以降の末尾の項目だけを照合する。 部分一致: 前回のすべての語が、今回のいずれかの語の部分文字列である。 ワイルドカードと、`regex_and` が `space` または `bracket_aware` の正規表現: 前回の語の集合が、今回の語の集合に含まれる。 それ以外（正規表現で `regex_and` が `off`、語を減らした場合）は、全体を走査する。 前回の結果は、上位 1,000 件でなく、一致した全項目の番号の列（最大 100 万件 × 4 B）として、ワーカーが保持する。 保持は、直前の 1 件だけである
- 結果の総数は、全項目の走査で求める（要件 5.3）。 絞り込みでも、前回の全一致の列から数える


## 要件 6 と 5.5: 種類の絞り込みと種類の並び

項目の種類は、インデックスが記録した印（`index` の要件 9 の `ItemFlags`）のフォルダーのビットで判定する。 再解析ポイントのフォルダー（ジャンクション）はフォルダー、ファイルのシンボリック リンクはファイルとする。


### 種類の絞り込み（要件 6）

- 型: `KindFilter { All, Files, Folders }`（`search/mode.rs`）。 `SearchRequest` に `kind: KindFilter` を加える。 ウィンドウを表示するたびに `All` で始める（`keybindings-modes` の状態の初期化）
- 走査（`scan`）: 名前の部分一致は、`Finder` の一致ごとに、項目の境界を求めた直後に印を検査し、対象外なら照合を省く。 ワイルドカードと正規表現、パスを含む対象は、項目ごとの照合の前に印を検査する。 印の検査は 1 バイトの読み取りで、照合より軽い
- 絞り込みの検索（要件 5.1）: 前回と今回で `kind` が同じときだけ、前回の結果から絞り込む。 異なれば、全体を走査する（6.4）
- 総数（要件 5.3）: 種類で絞った後の数を返す（6.2）
- 種類を変えたときは、`ui` が、入力を変えずに要求を出し直す（6.3）


### 種類の並び（要件 5.5）

- 設定: `[search] kind_order`（`"none"`、`"folders_first"`、`"files_first"`。 既定 `"none"`）。 それ以外の値と型の誤りは、既定にして警告する（`config.invalid_value`）
- 並べ替え（`rank::select_top`）: 比較を、履歴の値、種類の順（`none` なら比較しない）、名前、パスの順にする。 履歴の値が違う項目の間では、種類で並べない


### 試験

- V1: 3 つの絞り込みの結果と総数。 名前の部分一致、ワイルドカード、正規表現、パスを含む対象のそれぞれ。 絞り込みの検索と全体の走査の一致（種類を変えた場合は全体の走査になる）。 ジャンクションとファイルのリンクの扱い。 `kind_order` の 3 つの設定、履歴の値が違う場合に種類で並べないこと、上位 1,000 件の切り出しで種類の順が保たれること、設定の誤り
- Mutation Testing: `search/mode.rs`、`search/scan.rs`、`search/rank.rs`、`search/engine.rs`、`search/config.rs` の変更した範囲


## Data Models

本仕様は、永続するデータを持たない。 ワーカーは、直前の検索の全一致の番号の列（絞り込み用。 最大 4 MB）と、`ResolvedHistory`（最大 10,000 件）を保持する。 走査の間は、パスを含む対象のディレクトリのビット配列（語の数 × ディレクトリ数ビット）を持つ。


## Error Handling

### Error Strategy

- 検索語の異常（長さ、語の数、パターンの不正）: `Invalid` を返して、実行しない。 異常終了しない。 パターンの内容を、診断とログに入れない
- 走査の中断: 新しい要求が来たとき、結果を捨てる。 中断した検索で、共有ロックを持ち続けない
- 版の変化: 走査の間は、共有ロックの下で版が変わらない。 結果を使うとき（`describe`）に版が変わっていたら、`None` を返す
- 履歴のパスが、インデックスにない（削除されたファイル）: 履歴の項目として扱わない（飛ばす）
- 資源: 全一致の列は、100 万件で 4 MB である。 並列のスレッドの数は 4 以下で、走査が終わると消える


### Error Categories and Responses

- 診断: `search.modes_invalid`（警告。 `Detail::Key`）、`search.engine_not_started`（エラー。 検索のスレッドを作れなかった）、共通の `config.invalid_value`（警告。 `Detail::Key`。 数値と `kind_order` の値の誤り）だけである。 検索時のエラーは、診断ではなく、`SearchOutcome` で返す（検索のたびにログへ書かない）
- 内部情報: エラーに、正規表現のエンジンの文言を含めない（利用者が書いた内容が含まれるため）


## Testing Strategy

試験の関数名かコメントに、要件の ID（例: `search/5.1`）を含める。 試験は、メモリ上のインデックスと、固定の履歴で行い、OS に触れない。


### Unit Tests（V1）

- T-query（1.1〜1.3、1.7、2.7、2.10）: 連続、先頭、末尾のスペース、全角スペース、空、スペースだけ、1,024 文字ちょうどと 1,025 文字、語の数 8 と 9、正規表現の `[ ]` の内側のスペース（`[a b]`、`[]a b]`、`[^ ]`、`\[ `、エスケープ、閉じない `[`）
- T-mode（2.1、3.1、3.2、3.4）: 3 つのモードの任意の順序と部分集合、要素 1 つで固定、切り替えの循環、配列にないモードの設定
- T-config（2.6、3.3）: 空、未知の名前、重複、範囲外の数値、既定値
- T-matcher（2.3〜2.5）: ワイルドカードの全体の一致、正規表現の一部の一致、AND の有無、語の中のスペース（`\x20`）、不正な式、`thread_local_clone` の結果の同一性
- T-scan（1.1、1.4〜1.6、2.2、4.1〜4.3、5.3、5.6）: ASCII の大文字小文字、全角と半角、ひらがなとカタカナ、項目の境界をまたぐヒット（`ab` と `cd` の 2 項目の領域で語 `bc`）、重なるヒット、削除済みの項目、`*` と `?` を含む部分一致、パスを含む対象（`\` を含む語、ディレクトリだけに一致、名前だけに一致、またがる）、孤立したサロゲートの項目、総数。 性質試験: 並列の走査と 1 スレッドの走査の結果の一致、乱数のデータでの、単純な全件比較との一致
- T-rank（5.4、5.5）: 1,000 件の切り捨て、同名の項目のパスの順、履歴の項目が先、履歴の値の降順、大文字小文字の違いの順序、履歴にない項目が履歴の項目を押し出さないこと
- T-refine（5.1）: 部分一致の語の追加と、語の伸長、ワイルドカードの語の追加、正規表現の AND の語の追加、語の削除、モードの変更、版の変化（追加、削除、圧縮、差し替え）。 性質試験: 任意の語の列で、絞り込みの結果が、全体の検索の結果と一致すること
- T-engine（1.7、2.8、3.5、4.4、5.2）: 連続する要求で、古い番号の結果が新しい番号より後に出ないこと、不正な検索語、モードの切り替え後の再実行、インデックスの切り替え、中断、`refresh`


### 性能の確認（V1 の補助）

- 50 万件と 100 万件の合成データ（PoC-01 の標準と、`C:\Windows` 型の分布）で、部分一致、ワイルドカード、正規表現、パスを含む対象の時間を測る（`cargo bench` または試験の補助のバイナリ）。 実機の確認（`nfr/3.5`）は、`nfr` の V2 に従う


### 文書とコードの照合（V3）

- 2.9: `matcher.rs` が、ワイルドカードと正規表現を `path-rules` の `Pattern` だけで照合し、独自の構文を持たないこと


## Security Considerations

- 検索語は、利用者が入力する外部入力である。 長さ（1,024 文字）、語の数（8 語）、正規表現の大きさと入れ子に、上限がある。 正規表現は、入力の長さに線形の時間で終わる（`path-rules/8.1`）
- 検索語、結果のファイル名を、ログと診断に記録しない（`nfr/6.3`）


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- 正規表現のモードが、50 万件で 100 ms 以内、100 万件で 200 ms 以内か（`nfr/3.5`）。 部分一致とワイルドカードは、50 万件で 16 ms 以内、100 万件で 50 ms 以内
- パスを含む対象の検索時間。 実測で、既定の対象を `Name` に限るか、並列とキャッシュで満たすかを判断する
- 並列のスレッドの生成の費用と、`std::thread::scope` の挙動（実測する）
- 上位 1,000 件の選択の実測の時間（1 文字の検索で、28 万件の一致）


## Supporting References

- `docs/specs/search/research.md`: 調査の記録と設計判断
