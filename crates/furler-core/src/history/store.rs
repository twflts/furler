//! 履歴の表（`history-ranking/1.1`〜`1.6`、`2.2`、`4.1`）。
//!
//! 記録はメモリ上の更新だけで返り、保存は、保存の要求の印を介して、別のスレッドが実行する。
//! 保存の最中に記録があっても、印が立つだけで、完了後に 1 回だけ保存される。

use super::codec::{is_storable, merge_duplicates};
use super::score::score;
use crate::actions::report::HistorySink;
use crate::actions::target::AbsPath;
use crate::search::rank::HistoryRanks;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// 件数の上限。
pub const MAX_ENTRIES: usize = 10_000;
/// 記録するパスの長さの上限（UTF-8 のバイト数）。
pub const MAX_PATH_BYTES: usize = 2_048;

/// 履歴の 1 件。 検索語と引数は持たない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    /// 実行した対象のパス（最後に記録した綴り）。
    pub path: String,
    /// 実行回数。
    pub count: u32,
    /// 最終実行日時（UNIX 時刻の秒）。
    pub last: i64,
}

/// 現在の時刻の提供者。 試験で差し替える。
pub trait Clock: Send + Sync {
    /// UNIX 時刻（秒）。
    fn now(&self) -> i64;
}

/// 実際の時計。
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_secs()).ok())
            .unwrap_or(0)
    }
}

/// 履歴の表。 複数のスレッドから共有する。
pub struct HistoryStore {
    inner: Mutex<HashMap<String, HistoryEntry>>,
    enabled: AtomicBool,
    generation: AtomicU64,
    save_requested: AtomicBool,
    /// 履歴ファイルの読み込みを済ませたか（無効の間は、起動時に読まない。 有効にしたとき、1 回だけ読む）。
    loaded: AtomicBool,
    /// 真の間は、履歴ファイルを上書きしない（読めなかった既存のファイルを、残すため。 `clear` で解く）。
    save_held: AtomicBool,
    clock: Box<dyn Clock>,
}

impl std::fmt::Debug for HistoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryStore").finish_non_exhaustive()
    }
}

fn key_of(path: &str) -> String {
    path.to_ascii_lowercase()
}

impl HistoryStore {
    /// 空の表を作る。
    #[must_use]
    pub fn new(enabled: bool, clock: Box<dyn Clock>) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            enabled: AtomicBool::new(enabled),
            generation: AtomicU64::new(1),
            save_requested: AtomicBool::new(false),
            save_held: AtomicBool::new(false),
            loaded: AtomicBool::new(false),
            clock,
        }
    }

    fn table(&self) -> std::sync::MutexGuard<'_, HashMap<String, HistoryEntry>> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Release);
        self.save_requested.store(true, Ordering::Release);
    }

    /// 記録の有効と無効を切り替える。 既存の履歴は消さない。
    pub fn set_enabled(&self, enabled: bool) {
        if self.enabled.swap(enabled, Ordering::Relaxed) != enabled {
            self.generation.fetch_add(1, Ordering::Release);
        }
    }

    /// 有効かどうか。
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// 起動時に、復元した履歴を設定する。 復号が受け付けない項目（空のパス、NUL、実行回数 0、長すぎるパス）は除き、同じ
    /// キーの項目は統合する。 上限を超える分は、最終実行が古いものから除く。 保存は要求しない（全体レビュー SRCH-05）。
    pub fn load(&self, entries: Vec<HistoryEntry>) {
        let mut t = self.table();
        t.clear();
        let valid = entries
            .into_iter()
            .filter(|e| is_storable(e, MAX_PATH_BYTES as u32))
            .collect();
        for e in merge_duplicates(valid) {
            t.insert(key_of(&e.path), e);
        }
        while t.len() > MAX_ENTRIES {
            evict_oldest(&mut t);
        }
        drop(t);
        self.loaded.store(true, Ordering::Release);
        self.generation.fetch_add(1, Ordering::Release);
    }

    /// 履歴ファイルを読み込み済みか（`load` を呼んだか）。
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.loaded.load(Ordering::Acquire)
    }

    /// 全件を削除し、保存を要求する。 有効と無効のどちらでも実行する。 保存の保留（`hold_saves`）も解く。
    pub fn clear(&self) {
        self.table().clear();
        self.save_held.store(false, Ordering::Release);
        self.changed();
    }

    /// 読めなかった既存のファイルを上書きしないよう、保存を保留する（`clear` で解く。 全体レビュー SRCH-08）。
    pub fn hold_saves(&self) {
        self.save_held.store(true, Ordering::Release);
    }

    /// 保存を保留しているか。
    #[must_use]
    pub fn saves_held(&self) -> bool {
        self.save_held.load(Ordering::Acquire)
    }

    /// 保存の要求があれば、印を下ろして真。
    pub fn take_save_request(&self) -> bool {
        self.save_requested.swap(false, Ordering::AcqRel)
    }

    /// 保存の失敗のあと、次の機会に再度保存するため、要求を立て直す。
    pub fn request_save_again(&self) {
        self.save_requested.store(true, Ordering::Release);
    }

    /// 保存用の複製。 最終実行日時の新しい順。
    #[must_use]
    pub fn snapshot(&self) -> Vec<HistoryEntry> {
        let mut v: Vec<HistoryEntry> = self.table().values().cloned().collect();
        v.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.path.cmp(&b.path)));
        v
    }

    /// 件数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.table().len()
    }

    /// 空かどうか。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.table().is_empty()
    }

    /// 実行を記録する。 無効のとき、空のパス、NUL を含むパス、長すぎるパスのときは、何もしない（復号が拒否するため）。
    pub fn record(&self, path: &str) {
        if !self.is_enabled()
            || path.is_empty()
            || path.contains('\0')
            || path.len() > MAX_PATH_BYTES
        {
            return;
        }
        let now = self.clock.now();
        {
            let mut t = self.table();
            match t.get_mut(&key_of(path)) {
                Some(e) => {
                    e.count = e.count.saturating_add(1);
                    e.last = now;
                    e.path = path.to_string();
                }
                None => {
                    // 上限のとき、挿入の前に、既存の最も古い項目を除く（挿入の後だと、時計が戻っているとき、新しい項目が
                    // 自分自身を追い出す。 全体レビュー SRCH-06）。
                    if t.len() >= MAX_ENTRIES {
                        evict_oldest(&mut t);
                    }
                    t.insert(
                        key_of(path),
                        HistoryEntry {
                            path: path.to_string(),
                            count: 1,
                            last: now,
                        },
                    );
                }
            }
        }
        self.changed();
    }
}

/// `last` が最小の項目を 1 件削除する（同じなら `count` が小さい方、さらに同じならキーの小さい方）。
fn evict_oldest(t: &mut HashMap<String, HistoryEntry>) {
    let victim = t
        .iter()
        .min_by(|(ka, a), (kb, b)| {
            a.last
                .cmp(&b.last)
                .then(a.count.cmp(&b.count))
                .then_with(|| ka.cmp(kb))
        })
        .map(|(k, _)| k.clone());
    if let Some(k) = victim {
        t.remove(&k);
    }
}

impl HistorySink for HistoryStore {
    fn executed(&self, path: &AbsPath) {
        self.record(path.as_str());
    }
}

impl HistoryRanks for HistoryStore {
    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn entries(&self) -> Vec<(String, u64)> {
        if !self.is_enabled() {
            return Vec::new();
        }
        let now = self.clock.now();
        self.table()
            .values()
            .map(|e| (e.path.clone(), score(e.count, e.last, now)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicI64;

    #[derive(Clone, Default)]
    struct TestClock(Arc<AtomicI64>);

    impl Clock for TestClock {
        fn now(&self) -> i64 {
            self.0.load(Ordering::Relaxed)
        }
    }

    fn store(enabled: bool) -> (HistoryStore, TestClock) {
        let c = TestClock::default();
        c.0.store(1_000, Ordering::Relaxed);
        (HistoryStore::new(enabled, Box::new(c.clone())), c)
    }

    #[test]
    fn history_ranking_1_1_first_record_creates_an_entry_with_count_1() {
        let (s, _) = store(true);
        assert!(s.is_empty());
        s.record("C:\\a\\b.exe");
        assert!(!s.is_empty());
        assert_eq!(
            s.snapshot(),
            vec![HistoryEntry {
                path: "C:\\a\\b.exe".into(),
                count: 1,
                last: 1_000
            }]
        );
    }

    #[test]
    fn history_ranking_1_2_second_record_increments_updates_time_and_spelling() {
        let (s, c) = store(true);
        s.record("C:\\Dir\\App.exe");
        c.0.store(2_000, Ordering::Relaxed);
        s.record("c:\\dir\\APP.EXE");
        assert_eq!(
            s.snapshot(),
            vec![HistoryEntry {
                path: "c:\\dir\\APP.EXE".into(),
                count: 2,
                last: 2_000
            }]
        );
    }

    #[test]
    fn history_ranking_1_2_only_ascii_case_is_folded_so_fullwidth_and_halfwidth_differ() {
        let (s, _) = store(true);
        s.record("C:\\ａ.exe");
        s.record("C:\\Ａ.exe");
        s.record("C:\\a.exe");
        assert_eq!(s.len(), 3);
        s.record("C:\\A.EXE");
        assert_eq!(s.len(), 3);
    }

    #[test]
    fn history_ranking_1_2_count_saturates_at_u32_max() {
        let (s, _) = store(true);
        s.load(vec![HistoryEntry {
            path: "C:\\x".into(),
            count: u32::MAX,
            last: 5,
        }]);
        s.record("C:\\x");
        assert_eq!(s.snapshot()[0].count, u32::MAX);
    }

    #[test]
    fn history_ranking_1_3_limit_is_10000_and_the_oldest_is_evicted_with_count_tiebreak() {
        let (s, c) = store(true);
        for i in 0..MAX_ENTRIES {
            c.0.store(10_000 + i as i64, Ordering::Relaxed);
            s.record(&format!("C:\\f{i}"));
        }
        assert_eq!(s.len(), MAX_ENTRIES);
        c.0.store(99_999, Ordering::Relaxed);
        s.record("C:\\new");
        assert_eq!(s.len(), MAX_ENTRIES);
        let paths: Vec<String> = s.snapshot().into_iter().map(|e| e.path).collect();
        assert!(!paths.contains(&"C:\\f0".to_string()));
        assert!(paths.contains(&"C:\\f1".to_string()) && paths.contains(&"C:\\new".to_string()));
        // 既存の項目の更新は、件数を増やさず、削除も起こさない。
        s.record("C:\\f1");
        assert_eq!(s.len(), MAX_ENTRIES);
    }

    #[test]
    fn history_ranking_1_3_equal_times_evict_the_smaller_count() {
        let (s, _) = store(true);
        let mut v: Vec<HistoryEntry> = (0..MAX_ENTRIES)
            .map(|i| HistoryEntry {
                path: format!("C:\\f{i}"),
                count: 5,
                last: 100,
            })
            .collect();
        v[7].count = 2;
        s.load(v);
        s.record("C:\\new");
        let paths: Vec<String> = s.snapshot().into_iter().map(|e| e.path).collect();
        assert!(!paths.contains(&"C:\\f7".to_string()));
        assert_eq!(paths.len(), MAX_ENTRIES);
    }

    #[test]
    fn history_ranking_1_3_load_over_the_limit_keeps_the_newest() {
        let (s, _) = store(true);
        let v: Vec<HistoryEntry> = (0..MAX_ENTRIES + 5)
            .map(|i| HistoryEntry {
                path: format!("C:\\f{i}"),
                count: 1,
                last: i as i64,
            })
            .collect();
        s.load(v);
        assert_eq!(s.len(), MAX_ENTRIES);
        assert_eq!(s.snapshot().last().map(|e| e.last), Some(5));
    }

    #[test]
    fn history_ranking_1_5_paths_over_2048_bytes_are_not_recorded() {
        let (s, _) = store(true);
        s.record(&"a".repeat(2_049));
        assert!(s.is_empty() && !s.take_save_request());
        s.record(&"a".repeat(2_048));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn history_ranking_1_4_disabled_records_nothing_and_ranks_nothing_but_keeps_data_and_clear_works()
     {
        let (s, _) = store(true);
        s.record("C:\\a");
        let g = s.generation();
        s.set_enabled(false);
        assert!(s.generation() > g);
        let before = s.generation();
        s.take_save_request();
        s.record("C:\\b");
        assert_eq!(s.len(), 1);
        assert!(!s.take_save_request());
        assert_eq!(s.generation(), before);
        assert!(s.entries().is_empty());
        s.set_enabled(true);
        assert_eq!(s.entries().len(), 1);
        s.set_enabled(false);
        s.clear();
        assert!(s.is_empty() && s.take_save_request());
    }

    #[test]
    fn history_ranking_1_6_every_change_bumps_generation_and_requests_a_save_once() {
        let (s, _) = store(true);
        let g0 = s.generation();
        assert!(!s.take_save_request());
        s.record("C:\\a");
        s.record("C:\\a");
        s.record("C:\\b");
        assert!(s.generation() >= g0 + 3);
        assert!(s.take_save_request());
        assert!(
            !s.take_save_request(),
            "連続する記録は、1 回の保存にまとまる"
        );
        // 保存の最中の記録は、完了後に、もう 1 回だけ保存を要求する。
        s.record("C:\\c");
        assert!(s.take_save_request());
        s.record("C:\\d"); // 保存の最中
        s.record("C:\\e");
        let _snapshot = s.snapshot();
        assert!(s.take_save_request());
        assert!(!s.take_save_request());
        s.request_save_again();
        assert!(s.take_save_request());
    }

    #[test]
    fn history_ranking_2_2_entries_use_score_and_recent_frequent_items_rank_first() {
        let (s, c) = store(true);
        s.record("C:\\old");
        c.0.store(1_000 + 90 * 86_400, Ordering::Relaxed);
        s.record("C:\\new");
        s.record("C:\\freq");
        s.record("C:\\freq");
        let mut e = s.entries();
        e.sort_by_key(|a| std::cmp::Reverse(a.1));
        assert_eq!(
            e.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(),
            ["C:\\freq", "C:\\new", "C:\\old"]
        );
    }

    #[test]
    fn history_ranking_4_1_clear_removes_everything_and_requests_a_save_of_the_empty_table() {
        let (s, _) = store(true);
        s.record("C:\\a");
        s.take_save_request();
        let g = s.generation();
        s.clear();
        assert!(s.is_empty() && s.generation() > g && s.take_save_request());
        assert!(s.entries().is_empty());
    }

    #[test]
    fn history_ranking_1_1_concurrent_records_do_not_lose_counts() {
        let (s, _) = store(true);
        let s = Arc::new(s);
        let hs: Vec<_> = (0..8)
            .map(|_| {
                let s = Arc::clone(&s);
                std::thread::spawn(move || {
                    for _ in 0..500 {
                        s.record("C:\\same");
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(s.snapshot()[0].count, 4_000);
    }

    /// 実際の時計は、現在の UNIX 時刻（秒）を返す。 2020-01-01 より前の値は、時計の誤りとみなす。
    #[test]
    fn history_ranking_1_1_system_clock_returns_the_current_unix_time() {
        const Y2020: i64 = 1_577_836_800;
        assert!(SystemClock.now() > Y2020);
    }

    /// デバッグ表示は、履歴の内容（パス）を出さない（ログに履歴を残さないため）。
    #[test]
    fn history_ranking_1_5_debug_output_never_shows_the_recorded_paths() {
        let (s, _) = store(true);
        s.record("C:\\secret\\x.exe");
        let text = format!("{s:?}");
        assert!(text.starts_with("HistoryStore"), "{text}");
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn history_ranking_1_1_sink_records_the_path_of_a_launched_target() {
        let (s, _) = store(true);
        let p = AbsPath::new("C:\\Tools\\x.exe").unwrap();
        HistorySink::executed(&s, &p);
        assert_eq!(s.snapshot()[0].path, "C:\\Tools\\x.exe");
    }

    /// 復号が拒否する項目は、記録しない（1 件の混入で、履歴の全体が失われる。 全体レビュー SRCH-05）。
    #[test]
    fn history_ranking_1_1_a_path_that_decode_rejects_is_not_recorded() {
        let (s, _) = store(true);
        s.record("");
        s.record("C:\\a\0b");
        assert!(s.is_empty());
        assert!(!s.take_save_request());
    }

    /// 復元した履歴のうち、復号が受け付けない項目は除き、同じキーの項目は統合する。
    #[test]
    fn history_ranking_3_3_load_drops_invalid_entries_and_merges_duplicates() {
        let (s, _) = store(true);
        let e = |p: &str, count, last| HistoryEntry {
            path: p.into(),
            count,
            last,
        };
        s.load(vec![
            e("", 1, 1),
            e("C:\\nul\0", 1, 1),
            e("C:\\zero", 0, 1),
            e("C:\\A", 2, 10),
            e("c:\\a", 3, 20),
        ]);
        assert_eq!(s.snapshot(), vec![e("c:\\a", 5, 20)]);
    }

    /// 上限のとき、時計が戻っていても、新しい項目が自分自身を追い出さない（SRCH-06）。
    #[test]
    fn history_ranking_1_6_a_full_table_evicts_an_old_entry_not_the_new_one_when_the_clock_is_behind()
     {
        let (s, clock) = store(true);
        let e = |i: usize| HistoryEntry {
            path: format!("C:\\f{i}"),
            count: 1,
            last: 5_000 + i64::try_from(i).unwrap(),
        };
        s.load((0..MAX_ENTRIES).map(e).collect());
        clock.0.store(1_000, Ordering::Relaxed);
        s.record("C:\\new");
        assert_eq!(s.len(), MAX_ENTRIES);
        assert!(s.snapshot().iter().any(|x| x.path == "C:\\new"));
        assert!(
            !s.snapshot().iter().any(|x| x.path == "C:\\f0"),
            "最も古い既存の項目を除く"
        );
    }
}
