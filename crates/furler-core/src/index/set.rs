//! 複数のインデックスの保持と、読み取りの契約（`index/4.10`、`5.1`、`6.2`、`7.1`、`7.2`、`8.2`）。
//!
//! インデックスごとに `RwLock` で保護する。 読み取りは共有ロック、更新は 256 イベントまたは 1 ms の単位の
//! 排他ロックで行う。 再構築と復元は、ロックの外で新しいデータを作り、差し替える。

use super::apply::{ApplyOutcome, apply_batch, limit_warning, reconcile_scope};
use super::build::{ListedDir, ScopeListing, walk_definition};
use super::cap::CapCounter;
use super::config::{IndexConfigSet, SearchTarget};
use super::data::{ChildLists, IndexData, Version};
use super::diag::IndexDiag;
use super::event::{ChangeEvent, Lister, Probe};
use super::names::{Bitmap, NameStore};
use crate::common::diag::{DiagBag, DiagKind};
use crate::rules::definition::Definition;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

/// 更新の排他ロックを、一度に保持するイベントの数の上限。
pub const APPLY_CHUNK_EVENTS: usize = 256;
/// 更新の排他ロックを、一度に保持する時間の目安。
pub const APPLY_CHUNK_TIME: Duration = Duration::from_millis(1);
/// 最初の変更から、保存の期限までの時間。
pub const SAVE_DELAY: Duration = Duration::from_secs(5 * 60);
/// 初回の作成で、排他ロックを取って追加する項目の数。
pub const BUILD_CHUNK_ITEMS: usize = 100;
/// 圧縮する、生存しない項目の最小の件数と割合。
pub const COMPACT_MIN_DEAD: usize = 10_000;
/// 圧縮する、生存しない項目の割合（分母が 4。 25%）。
pub const COMPACT_DEAD_DIVISOR: usize = 4;

/// 作成と再構築の結果。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuildOutcome {
    /// 完了後に、検証の差分走査が要る（作成の間に起きた変更の取りこぼしを解消する）。
    pub needs_diff_scan: bool,
    /// 列挙できずに飛ばしたディレクトリの数。
    pub failed_dirs: u32,
    /// 件数の上限に達した。
    pub cap_reached: bool,
}

/// 直下の生存する項目とディレクトリの名前（差分走査用）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Children {
    /// 直下の項目の名前（元の綴り）。
    pub files: Vec<String>,
    /// `files` の各項目の種類と属性の印（同じ順序）。
    pub file_flags: Vec<super::flags::ItemFlags>,
    /// 直下のディレクトリの名前（元の綴り）。
    pub dirs: Vec<String>,
}

#[derive(Debug)]
struct IndexSlot {
    name: String,
    search_target: SearchTarget,
    defs: Vec<Definition>,
    data: RwLock<IndexData>,
    dirty_since: Mutex<Option<Instant>>,
    /// 差分走査の間だけ持つ、ディレクトリ別の一覧。
    /// 差分走査の間の一覧と、作ったときの `epoch`（圧縮や差し替えで番号が変わると、使えない）。
    diff_lists: Mutex<Option<(u64, ChildLists)>>,
}

/// 複数のインデックスの集まり。
#[derive(Debug)]
pub struct IndexSet {
    slots: Vec<IndexSlot>,
    default: usize,
    cap: Arc<CapCounter>,
}

fn lock_read<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn lock_write<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 保存が必要な変更の検出に使う値。 項目だけでなく、ディレクトリの作成と削除も含める（全体レビュー I12）。
fn change_marker(data: &IndexData) -> (u64, usize, u64, usize, u64) {
    (
        data.live_items(),
        data.item_slots(),
        data.live_dirs(),
        data.dir_slots(),
        data.version().dir_gen,
    )
}

fn lock_mutex<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 読み取りの視点を得るための、共有ロックの保持。
#[derive(Debug)]
pub struct IndexReadGuard<'a> {
    name: &'a str,
    guard: RwLockReadGuard<'a, IndexData>,
}

impl IndexReadGuard<'_> {
    /// 保存（符号化）のために、データを読む。
    pub(crate) fn data(&self) -> &IndexData {
        &self.guard
    }

    /// 読み取りの視点。 保持の間だけ有効である。
    #[must_use]
    pub fn view(&self) -> IndexView<'_> {
        IndexView {
            name: self.name,
            data: &self.guard,
        }
    }
}

/// `search` と `history-ranking` が項目を読む契約。
///
/// 版の意味: `epoch` と `dir_gen` が前回と同じなら、前回の結果の項目の番号は有効である。
/// 新しい項目は、`len` が増えた分の末尾にある。 削除された項目は `alive` で除く。 `epoch` が変わったら、前回の結果は捨てる。
#[derive(Clone, Copy, Debug)]
pub struct IndexView<'a> {
    name: &'a str,
    data: &'a IndexData,
}

impl<'a> IndexView<'a> {
    /// インデックスの名前。
    #[must_use]
    pub fn name(&self) -> &'a str {
        self.name
    }

    /// 版。
    #[must_use]
    pub fn version(&self) -> Version {
        self.data.version()
    }

    /// 小文字化した名前の領域（開始位置の表、大文字の印を含む）。
    #[must_use]
    pub fn names(&self) -> &'a NameStore {
        self.data.names()
    }

    /// 生存の印。
    #[must_use]
    pub fn alive(&self) -> &'a Bitmap {
        self.data.alive()
    }

    /// 項目の所属ディレクトリの表。
    #[must_use]
    pub fn item_dir(&self) -> &'a [u32] {
        self.data.item_dirs()
    }

    /// ディレクトリの絶対パスの領域（検索の対象がパスのとき）。
    #[must_use]
    pub fn dir_paths(&self) -> Option<&'a NameStore> {
        self.data.dir_paths()
    }

    /// 生存する項目の数。
    #[must_use]
    pub fn live_items(&self) -> u64 {
        self.data.live_items()
    }

    /// 項目の名前（元の綴り）。
    #[must_use]
    pub fn name_of(&self, id: u32) -> String {
        self.data.item_name(id)
    }

    /// 項目の絶対パス（元の綴り）。 表示と実行に使う。
    #[must_use]
    pub fn full_path(&self, id: u32) -> String {
        self.data.item_full_path(id).unwrap_or_default()
    }

    /// 全項目の種類と属性の印（添字は項目の番号。 `index/9.1`）。
    #[must_use]
    pub fn item_flag_bytes(&self) -> &'a [u8] {
        self.data.item_flag_bytes()
    }

    /// 項目の種類と属性の印（`index/9.1`）。
    #[must_use]
    pub fn item_flags(&self, id: u32) -> super::flags::ItemFlags {
        self.data.item_flags(id)
    }

    /// 孤立したサロゲートを含む名前の、元の UTF-16。
    #[must_use]
    pub fn exact_utf16(&self, id: u32) -> Option<&'a [u16]> {
        self.data.item_exact(id)
    }

    /// 絶対パスから、生存する項目の番号を探す（履歴の順位づけ用）。
    #[must_use]
    pub fn find(&self, full_path: &str) -> Option<u32> {
        self.data.find_item_by_path(full_path)
    }
}

impl IndexSet {
    /// 設定から、空のインデックスの集まりを作る。 上限は、製品の値（100 万件）。
    #[must_use]
    pub fn new(cfg: &IndexConfigSet) -> Self {
        Self::with_cap(cfg, Arc::new(CapCounter::standard()))
    }

    /// 上限の計数を指定して作る（試験用）。
    #[must_use]
    pub fn with_cap(cfg: &IndexConfigSet, cap: Arc<CapCounter>) -> Self {
        let slots = cfg
            .indexes
            .iter()
            .map(|c| IndexSlot {
                name: c.name.clone(),
                search_target: c.search_target,
                defs: c.definitions.clone(),
                data: RwLock::new(IndexData::new(
                    Arc::clone(&cap),
                    c.search_target == SearchTarget::Path,
                )),
                dirty_since: Mutex::new(None),
                diff_lists: Mutex::new(None),
            })
            .collect();
        Self {
            slots,
            default: cfg.default,
            cap,
        }
    }

    /// インデックスの数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// インデックスがないか。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// 既定のインデックスの添字。
    #[must_use]
    pub fn default_index(&self) -> usize {
        self.default
    }

    /// インデックスの名前。
    #[must_use]
    pub fn name(&self, index: usize) -> Option<&str> {
        self.slots.get(index).map(|s| s.name.as_str())
    }

    /// 検索の対象。
    #[must_use]
    pub fn search_target(&self, index: usize) -> Option<SearchTarget> {
        self.slots.get(index).map(|s| s.search_target)
    }

    /// インデックスの定義。
    #[must_use]
    pub fn definitions(&self, index: usize) -> &[Definition] {
        self.slots.get(index).map_or(&[], |s| s.defs.as_slice())
    }

    /// 登録件数の計数。
    #[must_use]
    pub fn cap(&self) -> &Arc<CapCounter> {
        &self.cap
    }

    /// 共有ロックを取り、読み取りの視点を返す。 範囲外の添字は `None`。
    #[must_use]
    pub fn read(&self, index: usize) -> Option<IndexReadGuard<'_>> {
        let slot = self.slots.get(index)?;
        Some(IndexReadGuard {
            name: &slot.name,
            guard: lock_read(&slot.data),
        })
    }

    fn mark_dirty(slot: &IndexSlot) {
        let mut d = lock_mutex(&slot.dirty_since);
        if d.is_none() {
            *d = Some(Instant::now());
        }
    }

    /// 保存が必要なことを記録する（保存に失敗したときの再記録にも使う）。
    pub fn mark_dirty_index(&self, index: usize) {
        if let Some(s) = self.slots.get(index) {
            Self::mark_dirty(s);
        }
    }

    /// 変更イベントを、すべてのインデックスに適用する。 排他ロックは、256 イベントまたは 1 ms ごとに解放する。
    pub fn apply(
        &self,
        events: &[ChangeEvent],
        probe: &mut dyn Probe,
        bag: &mut DiagBag,
    ) -> ApplyOutcome {
        let mut total = ApplyOutcome::default();
        // 要求の範囲（小文字）から、`total.enumerate` の位置へ。 線形探索にすると、要求の数の 2 乗になる（全体レビュー I14）。
        let mut requested: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for slot in &self.slots {
            let mut rest = events;
            let mut changed = false;
            while !rest.is_empty() {
                let mut data = lock_write(&slot.data);
                let before = change_marker(&data);
                let start = Instant::now();
                let mut taken = 0usize;
                // 時間切れでも、最低 1 回は進める。
                while taken < rest.len()
                    && taken < APPLY_CHUNK_EVENTS
                    && (taken == 0 || start.elapsed() < APPLY_CHUNK_TIME)
                {
                    let step = (rest.len() - taken).min(16);
                    let part = rest.get(taken..taken + step).unwrap_or(&[]);
                    let out = apply_batch(&mut data, &self.cap, &slot.defs, part, probe);
                    for w in out.warnings {
                        if w.id == IndexDiag::LimitReached.id() {
                            bag.push(limit_warning(&slot.name));
                        }
                    }
                    for e in out.enumerate {
                        // 同じ範囲は 1 つにまとめる。 置き換えを要する要求を、追加のみの要求に吸収させない。
                        let key = e.path.text.to_ascii_lowercase();
                        match requested
                            .get(&key)
                            .and_then(|&i| total.enumerate.get_mut(i))
                        {
                            Some(x) => x.replace |= e.replace,
                            None => {
                                requested.insert(key, total.enumerate.len());
                                total.enumerate.push(e);
                            }
                        }
                    }
                    taken += step;
                }
                changed |= before != change_marker(&data);
                drop(data);
                self.compact_if_needed(slot);
                rest = rest.get(taken..).unwrap_or(&[]);
            }
            if changed {
                Self::mark_dirty(slot);
            }
        }
        total
    }

    /// 生存しない項目が、10,000 件以上かつ 25% 以上か。
    fn needs_compaction(data: &IndexData) -> bool {
        let slots = data.item_slots();
        let dead = slots.saturating_sub(data.live_items() as usize);
        dead >= COMPACT_MIN_DEAD && dead * COMPACT_DEAD_DIVISOR >= slots
    }

    /// 必要なら、共有ロックで圧縮したデータを作り、排他ロックでは差し替えだけを行う（全体レビュー I2。
    /// 50 万件で、圧縮は数十 ms かかるため、排他ロックの中では行わない）。 作っている間にデータが変わった
    /// ときは、差し替えずに捨てる（次の `apply` で、再び試す）。
    fn compact_if_needed(&self, slot: &IndexSlot) {
        let (marker, epoch, mut fresh) = {
            let data = lock_read(&slot.data);
            if !Self::needs_compaction(&data) {
                return;
            }
            (change_marker(&data), data.version().epoch, data.compacted())
        };
        let old = {
            let mut data = lock_write(&slot.data);
            if change_marker(&data) != marker || data.version().epoch != epoch {
                return;
            }
            fresh.bump_epoch(epoch);
            fresh.rebind(Arc::clone(&self.cap));
            let mut old = std::mem::replace(&mut *data, fresh);
            old.release_cap();
            old
        };
        // 古いデータの解放（大きな領域）は、ロックの外で行う。
        drop(old);
    }

    /// 新しいデータを、ロックの外で作った後に、差し替える。 版を進め、保存が必要なことを記録する。
    /// 合計の上限を超えるときは、差し替えずに、新しいデータを返す（`Err`。 大きいため、`Box`）。 上限の確認と、枠の差し替え（新しい枠の追加と、
    /// 古い枠の返却）は、排他ロックの中で、1 回の比較交換（`CapCounter::try_replace`）で行う（確認と更新の間に、別のインデックスが
    /// 枠を取って、上限を超えないように。 全体レビュー I3、I23、IDX-08）。 古いデータの解放は、ロックの外で行う。
    fn swap_in(
        &self,
        slot: &IndexSlot,
        mut fresh: IndexData,
        mark_dirty: bool,
    ) -> Result<(), Box<IndexData>> {
        fresh.shrink_to_fit();
        let old = {
            let mut data = lock_write(&slot.data);
            if !self.cap.try_replace(data.live_items(), fresh.live_items()) {
                drop(data);
                return Err(Box::new(fresh));
            }
            let previous_epoch = data.version().epoch;
            fresh.bump_epoch(previous_epoch);
            fresh.attach_counted(Arc::clone(&self.cap));
            let mut old = std::mem::replace(&mut *data, fresh);
            old.forget_counted();
            old
        };
        drop(old);
        if mark_dirty {
            Self::mark_dirty(slot);
        }
        Ok(())
    }

    /// 差し替えで、このインデックスが使える件数（上限から、他のインデックスの合計を引いた値）。
    /// 差し替えは、古いデータの枠を返す前に、新しいデータの枠を加えるため、確認しないと合計が上限を超える（全体レビュー I3）。
    fn room_for(&self, slot: &IndexSlot) -> u64 {
        let own = lock_read(&slot.data).live_items();
        let others = self.cap.count().saturating_sub(own);
        self.cap.limit().saturating_sub(others)
    }

    /// 復元したデータを差し替える（`snapshot_mgr` が使う）。 保存の期限は、設定しない（保存したばかりの内容のため）。
    /// 他のインデックスとの合計が上限を超えるときは、差し替えずに `false`（呼び出し側は、警告して作成に回す）。
    pub fn install(&self, index: usize, restored: IndexData) -> bool {
        let Some(slot) = self.slots.get(index) else {
            return false;
        };
        // 保存したばかりの内容のため、保存の期限は設定しない。 差し替えの後に、別のスレッドの `apply` が
        // 付けた印を消さないよう、ここで印を戻さない（全体レビュー I13）。
        self.swap_in(slot, restored, false).is_ok()
    }

    /// 設定の再読み込みで、定義が変わらないインデックスのデータを、前の集まりから移す（`keybindings-modes/4.3`）。
    /// 保存と復元、差分走査を行わずに、メモリのデータを引き継ぐ。 保存の期限（未保存の変更）も引き継ぐ。
    /// 合計の上限を超える場合は、移さずに `false`（前の集まりに、データを戻す）。 呼び出し側は、前の集まりの監視と走査を、止めてから呼ぶ。
    pub fn adopt(&self, index: usize, from: &IndexSet, from_index: usize) -> bool {
        let (Some(slot), Some(src)) = (self.slots.get(index), from.slots.get(from_index)) else {
            return false;
        };
        let path_target = src.search_target == SearchTarget::Path;
        let taken = std::mem::replace(
            &mut *lock_write(&src.data),
            IndexData::new(Arc::clone(&from.cap), path_target),
        );
        let dirty = lock_mutex(&src.dirty_since).is_some();
        match self.swap_in(slot, taken, dirty) {
            Ok(()) => true,
            Err(taken) => {
                *lock_write(&src.data) = *taken;
                false
            }
        }
    }

    /// 再構築する。 新しいデータを、ロックの外で、私的な計数で作り、完了後に差し替える。
    /// 作成の間は、再構築の前の項目から検索結果を返す（要件 8.2）。
    pub fn rebuild(
        &self,
        index: usize,
        lister: &mut dyn Lister,
        bag: &mut DiagBag,
    ) -> BuildOutcome {
        let Some(slot) = self.slots.get(index) else {
            return BuildOutcome::default();
        };
        // 私的な計数の上限は、他のインデックスが使っていない分だけにする（合計が上限を超えないように）。
        let mut fresh = IndexData::new(
            Arc::new(CapCounter::new(self.room_for(slot))),
            slot.search_target == SearchTarget::Path,
        );
        let mut outcome = BuildOutcome {
            needs_diff_scan: true,
            ..BuildOutcome::default()
        };
        for def in &slot.defs {
            outcome.failed_dirs += walk_definition(lister, def, def.root(), &mut |d: ListedDir| {
                if !super::build::register_listing(&mut fresh, &d) {
                    outcome.cap_reached = true;
                    return ControlFlow::Break(());
                }
                ControlFlow::Continue(())
            });
            if outcome.cap_reached {
                break;
            }
        }
        if lister.should_stop() {
            // 中断された走査の結果は不完全なため、差し替えない（古いデータを残す。 全体レビュー W7）。
            outcome.needs_diff_scan = false;
            return outcome;
        }
        if outcome.cap_reached {
            bag.push(limit_warning(&slot.name));
        }
        // 作成の間に、別のインデックスが枠を取り、合計が上限を超えるときは、差し替えない（古いデータを残す）。
        if self.swap_in(slot, fresh, true).is_err() {
            outcome.cap_reached = true;
            outcome.needs_diff_scan = false;
            bag.push(limit_warning(&slot.name));
        }
        outcome
    }

    /// 初回の作成。 100 件ごとの塊で排他ロックを取って追加し、作成の途中でも、登録済みの項目を検索に使える（要件 2.5）。
    pub fn populate(
        &self,
        index: usize,
        lister: &mut dyn Lister,
        bag: &mut DiagBag,
    ) -> BuildOutcome {
        let Some(slot) = self.slots.get(index) else {
            return BuildOutcome::default();
        };
        let mut outcome = BuildOutcome {
            needs_diff_scan: true,
            ..BuildOutcome::default()
        };
        for def in &slot.defs {
            outcome.failed_dirs += walk_definition(lister, def, def.root(), &mut |d: ListedDir| {
                for chunk in d.entries.chunks(BUILD_CHUNK_ITEMS) {
                    let part = ListedDir {
                        path: d.path.clone(),
                        entries: chunk.to_vec(),
                    };
                    let mut data = lock_write(&slot.data);
                    if !super::build::register_listing(&mut data, &part) {
                        outcome.cap_reached = true;
                        return ControlFlow::Break(());
                    }
                }
                ControlFlow::Continue(())
            });
            if outcome.cap_reached {
                break;
            }
        }
        // 中断された作成は、不完全である。 保存の印を付けず（不完全な索引を、スナップショットにしない）、差分走査も求めない
        // （全体レビュー IDX-09）。 登録済みの項目は、検索に使える。
        if lister.should_stop() {
            outcome.needs_diff_scan = false;
            return outcome;
        }
        {
            let mut data = lock_write(&slot.data);
            data.shrink_to_fit();
        }
        if outcome.cap_reached {
            bag.push(limit_warning(&slot.name));
        }
        Self::mark_dirty(slot);
        outcome
    }

    /// 列挙を始める前の、項目の領域の版。 `reconcile` に渡し、列挙の後に追加された項目を、削除の対象から外す。
    #[must_use]
    pub fn version_of(&self, index: usize) -> Option<Version> {
        self.slots
            .get(index)
            .map(|slot| lock_read(&slot.data).version())
    }

    /// `scope` 配下に、列挙の結果を取り込む。 `replace` が真なら、結果にない項目を削除する
    /// （`listed_at` より後に追加された項目を除く。 詳細は `reconcile_scope`）。
    /// 列挙の最中に圧縮が起き、削除を行わなかったとき、真を返す（呼び出し側は、同じ範囲を列挙し直す）。
    #[must_use]
    pub fn reconcile(
        &self,
        index: usize,
        scope: &str,
        replace: bool,
        listed_at: Version,
        listing: &ScopeListing,
        bag: &mut DiagBag,
    ) -> bool {
        let Some(slot) = self.slots.get(index) else {
            return false;
        };
        let mut out = ApplyOutcome::default();
        let (added, removed) = {
            let mut data = lock_write(&slot.data);
            reconcile_scope(
                &mut data, &self.cap, scope, replace, listed_at, listing, &mut out,
            )
        };
        for _ in &out.warnings {
            bag.push(limit_warning(&slot.name));
        }
        if added + removed > 0 {
            Self::mark_dirty(slot);
        }
        // 削除で、生存しない項目が増えたら、圧縮する（`apply` と同じ。 全体レビュー IDX-12）。
        self.compact_if_needed(slot);
        out.rescan_needed
    }

    /// 差分走査の開始。 ディレクトリ別の一覧を、一時的に作る。
    pub fn begin_diff_scan(&self, index: usize) {
        if let Some(slot) = self.slots.get(index) {
            let data = lock_read(&slot.data);
            let lists = (data.version().epoch, data.child_lists());
            drop(data);
            *lock_mutex(&slot.diff_lists) = Some(lists);
        }
    }

    /// 差分走査の終了。 一覧を解放する。
    pub fn end_diff_scan(&self, index: usize) {
        if let Some(slot) = self.slots.get(index) {
            *lock_mutex(&slot.diff_lists) = None;
        }
    }

    /// ディレクトリの直下の、生存する項目とディレクトリの名前。 ディレクトリの節がなければ `None`。
    /// 差分走査の間は、開始時に作った一覧を使う（なければ、その場で作る）。
    #[must_use]
    pub fn children_of(&self, index: usize, dir_path: &str) -> Option<Children> {
        let slot = self.slots.get(index)?;
        let data = lock_read(&slot.data);
        let dir = data.find_dir(dir_path)?;
        let mut cached = lock_mutex(&slot.diff_lists);
        let local;
        // 圧縮や差し替えの後は、開始時の一覧の番号が別の項目を指すため、作り直す（全体レビュー I4）。 差分走査の間は、作り直した
        // 一覧を、キャッシュに書き戻す。 捨てると、残りの全ディレクトリで、全項目の一覧を作り直し、`O(D * N)` になる
        // （全体レビュー IDX-03）。
        let epoch = data.version().epoch;
        let lists = match cached.as_mut() {
            Some(entry) => {
                if entry.0 != epoch {
                    *entry = (epoch, data.child_lists());
                }
                &entry.1
            }
            None => {
                local = data.child_lists();
                &local
            }
        };
        let alive: Vec<u32> = lists
            .items_of(dir)
            .iter()
            .copied()
            .filter(|&i| data.alive().get(i as usize))
            .collect();
        let files = alive.iter().map(|&i| data.item_name(i)).collect();
        let file_flags = alive.iter().map(|&i| data.item_flags(i)).collect();
        let dirs = lists
            .dirs_of(dir)
            .iter()
            .filter(|&&d| data.is_dir_alive(d))
            .map(|&d| data.dir_name(d))
            .collect();
        Some(Children {
            files,
            file_flags,
            dirs,
        })
    }

    /// 最も早い、保存の期限。 変更のあったインデックスがなければ `None`。
    #[must_use]
    pub fn next_save_due(&self) -> Option<Instant> {
        self.slots
            .iter()
            .filter_map(|s| (*lock_mutex(&s.dirty_since)).map(|t| t + SAVE_DELAY))
            .min()
    }

    /// 変更のあるインデックスの添字を返し、記録を消す。 保存に失敗したときは、`mark_dirty_index` で戻す。
    #[must_use]
    pub fn take_dirty(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, s) in self.slots.iter().enumerate() {
            if lock_mutex(&s.dirty_since).take().is_some() {
                out.push(i);
            }
        }
        out
    }

    /// 期限を過ぎたインデックスの添字を返し、記録を消す。
    #[must_use]
    pub fn take_due(&self, now: Instant) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, s) in self.slots.iter().enumerate() {
            let mut d = lock_mutex(&s.dirty_since);
            if d.is_some_and(|t| t + SAVE_DELAY <= now) {
                *d = None;
                out.push(i);
            }
        }
        out
    }
}
