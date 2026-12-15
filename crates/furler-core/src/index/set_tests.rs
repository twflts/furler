//! 複数のインデックスの保持の試験（T-set。 `index/4.10`、`5.1`、`6.2`、`7.1`、`7.2`、`8.2`）。

use super::build::{ListedDir, ListedEntry, ScopeListing};
use super::cap::CapCounter;
use super::config::{IndexConfig, IndexConfigSet, SearchTarget};
use super::data::IndexData;
use super::event::{Attrs, ChangeEvent, EntryKind, EventPath, ListError, Lister, RawEntry};
use super::memtree::MemTree;
use super::set::{IndexSet, SAVE_DELAY};
use crate::common::diag::DiagBag;
use crate::rules::definition::{Definition, MatchTarget, Options};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn def(root: &str) -> Definition {
    Definition::new(
        root.to_string(),
        MatchTarget::Name,
        vec![],
        vec![],
        Options::default(),
        "t definition 1".to_string(),
    )
}

fn cfg(names: &[&str]) -> IndexConfigSet {
    cfg_targets(
        &names
            .iter()
            .map(|n| (*n, SearchTarget::Name))
            .collect::<Vec<_>>(),
    )
}

fn cfg_targets(indexes: &[(&str, SearchTarget)]) -> IndexConfigSet {
    IndexConfigSet {
        indexes: indexes
            .iter()
            .map(|&(n, search_target)| IndexConfig {
                name: n.to_string(),
                search_target,
                definitions: vec![def("C:\\r")],
            })
            .collect(),
        default: 0,
    }
}

fn added(p: &str) -> ChangeEvent {
    ChangeEvent::Added {
        path: EventPath::new(p),
        kind: Some(EntryKind::File),
        attrs: Attrs::default(),
    }
}

fn removed(p: &str) -> ChangeEvent {
    ChangeEvent::Removed {
        path: EventPath::new(p),
    }
}

fn live(set: &IndexSet, i: usize) -> u64 {
    set.read(i).unwrap().view().live_items()
}

#[test]
fn index_5_1_events_reach_every_index_and_views_read_names_and_paths() {
    let set = IndexSet::new(&cfg(&["A", "B"]));
    let mut tree = MemTree::new();
    tree.file("C:\\r\\Docs\\Report.TXT");
    let mut bag = DiagBag::new();
    set.apply(&[added("C:\\r\\Docs\\Report.TXT")], &mut tree, &mut bag);
    for i in 0..2 {
        let g = set.read(i).unwrap();
        let v = g.view();
        assert_eq!(v.live_items(), 1);
        let id = v.find("c:\\R\\docs\\report.txt").unwrap();
        assert_eq!(v.name_of(id), "Report.TXT");
        assert_eq!(v.full_path(id), "C:\\r\\Docs\\Report.TXT");
        assert_eq!(v.names().lower_str(id), "report.txt");
        assert_eq!(v.exact_utf16(id), None);
    }
    assert_eq!(set.name(1), Some("B"));
    assert!(set.read(2).is_none());
}

#[test]
fn index_4_10_readers_always_see_a_consistent_state_while_updates_run() {
    let set = Arc::new(IndexSet::new(&cfg(&["A"])));
    let writer_set = Arc::clone(&set);
    std::thread::scope(|s| {
        s.spawn(move || {
            let mut tree = MemTree::new();
            let mut bag = DiagBag::new();
            for round in 0..40 {
                let events: Vec<ChangeEvent> = (0..50)
                    .map(|i| added(&format!("C:\\r\\d{}\\f{round}_{i}.txt", i % 5)))
                    .collect();
                for e in &events {
                    if let ChangeEvent::Added { path, .. } = e {
                        tree.file(&path.text);
                    }
                }
                writer_set.apply(&events, &mut tree, &mut bag);
                let gone: Vec<ChangeEvent> = (0..25)
                    .map(|i| removed(&format!("C:\\r\\d{}\\f{round}_{i}.txt", i % 5)))
                    .collect();
                writer_set.apply(&gone, &mut tree, &mut bag);
            }
        });
        for _ in 0..2 {
            let reader = Arc::clone(&set);
            s.spawn(move || {
                for _ in 0..300 {
                    let g = reader.read(0).unwrap();
                    let v = g.view();
                    let n = v.names().len();
                    assert_eq!(n, v.item_dir().len());
                    assert_eq!(n, v.alive().len());
                    assert_eq!(v.version().len as usize, n);
                    let alive = (0..n).filter(|&i| v.alive().get(i)).count() as u64;
                    assert_eq!(alive, v.live_items());
                }
            });
        }
    });
    assert_eq!(live(&set, 0), 40 * 25);
}

#[test]
fn index_7_1_cap_rejects_extra_items_warns_once_and_removal_frees_a_slot() {
    let cap = Arc::new(CapCounter::new(5));
    let set = IndexSet::with_cap(&cfg(&["A", "B"]), Arc::clone(&cap));
    let mut tree = MemTree::new();
    for i in 0..10 {
        tree.file(&format!("C:\\r\\f{i}"));
    }
    let mut bag = DiagBag::new();
    let events: Vec<ChangeEvent> = (0..10).map(|i| added(&format!("C:\\r\\f{i}"))).collect();
    set.apply(&events, &mut tree, &mut bag);
    // 全インデックスの合計で数える（A が 5 件を使い切り、B は 0 件）。
    assert_eq!(cap.count(), 5);
    assert_eq!(live(&set, 0) + live(&set, 1), 5);
    assert_eq!(
        bag.all()
            .iter()
            .filter(|d| d.id == "index.limit_reached")
            .count(),
        1
    );
    set.apply(
        &[removed("C:\\r\\f0"), removed("C:\\r\\f1")],
        &mut tree,
        &mut bag,
    );
    assert_eq!(cap.count(), 3);
    set.apply(&[added("C:\\r\\f8")], &mut tree, &mut bag);
    assert_eq!(cap.count(), 5);
    // 上限に達しても、読み取りは動作する（要件 7.2）。
    assert!(set.read(0).unwrap().view().find("C:\\r\\f8").is_some());
}

/// 列挙の最中に、読み取りの視点が、再構築の前の項目を返すことを記録する `Lister`。
struct Spy<'a> {
    tree: MemTree,
    set: &'a IndexSet,
    seen: Vec<(u64, u64)>,
}

impl Lister for Spy<'_> {
    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
        let g = self.set.read(0).unwrap();
        self.seen
            .push((g.view().live_items(), g.view().version().epoch));
        drop(g);
        self.tree.list(dir, out)
    }
}

#[test]
fn index_8_2_rebuild_keeps_serving_the_old_items_until_the_swap() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    for f in ["C:\\r\\a", "C:\\r\\b", "C:\\r\\sub\\c"] {
        tree.file(f);
    }
    let mut bag = DiagBag::new();
    let first = set.populate(0, &mut tree.clone(), &mut bag);
    assert!(first.needs_diff_scan);
    assert_eq!(live(&set, 0), 3);
    let epoch0 = set.read(0).unwrap().view().version().epoch;

    tree.file("C:\\r\\d");
    tree.remove("C:\\r\\a");
    let mut spy = Spy {
        tree,
        set: &set,
        seen: Vec::new(),
    };
    let out = set.rebuild(0, &mut spy, &mut bag);
    assert!(out.needs_diff_scan);
    assert!(!spy.seen.is_empty());
    assert!(
        spy.seen.iter().all(|&(n, e)| n == 3 && e == epoch0),
        "{:?}",
        spy.seen
    );
    let g = set.read(0).unwrap();
    assert_eq!(g.view().live_items(), 3);
    assert!(g.view().version().epoch > epoch0);
    assert!(g.view().find("C:\\r\\d").is_some() && g.view().find("C:\\r\\a").is_none());
    drop(g);
    assert_eq!(set.cap().count(), 3, "差し替えで、枠が二重に数えられない");
}

#[test]
fn index_2_5_populate_registers_in_chunks_and_counts_failed_directories() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    for i in 0..250 {
        tree.file(&format!("C:\\r\\f{i}"));
    }
    tree.dir("C:\\r\\locked");
    tree.fail_listing("C:\\r\\locked", ListError::AccessDenied);
    let mut bag = DiagBag::new();
    let out = set.populate(0, &mut tree, &mut bag);
    assert_eq!(out.failed_dirs, 1);
    assert_eq!(live(&set, 0), 250);
}

#[test]
fn index_6_2_save_deadline_is_five_minutes_from_the_first_change_and_never_extends() {
    let set = IndexSet::new(&cfg(&["A", "B"]));
    let mut tree = MemTree::new();
    tree.file("C:\\r\\a");
    tree.file("C:\\r\\b");
    let mut bag = DiagBag::new();
    assert!(set.next_save_due().is_none());
    let before = Instant::now();
    set.apply(&[added("C:\\r\\a")], &mut tree, &mut bag);
    let due1 = set.next_save_due().unwrap();
    assert!(due1 >= before + SAVE_DELAY && due1 <= Instant::now() + SAVE_DELAY);
    std::thread::sleep(Duration::from_millis(20));
    set.apply(&[added("C:\\r\\b")], &mut tree, &mut bag);
    assert_eq!(set.next_save_due(), Some(due1));
    assert!(set.take_due(Instant::now()).is_empty());
    assert_eq!(set.take_due(due1 + Duration::from_millis(100)), vec![0, 1]);
    assert!(set.next_save_due().is_none());
    // 変更のないイベント（既存の追加）では、期限を設定しない。
    set.apply(&[added("C:\\r\\a")], &mut tree, &mut bag);
    assert!(set.next_save_due().is_none());
    set.mark_dirty_index(1);
    assert_eq!(set.take_dirty(), vec![1]);
    assert!(set.take_dirty().is_empty());
}

/// 全体レビュー IDX-05: 列挙の最中に圧縮が起きたとき、`reconcile` は削除を行わず、再列挙が要ることを返す。
#[test]
fn index_4_9_reconcile_reports_a_rescan_when_compaction_happened_during_enumeration() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    for i in 0..20_000 {
        tree.file(&format!("C:\\r\\f{i}"));
    }
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree, &mut bag);
    let listed_at = set.version_of(0).unwrap();
    let listing = ScopeListing {
        scope: "C:\\r".to_string(),
        dirs: Vec::new(),
        failed_dirs: 0,
    };
    // 列挙の後に、大量の削除で圧縮が起きる（項目の番号が、別の項目を指す）。
    let events: Vec<ChangeEvent> = (0..15_000)
        .map(|i| removed(&format!("C:\\r\\f{i}")))
        .collect();
    set.apply(&events, &mut tree, &mut bag);
    assert!(set.version_of(0).unwrap().epoch > listed_at.epoch);
    let live_before = live(&set, 0);
    assert!(
        set.reconcile(0, "C:\\r", true, listed_at, &listing, &mut bag),
        "再列挙を求める"
    );
    assert_eq!(live(&set, 0), live_before, "削除を行わない");
    // 版が変わっていなければ、求めない。
    let now = set.version_of(0).unwrap();
    assert!(!set.reconcile(0, "C:\\r", false, now, &listing, &mut bag));
}

#[test]
fn index_4_10_many_removals_compact_the_arrays_and_advance_the_epoch() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    for i in 0..20_000 {
        tree.file(&format!("C:\\r\\f{i}"));
    }
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree, &mut bag);
    let epoch0 = set.read(0).unwrap().view().version().epoch;
    let events: Vec<ChangeEvent> = (0..15_000)
        .map(|i| removed(&format!("C:\\r\\f{i}")))
        .collect();
    set.apply(&events, &mut tree, &mut bag);
    let g = set.read(0).unwrap();
    let v = g.view();
    assert_eq!(v.live_items(), 5_000);
    assert!(v.version().epoch > epoch0, "圧縮で版が進む");
    assert!((v.version().len as usize) < 20_000);
    assert!(v.find("C:\\r\\f19999").is_some());
    assert!(v.find("C:\\r\\f0").is_none());
    drop(g);
    assert_eq!(set.cap().count(), 5_000);
}

#[test]
fn watcher_scanner_3_1_children_of_lists_direct_children_with_and_without_a_diff_scan_cache() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    for f in [
        "C:\\r\\a.txt",
        "C:\\r\\sub\\b.txt",
        "C:\\r\\sub\\deep\\c.txt",
    ] {
        tree.file(f);
    }
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree, &mut bag);
    let check = |set: &IndexSet| {
        let c = set.children_of(0, "C:\\r").unwrap();
        assert_eq!(c.files, vec!["a.txt".to_string()]);
        assert_eq!(c.dirs, vec!["sub".to_string()]);
        let s = set.children_of(0, "c:\\R\\SUB").unwrap();
        assert_eq!((s.files.len(), s.dirs.len()), (1, 1));
        assert!(set.children_of(0, "C:\\nope").is_none());
    };
    check(&set);
    set.begin_diff_scan(0);
    check(&set);
    set.end_diff_scan(0);
}

#[test]
fn index_6_3_install_swaps_restored_data_without_a_save_deadline() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut restored = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
    let dir = restored.ensure_dir("C:\\r\\x", None).unwrap();
    restored.add_plain_item(dir, "Restored.txt", None);
    set.install(0, restored);
    assert_eq!(live(&set, 0), 1);
    assert!(set.read(0).unwrap().view().version().epoch >= 1);
    assert!(set.next_save_due().is_none());
    assert_eq!(set.cap().count(), 1);
}

/// 他のインデックスが枠を使っているとき、復元と再構築は、合計の上限を超えない（全体レビュー I3）。
#[test]
fn index_7_1_restore_and_rebuild_never_exceed_the_total_cap_across_indexes() {
    let set = IndexSet::with_cap(&cfg(&["A", "B"]), Arc::new(CapCounter::new(10)));
    let make = |n: usize| {
        let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
        let dir = d.ensure_dir("C:\\r\\x", None).unwrap();
        for i in 0..n {
            d.add_plain_item(dir, &format!("f{i}.txt"), None);
        }
        d
    };
    assert!(set.install(0, make(8)));
    // B の 8 件は、合計 16 件になるため、差し替えない。
    assert!(!set.install(1, make(8)));
    assert_eq!(set.cap().count(), 8);
    assert_eq!(live(&set, 1), 0);
    // 残りの枠（2 件）に収まるデータは、差し替える。
    assert!(set.install(1, make(2)));
    assert_eq!(set.cap().count(), 10);
    // A を 8 件から 8 件へ差し替えるときは、自分の枠を数えない。
    assert!(set.install(0, make(8)));
    assert_eq!(set.cap().count(), 10);
}

#[test]
fn index_7_1_rebuild_stops_at_the_room_left_by_the_other_indexes() {
    let set = IndexSet::with_cap(&cfg(&["A", "B"]), Arc::new(CapCounter::new(10)));
    let mut other = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
    let dir = other.ensure_dir("C:\\r\\x", None).unwrap();
    for i in 0..7 {
        other.add_plain_item(dir, &format!("o{i}.txt"), None);
    }
    assert!(set.install(1, other));
    let mut tree = MemTree::new();
    for i in 0..5 {
        tree.file(&format!("C:\\r\\f{i}"));
    }
    let mut bag = DiagBag::new();
    let out = set.rebuild(0, &mut tree, &mut bag);
    assert!(out.cap_reached);
    assert_eq!(live(&set, 0), 3);
    assert_eq!(set.cap().count(), 10, "合計が上限を超えない");
}

/// 列挙の回数を数え、`stop_after` 回の後に、中断を求める木。
struct CountingTree {
    tree: MemTree,
    lists: usize,
    stop_after: usize,
}

impl Lister for CountingTree {
    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
        self.lists += 1;
        self.tree.list(dir, out)
    }

    fn should_stop(&self) -> bool {
        self.lists >= self.stop_after
    }
}

fn many_dirs() -> MemTree {
    let mut tree = MemTree::new();
    for d in 0..20 {
        for f in 0..3 {
            tree.file(&format!("C:\\r\\d{d}\\f{f}"));
        }
    }
    tree
}

/// 初回の作成は、中断が求められたら、そこで終え、差分走査も求めず、不完全な索引を保存の対象にしない（全体レビュー IDX-09）。
#[test]
fn index_2_5_populate_stops_when_asked_and_asks_for_neither_a_scan_nor_a_save() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = CountingTree {
        tree: many_dirs(),
        lists: 0,
        stop_after: 3,
    };
    let out = set.populate(0, &mut tree, &mut DiagBag::new());
    assert!(!out.needs_diff_scan);
    assert!(tree.lists <= 4, "中断の後、列挙を続けない: {}", tree.lists);
    assert!(live(&set, 0) < 60);
    assert!(
        set.take_due(Instant::now() + SAVE_DELAY * 2).is_empty(),
        "不完全な索引は、保存しない"
    );
}

/// 件数の上限に達したら、以降のディレクトリを列挙しない（`populate`、`rebuild`）。
#[test]
fn index_7_1_populate_and_rebuild_stop_listing_when_the_cap_is_reached() {
    for rebuild in [false, true] {
        let set = IndexSet::with_cap(&cfg(&["A"]), Arc::new(CapCounter::new(5)));
        let mut tree = CountingTree {
            tree: many_dirs(),
            lists: 0,
            stop_after: usize::MAX,
        };
        let out = if rebuild {
            set.rebuild(0, &mut tree, &mut DiagBag::new())
        } else {
            set.populate(0, &mut tree, &mut DiagBag::new())
        };
        assert!(out.cap_reached, "rebuild={rebuild}");
        assert_eq!(live(&set, 0), 5);
        assert!(tree.lists <= 3, "rebuild={rebuild}: {}", tree.lists);
    }
}

/// 実測（`cargo test --release -p furler-core --lib measure_replace -- --ignored --nocapture`）。
/// 50 万項目、5 万ディレクトリの索引で、置き換えの範囲の再列挙（`reconcile`）にかかる時間を測る（全体レビュー W4b）。
#[test]
#[ignore = "実測用。 通常の試験に含めない"]
#[allow(clippy::print_stderr)] // 実測の結果を、標準エラーに出す
fn measure_replace_reconcile_on_500k_items() {
    use crate::index::build::ScopeListing;
    use std::time::Instant;
    let set = IndexSet::new(&cfg(&["A"]));
    let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
    for dir_n in 0..50_000u32 {
        let path = format!("C:\\r\\a{}\\b{}\\c{}", dir_n % 20, dir_n % 500, dir_n);
        let dir = d.ensure_dir(&path, None).unwrap();
        for i in 0..10 {
            d.add_plain_item(dir, &format!("file_{dir_n}_{i}.txt"), None);
        }
    }
    assert!(set.install(0, d));
    assert_eq!(live(&set, 0), 500_000);
    let mut bag = DiagBag::new();
    for scope in ["C:\\r\\a3\\b3\\c3", "C:\\r\\a3", "C:\\r"] {
        let listed_at = set.version_of(0).unwrap();
        let listing = ScopeListing {
            scope: scope.to_string(),
            dirs: Vec::new(),
            failed_dirs: 0,
        };
        let start = Instant::now();
        // 排他ロックの占有時間は、この呼び出しの時間に近い。
        let _ = set.reconcile(0, scope, true, listed_at, &listing, &mut bag);
        eprintln!("reconcile(replace) scope={scope}: {:?}", start.elapsed());
        // 次の範囲の測定のため、項目を戻す。
        let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
        for dir_n in 0..50_000u32 {
            let path = format!("C:\\r\\a{}\\b{}\\c{}", dir_n % 20, dir_n % 500, dir_n);
            let dir = d.ensure_dir(&path, None).unwrap();
            for i in 0..10 {
                d.add_plain_item(dir, &format!("file_{dir_n}_{i}.txt"), None);
            }
        }
        assert!(set.install(0, d));
    }
}

/// 実測（`cargo test --release -p furler-core --lib measure_remove_dir_tree -- --ignored --nocapture`）。
/// 50 万項目、5 万ディレクトリの索引から、末端のディレクトリを 1 件ずつ削除する時間を測る（全体レビュー I1）。
#[test]
#[ignore = "実測用。 通常の試験に含めない"]
#[allow(clippy::print_stderr)] // 実測の結果を、標準エラーに出す
fn measure_remove_dir_tree_on_500k_items() {
    let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
    let mut dirs = Vec::new();
    for dir_n in 0..50_000u32 {
        let path = format!("C:\\r\\a{}\\b{}\\c{}", dir_n % 20, dir_n % 500, dir_n);
        let dir = d.ensure_dir(&path, None).unwrap();
        dirs.push(dir);
        for i in 0..10 {
            d.add_plain_item(dir, &format!("file_{dir_n}_{i}.txt"), None);
        }
    }
    let start = Instant::now();
    for &dir in dirs.iter().take(1000) {
        d.remove_dir_tree(dir);
    }
    eprintln!("remove_dir_tree x1000: {:?}", start.elapsed());
}

/// 空のディレクトリの作成も、保存が必要な変更として記録する（全体レビュー I12）。
#[test]
fn index_6_2_creating_an_empty_directory_marks_the_index_dirty() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    tree.dir("C:\\r\\empty");
    let mut bag = DiagBag::new();
    assert!(set.next_save_due().is_none());
    let ev = ChangeEvent::Added {
        path: EventPath::new("C:\\r\\empty"),
        kind: Some(EntryKind::Dir),
        attrs: Attrs::default(),
    };
    set.apply(&[ev], &mut tree, &mut bag);
    assert_eq!(live(&set, 0), 0);
    assert!(set.next_save_due().is_some());
}

/// 差分走査の間に圧縮が起きても、開始時の一覧の古い番号で、別の項目の名前を返さない（全体レビュー I4）。
#[test]
fn index_5_2_children_of_survives_a_compaction_during_a_diff_scan() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    for i in 0..13_000 {
        tree.file(&format!("C:\\r\\old\\f{i}"));
    }
    tree.file("C:\\r\\keep\\kept.txt");
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree.clone(), &mut bag);
    set.begin_diff_scan(0);
    // 古い項目を 1 万件以上削除して、圧縮を起こす（項目の番号が詰め直される）。
    let events: Vec<ChangeEvent> = (0..13_000)
        .map(|i| removed(&format!("C:\\r\\old\\f{i}")))
        .collect();
    let epoch = set.version_of(0).unwrap().epoch;
    for chunk in events.chunks(256) {
        set.apply(chunk, &mut tree, &mut bag);
    }
    assert!(set.version_of(0).unwrap().epoch > epoch, "圧縮が起きた");
    let c = set.children_of(0, "C:\\r\\keep").unwrap();
    assert_eq!(c.files, vec!["kept.txt".to_string()]);
    set.end_diff_scan(0);
}

/// 実測（`cargo test --release -p furler-core --lib measure_compacted -- --ignored --nocapture`）。
/// 50 万項目のうち 12.5 万件が削除済みの索引で、圧縮（`compacted`）にかかる時間を測る（全体レビュー I2）。
#[test]
#[ignore = "実測用。 通常の試験に含めない"]
#[allow(clippy::print_stderr)] // 実測の結果を、標準エラーに出す
fn measure_compacted_on_500k_items() {
    let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
    let mut ids = Vec::new();
    for dir_n in 0..50_000u32 {
        let path = format!("C:\\r\\a{}\\b{}\\c{}", dir_n % 20, dir_n % 500, dir_n);
        let dir = d.ensure_dir(&path, None).unwrap();
        for i in 0..10 {
            if let super::data::AddResult::Added(id) =
                d.add_plain_item(dir, &format!("file_{dir_n}_{i}.txt"), None)
            {
                ids.push(id);
            }
        }
    }
    for id in ids.iter().step_by(4) {
        d.remove_item(*id);
    }
    let start = Instant::now();
    let c = d.compacted();
    eprintln!("compacted: {:?} (live {})", start.elapsed(), c.live_items());
}

/// 走査の間に消えたディレクトリ（`NotFound`）は、アクセスの失敗として数えない（全体レビュー W22）。
#[test]
fn index_2_5_a_directory_that_vanished_during_the_walk_is_not_counted_as_failed() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    tree.file("C:\\r\\ok\\a");
    tree.dir("C:\\r\\gone");
    tree.fail_listing("C:\\r\\gone", ListError::NotFound);
    tree.dir("C:\\r\\locked");
    tree.fail_listing("C:\\r\\locked", ListError::AccessDenied);
    let mut bag = DiagBag::new();
    let out = set.populate(0, &mut tree, &mut bag);
    assert_eq!(out.failed_dirs, 1, "アクセス拒否の 1 件だけ");
}

fn filled(names: &[&str], files: &[&str]) -> IndexSet {
    let set = IndexSet::new(&cfg(names));
    let mut tree = MemTree::new();
    for f in files {
        tree.file(f);
    }
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree, &mut bag);
    set
}

#[test]
fn keybindings_modes_4_3_adopt_moves_the_data_and_the_cap_count_to_the_new_set() {
    let old = filled(&["A"], &["C:\\r\\a", "C:\\r\\b", "C:\\r\\sub\\c"]);
    assert_eq!((live(&old, 0), old.cap().count()), (3, 3));
    let new = IndexSet::new(&cfg(&["B", "A"]));
    // 名前でなく、位置を指定する。 新しい集まりの 1 番目（`A`）に、前の 0 番目を移す。
    assert!(new.adopt(1, &old, 0));
    assert_eq!(live(&new, 1), 3);
    assert_eq!(live(&new, 0), 0, "ほかのインデックスは、空のまま");
    assert!(new.read(1).unwrap().view().find("C:\\r\\sub\\c").is_some());
    assert_eq!(new.cap().count(), 3, "件数の計数は、新しい集まりに付く");
    assert_eq!(
        (live(&old, 0), old.cap().count()),
        (0, 0),
        "前の集まりは、空になり、枠を返す"
    );
}

#[test]
fn keybindings_modes_4_3_adopt_carries_the_unsaved_change_mark_only_when_there_is_one() {
    // 保存済み（印なし）。
    let old = filled(&["A"], &["C:\\r\\a"]);
    let _ = old.take_dirty();
    let new = IndexSet::new(&cfg(&["A"]));
    assert!(new.adopt(0, &old, 0));
    assert!(
        new.next_save_due().is_none(),
        "印のないデータは、印を付けない"
    );
    // 未保存の変更がある。
    let old = filled(&["A"], &["C:\\r\\a"]);
    old.mark_dirty_index(0);
    let new = IndexSet::new(&cfg(&["A"]));
    assert!(new.adopt(0, &old, 0));
    assert!(
        new.next_save_due().is_some(),
        "未保存の変更の印を、引き継ぐ"
    );
}

#[test]
fn keybindings_modes_4_3_adopt_over_the_cap_leaves_the_old_data_in_place() {
    let old = filled(&["A"], &["C:\\r\\a", "C:\\r\\b", "C:\\r\\c"]);
    let new = IndexSet::with_cap(&cfg(&["A"]), Arc::new(CapCounter::new(2)));
    assert!(!new.adopt(0, &old, 0));
    assert_eq!(live(&old, 0), 3, "移せなかったデータは、前の集まりに戻る");
    assert_eq!(old.cap().count(), 3);
    assert_eq!((live(&new, 0), new.cap().count()), (0, 0));
}

#[test]
fn keybindings_modes_4_3_adopt_rejects_out_of_range_positions() {
    let old = filled(&["A"], &["C:\\r\\a"]);
    let new = IndexSet::new(&cfg(&["A"]));
    assert!(!new.adopt(1, &old, 0));
    assert!(!new.adopt(0, &old, 1));
    assert_eq!(live(&old, 0), 1);
}

#[test]
fn index_1_4_the_set_reports_its_indexes_default_and_view_names_as_configured() {
    assert!(IndexSet::new(&cfg(&[])).is_empty());
    let mut c = cfg(&["A", "B", "C"]);
    c.default = 2;
    let set = IndexSet::new(&c);
    assert!(!set.is_empty());
    assert_eq!(set.default_index(), 2);
    assert_eq!(set.read(1).unwrap().view().name(), "B");
}

#[test]
fn index_3_1_each_index_keeps_its_search_target_and_path_targets_hold_directory_paths() {
    let set = IndexSet::new(&cfg_targets(&[
        ("N", SearchTarget::Name),
        ("P", SearchTarget::Path),
    ]));
    assert_eq!(set.search_target(0), Some(SearchTarget::Name));
    assert_eq!(set.search_target(1), Some(SearchTarget::Path));
    assert_eq!(set.search_target(2), None);
    let mut tree = MemTree::new();
    tree.file("C:\\r\\Docs\\a.txt");
    let mut bag = DiagBag::new();
    set.apply(&[added("C:\\r\\Docs\\a.txt")], &mut tree, &mut bag);
    assert!(set.read(0).unwrap().view().dir_paths().is_none());
    let dir_path_of_a = |set: &IndexSet| {
        let g = set.read(1).unwrap();
        let v = g.view();
        let id = v.find("C:\\r\\Docs\\a.txt").unwrap();
        let dir = v.item_dir()[id as usize];
        v.dir_paths().unwrap().original(dir).to_string()
    };
    assert_eq!(dir_path_of_a(&set), "C:\\r\\Docs");
    // 再構築で作り直したデータも、パスの領域を持つ。
    set.rebuild(1, &mut tree, &mut bag);
    assert_eq!(dir_path_of_a(&set), "C:\\r\\Docs");
}

#[test]
fn index_2_4_the_view_returns_the_exact_utf16_of_a_lone_surrogate_name() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut restored = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
    let dir = restored.ensure_dir("C:\\r", None).unwrap();
    let units = [0x61u16, 0xD800];
    restored.add_plain_item(dir, "a\u{FFFD}", Some(&units));
    assert!(set.install(0, restored));
    let g = set.read(0).unwrap();
    let id = g.view().find("C:\\r\\a\u{FFFD}").unwrap();
    assert_eq!(g.view().exact_utf16(id), Some(&units[..]));
}

/// 新しいディレクトリの追加（追加のみの要求）と、同じ範囲の要再走査が 1 回の適用に並んでも、置き換えの要求を残す。
#[test]
fn index_4_7_a_rescan_merged_with_an_added_directory_keeps_the_replacing_request() {
    let set = IndexSet::new(&cfg(&["A", "B"]));
    let mut tree = MemTree::new();
    tree.dir("C:\\r\\new");
    let mut bag = DiagBag::new();
    let ev = ChangeEvent::Added {
        path: EventPath::new("C:\\r\\new"),
        kind: Some(EntryKind::Dir),
        attrs: Attrs::default(),
    };
    let rescan = ChangeEvent::Rescan {
        scope: EventPath::new("C:\\r\\NEW"),
    };
    let out = set.apply(&[ev, rescan], &mut tree, &mut bag);
    assert_eq!(
        out.enumerate
            .iter()
            .map(|e| (e.path.text.as_str(), e.replace))
            .collect::<Vec<_>>(),
        vec![("C:\\r\\new", true)]
    );
}

/// 生存しない項目が 1 万件に満たない索引は、割合が 25% 以上でも圧縮しない。
#[test]
fn index_4_10_a_few_removals_do_not_compact_a_small_index() {
    let set = filled(&["A"], &["C:\\r\\a", "C:\\r\\b", "C:\\r\\c", "C:\\r\\d"]);
    let before = set.version_of(0).unwrap();
    let mut tree = MemTree::new();
    let mut bag = DiagBag::new();
    set.apply(&[removed("C:\\r\\a")], &mut tree, &mut bag);
    let after = set.version_of(0).unwrap();
    assert_eq!((after.epoch, after.len), (before.epoch, 4));
    assert_eq!(live(&set, 0), 3);
}

#[test]
fn keybindings_modes_4_3_adopt_leaves_an_empty_index_with_the_same_search_target() {
    for target in [SearchTarget::Name, SearchTarget::Path] {
        let old = IndexSet::new(&cfg_targets(&[("A", target)]));
        let mut tree = MemTree::new();
        tree.file("C:\\r\\a");
        old.populate(0, &mut tree, &mut DiagBag::new());
        let new = IndexSet::new(&cfg_targets(&[("A", target)]));
        assert!(new.adopt(0, &old, 0));
        let g = old.read(0).unwrap();
        assert_eq!(g.view().live_items(), 0);
        assert_eq!(
            g.view().dir_paths().is_some(),
            target == SearchTarget::Path,
            "{target:?}"
        );
    }
}

#[test]
fn keybindings_modes_4_3_adopt_exactly_up_to_the_cap_moves_the_data() {
    let old = filled(&["A"], &["C:\\r\\a", "C:\\r\\b"]);
    let new = IndexSet::with_cap(&cfg(&["A"]), Arc::new(CapCounter::new(2)));
    assert!(new.adopt(0, &old, 0));
    assert_eq!((live(&new, 0), new.cap().count()), (2, 2));
}

#[test]
fn index_2_5_rebuild_counts_failed_directories_like_populate() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut tree = MemTree::new();
    tree.file("C:\\r\\a");
    tree.dir("C:\\r\\locked");
    tree.fail_listing("C:\\r\\locked", ListError::AccessDenied);
    let out = set.rebuild(0, &mut tree, &mut DiagBag::new());
    assert_eq!(out.failed_dirs, 1);
    assert_eq!(live(&set, 0), 1);
}

/// 範囲の取り込みは、項目が増えたか減ったときだけ、保存が必要な印を付ける。
#[test]
fn index_6_2_reconcile_marks_the_index_dirty_only_when_items_change() {
    let set = IndexSet::new(&cfg(&["A"]));
    let mut bag = DiagBag::new();
    let listing = |names: &[&str]| ScopeListing {
        scope: "C:\\r".to_string(),
        dirs: vec![ListedDir {
            path: "C:\\r".to_string(),
            entries: names
                .iter()
                .map(|n| ListedEntry {
                    name: (*n).to_string(),
                    exact: None,
                    kind: EntryKind::File,
                    attrs: crate::index::event::Attrs::default(),
                })
                .collect(),
        }],
        failed_dirs: 0,
    };
    // (置き換え, 列挙の結果, 印が付くか): 追加だけ、変化なし、削除だけ。
    for (replace, names, dirty) in [
        (false, &["a", "b"][..], true),
        (false, &["a", "b"][..], false),
        (true, &["a"][..], true),
    ] {
        let at = set.version_of(0).unwrap();
        let _ = set.reconcile(0, "C:\\r", replace, at, &listing(names), &mut bag);
        assert_eq!(set.take_dirty() == vec![0], dirty, "{replace} {names:?}");
    }
    assert_eq!(live(&set, 0), 1);
}

/// 差分走査の間は、開始時の一覧を使う。 終了の後は、その時点の項目から作る。
#[test]
fn watcher_scanner_3_2_children_of_uses_the_list_from_the_start_until_the_diff_scan_ends() {
    let set = filled(&["A"], &["C:\\r\\old.txt"]);
    let mut tree = MemTree::new();
    tree.file("C:\\r\\new.txt");
    let mut bag = DiagBag::new();
    let files = |set: &IndexSet| set.children_of(0, "C:\\r").unwrap().files;
    set.begin_diff_scan(0);
    set.apply(&[added("C:\\r\\new.txt")], &mut tree, &mut bag);
    assert_eq!(files(&set), vec!["old.txt".to_string()]);
    set.end_diff_scan(0);
    assert_eq!(
        files(&set),
        vec!["old.txt".to_string(), "new.txt".to_string()]
    );
}

#[test]
fn index_6_2_the_save_delay_is_five_minutes() {
    assert_eq!(SAVE_DELAY, Duration::from_secs(300));
}
