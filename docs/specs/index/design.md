# Design Document

## Overview

本設計は、`index` の要件（要件 1〜9）を実現する、インデックスの保持、変更の反映、スナップショットの保存と復元、項目の種類と属性の記録を定める。 インデックスは、ファイル名を連続した領域に持つメモリ上の構造で、ディレクトリの木を別に持つ。 変更の反映は、変更イベントを冪等に適用する関数で行い、全体を作り直した結果と一致する。
利用者は、名前をつけた複数のインデックスを定義し、起動時にスナップショットから復元して、すぐに検索できる。 `search` は、本設計の読み取りの契約（`IndexView`）で項目を読み、`watcher-scanner` は、本設計の変更イベントの型で変更を渡す。


### Goals

- 50 万件の登録で、常駐メモリを小さく保つ（`nfr/3.2` の予算の内訳を、本設計で配分する）
- 任意の変更イベントの列の反映結果が、全体を作成した結果と一致する（要件 4.9）
- 変更の反映と作成の間も、`search` が一貫した状態を読める（要件 4.10、8.2）
- 破損、改ざん、上限超過のスナップショットを、異常終了せずに拒否して作り直す


### Non-Goals

- パターンの構文と照合、パスの正準化（`path-rules`）
- ディレクトリの列挙の実装、変更の検知（`watcher-scanner`。 本設計は、列挙の結果を受け取る契約だけを定める）
- 検索の走査と順位付け（`search`、`history-ranking`）
- 警告とインデックスの作成中の表示（`ui`）、切り替えと再構築のキー（`keybindings-modes`）


## Boundary Commitments

### This Spec Owns

- 変更イベントの型（`ChangeEvent`）と、列挙の入力の型（`RawEntry`、`Lister`）
- インデックスの定義の設定（`[[index]]` の `name`、`search_target`、`default_index`）と既定の定義
- インデックスのメモリ上のデータ構造、項目の登録と削除、ディレクトリの木、重複の排除、件数の上限（100 万件）
- 複数のインデックスの保持（`IndexSet`）、読み取りの契約（`IndexView`）、更新の排他
- スナップショットの形式、保存、復元、検証、削除（保存先のファイル名を含む）
- 手動の再構築、作成中の検索結果の提供


### Out of Boundary

- 定義の判定（`Definition::judge`）と、定義の設定キー（`dir`、`include`、`exclude` など）は `path-rules` が持つ
- ディレクトリの列挙の実装（`Lister` の実装）、監視、差分の求め方は `watcher-scanner` が持つ
- 検索語の照合、候補の絞り込み、結果の整列は `search` が持つ
- ログの書式、設定の読み取りの共通の規則、保存の手順は `nfr` が持つ（本設計は、その API を使う）
- 保存のタイミングを起こす仕組み（タイマー、終了の通知）は、`furler` のバイナリが持つ。 本設計は、保存の要否と期限を返すだけである


### Allowed Dependencies

- `nfr` の `common`（`Diag`、`Section`、`Storage`、`NameConv`、`limits`）
- `path-rules` の `Definition`（判定と正規の文字列表現）
- 外部の crate: `ruzstd`（スナップショットの圧縮と展開）。 CRC-32 は、`common` の共有の実装を使う
- `furler-core` の内部に閉じる。 OS の API を呼ばず、`unsafe` を使わない


### Revalidation Triggers

- `ChangeEvent`、`RawEntry`、`Lister` の変更: `watcher-scanner`
- `IndexView` の変更（領域の形、版の意味）: `search`、`history-ranking`
- `Definition` の判定の契約の変更: 本設計の反映と作成の一致（要件 4.9）
- スナップショットの形式の変更: 版を上げ、旧い版は使わずに作り直す
- 設定キーの変更: 既定の設定ファイル（`nfr`）


## Architecture

### Existing Architecture Analysis

実装はない。 PoC-01（索引の構成）、PoC-02（スナップショット）の結果を設計の入力にする。 索引は、名前を連続して持つ構成 B（ASCII を小文字にした複製を持つ。 本設計は、元の綴りの複製を持たず、小文字化した列に統一する）が、50 万件で検索 p95 10 ms 以下だった。 パスは、ディレクトリ表（P2）が、項目ごとに絶対パスを連結する方式（P1）より、メモリが約 4.4 分の 1 だった。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Scanner[watcher-scanner]
    Rules[path-rules]
    Builder[builder and rescan]
    Apply[event apply]
    Set[IndexSet]
    Data[IndexData per index]
    Snap[snapshot codec]
    Mgr[snapshot manager]
    Search[search]
    Store[nfr Storage]
    Scanner -->|ChangeEvent RawEntry| Set
    Set --> Apply
    Set --> Builder
    Apply --> Rules
    Builder --> Rules
    Apply --> Data
    Builder --> Data
    Set --> Data
    Search -->|IndexView| Set
    Mgr --> Snap
    Mgr --> Set
    Mgr --> Store
```

- Selected pattern: インデックスごとに `RwLock` で保護した `IndexData` を、`IndexSet` が束ねる。 読み取りは共有ロック、更新は、短い単位（256 イベントまたは 1 ms）の排他ロックで行う。 再構築と復元は、ロックの外で新しい `IndexData` を作り、差し替える
- Domain/feature boundaries: 判定は `path-rules`、列挙は `watcher-scanner` が持つ。 `index` は、それらの結果を、一貫した状態として保持する
- New components rationale: スナップショットの符号化は、保存先の操作（`Storage`）と分け、V1 の試験を、入出力なしで書けるようにする
- Steering compliance: コアは OS に依存せず、`unsafe` を使わない。 資源の使用は、小さい方式を選ぶ


### Technology Stack

- 圧縮: `ruzstd`（標準の zstd のフレーム。 PoC-02 の判定）。 圧縮の水準は `Fastest`（PoC と同じ）。 復元が 50 万件で 97 ms（Windows）、平坦な並びの 12.5%
- 整合の検査: CRC-32（`common` の共有の実装。 `history-ranking` と共有する）。 暗号学的な改ざん検出は、要件にない
- 名前の文字列: UTF-8。 孤立したサロゲートを含む名前は、`nfr` の `NameConv` で置換し、元の UTF-16 を側表に持つ


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/index/
├── mod.rs           # 公開の再エクスポート
├── event.rs         # ChangeEvent、EventPath、EntryKind、Attrs、RawEntry、Lister
├── flags.rs         # 項目の種類と属性の印（ItemFlags。 要件 9）
├── config.rs        # [[index]] の読み取り（IndexConfig、既定の定義、診断の種類）
├── data.rs          # IndexData（小文字化した名前の領域、大文字の印、ディレクトリの木、生存の印、側表）
├── names.rs         # NameStore（名前の領域。 小文字化した列と、大文字の印）
├── lookup.rs        # 開番地法のハッシュ表（ディレクトリと項目の索引）
├── cap.rs           # CapCounter（全インデックス合計の件数の上限）
├── diag.rs          # IndexDiag（診断の種類）
├── build.rs         # 列挙の結果から IndexData を作る（初回の作成、再構築、再走査）
├── apply.rs         # ChangeEvent の適用
├── set.rs           # IndexSet、IndexView、版、件数の上限、保存の期限
├── memtree.rs       # MemTree（試験用のメモリ上の木。 Lister と Probe を実装する）
├── snapshot.rs      # スナップショットの符号化、復号、検証（CRC-32 は common/crc32.rs）
└── snapshot_mgr.rs  # 保存、復元、保存先の掃除（Storage を使う）
crates/furler-core/res/default_config.toml   # [[index]] の既定の定義を足す
```


### Modified Files

- `crates/furler-core/res/default_config.toml`: スタート メニューの定義（要件 1.7）
- `crates/furler-core/Cargo.toml`: `ruzstd` を追加する

> `lookup.rs` は、標準の `HashMap` よりメモリが小さい（スロットは項目の番号の 4 バイトだけで、キーは項目から再計算する）ため、独立させる。 他のファイルは、依存の向き（`event` ← `data` ← `build`・`apply` ← `set` ← `snapshot_mgr`）に従い、逆向きに参照しない。


## System Flows

### 変更の適用と作成

```mermaid
sequenceDiagram
    participant S as scanner
    participant W as index worker
    participant L as lock
    participant D as IndexData
    S->>W: events
    W->>L: write lock per batch
    L->>D: apply
    D-->>W: outcome
    W-->>S: enumerate requests
    Note over W: rebuild builds new data off lock then swaps
```

- 全体の変更は、1 つの「インデックスのワーカー」（バイナリが持つ 1 スレッド）が適用する。 `watcher-scanner` のスレッドは、チャネルでイベントを渡す
- 排他ロックは、256 イベントまたは 1 ms で一度解放する。 `search` が待つ時間の上限を小さくし、`nfr/3.5` の予算を守る
- 作成中の変更（初回の作成と再構築）は、作成の完了後に、`NeedsDiffScan` の結果として、検証の差分走査を `watcher-scanner` に要求する。 作成の途中に起きた変更の取りこぼしを、差分走査で解消する


### スナップショットの復元

```mermaid
flowchart TD
    A[start] --> B[read file with limit]
    B -->|missing| R[build from definition]
    B --> C[check header and fingerprint]
    C -->|fingerprint differs| R
    C --> D[check declared sizes]
    D -->|too large or bad| W[warn and build]
    D --> E[decompress and check CRC]
    E -->|bad| W
    E --> F[decode and validate structure]
    F -->|bad| W
    F --> G[swap in and request diff scan]
```


## Requirements Traceability

- 1.1（V1）: `IndexConfig::parse` が `[[index]]` の配列を読み、複数を保持する。 確認: T-config
- 1.2（V1）: `[[index.definition]]` の配列を `path-rules` の `Definition` に渡す。 確認: T-config
- 1.3（V1）: 名前が空または重複するインデックスを、警告して除外する。 確認: T-config
- 1.4（V1）: `default_index` を解決し、未指定なら最初の有効なインデックスにする。 確認: T-config
- 1.5（V1）: 既定の指定が存在しないか無効なら、最初の有効なインデックスにして警告する。 確認: T-config
- 1.6（V1）: 有効なインデックスが 0 件のとき、空の `IndexSet` で警告する。 確認: T-config
- 1.8（V1）: `index` が配列なら `[[index]]` の形式、表なら名前つきの形式として読む（`Section::is_table`）。 名前つきの形式の並びは、`Section::named_tables`（`ConfigDoc` が読み込み時に求めた `key_order` を使う）。 確認: T-config-named
- 1.7（V2）: `default_config.toml` のスタート メニューの定義。 確認: 実機のフォルダー確認
- 2.1（V1）: `build.rs` が、対象のリスト、除外、登録の順で作る。 確認: T-build
- 2.2（V1）: `ItemLookup` による重複の排除。 確認: T-build、T-apply
- 2.3（V1）: インデックスごとに `IndexData` を持つ。 確認: T-build
- 2.4（V1）: 列挙の名前を、変換せずに登録する（`NameConv` の置換だけ）。 確認: T-build
- 2.5（V1）: 作成は、100 件ごとの塊で、排他ロックを取って追加する。 確認: T-build
- 2.6（V1）: 無効な定義は、`IndexConfig` の段階で除外する。 確認: T-build
- 3.1（V1）: `search_target` と、パス用の領域の有無。 確認: T-config、T-data
- 4.1（V1）: `apply` の追加の分岐（判定が `Include` の場合だけ登録する）。 確認: T-apply
- 4.2（V1）: 削除の分岐。 確認: T-apply
- 4.3（V1）: 名前変更の分岐（新しい名前を判定し、旧い項目を削除する）。 確認: T-apply
- 4.4（V1）: ディレクトリの節の名前と親の更新（配下の項目は番号で参照するため、更新が 1 件で済む）。 確認: T-apply
- 4.5（V1）: ディレクトリの削除で、配下の節と項目を削除する。 確認: T-apply
- 4.6（V1）: 内容の変更は、何もしない。 確認: T-apply
- 4.7（V1）: 要再走査は、`ScopeListing` との差分で置き換える。 確認: T-apply
- 4.8（V1）: 存在しない削除と、登録済みの追加を無視する。 確認: T-apply
- 4.9（V1）: 性質試験（任意の列の反映結果と、全体の作成の結果の一致）。 確認: T-apply
- 4.10（V1）: ロックの単位。 確認: T-set
- 5.1（V1）: `IndexSet` が有効なすべてを保持し、イベントを全部に振り分ける。 確認: T-set
- 5.2（V2）: 切り替えは、保持済みの `IndexData` を選ぶだけである。 確認: 実機の測定
- 6.1（V2）: `SnapshotManager::save_all` を、終了の処理が呼ぶ。 確認: 実機の操作
- 6.2（V1）: `IndexSet::next_save_due`（最初の変更から 5 分）。 確認: T-set
- 6.3（V1）: `restore_index` が、検証後に差し替え、成功を真で返す（呼び出し側が差分走査を要求する）。 確認: T-snapshot
- 6.4（V1）: 定義の指紋が異なる場合は、使わずに作成し直す。 確認: T-snapshot
- 6.5（V1）: 破損、版、上限の超過を、警告して作成し直す。 版の不一致は、別の版の Furler が作ったことを示す文言にする。 確認: T-snapshot
- 6.6（V1）: 本体の並びと圧縮。 確認: T-snapshot
- 6.7（V3）: 本体の型が、名前と階層、項目の種類と属性だけを持つこと。 確認: コードの照合
- 6.8（V2）: `cleanup_orphans`。 確認: 実機のフォルダー確認
- 6.9（V2）: 保存のコマンドから `save_all` を呼ぶ。 確認: 実機の操作
- 7.1（V1）: `IndexSet` の件数の計数と、超過分の拒否。 確認: T-set
- 7.2（V1）: 上限に達した状態でも、読み取りは動作する。 確認: T-set
- 8.1（V2）: `IndexSet::rebuild`。 確認: 実機の操作
- 8.2（V1）: 再構築は、ロックの外で新しい `IndexData` を作り、差し替える。 確認: T-set
- 9.1（V1）: `ItemFlags::from_entry` と `IndexData` の `item_flags`。 確認: T-flags、T-data、T-build
- 9.2（V1）: ファイルの名前の変更で引き継ぐ。 フォルダーの移動で、配下の項目の番号と印が変わらない。 確認: T-apply
- 9.3（V1）: スナップショットの列 1。 確認: T-snapshot
- 9.4（V1）: 要再走査の `register_listing` で更新し、追加のイベントでは変えない。 確認: T-apply
- 9.5（V1）: `ItemInfo` の `flags`。 確認: T-engine


## Components and Interfaces

- `event`（core）: 変更イベントと列挙の入力の型。 要件: 4.1〜4.8。 依存: `common::text`（P0）。 契約: Event
- `config`（core）: `[[index]]` の読み取りと既定の定義。 要件: 1.1〜1.7、3.1。 依存: `common::config_read`（P0）、`path-rules`（P0）。 契約: Service
- `data`、`lookup`（core）: 索引のデータ構造。 要件: 2.2〜2.4、3.1。 依存: なし。 契約: State
- `build`（core）: 列挙の結果から作る。 要件: 2.1、2.5、2.6、8.1、8.2。 依存: `path-rules`（P0）、`data`（P0）。 契約: Batch
- `apply`（core）: 変更イベントの適用。 要件: 4.1〜4.9。 依存: `path-rules`（P0）、`data`（P0）。 契約: Service
- `set`（core）: 複数のインデックスの保持と読み取り。 要件: 4.10、5.1、5.2、6.2、7.1、7.2。 依存: `data`（P0）。 契約: Service、State
- `snapshot`、`snapshot_mgr`（core）: 保存と復元。 要件: 6.1〜6.9。 依存: `ruzstd`（P0）、`common::store`（P0）。 契約: Service、Batch


### Event

#### event

```rust
pub enum EntryKind { File, Dir }
pub struct Attrs { pub hidden: bool, pub system: bool, pub reparse: bool, pub online_only: bool, pub pinned: bool }   // 前の 3 つは path-rules の対象のオプション用。 後ろの 2 つは種類と属性の記録用（9.1）

pub struct EventPath {
    pub text: String,                 // 絶対パス。 区切りは `\`。 正準化は path-rules が行ったもの
    pub exact: Option<Box<[u16]>>,    // 孤立したサロゲートを含む場合の元の UTF-16
}

pub enum ChangeEvent {
    Added   { path: EventPath, kind: Option<EntryKind>, attrs: Attrs },
    Removed { path: EventPath },
    Modified { path: EventPath },
    Renamed { from: EventPath, to: EventPath, kind: Option<EntryKind>, attrs: Attrs },
    Rescan  { scope: EventPath },     // scope 配下を、列挙し直した結果で置き換える
}

pub trait Probe { fn probe(&mut self, path: &str) -> Option<(EntryKind, Attrs)>; }   // 存在しなければ None。 watcher-scanner が実装する

pub struct RawEntry { pub name: String, pub exact: Option<Box<[u16]>>, pub kind: EntryKind, pub attrs: Attrs }
pub trait Lister { fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError>; }
pub enum ListError { NotFound, AccessDenied, Other(u32) }
```

- `Lister` は、`watcher-scanner` が `furler-win` で実装する。 試験では、メモリ上の木で実装する。 `list` は、1 つのディレクトリの直下の項目を返す。 再帰と枝刈りは、`build` が `Definition` の判定で行う
- `Removed` の種別は不明である（削除されたパスは調べられない）。 `apply` が、自分のディレクトリの木に節があるかで判定する
- `kind` が `None` のとき、`apply` は、`Renamed` では `from` の節があればディレクトリとし、それ以外（`Added` を含む）は `Probe` で `to`（`path`）の種別と属性を調べる。 存在しなければ、ファイルとして扱う（節のない隠しのディレクトリを、ファイルと誤認しないため）


### Service

#### config

```rust
pub enum SearchTarget { Name, Path }
pub struct IndexConfig { pub name: String, pub search_target: SearchTarget, pub definitions: Vec<Definition> }
pub struct IndexConfigSet { pub indexes: Vec<IndexConfig>, pub default: usize }   // 有効なものだけ。 default は indexes の添字
pub fn read_indexes(doc: &ConfigDoc, bag: &mut DiagBag, lookup: &dyn Fn(&str) -> Option<String>) -> IndexConfigSet;
```

名前つきの形式（要件 1.8）: `[index.<名前>]` の表を、インデックスとして読む。 表のキーが、インデックスの名前である（`name` キーは、読まない。 書かれていれば、未知のキーとして警告される）。 名前に空白や日本語を含むときは、`[index."Start Menu"]` のように引用符で囲む（TOML の規則）。 `search_target`、`paths`、定義は、表の中に置く（`[[index.<名前>.definition]]`）。 名前の検証（空、長さの上限、大文字小文字を区別しない重複）は、`[[index]]` の形式と同じである。 `toml` の表は、既定では、キーの辞書順に並び、書かれた順が失われる。 そのため、`ConfigDoc` は、読み込みのときに、`toml::de::DeTable::parse`（キーの位置を持つ）で、最上位の表ごとに、子のキーを位置の順に並べて保持する（`key_order_of`。 `named_tables` は、最上位のキーに限り、これを使う）（`preserve_order` の機能は、有効にしない。 依存を増やさないため）。 `index` が配列（`[[index]]`）か、表（`[index.<名前>]`）かで、形式を決める。 並びは、`[index.<名前>]` の見出しの位置で決まる。 見出しがなく、子の表（`[[index.<名前>.definition]]`）だけのときは、最初に現れた位置で決まる（`DeTable` のキーの位置の規則）。 両方の形式の混在は、`[index.<名前>]` を先に書くと TOML の構文の誤りになり、`[[index]]` を先に書くと、`[index.<名前>]` が直前の要素の子の表（未知のキーの警告）になる。 黙って読まれることはない `default_config.toml` は、従来の `[[index]]` の形式のままにし、名前つきの形式の例を、コメントで加える

設定のキーは、次のとおりである（`path-rules` のキーは、`[[index.definition]]` の中に置く）。

```toml
default_index = "Start Menu"          # 省略可。 最初の有効なインデックスが既定になる

[[index]]
name = "Start Menu"                   # 必須。 128 文字以内。 重複は設定の誤り
search_target = "name"                # "name"（既定）または "path"

[[index.definition]]                  # 1 つ以上。 キーは path-rules の設計が定める
dir = '%ProgramData%\Microsoft\Windows\Start Menu\Programs'
include = ["*.lnk", "*.url"]
```

- 既定の設定ファイルは、`%ProgramData%\Microsoft\Windows\Start Menu\Programs`（全ユーザ）と `%APPDATA%\Microsoft\Windows\Start Menu\Programs`（ユーザ）の 2 つの定義を持つ `Start Menu` を 1 つ含む（要件 1.7）。 環境変数が未定義の定義は、`nfr/5.9` に従い無効になる
- 診断の種類（`IndexDiag`、`DiagKind` の実装）: `index.name_missing`、`index.name_duplicate`、`index.default_missing`、`index.none_valid`、`index.limit_reached`、`index.snapshot_corrupt`、`index.snapshot_too_large`、`index.snapshot_version`。 詳細は `Detail::Name`（インデックスの名前）だけを使う


### State

#### data と lookup

| Field        | Detail                                         |
|--------------|------------------------------------------------|
| Intent       | 名前、ディレクトリの木、生存の印を、小さく持つ |
| Requirements | 2.2、2.3、2.4、3.1                             |

**構造（インデックスごと）**

- 名前の領域: `names_lower: Vec<u8>`（UTF-8 を連結し、ASCII の大文字を小文字にした列）、`name_starts: Vec<u32>`（項目数 + 1）。 区切りの NUL は持たない。 元の綴りの複製は持たない
- 大文字の印: `upper_mask: Vec<u64>`（名前の領域の 1 バイトにつき 1 ビット。 元の名前の ASCII の大文字（A〜Z）の位置が 1）。 元の名前は、小文字化した列の印の位置を、大文字に戻して作る（ASCII の小文字化は、印があれば、損失なく戻せる）。 検索、並べ替え、探索は、小文字化した列だけを使い、元の綴りは、表示と実行のときだけ作る
- 項目: `item_dir: Vec<u32>`（所属するディレクトリの節）、`alive: Bitmap`（生存の印。 1 ビット）
- ディレクトリの木: `dir_parent: Vec<u32>`（根は `NO_PARENT`）、`dir_name_off: Vec<u32>`、`dir_names: Vec<u8>`、`dir_alive: Bitmap`。 節は、ドライブの根（`C:`）から作る（後述）
- 側表: `lossy_items: Vec<(u32, Box<[u16]>)>`（項目の番号の昇順。 `lossless = false` の項目の元の UTF-16）。 `lossy_dirs` も同様。 ただし、列挙（`ListedDir`）はフォルダーの元の UTF-16 を持たないため、列挙で作る索引の `lossy_dirs` は空である。 孤立したサロゲートを含むフォルダー名は、置換した名前で扱い、その配下は、開けない（制限とする）
- 検索の対象が `Path` のインデックスだけ: `dir_paths: Vec<u8>` と `dir_paths_lower: Vec<u8>`（ディレクトリごとの絶対パスの連結）と、その開始位置の表。 項目の絶対パスは、`dir_paths[item_dir] + '\' + name` である（P2）
- 領域の確保: 作成、復元、圧縮の完了時に、`shrink_to_fit` で、余った容量を返す。 復元は、スナップショットの件数と大きさから、確保する大きさを決める（追加の増加で、容量が最大 2 倍になる状態を残さない）
- 版: `epoch: u64`（圧縮と差し替えで増える）、`dir_gen: u64`（ディレクトリの名前変更と移動で増える）。 `len`（項目の領域の長さ）は、`epoch` が同じ間、単調に増える

**ディレクトリの木の根**

- 木は、ドライブの根から作る。 定義の対象ディレクトリ（`C:\a\b`）が、`C:` → `a` → `b` の節の連なりになる。 対象ディレクトリが重なる複数の定義（`C:\a` と `C:\a\b`）が、同じ節を共有するため、同じパスの項目は 1 つだけ登録される（要件 2.2）
- 節の探索のキーは、親の節と、名前を ASCII で小文字にしたハッシュである。 名前の比較も ASCII の大文字小文字を区別しない（NTFS は大文字小文字を区別せず、保持する）。 ASCII 以外の大文字小文字の違いは、イベントが実際の綴りで届く前提で、別の名前として扱う
- `ItemLookup` と `DirLookup` は、開番地法の表で、スロットは節または項目の番号（`u32`）である。 キーは、番号から名前と親を引いて再計算する。 負荷率は 0.5 以下に保つ

**メモリの見積もり（50 万件、名前のみ）**

- 名前の平均を L とすると、項目あたり 1.125 L（小文字化した名前と、大文字の印）+ 20.1 B（開始位置 4、ディレクトリ 4、探索の表 8〜16（平均 12）、生存の印 0.1）である。 ディレクトリは、1 つあたり 1.125 L_dir + 20.3 B（親 4、名前の位置 4、探索の表 8〜16（平均 12）、印）である
- `C:\Windows` 型の分布（L は約 40、L_dir は約 25、ディレクトリは項目の 0.73 倍）で、約 100 B/件、50 万件で約 50 MB と見積もる。 PoC の 352 B/件は、ディレクトリごとの絶対パスの文字列（大小の 2 種）を全ディレクトリ分持ち、名前も大小の 2 種を持つ構成の値である。 本設計は、そのどちらも持たない。 実測は、実装の完了時に A17 と同じ分布で行う
- 検索の対象が `Path` のインデックスは、ディレクトリのパスの領域（小文字化した列と、大文字の印）が加わり、メモリが増える。 `nfr/3.2` の対象は、既定の `Name` とする
- 追加の削減の候補（実測の結果、100 MiB を超える場合に検討する）: 名前の重複の排除（同じ名前の項目が、1 つの名前を共有する。 Linux の `/usr` の試算で、名前の領域が約 20% 減る。 検索は、重複を除いた名前を走査する）、探索の表の遅延作成


### 差分走査のためのディレクトリ別の一覧

- `children_of` と、`watcher-scanner` の差分走査は、ディレクトリごとの項目の一覧を要する。 常駐の構造には持たない（項目あたり 4 B と、ディレクトリあたり 4 B を、節約する）。 差分走査の開始時に、項目の `item_dir` から、計数の整列（O(件数)）で、一時的な一覧（項目あたり 4 B）を作り、走査の終了で、解放する
- `reconcile` の置き換え（`replace` が真）は、`dir_parent` を走査して、範囲の配下のディレクトリを求め、`item_dir` を走査して、項目を求める（50 万件で数 ms。 溢れと名前の変更だけが対象で、まれなため、一時的な一覧を作らない）。 追加のみの取り込み（`replace` が偽）は、この走査をしない。 追加されたフォルダーの複製が続く場合（1 万フォルダーなど）に、フォルダーごとの索引全体の走査と排他ロックの占有を避けるためである


### Operations

#### build

```rust
pub struct ScopeListing { /* scope 配下で、判定が Include のファイルと、辿ったディレクトリの一覧 */ }
pub fn enumerate_scope(lister: &mut dyn Lister, defs: &[Definition], scope: &str) -> ScopeListing;
pub fn build_index(listing: &ScopeListing, path_target: bool, cap: Arc<CapCounter>) -> IndexData;
```

- `enumerate_scope` は、`Lister` で 1 ディレクトリずつ列挙する。 各項目を、`Definition::judge` に渡す。 判定は、`Include`（登録）、`Skip`（登録しないが、辿る）、`SkipSubtree`（配下を辿らない）の 3 つの値とする（`path-rules` の設計と整合させる）
- 同じ列挙を、再走査（要件 4.7）と再構築（要件 8.1）で使う。 列挙の最中に起きるエラー（`AccessDenied`、`NotFound`）は、その枝だけを飛ばして続け、`watcher-scanner` の規則に従って通知する
- 初回の作成の間、作成済みの項目を検索に使えるよう、100 件ごとの塊で排他ロックを取り、`IndexData` に追加する（要件 2.5）。 再構築は、新しい `IndexData` に作り、完了後に差し替える（要件 8.2）


#### apply

```rust
pub struct EnumerateRequest { pub path: EventPath, pub replace: bool }   // replace が偽なら、結果にない既存の項目を削除しない
pub struct ApplyOutcome { pub enumerate: Vec<EnumerateRequest>, pub needs_diff_scan: bool, pub warnings: Vec<Diag> }
pub fn apply_batch(data: &mut IndexData, cap: &CapCounter, defs: &[Definition], events: &[ChangeEvent], probe: &mut dyn Probe) -> ApplyOutcome;
```

規則は、次のとおりである。 いずれも冪等で、順序の逆転に耐える。

- `Added`（ファイル）: パスの親のディレクトリの節を、根から探す。 節が存在しない場合は、存在しない祖先ごとに、`probe` で属性を得て `judge` する。 1 つでも `SkipSubtree`（隠しのディレクトリ、除外されたディレクトリなど）なら、イベントを無視する。 すべて通れば、節を作る（列挙の作成と同じ判定になる） 定義のいずれかが `Include` を返し、同じ項目が未登録の場合に限り、登録する
- `Added`（ディレクトリ）: 判定が `SkipSubtree` でない場合、節を作り、`enumerate` に配下の列挙を要求する（配下のイベントが届く前提にしない）。 節が新しく作られた場合は `replace` を偽にする（新しい節には、置き換える既存の項目がなく、列挙の後に監視が追加した項目を消さないため）。 節が既にある場合は、真にする
- `Removed`: 項目の探索に当たれば、項目を削除する（生存の印を外し、件数を減らす）。 ディレクトリの節に当たれば、配下の節と項目をすべて削除する。 どちらにも当たらなければ無視する
- `Renamed`（ファイル）: 旧い項目を削除し、新しい名前を `Added` と同じ規則で登録する
- `Renamed`（ディレクトリ）: 節の名前と親を更新する（配下の項目は番号で節を参照するため、更新は節 1 つで済む。 `dir_gen` を増やし、検索の対象が `Path` のインデックスは、配下の `dir_paths` を更新する）。 移動先が移動元の祖先のとき（移動元の節も削除される）は、新しく作って列挙を要求する。 移動元と移動先を覆う定義の集合が異なる（定義をまたぐ移動）ときも、再列挙を要求する。 更新後のパスを判定して `SkipSubtree` なら、配下を削除する。 判定が、パスに依存する定義（`Definition::path_sensitive()` が真。 フルパスを対象にするパターン、またはフォルダーを除外できるパターンを持つ定義）がある場合は、`enumerate`（`replace` は真）に新しいパスを要求し、配下を再判定する（要件 4.9 を満たすため）
- `Modified`: 何もしない
- `Rescan { scope }`: `enumerate`（`replace` は真）に scope を要求する。 列挙は `watcher-scanner` の走査スレッドが `enumerate_scope` で行い、結果を `IndexSet::reconcile` に渡す。 `reconcile` は、結果にあって未登録のものを追加する。 `replace` が真のときは、scope 配下の既存の項目のうち、結果にないものを削除する。 ただし、呼び出し側が列挙の前に控えた版（`IndexSet::version_of`）と同じ `epoch` で、項目の番号が版の `len` 以上の項目（列挙の開始より後に追加された項目）は削除しない。 列挙の後に、監視のイベントが追加した項目を、列挙の結果にないことを理由に消さないためである。 項目の番号は、`epoch` が同じ間、増え続ける。 `epoch` が変わった場合（圧縮、差し替え）は、項目の番号で保護できないため、削除を行わず、追加だけを行い、再列挙が要ることを返す（`IndexSet::reconcile` が真を返し、走査スレッドが、同じ scope を列挙し直す。 全体レビュー IDX-05）。
- 件数の上限（100 万件）を超える追加は、登録せず、`index.limit_reached` を 1 回だけ発行する。 上限に達しても、削除と変更の適用は続ける


#### set

```rust
pub struct IndexSet { /* indexes: Vec<IndexSlot>, cap: CapCounter, dirty: ..., */ }

pub struct IndexView<'a> {
    pub name: &'a str,
    pub version: Version,                               // { epoch, len, dir_gen }
    pub names: NameArena<'a>,                           // lower: &[u8]（小文字化済み）, upper_mask: &[u64], starts: &[u32]
    pub alive: &'a Bitmap,
    pub item_dir: &'a [u32],
    pub dir_paths: Option<DirPathArena<'a>>,            // search_target = Path のとき
}
impl IndexView<'_> {
    pub fn name(&self, id: u32) -> String;              // 元の綴りを、小文字化した列と大文字の印から作る
    pub fn full_path(&self, id: u32) -> String;         // 表示と実行の用途。 側表があれば、元の UTF-16 を返す版もある
    pub fn exact_utf16(&self, id: u32) -> Option<&[u16]>;
    pub fn find(&self, full_path: &str) -> Option<u32>;  // 絶対パスから項目の番号（履歴の順位づけ用）。 生存していない項目は None
}

impl IndexSet {
    pub fn new(cfg: IndexConfigSet) -> IndexSet;
    pub fn read(&self, index: usize) -> IndexReadGuard<'_>;               // 共有ロック。 view() で IndexView を得る
    pub fn apply(&self, events: &[ChangeEvent], probe: &mut dyn Probe, bag: &mut DiagBag) -> ApplyOutcome;
    pub fn rebuild(&self, index: usize, lister: &mut dyn Lister, bag: &mut DiagBag) -> BuildOutcome;   // BuildOutcome: needs_diff_scan、failed_dirs、cap_reached
    pub fn children_of(&self, index: usize, dir_path: &str) -> Option<Children>;   // 直下の生存する項目とディレクトリの名前。 差分走査用
    pub fn version_of(&self, index: usize) -> Option<Version>;   // 列挙の前に控える版
    pub fn reconcile(&self, index: usize, scope: &str, replace: bool, listed_at: Version, listing: &ScopeListing, bag: &mut DiagBag);   // scope 配下を、列挙の結果で取り込む。 replace が真なら、結果にない項目を削除する
    pub fn next_save_due(&self) -> Option<Instant>;
    pub fn take_dirty(&self) -> Vec<usize>;
}
```

- `IndexView` の版の意味（`search` との契約）: `epoch` が前回と同じで、`dir_gen` も同じなら、前回の結果の項目の番号は有効である。 新しい項目は、`len` が増えた分の末尾にある。 削除された項目は、`alive` で除く。 `epoch` が変わったら、前回の結果は捨てる
- 読み取りは、そのインデックスの共有ロックを、`IndexReadGuard` の寿命の間だけ持つ。 更新は、そのインデックスの排他ロックを、256 イベントまたは 1 ms の単位で取る
- 保存の期限（要件 6.2）: インデックスが最初に変更されたとき `dirty_since` を設定し、`dirty_since + 5 分` を `next_save_due` が返す。 保存した後に消す。 期限の間の変更では、期限を延ばさない
- 圧縮（`epoch` が増える）は、生存しない項目が全体の 25% 以上かつ 10,000 件以上のとき、更新のワーカーが行う。 新しいデータは、共有ロックで作り（50 万件、12.5 万件の削除済みで約 38 ms の実測）、排他ロックでは、変更がなければ差し替えるだけにする。 作る間にデータが変わった（項目、ディレクトリの数、`dir_gen`、`epoch` の組が変わった）ときは、差し替えずに捨て、次の更新で再び試す。 差し替えでは、新しい枠の追加と古い枠の返却を、排他ロックの中で続けて行う


### Batch

#### snapshot（符号化）

```rust
pub struct SnapshotLimits { pub max_items: u64 /*1,000,000*/, pub max_dirs: u64 /*1,000,000*/, pub max_name_bytes: u32 /*1,024*/, pub max_raw: u64 /*256 MiB*/ }
pub enum SnapshotError { Truncated, BadMagic, BadVersion, FingerprintMismatch, TooLarge, BadChecksum, Malformed(&'static str) }
pub fn encode(data: &IndexData, fingerprint: u64) -> Vec<u8>;           // encode_body + seal
pub fn encode_body(data: &IndexData) -> EncodedBody;                    // 共有ロックの中で呼ぶ（走査だけ）
pub fn seal(body: &EncodedBody, fingerprint: u64) -> Vec<u8>;           // ロックの外で、圧縮、CRC、ヘッダー
pub fn decode(bytes: &[u8], expect_fingerprint: u64, limits: &SnapshotLimits, path_target: bool) -> Result<IndexData, SnapshotError>;
```

- 保存は、共有ロックの中で本体（圧縮前のバイト列）を作り、圧縮と CRC の計算はロックの外で行う（検索を止める時間を、走査の時間に限る）。 CRC-32 は slicing-by-8 で計算する
- 圧縮前の本体は、ディレクトリ表の並びである（PoC-02）。 ファイルの形式は、「Data Models」に示す
- `decode` の検証の順序: 長さ → マジック → 版 → ヘッダーの CRC → 宣言された大きさの上限 → 指紋 → 展開（宣言された大きさ + 1 バイトで打ち切り、ちょうど一致を確認）→ 本体の CRC → 構造（親の番号が自分より小さい、ディレクトリの番号が範囲内、名前が UTF-8 で NUL と `\` を含まない、長さの上限、件数の一致）
- `max_raw` は、宣言された大きさの上限である。 宣言が上限を超えるファイルは、展開せずに `TooLarge` にする（展開爆弾の対策）
- 宣言値を信用して大きく確保しない（全体レビュー I7）。 展開先の先の確保は、宣言した大きさと 16 MiB の小さい方までにして、残りは展開に応じて伸ばす。 展開の窓の上限は、宣言した大きさを 1 MiB 以上、128 MiB 以下に収めた値にする（ruzstd の `new_with_max_window_size`。 窓が本体より大きくても利点がない）。 本体の構造の検査は、ディレクトリと項目の宣言された件数に、最小の大きさ（1 件あたり 2 バイト）を掛けた値が、本体の残りのバイト数を超えるとき、確保の前に `Malformed("counts exceed the body")` にする


#### snapshot_mgr

```rust
pub fn snapshot_file_name(index_name: &str) -> String;                 // "idx_<名前の FNV-1a 64 の 16 桁の 16 進>.snap"
pub fn fingerprint(cfg: &IndexConfig) -> u64;                          // 定義の正規の表現、検索の対象、形式の版の FNV-1a 64
pub fn restore_index(storage: &Storage, set: &IndexSet, index: usize, bag: &mut DiagBag) -> bool;   // 復元して差し替える。 復元できたとき真（呼び出し側は、差分走査を要求する）
pub fn save_all(storage: &mut Storage, set: &IndexSet, bag: &mut DiagBag);
pub fn save_dirty(storage: &mut Storage, set: &IndexSet, bag: &mut DiagBag);
pub fn cleanup_orphans(storage: &mut Storage, cfg: &IndexConfigSet);
```

- ファイル名は、インデックスの名前の文字（空白や禁則文字）に依存しないよう、名前のハッシュにする。 衝突は、指紋の不一致として検出され、作り直しになる
- `save_all` は、`Storage::write_atomic` を使う（`nfr/4.6`）。 書き込みの失敗は、`nfr` の規則で警告し、他のインデックスの保存を続ける
- `save` は、`IndexData` の読み取りロックを、符号化の間だけ持つ。 生存する項目だけを出力する（読み込み後の番号は詰まる）
- `restore_index` が真を返したとき、呼び出し側は、差し替えの後に差分走査を `watcher-scanner` に要求する（要件 6.3）
- `cleanup_orphans` は、`idx_*.snap` のうち、現在のインデックスのファイル名にないものを削除する（要件 6.8）。 `Storage` が `ReadOnly` のときは、削除しない


## 要件 9: 項目の種類と属性

項目ごとに、フォルダーかどうか、再解析ポイントかどうか、システム属性を持つかどうかを、1 バイトの印（`ItemFlags`）として記録する。 走査とイベントが既に得ている種類と属性から作り、記録のためにファイルを読み直さない。 `ui` は、アイコンの問い合わせの単位（拡張子ごとか、パスごとか）の判定に使う（`ui` の要件 3.14）。 後から属性や列を加えられるように、印の予約ビットと、スナップショットの列の表を設ける。


### 記録の形（core: `index/flags.rs`、`index/data.rs`）

- `ItemFlags(u8)`: ビット 0 がフォルダー（`DIR`）、ビット 1 が再解析ポイント（`REPARSE`）、ビット 2 がシステム属性（`SYSTEM`）、ビット 3 が内容がローカルにない（`ONLINE_ONLY`。 `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` か `FILE_ATTRIBUTE_OFFLINE`）、ビット 4 がピン留め（`PINNED`。 `FILE_ATTRIBUTE_PINNED`）。 ビット 5〜7 は予約（0）
- `Attrs` は `online_only` と `pinned` を持ち、走査（`FindFirstFileExW` の `dwFileAttributes`）と確認の処理（`GetFileAttributesW`）から得る。 どちらも、ファイルの内容を読まない。 `FILE_ATTRIBUTE_RECALL_ON_OPEN`（`0x00040000`）は、`FILE_ATTRIBUTE_EA` と同じ値で区別できないため使わない。 Cloud Files API は既定で再解析ポイントを隠すため、クラウド上のファイルの判定に、再解析のタグを使わない
- 種類と属性から印を作る処理は、`ItemFlags::from_entry(kind: EntryKind, attrs: Attrs)` の 1 か所だけに置く。 走査（`walk_definition`）、イベントの反映（`apply_added`）、試験は、すべてこの関数を通す
- `IndexData` は、`item_flags: Vec<u8>` を、`item_dir` と同じ添字（項目の番号）で持つ。 `add_item` は印を受け取る。 圧縮（`compacted`）と `shrink_to_fit` は、ほかの列と同じく詰める
- メモリは、1 項目 1 バイトである（通常規模の 50 万件で約 0.5 MiB、上限の 100 万件で約 1 MiB。 `nfr` の要件 3.2 の 100 MiB に対して小さい）
- 読み出し: `IndexView::item_flags(id)`。 検索の結果の表示の情報（`ItemInfo`）に `flags` を加える（9.5）


### 記録の更新（9.1、9.2、9.4）

- 作成と再構築（`walk_definition`、`build_index`）: 列挙の結果の種類と属性から作る。 `ListedEntry` に印を加える
- 要再走査（`register_listing`）: 新しい項目は、列挙の結果から作る。 登録済みの項目（`AddResult::Exists`）は、列挙の結果で印を更新する（9.4）
- 追加のイベント（`apply_added`）: 新しい項目は、イベントの種類と属性（不明なら、既存の確認の処理 `Probe` の結果）から作る。 登録済みの項目は、変えない（要件 4.8）
- ファイルの名前の変更（`apply_renamed`）: 元の項目があれば、その印を引き継ぐ（名前の変更は、属性を変えないため）。 なければ、追加と同じ
- 種類の解決（`resolve_kind`）: 名前の変更のイベントに種類がない場合、元の項目の印から種類（フォルダーかファイルか）と属性を得る。 これまでは、ディレクトリの節がある場合だけ種類が分かり、それ以外は確認の処理（`Probe`。 ファイルの属性の読み直し）を使っていた。 印で分かる場合は、確認の処理を呼ばない（ディスクの読み取りが減り、`recurse = false` の定義の下のフォルダーも正しく扱える）
- フォルダーの名前の変更と移動: 配下の項目は、番号が変わらず、印もそのまま。 フォルダー自身の項目は、ファイルと同じく引き継ぐ（9.2）
- 内容の変更、削除のイベント: 変えない（削除では、項目ごと消える）

- 登録の後に属性だけが変わった場合（`attrib +s` など）、印は、要再走査か再構築まで古いまま残る（9.4。 既知の制約）


### スナップショット（版 2。 6.5、6.7、9.3）

- 形式の版（`FORMAT_VERSION`）を 2 に上げる。 版 1 のファイルは、既存の処理で `BadVersion` になり、使わずに作成し直す。 作成し直した内容は、同じ名前のファイルに上書きする
- 本体の末尾に、列の表を加える: 列の数（varint）、列ごとに、列の番号（varint）、長さ（varint）、内容
    - 列 1: 項目の種類と属性。 生存している項目の順（項目の並びと同じ）に、1 項目 1 バイト。 長さは、項目の数と一致しなければならない
- 版 2 では、列 1 が必ずある。 列が足りない、未知の列の番号、長さの不一致、予約ビットが 0 でない場合は、`Malformed` として使わずに作成し直す（改ざんされ得る入力として扱う）
- 版の不一致の警告（`index.snapshot_version`）の文言を、"A saved index was created by a different version of Furler. It is discarded and rebuilt." にする（6.5）
- 本体の大きさは、1 項目あたり 1 バイト（圧縮前）増える。 同じ値が続くため、よく圧縮される。 6.6 の 20 % 以下の試験で確かめる


### 拡張の方法

後から種類や属性を加える場合の手順を、次に定める。 どの場合も、スナップショットの形式の版を上げ、古いファイルは作成し直す。

- 属性を 1 つ加える（例: 隠し、オフライン、クラウドのプレースホルダー）: 走査が得る属性（`Attrs`。 Windows では、列挙の `dwFileAttributes` から得るため、追加の読み取りはない）にフィールドを加え、`ItemFlags` の予約ビットに割り当て、`from_entry` に 1 行を加える
- 8 種類を超える印や、数値の情報（大きさ、更新日時など）を加える: `IndexData` に新しい列（`Vec<T>`、項目の番号で引く）を加え、スナップショットの列の表に、新しい番号の列を加える。 列の表の読み書きの処理は、列の番号ごとの分岐だけを足す
- 印の意味を変える、またはビットを付け替える: 版を上げる。 古い版のファイルは、版の検査で作成し直すため、移行の処理は書かない


### 試験

- T-flags（9.1）: `from_entry` の対応（ファイル、フォルダー、再解析ポイント、システム、組み合わせ）。 予約ビットが 0 であること
- T-data（9.1）: `add_item` が印を記録すること。 圧縮の前後で、印が項目に付いたままであること
- T-build（9.1）: 列挙の結果の種類と属性が、印になること
- T-apply（9.2、9.4）: 追加のイベントで記録し、登録済みの項目の追加では変えないこと。 ファイルの名前の変更で引き継ぐこと。 種類のない名前の変更のイベントで、印から種類を得て、確認の処理を呼ばないこと（ディレクトリの節のないフォルダーを含む）。 フォルダーの移動で、配下の印が変わらないこと。 要再走査で、登録済みの項目の印を更新すること
- T-snapshot（6.5、9.3）: 印の往復。 版 1 のファイルが `BadVersion` になること。 列 1 がない、未知の列、長さの不一致、予約ビットが 0 でない場合に `Malformed` になること。 全バイトの反転と切り詰めの総当たり（既存）に、列の表を含めること
- T-engine（9.5）: `describe` の `ItemInfo` に印が入ること
- Mutation Testing: `index/flags.rs`、`index/data.rs`、`index/build.rs`、`index/apply.rs`、`index/snapshot.rs` の変更した範囲


## Data Models

### Physical Data Model

スナップショットのファイルは、ヘッダー（48 バイト、リトル エンディアン）と、圧縮した本体からなる。

- ヘッダー: マジック `FSNP`（4）、形式の版 u16、並び u8（1 = ディレクトリ表）、圧縮方式 u8（1 = zstd フレーム）、項目数 u64、圧縮前の長さ u64、圧縮後の長さ u64、本体の CRC-32 u32、定義の指紋 u64、ヘッダーの CRC-32 u32（直前までの 44 バイト）
- 本体（圧縮前）: ディレクトリ数（varint）、各ディレクトリ（親の番号 + 1、名前の長さ、名前の UTF-8）、項目数、各項目（ディレクトリの番号、名前の長さ、名前の UTF-8）、ディレクトリの側表と項目の側表（それぞれ、件数と、各（番号、符号単位の数、UTF-16 の列）。 番号は昇順で、置換した名前と一致すること）。 版 2 では、末尾に列の表（列の数、列ごとに番号と長さと内容）を置く。 列 1 は、項目の種類と属性（1 項目 1 バイト。 「要件 9: 項目の種類と属性」）
- ディレクトリは、親が子より前に並ぶ。 根は、親の番号 + 1 が 0 である
- 幅とエンディアンを固定し、`usize` に依存しない（`tech.md` の移植性）
- 保存するのは、ファイル名とパスの情報と、項目の種類と属性（要件 9）だけである（要件 6.7）。 検索語と実行履歴を持つ型は、本体の符号化に渡さない


## Error Handling

### Error Strategy

- スナップショットの異常（欠落、切り詰め、マジックの不一致、版の違い、CRC の不一致、上限の超過、構造の不整合）は、どれも、そのインデックスだけを作り直す。 欠落は警告せず、定義の変更（指紋の不一致）も警告しない。 それ以外は `index.snapshot_corrupt`、`index.snapshot_too_large`、`index.snapshot_version` を発行する
- 変更イベントの異常（存在しないパスの削除、登録済みの追加、定義の外のパス、判定が `Skip` のパス）は、無視する（要件 4.8）。 イベントのパスが絶対パスでない、または空の場合は、無視する
- 列挙の異常（アクセス拒否、消えたディレクトリ）は、その枝を飛ばして続ける。 結果から外れた項目は、再走査の置き換えで削除される
- 件数の上限は、超過分を登録せず、1 回だけ警告する。 検索は、登録済みの項目で動作する（要件 7.2）
- 保存の失敗は、`nfr` の規則に従い、警告して続ける。 保存の途中で終了した場合は、直前に完了した内容が残る（`nfr/4.6`）


### Error Categories and Responses

- 破壊的な操作: 保存先の置き換えは、`write_atomic` に委ねる。 `cleanup_orphans` は、現在の設定の名前から計算したファイル名との比較だけで削除し、`idx_` で始まり `.snap` で終わる名前に限る。 設定の読み込みが失敗してインデックスが 0 件になった場合は、すべてのスナップショットを削除しない（設定の誤りで、保存済みのデータを失わないため）。 削除は、設定が有効に読めたときだけ行う
- 資源: 復元の途中のメモリは、圧縮した入力と、展開した本体が同時にある。 展開の直後に、圧縮した入力を解放する。 本体の上限は 256 MiB で、100 万件の標準的な本体（約 200 MiB 未満）に対応する
- 全インデックス合計の上限（要件 7.1）と差し替え: 差し替えは、古いデータの枠を返す前に新しいデータの枠を加えるため、合計を確認しない。 そのため、再構築は、私的な計数の上限を「上限 − 他のインデックスの合計」にして作り、`install`（復元）は、新しいデータの件数がその残りを超えるときは、差し替えずに偽を返す（呼び出し側は、作成に回す。 全体レビュー I3）
- 同時実行: 1 つのインデックスの更新は、1 つのワーカーだけが行う。 差し替え（再構築と復元）は、排他ロックの下で `IndexData` を入れ替える


## Testing Strategy

検証の区分は、`requirements.md` の値に従う。 試験の関数名かコメントに、要件の ID（例: `index/4.9`）を含める。 試験は、メモリ上の木で実装した `Lister` を使い、OS に触れない。


### Unit Tests（V1）

- T-config-named（1.8）: 名前つきの形式で、辞書順でない並び（`Zeta`、`Alpha`、`Mid`）が、書かれた順に保たれること。 空白と日本語の名前（引用符）、空の名前、大文字小文字を区別しない重複、長すぎる名前、`name` キーの警告、`default_index` が名前で解決されること、`[[index]]` の形式が従来どおり読めること、2 つの形式の混在が（書く順序によって）構文の誤り、または未知のキーの警告になること、見出しの位置と、子の表だけのときの並び、定義（`[[index.<名前>.definition]]`）が、その名前のインデックスに入ること
- T-config（1.1〜1.6、3.1）: 複数、名前なし、名前の重複、128 文字超、既定の指定が存在しない、有効が 0 件、検索の対象の不正な値、定義が 0 件
- T-data（2.2〜2.4、3.1）: 重複の排除、ASCII 大小文字違いの探索、孤立したサロゲートの名前（側表が保持され、元の UTF-16 を復元できる）、空の名前、長い名前（255 符号単位）、`Path` 用の領域の更新
- T-build（2.1、2.5、2.6）: 含める → 除外の順、除外されたディレクトリの配下を辿らないこと、同じファイルが複数のインデックスに入ること、作成の途中の読み取り
- T-apply（4.1〜4.9）: 各イベントの分岐、順序の逆転（追加の前の削除）、同じイベントの 2 回の適用（冪等）、ディレクトリの名前変更と移動（フルパスに依存する定義と、しない定義）、`Rescan` の置き換え。 性質試験: 乱数で作った木と、乱数のイベント列を適用した結果が、最終の木から作成した結果と、項目の集合として一致すること（4.9）
- T-set（4.10、5.1、6.2、7.1、7.2、8.2）: 読み取りの最中の更新の待ち、版の変化（追加、削除、圧縮、差し替え）、件数の上限（100 万 + 1 件目の拒否と警告が 1 回）、再構築の途中の読み取りが前の項目を返すこと、保存の期限（最初の変更から 5 分で、延びないこと）
- T-snapshot（6.3〜6.6）: 往復、定義の変更（指紋）、空、版の違い、全バイトの反転と切り詰めの総当たり（異常終了 0 件、検証のすり抜け 0 件）、宣言された大きさの超過（展開しない）、展開結果が宣言と異なる場合、構造の不整合（親の番号が自分以上、範囲外の番号、NUL と `\` を含む名前、UTF-8 でない名前）、50 万件で、平坦な並びの 20% 以下


### Integration Tests

- 復元から差分の要求までの流れ（V1）: `restore_index` → 差し替え → `needs_diff_scan`
- 保存先が書き込めない場合に、保存が警告して続くこと（V1。 `Storage` を読み取り専用にする）


### 実機の確認（V2）

- 1.7: 既定の設定ファイルの作成後に、スタート メニューのショートカットが検索できる
- 5.2: 3 つ以上のインデックスを切り替えて、`nfr/3.5` の値以内で検索できる
- 6.1、6.9、8.1: 終了時、保存のコマンド、再構築の実行と、保存先のファイルの更新時刻
- 6.8: 設定から削除したインデックスのスナップショットが、次の起動で削除される


### 文書とコードの照合（V3）

- 6.7: `encode` が受け取る型に、検索語と履歴が含まれないこと（項目の種類と属性は含めてよい）


## Security Considerations

- スナップショットは、改ざんされ得る入力として扱う（`nfr/7.2`）。 宣言された大きさを先に検査し、展開を打ち切り、構造を検証する。 CRC-32 は、破損の検出であり、悪意のある改ざんの検出ではない。 悪意のある内容でも、検証を通った内容は、名前と階層の構造を満たす。 パスは、後の実行の前に、`actions` が再度検査する
- 保存するのは、ファイル名とパスだけである（要件 6.7）。 保存先は、利用者のプロファイルの中にある


## 設計で確認する事項

### 未決事項

1. `Definition` の契約（`judge` の 3 値、`path_sensitive`、`canonical`）は、`path-rules` の設計で、本設計に合わせて定めた。 実装の前に、両方の設計書の型を照合する


### 実機で未確認の事項

- 50 万件の `C:\Windows` 型の分布での、本設計のメモリの実測値（見積もりは約 45 MB）。 100 MiB を超える場合は、追加の削減の候補を適用する
- 検索の対象が `Path` のインデックスの検索時間（`nfr/3.5` の 16 ms を満たすか）。 実測で、既定の対象を `Name` に限るか、並列で満たすかを判断する
- 100 万件のスナップショットの保存と復元の時間（PoC は 500 万件で復元 0.93 秒、圧縮 1.08 秒）
- HDD での復元の時間
- クラウド上のファイルの属性（`ONLINE_ONLY`、`PINNED`）が、Cloud Files API が再解析ポイントを隠す既定の状態でも、列挙の結果に現れること。 開発の環境に OneDrive がなく、PoC-15 を保留した（優先度は低い）。 設計は Microsoft の文書に基づく。 現れない場合は、印が付かず、従来と同じ扱い（アイコンは、パスごとの問い合わせ）になる


## Supporting References

- `docs/specs/index/research.md`: 調査の記録と、設計判断
- `docs/specs/nfr/design.md`: `Storage`、`Diag`、`Section`、`NameConv`
