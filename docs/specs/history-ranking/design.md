# Design Document

## Overview

本設計は、`history-ranking` の要件（要件 1〜4）を実現する、実行履歴の記録、順位の計算、保存と復元、消去を定める。 履歴は、パス、実行回数、最終実行日時の 3 つだけを持つ（検索語と引数は持たない）。 順位の値は、実行回数の対数と、最終実行日時からの経過時間による減衰を組み合わせて計算し、検索の結果の並べ替えに渡す。
利用者は、よく使う対象と最近使った対象を、少ない入力で選べる。 履歴は、OS のユーザごとに保存先へ保存され、破損しても、空の履歴で起動する。


### Goals

- 順位の値が、要件の単調な性質（回数が多いほど上位、最終実行が新しいほど上位）を、あらゆる経過時間で厳密に満たす
- 履歴が、検索の応答時間（`nfr/3.5`）を悪化させない
- 履歴のファイルが、破損、切り詰め、改ざん、未来の日時でも、異常終了しない


### Non-Goals

- 検索結果の生成と、履歴を使わない並び（`search`）、実行（`actions`）
- 消去のキーと確認の画面（`keybindings-modes`、`ui`）
- 履歴の同期、複数の PC 間の統合


## Boundary Commitments

### This Spec Owns

- 履歴の型（`HistoryEntry`）、記録、件数の上限（10,000 件）、削除（最終実行が最も古いもの）、消去
- 順位の値の計算式
- 履歴のファイルの形式、保存、復元、検証
- 設定 `[history]`（有効 / 無効）
- `search` への順位の提供（`HistoryRanks`）と、`actions` からの通知の受け取り（`HistorySink`）


### Out of Boundary

- 検索結果の並べ替え、履歴にない項目の並び（`search`）
- 実行の成否の判定と通知の呼び出し（`actions`）
- 保存の手順の実装、保存先（`nfr` の `Storage`）、保存を実行するスレッド（バイナリ）


### Allowed Dependencies

- `nfr` の `common`（`Storage`、`Diag`、`Section`、`limits`）、`search` の `HistoryRanks`（実装する側）、`actions` の `HistorySink`（実装する側）
- 外部の crate なし。 CRC-32 は、`index` と共有する実装を使う（`common` に置く）。 `furler-core` は、OS に依存せず、`unsafe` を使わない


### Revalidation Triggers

- `HistoryRanks` と `HistorySink` の契約の変更（`search`、`actions`）
- 順位の計算式の変更（`search` の順位の試験）
- ファイルの形式の変更（版を上げる。 旧い版は、空の履歴にして警告する）
- 件数と、パスの長さの上限の変更


## Architecture

### Existing Architecture Analysis

実装はない。 `index` のスナップショットと同じ方針（原子的な保存、版とチェックサム、上限つきの読み込み、破損時は使わない）を使う。 履歴は、最大 10,000 件で、1 件のパスは、ほとんどが 300 バイト未満である。 ファイルは、約 1〜3 MB 以下になる。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    Act[actions HistorySink]
    Store[HistoryStore]
    Score[score]
    Codec[codec]
    Saver[save coalescer]
    Worker[index worker]
    Disk[nfr Storage]
    Search[search HistoryRanks]
    Act -->|executed path| Store
    Store --> Score
    Store -->|needs save| Saver
    Saver --> Worker
    Worker --> Codec
    Codec --> Disk
    Store --> Search
```

- Selected pattern: 履歴は、メモリ上の表（キーは、ASCII を小文字にしたパス）で持ち、変更のたびに、全体を原子的に書き換える。 保存は、索引のワーカーのスレッドが実行し、連続する記録は、1 回の保存にまとめる
- Domain/feature boundaries: 履歴は、パスで、索引の項目を参照する（項目の番号を持たない）。 `search` が、パスを現在のインデックスの番号に解決する
- Steering compliance: 圧縮しない（CPU とコードの大きさを使わない。 ファイルは小さい）


### Technology Stack

- 保存: `Storage::write_atomic`（`nfr`）、形式は自前のバイナリ、整合は CRC-32
- 時刻: UTC の Unix 時刻（秒）。 `Clock` を注入できる
- 数値: 順位の値の計算は `f64`


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/history/
├── mod.rs      # 公開の再エクスポート
├── store.rs    # HistoryEntry、HistoryStore（記録、消去、上限、世代）、HistorySink と HistoryRanks の実装
├── score.rs    # 順位の値の計算（score）
├── codec.rs    # ファイルの符号化、復号、検証
└── config.rs   # [history] の読み取り、診断の種類
crates/furler-core/src/common/crc32.rs   # index と共有する CRC-32
```


### Modified Files

- `docs/specs/index/design.md`: CRC-32 を、`common` の共有の実装にする（`snapshot.rs` の自前の実装を、`common` に移す）

> 依存の向きは、`score`・`codec` ← `store` ← `config` である。 逆向きに参照しない。


## System Flows

### 記録から保存まで

```mermaid
sequenceDiagram
    participant A as actions
    participant S as HistoryStore
    participant W as index worker
    participant D as Storage
    A->>S: executed path
    S->>S: update entry and evict
    S->>W: request save
    W->>S: take snapshot of entries
    W->>D: write atomic history file
```

- 記録（要件 1.1）は、メモリ上の更新だけで返る。 保存は、索引のワーカーが、直後に実行する。 保存の最中に、さらに記録があった場合は、保存の完了後に、もう 1 回だけ保存する（連続する記録を、1 回にまとめる）


## Requirements Traceability

- 1.1（V1）: `HistoryStore::executed` が、パス、実行回数、最終実行日時を記録する。 確認: T-store
- 1.2（V1）: キーを ASCII の小文字にして、1 件にまとめる。 確認: T-store
- 1.3（V1）: `enabled = false` のとき、記録も順位も空で、既存の履歴を削除しない。 確認: T-store
- 1.4（V1）: 10,000 件を超えるとき、最終実行が最も古い履歴から削除する。 確認: T-store
- 1.5（V3）: `HistoryEntry` が、パス、実行回数、最終実行日時だけを持つ。 確認: コードの照合
- 1.6（V1）: 記録のたびに、保存を要求する。 確認: T-store、T-saver
- 2.1（V1）: `[history] enabled`。 確認: T-config
- 2.2（V1）: `entries()` に含まれる項目が、`search` で、履歴にない項目より上位に並ぶ。 確認: T-score、`search` の T-rank
- 2.3（V1）: 順位の値が、実行回数について、厳密に単調である。 確認: T-score
- 2.4（V1）: 順位の値が、最終実行日時について、厳密に単調である。 確認: T-score
- 2.5（V1）: 履歴にない項目は、`search/5.5` に従う（本仕様は、並べない）。 確認: `search` の T-rank
- 2.6（V2）: 履歴の項目の解決と照合の費用。 確認: 実機の測定
- 3.1（V1）: `restore` が、ファイルを読み、検証して、復元する。 確認: T-codec
- 3.2（V1）: ファイルがないとき、空の履歴にする。 確認: T-codec
- 3.3（V1）: 破損、版の違い、上限の超過のとき、空の履歴にして警告する。 確認: T-codec
- 3.4（V1）: 未来の日時を、現在の時刻に切り上げて（経過時間を 0 にして）計算する。 確認: T-score、T-codec
- 4.1（V2）: `clear` が、全件を削除し、空のファイルを保存する。 確認: 実機の操作、T-store
- 4.2（V2）: 確認の取り消しで、何も呼ばない（`ui`）。 確認: 実機の操作


## Components and Interfaces

- `store`（core）: 履歴の保持と記録。 要件: 1.1〜1.4、1.6、4.1。 依存: `score`（P0）、`codec`（P1）。 契約: Service、State
- `score`（core）: 順位の値。 要件: 2.2〜2.4、3.4。 依存: なし。 契約: Service
- `codec`（core）: 保存形式。 要件: 3.1〜3.3。 依存: `common::crc32`（P0）、`common::store`（P0）。 契約: Service
- `config`（core）: `[history]`。 要件: 2.1。 依存: `common::config_read`（P0）。 契約: Service


### store

```rust
pub struct HistoryEntry { pub path: String, pub count: u32, pub last: i64 }   // last は UTC の Unix 時刻（秒）

pub trait Clock: Send + Sync { fn now(&self) -> i64; }

pub struct HistoryStore { /* Mutex<Inner>、世代、保存の要求の印 */ }
impl HistoryStore {
    pub fn new(enabled: bool, clock: Arc<dyn Clock>) -> HistoryStore;
    pub fn load(&self, entries: Vec<HistoryEntry>);          // 復元した内容を、置き換える
    pub fn clear(&self);                                       // 全件を削除し、保存を要求する
    pub fn take_save_request(&self) -> bool;                   // 保存の要求があれば、印を下ろして true
    pub fn snapshot(&self) -> Vec<HistoryEntry>;               // 保存用の複製
}
impl HistorySink for HistoryStore { fn executed(&self, path: &AbsPath); }
impl HistoryRanks for HistoryStore { fn generation(&self) -> u64; fn entries(&self) -> Vec<(String, u64)>; }
```

- 内部の表は、キー（パスを ASCII だけ小文字にした文字列）から `HistoryEntry` への写像である。 `executed` は、同じキーの項目があれば、`count` を 1 増やし（`u32` の上限で止める）、`last` を現在の時刻に更新し、パスを今回の綴りにする。 なければ、`count = 1` で追加する。 件数が 10,000 を超えたら、`last` が最小の項目を 1 件削除する（同じなら `count` が小さい方）。 世代を 1 増やし、保存の要求を立てる
- パスが 2,048 バイトを超える場合は、記録しない（長いパスの履歴は、順位に使わない。 ファイルの大きさの上限を決めるため）
- `enabled = false` のとき、`executed` は何もしない。 `entries()` は空を返す（要件 1.3）。 既存の履歴は、メモリにもファイルにも残す。 無効の間は、起動時にファイルを読まない（省メモリ）。 設定の再読み込みで有効になったとき、1 回だけ読み込む（`HistoryStore::is_loaded`、`history::restore_if_needed`）
- `clear` は、有効と無効のどちらでも、メモリを空にし、空の履歴のファイルを保存する（要件 4.1）


### score

```rust
pub fn score(count: u32, last: i64, now: i64) -> u64;
```

- 値は、`(1 + ln(1 + count)) / (1 + age / H)` を `10^15` 倍して、`u64` にしたものである。 `age` は、`max(0, now - last)` の秒数、`H` は 30 日（2,592,000 秒）である。 `count` が大きいほど、`ln` の項が増え、値が増える。 `last` が新しいほど、`age` が小さく、値が増える。 どちらも、すべての経過時間で、厳密な単調性を持つ（減衰が、べき乗の形で、0 に飽和しないため）。 `now < last`（未来の日時）は、`age = 0` にする（要件 3.4）
- `u64` への変換後の同値は、100 年を超える経過時間でだけ起こり得る（1 秒の差が、`10^15` 倍の値で 1 未満になる）。 試験では、100 年までの範囲で、厳密な単調性を確認する
- 値は、履歴にある項目の間の順序だけに使う。 履歴にない項目との比較は、`search` が、履歴にある項目を先に並べる規則で行う（要件 2.2）。 値の絶対値に、意味はない
- 古い履歴の影響が、時間とともに薄れる（`age` が 30 日で、値が約 1/2、1 年で約 1/13）。 実行回数が多くても、長く使わなければ、最近使った項目に抜かれる


### codec

```rust
pub struct HistoryLimits { pub max_entries: u32 /*10,000*/, pub max_path_bytes: u32 /*2,048*/, pub max_file_bytes: u64 /*24 MiB*/ }
pub enum HistoryError { Truncated, BadMagic, BadVersion, BadChecksum, TooLarge, Malformed(&'static str) }
pub fn encode(entries: &[HistoryEntry]) -> Vec<u8>;
pub fn decode(bytes: &[u8], limits: &HistoryLimits) -> Result<Vec<HistoryEntry>, HistoryError>;
pub fn restore(storage: &Storage, bag: &mut DiagBag) -> Vec<HistoryEntry>;
pub fn save(storage: &mut Storage, entries: &[HistoryEntry], bag: &mut DiagBag);
```

- ファイル名は `history.bin`（`%LOCALAPPDATA%\Furler`。 要件 4.2）。 形式（リトル エンディアン）: マジック `FHST`（4）、形式の版 u16、予約 u16、件数 u32、本体の CRC-32 u32、ヘッダーの CRC-32 u32（直前の 16 バイト）、本体。 本体は、件ごとに、パスの長さ（u16）、パスの UTF-8、実行回数（u32）、最終実行日時（i64）である。 圧縮しない
- 検証の順序: 長さ → マジック → 版 → ヘッダーの CRC → 件数の上限 → 本体の長さが、件数とパスの長さから計算した長さと一致すること → 本体の CRC → 各項目（UTF-8、NUL を含まない、長さの上限、実行回数が 1 以上）。 失敗は、すべて `HistoryError` にして、空の履歴にする
- 読み込みは、`Storage::read_limited(max_file_bytes)` で行う。 ファイルがなければ、空の履歴で、警告しない（要件 3.2）。 破損、版の違い、上限の超過のときは、`history.corrupt`、`history.version`、`history.too_large` を警告し、空の履歴で起動する（要件 3.3、`nfr/4.7`）。 破損したファイルは、削除も退避もしない。 次の保存で、置き換わる。 入出力の失敗（他のプロセスのロクなど）で読めなかったときは、破損と区別し、`history.unreadable` を警告し、空の履歴で起動する。 このときは、既存のファイルを上書きしないよう、保存を保留し、履歴の消去（`HistoryStore::clear`）で解く
- 同じキーの項目が複数あるファイルは、読み込み時に統合する（`count` を合計し、`last` は大きい方。 `u32` の上限で止める）


### config

```toml
[history]
enabled = true     # 履歴による順位付け。 既定は有効
```

- 型の誤りは、`nfr/5.6` に従い、既定値（有効）にして警告する


## Data Models

### Domain Model

- 履歴の項目は、パス（ASCII の大文字小文字を区別しない同一性）、実行回数、最終実行日時の 3 つである。 索引の項目との対応は、パスで、実行時に解決する（履歴は、索引の項目の番号を持たない）
- 不変条件: 項目数は、10,000 以下。 実行回数は、1 以上。 キーは、一意


### Physical Data Model

`codec` の節のとおりである。 件数が 10,000 で、パスの平均が 150 バイトのとき、約 1.6 MB である。 保存のたびに、全体を書き換える（SSD で数 ms）。


## Error Handling

### Error Strategy

- 読み込みの失敗: 空の履歴で起動する。 警告は 1 回（`nfr` の重複の抑制）。 ファイルは、次の保存まで残る
- 保存の失敗: `Storage` の規則に従う。 権限の失敗は、`ReadOnly` で、以後の保存をしない（符号化も、書き込みもせず、保存の要求を消費する）。 一時的な失敗（容量、ロック）は、次の記録で再度保存する。 メモリ上の履歴は、保存の成否にかかわらず、更新済みである
- 時刻の異常: 未来の日時は、経過時間 0 として扱う（要件 3.4）。 時計が戻った場合も、同じである。 `last` が負の値のファイルは、`age` を大きくして扱う（異常にしない）
- 資源: 件数、パスの長さ、ファイルの大きさの上限が、確保の大きさを決める


### Error Categories and Responses

- 利用者への警告: `history.corrupt`、`history.version`、`history.too_large`、`history.unreadable`（`Detail::Store(History)`）。 パスと内容を含めない
- 履歴の内容は、ログに記録しない（`nfr/6.3`）。 件数と、エラーの種類だけを、診断に含める


## Testing Strategy

試験の関数名かコメントに、要件の ID（例: `history-ranking/2.4`）を含める。 時刻は、`Clock` を注入する。


### Unit Tests（V1）

- T-store（1.1〜1.4、1.6、4.1）: 初回の記録、2 回目（回数、日時、綴り）、ASCII の大文字小文字違いの統合、全角と半角の別の項目、10,000 件と 10,001 件（最古の削除、同時刻の扱い）、2,048 バイトを超えるパス、無効のときの記録と順位、無効のときの `clear`、`count` の上限、並行する記録
- T-score（2.2〜2.4、3.4）: 性質試験。 任意の `count1 < count2`、同じ `last`、任意の `now` で、`score1 < score2`。 任意の `last1 < last2`、同じ `count` で、`score1 < score2`（100 年の範囲）。 `last` が未来、`now` と等しい、`i64` の端、`count` が 0 と最大
- T-codec（3.1〜3.3）: 往復、空の履歴、ファイルなし、全バイトの反転と切り詰めの総当たり（異常終了 0、すり抜け 0）、版の違い、件数が 10,001、パスの長さが上限超過、UTF-8 でないパス、NUL を含むパス、`count` が 0、重複したキー、ファイルが上限を超える
- T-saver（1.6）: 連続する記録が 1 回の保存になること、保存の最中の記録が、完了後に 1 回の保存になること
- T-config（2.1）: 既定、型の誤り


### 実機の確認（V2）

- 2.6: 10,000 件の履歴で、`nfr/3.5` の値以内で候補が更新されること（`timing-trace`）
- 4.1、4.2: 消去の確認の承認と取り消し。 消去後に再起動して、履歴が空であること


### 文書とコードの照合（V3）

- 1.5: `HistoryEntry` と `codec` の符号化が、パス、実行回数、最終実行日時以外を持たないこと


## Security Considerations

- 履歴のファイルは、改ざんされ得る入力である。 大きさと件数の上限、長さの検査、CRC-32 で、破損と切り詰めを検出する。 悪意のある改ざんの検出は、要件にない。 履歴の内容は、順位にだけ使い、パスから、直接、何も実行しない
- 履歴は、利用者のプロファイルの中に保存する。 ログと診断に、パスを含めない


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- 履歴 10,000 件の解決（`find`）と照合を含めた、入力から更新までの時間（`search` の予算の内訳）
- 順位の式（`H` = 30 日）の使い勝手。 利用者の評価の後に、定数を調整する（式の形は、単調性の試験で守る）


## Supporting References

- `docs/specs/history-ranking/research.md`: 調査の記録と設計判断
- `docs/specs/index/design.md`（スナップショットの形式と検証）、`docs/specs/nfr/design.md`（`Storage`）
