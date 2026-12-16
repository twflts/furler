# Design Document

## Overview

本設計は、`watcher-scanner` の要件（要件 1〜4）を実現する、ディレクトリの監視、列挙、起動時の差分走査、回復を定める。 監視は、1 本のスレッドが、`ReadDirectoryChangesW` と I/O 完了ポートで、すべての対象ディレクトリを扱う。 列挙は、別の 1 本のスレッド（低優先度）が、`FindFirstFileExW` で行う。 変更の通知の復号、名前変更の対応づけ、回復の状態遷移、差分の計算は、OS に依存しない関数として `furler-core` に置き、V1 の自動テストで確認する。
利用者は、管理者権限なしで、ファイルの追加、削除、名前の変更を 1 秒以内に検索結果へ反映できる。 取りこぼしと監視の失敗は、再走査で回復する。


### Goals

- 1 本の監視スレッドで、複数の対象ディレクトリを監視し、待機中の CPU 使用を 0 にする（`nfr/3.6`）
- 通知の溢れ、監視の失敗、対象ディレクトリの消失から、状態遷移の表に従って回復する
- 起動時の差分走査で、追加と削除を漏れなく求める。 計算を `furler-core` に置き、V1 で確認する（要件 3.2）
- 列挙は、PoC で測定した方式（`FindExInfoBasic` と `FIND_FIRST_EX_LARGE_FETCH`）で行う


### Non-Goals

- 変更イベントの反映と索引の更新（`index`）、判定の規則（`path-rules`）、警告の表示（`ui`）
- NTFS 以外のファイル システムとネットワーク上のフォルダーの動作の保証（要件の範囲外。 ネットワーク上の定義は、`path-rules` が無効にする）
- NTFS の USN 変更ジャーナル（管理者権限が要るため使わない）


## Boundary Commitments

### This Spec Owns

- 監視の計画（どのディレクトリを、サブツリーつきで監視するか）、監視スレッド、通知の復号と、名前変更の対応づけ
- 監視の状態遷移（開始、再試行、無効、対象の消失、存在の確認）と、エラーの分類
- 列挙の実装（`Lister`）、走査サービス（要求の重複排除、再走査の間隔の制限）、起動時の差分走査（差分の計算と再確認）
- 取りこぼしの回復（溢れ → 要再走査）、アクセスできないフォルダーと競合の扱い
- 監視と走査に関する診断の種類


### Out of Boundary

- 変更イベントと `Lister` の型（`index` が定義する。 本設計は実装する側）
- 定義の判定（含める、除外する、枝刈り、リンクを辿るか）、パスの正準化（`path-rules`）
- 索引の更新と、スナップショットからの復元（`index`）
- 警告の表示（`ui`）


### Allowed Dependencies

- `index`（`ChangeEvent`、`Lister`、`IndexSet` の `children_of`、`reconcile`、`enumerate_scope`）、`path-rules`（`Definition`）、`nfr` の `common`（`Diag`、`NameConv`）
- `furler-win`: `windows-sys`。 `furler-core` は、OS に依存せず、`unsafe` を使わない


### Revalidation Triggers

- `ChangeEvent`、`Lister`、`RawEntry` の変更（`index`）
- `Definition` の契約（`judge`、`path_sensitive`、`follow_links`、`recurse`）の変更（`path-rules`）
- 監視の再試行の回数と間隔、存在の確認の間隔（診断と `ui` の表示）
- 走査の優先度とスレッドの数（`nfr/3.7`、`nfr/3.5` の予算）


## Architecture

### Existing Architecture Analysis

実装はない。 PoC-07 の結果が入力である。 標準ユーザで、`C:\Windows`、`C:\Program Files`、ユーザ フォルダー、OneDrive の監視と列挙ができた（`C:\System Volume Information` だけがアクセス拒否）。 フォルダーをまたぐ移動は、200 件中 200 件が削除と追加の対で届いた。 溢れは、4 KB のバッファで、読み取りを遅らせた試験で検出された（欠落 19,958 件に対し、溢れの検出が 42 回で、検出されない欠落は 0）。 64 KB 以上のバッファでは、20,000 件の作成で欠落がなかった。


### Architecture Pattern & Boundary Map

```mermaid
graph TB
    subgraph win[furler-win]
        Watcher[watcher thread IOCP]
        Scanner[scan thread]
        Lister[lister FindFirstFileExW]
        Probe[attribute probe]
    end
    subgraph core[furler-core watch]
        Plan[plan]
        Decoder[notify decoder]
        Health[health state machine]
        Diff[diff walker]
        Queue[scan queue]
    end
    Index[index IndexSet]
    Rules[path-rules]
    Watcher --> Decoder
    Watcher --> Health
    Plan --> Watcher
    Decoder --> Probe
    Decoder -->|ChangeEvent| Index
    Health -->|Rescan| Queue
    Scanner --> Queue
    Scanner --> Diff
    Diff --> Lister
    Diff --> Rules
    Diff -->|ChangeEvent| Index
    Index -->|enumerate requests| Queue
```

- Selected pattern: 状態の判断（計画、復号、遷移、差分）を `furler-core` の純粋な関数にし、OS の呼び出し（ハンドル、完了ポート、列挙）を `furler-win` の薄い層にする
- Domain/feature boundaries: 監視スレッドは、通知を `ChangeEvent` に変換して `index` のワーカーへ送るだけである。 索引を直接更新しない
- Steering compliance: `tech.md` の「資源の使用」に従い、監視は 1 スレッド、バッファは 64 KiB とし、待機中に起こされる要因を持たない


### Technology Stack

- 監視: `ReadDirectoryChangesW`（`bWatchSubtree`、重複 I/O）、`CreateIoCompletionPort`、`GetQueuedCompletionStatusEx`。 公式文書は、非同期の完了通知として、`GetOverlappedResult`、完了ポート、完了ルーチンを挙げる
- 列挙: `FindFirstFileExW`（`FindExInfoBasic`、`FIND_FIRST_EX_LARGE_FETCH`）。 22 万ファイル、16 万フォルダーで 6.4 秒（2 回目。 PoC-07）
- 属性の取得: `GetFileAttributesExW`
- 依存の追加なし（`windows-sys` の機能: `Win32_Storage_FileSystem`、`Win32_System_IO`、`Win32_System_Threading`）


## File Structure Plan

### Directory Structure

```
crates/furler-core/src/watch/
├── mod.rs        # 公開の再エクスポート
├── plan.rs       # RootSpec、WatchSpec、plan_watches（重なる対象の統合）
├── notify.rs     # RawNotify、NotifyDecoder（名前変更の対応づけ、イベントへの変換）、Probe
├── health.rs     # RootState、HealthInput、HealthAction、step、classify_os_error
├── diff.rs       # diff_walk（差分走査）、DiffSink
├── scan.rs       # ScanQueue（要求の重複排除、再走査の間隔の制限）
├── skipped.rs    # SkipTracker、RecordingLister（読めなかったフォルダーの件数の追跡と、パスの記録）
├── runner.rs     # run_request（走査の要求の実行。 差分走査のイベントを 1,000 件ずつ適用する ApplySink）
└── worker.rs     # 変更イベントの受け取りと適用のワーカー（監視のイベントの塊、列挙の要求）
crates/furler-win/src/watch/
├── mod.rs        # 公開の再エクスポート
├── watcher.rs    # WatchService（開始と停止。 監視の動的な追加と削除はない）、完了ポートのスレッド、ハンドル、バッファ、再発行
├── runtime.rs    # WatchRuntime、ScanService（走査のスレッド。 要求のキュー、中断、停止）
├── lister.rs     # Lister の実装（FindFirstFileExW。 中断の印を持つ）
└── probe.rs      # Probe の実装（GetFileAttributesExW）
crates/furler-win/src/fs_path.rs   # \\?\ の付与（パスを受け取る呼び出しで共通）
```


### Modified Files

- `docs/specs/index/design.md`: `IndexSet` に `children_of` と `reconcile` を持たせる（本設計の差分走査と再走査の入力）
- `docs/specs/nfr/design.md`: `furler-win` に `fs_path.rs` を持たせる（要件 `nfr/7.3`）

> `watch` の純粋な関数は、`furler-core` の中で、依存の向き（`plan`・`notify`・`health` ← `diff` ← `scan`）に従う。 `furler-win` は、`furler-core` の型を実装または利用する。


## System Flows

### 起動時の流れ

```mermaid
sequenceDiagram
    participant M as main
    participant W as watcher
    participant S as scan thread
    participant I as IndexSet
    M->>W: start watches plan
    W-->>M: started or failed per root
    M->>S: request diff scan or full build
    S->>I: children_of and enumerate
    S->>I: events
    W->>I: events during scan
```

- 監視を先に開始し、その後で差分走査を開始する（要件 3.3）。 走査の最中の通知は、走査の結果の前後を問わず、`index` に届き、冪等に反映される
- スナップショットがないインデックスは、差分走査ではなく、全体の走査（`index` の `build_index`）で作成する（要件 3.7）


### 監視の状態遷移

```mermaid
stateDiagram-v2
    [*] --> Starting
    Starting --> Watching : open ok
    Starting --> Retrying : transient error
    Starting --> Disabled : permanent error
    Starting --> Gone : root missing
    Watching --> Watching : overflow rescan
    Watching --> Retrying : read error transient
    Watching --> Gone : root missing
    Watching --> Disabled : permanent error
    Retrying --> Starting : timer 10s up to 3
    Retrying --> Disabled : 3 failures
    Gone --> Gone : timer 10s still missing
    Gone --> Starting : root exists
    Disabled --> [*]
```

- `Disabled` は、そのセッションの間、自動反映を止める。 起動時の差分走査と再構築は続く（要件 2.2）
- `Gone` に入るとき、対象ディレクトリの削除の通知（`Removed`）と警告を 1 回出す。 `Starting` に戻るとき、監視を始めてから、`Rescan` を要求する（要件 2.6）


## Requirements Traceability

- 1.1（V2）: `watcher` が通知を `NotifyDecoder` でイベントにして `index` へ送る。 確認: 実機の操作
- 1.2（V2）: 監視のハンドルは `FILE_LIST_DIRECTORY` で開き、特権を使わない。 確認: 実機の操作
- 1.3（V2）: 通知の到着から送出まで、待機を挟まない。 確認: 実機の測定
- 1.4（V2）: `bWatchSubtree` による。 追加されたフォルダーは、`index` の列挙の要求で取り込む。 確認: 実機の操作
- 1.5（V2）: `NotifyDecoder` が、旧い名前と新しい名前を対にする。 対にできないものは、削除と追加にする。 確認: 実機の操作、T-notify
- 1.6（V2）: 64 KiB のバッファ、溢れの検出、再走査。 確認: 実機の負荷試験
- 2.1（V2）: 溢れ（0 バイトの成功、または `ERROR_NOTIFY_ENUM_DIR`）から `Rescan` を出す。 確認: 実機の負荷試験、T-health
- 2.2（V2）: `Disabled` の状態と警告。 確認: 実機の操作
- 2.3（V2）: `Retrying`（10 秒、3 回まで）。 確認: T-health、実機の操作
- 2.4（V2）: アクセス拒否は `Disabled`（永続）。 差分走査で取り込む。 確認: 実機の操作
- 2.5（V2）: `Gone` への遷移で、対象のパスの `Removed` と警告を出す。 確認: 実機の操作
- 2.6（V2）: `Gone` の 10 秒の存在の確認と、再開。 確認: T-health、実機の操作
- 3.1（V2）: 差分走査が、`children_of` と列挙の差分をイベントにする。 確認: 実機の操作
- 3.2（V1）: `diff_walk` の追加と削除の求め方。 確認: T-diff
- 3.3（V2）: 監視の開始を先にする起動の順序。 確認: 実機の操作
- 3.4（V2）: 列挙の方式と低優先度。 確認: 実機の測定
- 3.5（V2）: 復元済みの索引を、走査の間も検索に使う（`index`）。 確認: 実機の操作
- 3.6（V1）: `diff_walk` が枝刈りの判定で配下を辿らない。 確認: T-diff
- 3.7（V2）: 全体の走査の分岐。 確認: 実機の操作
- 4.1（V2）: アクセス拒否のディレクトリを飛ばして続け、件数を 1 回の警告にまとめる。 確認: 実機の操作
- 4.2（V2）: 列挙のエラー `NotFound` を、その項目だけ飛ばす。 確認: 実機の操作、T-diff
- 4.3（V2）: `Definition` の `follow_links` に従う。 確認: 実機の操作
- 4.4（V2）: `fs_path.rs` が、`\\?\` を付ける。 確認: 実機の操作
- 4.5（V1）: `RecordingLister` が、飛ばしたフォルダーのパスを 20 件まで集め、ログ専用の診断にする。 確認: T-skipped


## Components and Interfaces

- `plan`（core）: 監視の計画。 要件: 1.1、1.4、4.3。 依存: `Definition`（P0）。 契約: Service
- `notify`（core）: 通知の復号。 要件: 1.1、1.5。 依存: `index::event`（P0）、`common::text`（P0）。 契約: Service
- `health`（core）: 状態遷移。 要件: 2.1〜2.6。 依存: なし。 契約: State
- `diff`（core）: 差分走査。 要件: 3.1、3.2、3.6、4.2。 依存: `index`（P0）、`Definition`（P0）。 契約: Batch
- `skipped`（core）: 飛ばしたフォルダーの数の追跡（`SkipTracker`）と、パスの記録（`RecordingLister`）。 要件: 4.1、4.5。 依存: `index::event`（P0）、`common::diag`（P0）。 契約: State
- `scan`（core）: 走査の要求の管理。 要件: 2.1、3.1、3.7。 依存: `diff`（P0）。 契約: Batch
- `watcher`（win）: 監視のスレッド。 要件: 1.1〜1.6、2.1〜2.6。 依存: `notify`（P0）、`health`（P0）。 契約: Event
- `lister`（win）: 列挙。 要件: 3.4、4.1、4.2、4.4。 依存: `fs_path`（P0）。 契約: Service


### core

#### plan

```rust
pub struct RootSpec { pub path: String, pub recurse: bool, pub link_target: Option<String> }
pub struct WatchSpec { pub open_path: String, pub report_path: String, pub subtree: bool }
pub fn plan_watches(roots: &[RootSpec]) -> Vec<WatchSpec>;
```

- 再帰する対象ディレクトリが、別の対象ディレクトリを含む場合、外側の 1 つの監視（サブツリーつき）にまとめる。 再帰しない対象は、サブツリーなしで監視する。 外側が再帰する場合は、内側を含める
- `report_path` は、通知のパスの前に付ける文字列である。 通常は `open_path` と同じである。 リンクを辿る定義のリンク先は、`open_path` をリンク先、`report_path` をリンクのパスにする（`index` が持つパスと一致させる）
- 監視の数が増えても、スレッドは 1 本のままである。 ハンドルとバッファ（64 KiB）は、監視の数だけ要る


#### notify

```rust
pub enum NotifyAction { Added, Removed, Modified, RenamedOld, RenamedNew }
pub struct RawNotify { pub action: NotifyAction, pub rel_name: Vec<u16> }

pub struct NotifyDecoder { /* 直前の RenamedOld を持ち越す */ }
impl NotifyDecoder {
    pub fn feed(&mut self, report_root: &str, batch: &[RawNotify], probe: &mut dyn Probe, is_pruned: &dyn Fn(&str) -> bool, out: &mut Vec<ChangeEvent>);
    pub fn flush_pending(&mut self, is_pruned: &dyn Fn(&str) -> bool, out: &mut Vec<ChangeEvent>);   // 持ち越した RenamedOld を削除にする
}
```

- 通知のパスは、`report_root` と相対名を `\` で連結し、`name_from_utf16` で変換する（孤立したサロゲートは `exact` に保持する。 保持するのは、最後の成分の名前だけである。 途中のフォルダーの名前に孤立したサロゲートがあるときは、その配下を、置換した名前で扱うため、開けない。 これは、制限とする）
- `RenamedOld` の直後が `RenamedNew` なら、`Renamed` にする。 直後がなく、バッファが終わった場合は、持ち越す。 次の通知の先頭が `RenamedNew` なら対にし、そうでなければ `Removed` にする。 持ち越してから 1 秒たっても次の通知が来ないときは、監視のスレッドの待機の時間切れで、`Removed` にする（旧い項目が残り続けないため）。 対にならない `RenamedNew` は `Added` にする
- `Added` と `RenamedNew` は、`probe` で種別と属性を得る。 存在しない（直後に削除された）場合は、イベントを出さない。 `Removed` が後続するため、結果は一致する
- 内容の変更（`Modified`）は、通知のフィルターが受け取らないため、通常は届かない（下の `watcher` の通知のフィルター）。 届いたときは、`Modified` として渡し（`index` は何もしない。 要件 1.1 のため）、同じパスの連続する `Modified` は、1 つにまとめる
- 対象外の判定は、ここでは行わない（`index` が、定義の判定で行う）。 ただし、`Definition::is_pruned(path)`（除外されたフォルダーの配下）が真のパスの通知は、送らずに捨てる。 ブラウザーのキャッシュなど、通知が多い除外対象で、CPU を使わないためである


#### health

```rust
pub enum RootState { Starting { rescan: bool, retries: u8 }, Watching { retries: u8 }, Retrying { attempt: u8, due: Instant }, Gone { next_check: Instant }, Disabled }
pub enum ErrorClass { Permanent, Gone, Transient }
pub enum HealthInput { Opened, OpenFailed { code: u32, root_exists: bool }, ReadFailed { code: u32, root_exists: bool }, Overflow, DataReceived, RootExists(bool), TimerDue }
pub enum HealthAction { OpenWatch, CloseWatch, StartRescan, WarnDisabled(u32), WarnGone, NoteBack, RemoveRoot, CheckRoot, ArmTimer(Instant) }

pub fn classify_os_error(code: u32) -> ErrorClass;
pub fn step(state: RootState, input: HealthInput, now: Instant) -> (RootState, Vec<HealthAction>);
```

- 再試行は 3 回まで、間隔は 10 秒である（要件 2.3）。 存在の確認の間隔は 10 秒である（要件 2.6）
- エラーの分類: 永続は、アクセス拒否（5）、機能なし（1）、不正なパスまたはパラメーター（123、87）。 消失は、ファイルまたはパスが見つからない（2、3）。 それ以外は、一時的である。 失敗の入力は、直後に確認した対象の存在（`root_exists`）を持ち、存在しなければ、エラーの番号に依らず、消失とする（対象が削除されたときに返るエラーの番号に依存しないため。 削除時の番号は PoC で未確認）。 `Gone` の存在の確認は、`CheckRoot` の動作に対する `RootExists` の入力で行う。 再試行の回数は `Starting.retries` と `Watching.retries` が持つ。 開くのは成功し、読み取りが毎回失敗する場合も、回数を数えて上限（3 回）で `Disabled` にする。 通知のデータ（1 バイト以上）を受け取ると（`DataReceived`）、`Watching.retries` を 0 に戻す。 回復（再試行と対象の再出現）の後に開けたときは、`rescan` により再走査を要求する
- `Lister::should_stop` が真のとき（走査の中断）、`walk_definition` はディレクトリごとに確かめて終える。 中断された結果は不完全なため、再構築は差し替えず、`Enumerate` は置き換えず（`cancelled` を返す）、全体の作成は、登録済みの項目を残す。 走査のスレッドは、要求を取り出して中断の印を戻した後に、停止の要求を再び確かめる
- 溢れ（`Overflow`）は、失敗ではない。 `Watching` のまま、`StartRescan` を出し、読み取りを再発行する
- 待機の期限は、`Retrying.due` と `Gone.next_check` の最も近い値である。 どちらもなければ、無期限に待つ（待機中の起床がない）


#### diff

```rust
pub trait DiffSink { fn push(&mut self, ev: ChangeEvent); fn ready(&mut self, probe: &mut dyn Probe); }
pub struct DiffStats { pub dirs: u64, pub denied: u64, pub vanished: u64, pub failed: u64, pub cycles: u64, pub cancelled: bool }
pub fn diff_walk(
    lister: &mut dyn Lister, set: &IndexSet, index: usize,
    probe: &mut dyn Probe, sink: &mut dyn DiffSink, cancel: &AtomicBool,
) -> DiffStats;   // 定義は、`set.definitions(index)` から得る
```

- 複数の定義がある場合、判定（含める、辿る）は、その項目を覆うすべての定義の和で行う（1 つの定義だけの判定で、他の定義が含める項目を削除しないため）。 対象ディレクトリごとに、明示的なスタックで、ディレクトリを深さ優先に辿る。 1 つのディレクトリで、`Lister::list` の結果と、`IndexSet::children_of` の結果を比べる
    - 判定は、作成（`index` の `enumerate_scope`）と同じく、登録するか（`Judge::registers`。 `Include` と `IncludeNoDescend`）と、配下を辿るか（`Judge::descends`。 `Include` と `Skip`）で行う。 辿らない設定のリンクのディレクトリ（ジャンクション）は、登録して、辿らない（`path-rules` の設計の judge の 2）
    - 列挙にあり、登録する判定で、索引にない項目は、`Added` を出す。 列挙にあり、索引にないディレクトリは、登録するか辿る判定なら、`Added`（ディレクトリ）を出し、辿る判定のときだけ辿る
    - 索引にあり、列挙にない項目は、`Removed` を出す（ディレクトリは、配下ごと索引が削除する）
    - 両方にあるディレクトリは、辿る判定のときだけ辿る。 判定が `SkipSubtree` のディレクトリは、索引から配下ごと削除する（要件 3.6）。 判定が `Skip` のディレクトリは、辿る（登録しない）。 判定が `IncludeNoDescend` のディレクトリは、残して辿らない
- イベントは、出す直前に `probe` で存在を再確認する（`Added` は存在すること、`Removed` は存在しないこと）。 並行する監視の通知で、索引と食い違った古い結果を出さないためである
- 飛ばしたフォルダーのパスの記録（要件 4.5）: `RecordingLister` が、`Lister` を包み、`list` が `AccessDenied` または `Other` を返したディレクトリのパスを、20 件（`SKIPPED_PATH_LOG_MAX`）まで控える。 `NotFound` は、控えず、数えない（`walk_definition` の数え方と同じ）。 `run_request` が、4 種類の要求のすべてで `RecordingLister` を通し、`RunReport::skipped_paths` に渡す。 呼び出し側は、`SkipTracker::record` が `scan.access_denied` を出したときだけ、そのパスを `scan.skipped_folder`（`Info`、ログ専用）の診断にして送る。 同じ数の再走査（起動の全体の作成と検証の差分走査）で、同じ内容を重ねて書かないためである
- `AccessDenied` のディレクトリは、飛ばして続け、`denied` を数える。 走査の最後に、件数を 1 つの警告にまとめる。 `NotFound` は、そのディレクトリまたは項目を飛ばす（`vanished`。 要件 4.2）
- リンクを辿る定義では、辿る前に、`Lister::first_visit`（`WinLister` は、ディレクトリの識別子（ボリュームのシリアル番号とファイル ID）の集合で判定する）で、同じ実体の再訪を検出し、打ち切る（循環）。 作成の列挙（`walk_definition`）も、同じ判定を使う
- `cancel` が真になったら、中断する。 イベントは `sink` に渡し、ディレクトリごとの処理の後に `ready` を呼ぶ。 実行側の `sink` は、1,000 件たまった時点で、`IndexSet::apply` に適用する（走査の全体が終わるまで、適用を遅らせない。 走査の間（50 万件で約 30 秒）に、監視が反映した削除や再作成を、古い結果で上書きしないため）。 走査の終了時に、残りを適用する
- 差分走査は、追加されたディレクトリの `Enumerate` を要求しない。 `diff_walk` が、追加されたディレクトリの配下を辿り、すべての項目のイベントを出すためである


#### scan

```rust
pub enum ScanRequest { DiffScan { index: usize }, FullBuild { index: usize }, Rebuild { index: usize }, Enumerate { index: usize, scope: String, replace: bool } }
pub struct ScanQueue { /* 重複排除、再走査の間隔 */ }
impl ScanQueue {
    pub fn push(&mut self, req: ScanRequest, now: Instant);
    pub fn pop_due(&mut self, now: Instant) -> Option<ScanRequest>;
    pub fn next_due(&self) -> Option<Instant>;
}
```

- 同じ `Enumerate` の要求は、1 つにまとめる。 `scope` が、実行を待つ別の `scope` の配下なら、配下の要求を捨てる。 まとめるときは、`replace` の論理和にする（置き換えを要する要求を、追加のみの要求に吸収させない）
- 溢れによる `Enumerate` は、同じ対象に対して、前回の開始から 10 秒の間隔を空ける。 間隔の間に溢れが重なった場合は、間隔の後に 1 回だけ実行する（継続する大量の変更で、列挙が連続して起動しないため）
- 要求の実行は、1 本の走査スレッドが、1 件ずつ行う（`thread_mode` の低優先度）。 `FullBuild` と `Enumerate` の結果は、`index` の `build_index` と `reconcile`（`replace` と、列挙の前に控えた版を渡す）に渡す


### win

#### watcher

**Contracts**: Event

- 1 本のスレッドが、`GetQueuedCompletionStatusEx` で待つ。 待機の時間切れは、`health` の期限である。 期限がなければ、無期限に待つ
- 監視ごとに、ディレクトリのハンドル（`FILE_LIST_DIRECTORY`、共有は読み取り・書き込み・削除、`FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED`）、`OVERLAPPED`、64 KiB のバッファを持つ。 開く前に、`fs_path` で `\\?\` を付ける
- 通知のフィルターは、ファイル名とディレクトリ名だけである。 内容、サイズ、時刻の変更は、索引が使わないため、受け取らない。 属性（隠し、システム、OneDrive の状態）の変更も、受け取らない: 受け取ると、ログなどへの書き込みのたびに、監視のスレッドが起き、通知のバッファが溢れやすいため。 属性の変更は、リアルタイムには反映せず、次回の起動の差分走査（`ItemFlags` の変化を更新する）か、再構築の後に反映する
- 完了ごとに、バッファを復号して `NotifyDecoder` に渡し、イベントの塊を、`index` のワーカーのチャネルへ送る。 次の読み取りは、復号の前に再発行する（通知の隙間を作らない）
- 完了のエラーと 0 バイトの完了は、`health::step` に渡し、返された `HealthAction` を実行する。 `OpenWatch` で開き直し、`RemoveRoot` でハンドルを閉じる。 停止は、`CancelIoEx` と完了の回収で行う


#### lister

- `FindFirstFileExW`（`FindExInfoBasic`、`FindExSearchNameMatch`、`FIND_FIRST_EX_LARGE_FETCH`）で、1 ディレクトリの直下を列挙する。 `.` と `..` は除く。 属性（隠し、システム、リパース ポイント）を `RawEntry` に入れる
- 名前は、`name_from_utf16` で変換する。 パスは、`fs_path` で `\\?\` を付ける（要件 4.4。 `LongPathsEnabled` が 0 の環境でも、260 文字を超えるパスを扱える。 PoC-07 の A25）
- エラーの変換: アクセス拒否（5）→ `AccessDenied`、ファイルまたはパスが見つからない（2、3）→ `NotFound`、それ以外 → `Other(code)`


## Data Models

本仕様は、永続するデータを持たない。 実行中の状態は、監視ごとの `RootState`、`ScanQueue`、`NotifyDecoder` の持ち越し 1 件だけである。 メモリは、監視の数 × 64 KiB のバッファと、列挙中のディレクトリ 1 つ分の `Vec<RawEntry>` が支配的である。


## Error Handling

### Error Strategy

- 監視の開始の失敗: 分類（永続、消失、一時）に従い、`Disabled`、`Gone`、`Retrying` へ遷移する。 どの場合も、他の監視と、走査は続く
- 溢れ: 失敗でなく、回復の入力である。 再走査で、索引を実態に合わせる
- 通知の復号の異常（バッファの長さの不整合、名前の長さが残りより大きい）: 残りのバッファを捨て、その監視に `Rescan` を要求する。 異常終了しない
- 列挙の異常: アクセス拒否と、消えた項目は、飛ばして続ける。 その他のエラーも、その枝を飛ばして続け、`vanished` と別に数える
- 資源: バッファの確保の失敗は、その監視の開始の失敗として、一時的に分類する


### Error Categories and Responses

- 利用者への警告: `watch.disabled`（`Detail::OsError`）、`watch.root_gone`、`watch.root_back`、`scan.access_denied`（`Detail::Count`）。 読めなかったフォルダーのパスは、`scan.skipped_folder`（`Detail::Path`）として、ログにだけ残す（要件 4.5。 画面の警告は、パスを含めない。 `nfr/6.3` が禁じる検索語、検索結果のファイル名、実行履歴ではないため）。 それ以外の診断は、パスをログに残さない。 対象のパスは、利用者の設定にあり、警告には入れない。 監視のスレッドは、警告に対象のパス（`WatchMessage::ScopedDiag` の `scope`）を付けて送り、ワーカーが、対象を含むインデックスの名前を、詳細（`Detail::Name`。 `watch.disabled` は `Detail::NameOsError`）に入れる。 複数のインデックスに含まれるときは、`, ` で並べる
- 再試行: 層は `health` の 1 つだけである。 `Retrying` は、冪等な操作（監視の開き直し）だけを再試行する


## Testing Strategy

試験の関数名かコメントに、要件の ID（例: `watcher-scanner/3.2`）を含める。


### Unit Tests（V1、`furler-core`）

- T-plan（1.4、4.3）: 重なる対象の統合、再帰しない対象、同じ対象の重複、リンク先の `report_path`
- T-notify（1.5）: 追加、削除、変更の変換。 旧い名前と新しい名前の対、バッファをまたぐ対、対にならない旧い名前、対にならない新しい名前、孤立したサロゲートの名前、除外されたフォルダーの配下の通知の破棄、連続する変更の統合、`probe` が `None` のとき
- T-health（2.1〜2.6）: 状態遷移の網羅（各状態 × 各入力）。 再試行が 3 回で `Disabled` になること、間隔が 10 秒であること、`Gone` の存在の確認と、再開、エラーの分類（5、1、123、87、2、3、その他）
- T-diff（3.2、3.6、4.2）: メモリ上の木の `Lister` と、固定の索引で、追加、削除、ディレクトリの追加と削除、枝刈り、`NotFound`、`AccessDenied` の件数、再確認で消えた項目、中断。 性質試験: 乱数の木 2 つ（索引側と実態）の差分を、`index` の `apply` で適用すると、索引が実態と一致すること
- T-skipped（4.1、4.5）: `RecordingLister` が、`AccessDenied` と `Other` のパスだけを控えること（`NotFound` と成功は控えない）、20 件で打ち切ること、4 種類の要求（作成、再構築、列挙、差分走査）の `skipped_paths` と `skipped_dirs` が、20 件以下で一致すること、`SkipTracker` が診断を出したときだけパスの診断を作ること、パスの診断が、画面に出ず、ログに出ること
- T-scan（2.1）: 重複排除、配下の要求の吸収、10 秒の間隔、溢れが重なった場合の 1 回の実行


### 実機の確認（V2）

利用者が、`tests/gui/verify_watch.ps1`（操作の後の候補の有無を、自動で判定する）と、`timing-trace` の版で実施し、`dist/verify/` に記録する。 スクリプトの 1.3 の判定は、操作の 1 秒後に検索語を打つ近似である。

- 1.1〜1.6: 作成、変更、名前変更、削除、フォルダーの作成と、配下のファイルの作成、ほかのフォルダーへの移動、20,000 件の作成。 反映までの時間（1.3）は、作成の時刻と、ログに記録した反映の時刻の差で測る
- 2.1〜2.6: 読み取りを遅らせた負荷（溢れ）、アクセスできないフォルダーの対象、対象ディレクトリの削除と再作成、監視の失敗の再試行
- 3.1〜3.7: スナップショットの復元後に、停止中のファイルの追加と削除が反映されること。 50 万件の差分走査の時間（30 秒以内）。 スナップショットがない場合
- 4.1〜4.4: 保護されたフォルダー（`C:\System Volume Information`）を含む対象、リンクを辿る設定、260 文字を超えるパス


## Security Considerations

- 通知と列挙の名前は、外部入力である。 長さと形式を検査し、`name_from_utf16` で、孤立したサロゲートがあっても異常終了しない（`nfr/7.1`）
- 監視は、管理者権限と特権を使わない。 `FILE_FLAG_BACKUP_SEMANTICS` を指定しても、特権がなければ、通常のアクセス検査が適用される
- ログに残す、読めなかったフォルダーのパスは、ユーザー名を含み得る（例: `C:\Users\<名前>\...`）。 ログは、利用者の `%LOCALAPPDATA%\Furler` にだけあり、Furler は送信しない。 ログを不具合の報告に添える利用者が、内容を確かめる。 件数を 20 件に限り、1 つのパスを 260 文字に切り詰める（`SafeText::from_path`）。 制御文字と書式制御文字は除く
- リンクを辿る設定では、循環と、対象の外へ出る経路を、識別子の集合で打ち切る。 辿る設定は、既定でオフである（`path-rules`）


## 設計で確認する事項

### 未決事項

なし。


### 実機で未確認の事項

- HDD での 50 万件の走査の所要時間（要件 3.4 の 30 秒は、SSD の PoC に基づく）。 報告を受けて直す
- 対象ディレクトリが削除されたときの、`ReadDirectoryChangesW` の完了のエラーの番号（本設計は番号に依存せず、存在の確認で決める）
- ディレクトリを丸ごと移動したときの、子孫の通知の形（本設計は、ディレクトリの `Added` を契機に、配下を列挙するため、依存しない）
- リンクを辿る定義で、リンク先の監視の動作（`report_path` の対応づけ）
- 低優先度のスレッドでの列挙の所要時間（`nfr` の未確認の事項と同じ）


## Supporting References

- `docs/specs/watcher-scanner/research.md`: 調査の記録と、設計判断
