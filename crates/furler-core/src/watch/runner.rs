//! 走査の要求の実行（`watcher-scanner/3.1`、`3.5`、`3.7`）。
//!
//! 差分走査、全体の作成、範囲の列挙を、`IndexSet` に対して実行する。 OS の列挙と属性の取得は、
//! `Lister` と `Probe` として渡される（走査のスレッドは、`furler-win` が持つ）。

use super::diff::{DiffSink, DiffStats, diff_walk};
use super::scan::ScanRequest;
use super::skipped::RecordingLister;
use crate::common::diag::DiagBag;
use crate::index::build::enumerate_scope;
use crate::index::event::{ChangeEvent, Lister, Probe};
use crate::index::set::IndexSet;
use std::sync::atomic::AtomicBool;

/// 1 件の実行の結果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunReport {
    /// アクセス拒否などで飛ばしたディレクトリの数。 警告は、呼び出し側が `SkipTracker` で、状態が変わったときだけ出す。
    pub skipped_dirs: u64,
    /// 飛ばしたディレクトリのパス（`SKIPPED_PATH_LOG_MAX` 件まで。 ログ専用。 `watcher-scanner/4.5`）。
    pub skipped_paths: Vec<String>,
    /// 実行の後に続けて行う要求（全体の作成の後の、検証の差分走査）。
    pub followups: Vec<ScanRequest>,
    /// 中断されたか。
    pub cancelled: bool,
}

/// 差分走査のイベントを適用する 1 回の塊の大きさ。
const EVENT_CHUNK: usize = 1_000;

/// 差分走査のイベントを、1,000 件ずつ、その場で索引に適用する出力先。
///
/// 走査の全体が終わってから適用すると、走査の間に監視が反映した削除や再作成を、古い結果で上書きする
/// （`watcher-scanner/3.1`）。 追加されたディレクトリの配下は、`diff_walk` がすべて辿るため、
/// 列挙の要求（`ApplyOutcome::enumerate`）は使わない。
struct ApplySink<'a> {
    set: &'a IndexSet,
    pending: Vec<ChangeEvent>,
    bag: &'a mut DiagBag,
}

impl ApplySink<'_> {
    fn flush(&mut self, probe: &mut dyn Probe) {
        if !self.pending.is_empty() {
            let _ = self.set.apply(&self.pending, probe, self.bag);
            self.pending.clear();
        }
    }
}

impl DiffSink for ApplySink<'_> {
    fn push(&mut self, ev: ChangeEvent) {
        self.pending.push(ev);
    }

    fn ready(&mut self, probe: &mut dyn Probe) {
        if self.pending.len() >= EVENT_CHUNK {
            self.flush(probe);
        }
    }
}

/// 要求を 1 件実行する。 列挙に失敗したディレクトリのパスを、`RunReport::skipped_paths` に控える（`watcher-scanner/4.5`）。
pub fn run_request(
    set: &IndexSet,
    req: &ScanRequest,
    lister: &mut dyn Lister,
    probe: &mut dyn Probe,
    cancel: &AtomicBool,
    bag: &mut DiagBag,
) -> RunReport {
    let mut recording = RecordingLister::new(lister);
    let mut report = run_recorded(set, req, &mut recording, probe, cancel, bag);
    report.skipped_paths = recording.into_paths();
    report
}

/// `run_request` の本体。 4 種類の要求のすべてが、同じ `lister`（記録つき）を通る。
fn run_recorded(
    set: &IndexSet,
    req: &ScanRequest,
    lister: &mut dyn Lister,
    probe: &mut dyn Probe,
    cancel: &AtomicBool,
    bag: &mut DiagBag,
) -> RunReport {
    let mut report = RunReport::default();
    match req {
        ScanRequest::FullBuild { index } => {
            let outcome = set.populate(*index, lister, bag);
            report.skipped_dirs = u64::from(outcome.failed_dirs);
            if outcome.needs_diff_scan {
                // 作成の間に起きた変更の取りこぼしを、検証の差分走査で解消する。
                report
                    .followups
                    .push(ScanRequest::DiffScan { index: *index });
            }
        }
        ScanRequest::Rebuild { index } => {
            let outcome = set.rebuild(*index, lister, bag);
            report.skipped_dirs = u64::from(outcome.failed_dirs);
            if outcome.needs_diff_scan {
                // 作り直しの間に起きた変更の取りこぼしを、検証の差分走査で解消する。
                report
                    .followups
                    .push(ScanRequest::DiffScan { index: *index });
            }
        }
        ScanRequest::Enumerate {
            index,
            scope,
            replace,
        } => {
            // 列挙の後に監視が追加した項目を、削除しないため、列挙の前に版を控える。
            let listed_at = set.version_of(*index);
            let listing = enumerate_scope(lister, set.definitions(*index), scope);
            report.skipped_dirs = u64::from(listing.failed_dirs);
            if lister.should_stop() {
                // 中断された列挙は不完全で、置き換えると、列挙できなかった項目を削除する。
                report.cancelled = true;
                return report;
            }
            if let Some(listed_at) = listed_at
                && set.reconcile(*index, scope, *replace, listed_at, &listing, bag)
            {
                // 列挙の最中に圧縮が起き、削除を行わなかった。 同じ範囲を、列挙し直す（`index/4.9`）。
                report.followups.push(req.clone());
            }
        }
        ScanRequest::DiffScan { index } => {
            set.begin_diff_scan(*index);
            let stats: DiffStats = {
                let mut sink = ApplySink {
                    set,
                    pending: Vec::new(),
                    bag: &mut *bag,
                };
                let stats = diff_walk(lister, set, *index, probe, &mut sink, cancel);
                sink.flush(probe);
                stats
            };
            set.end_diff_scan(*index);
            report.skipped_dirs = stats.denied + stats.failed;
            report.cancelled = stats.cancelled;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::diag::Detail;
    use crate::index::build::enumerate_scope;
    use crate::index::config::{IndexConfig, IndexConfigSet, SearchTarget};
    use crate::index::event::{ChangeEvent, EntryKind, EventPath, ListError, RawEntry};
    use crate::index::memtree::MemTree;
    use crate::rules::definition::{Definition, MatchTarget, Options};

    fn set() -> IndexSet {
        IndexSet::new(&IndexConfigSet {
            indexes: vec![IndexConfig {
                name: "A".to_string(),
                search_target: SearchTarget::Name,
                definitions: vec![Definition::new(
                    "C:\\r".to_string(),
                    MatchTarget::Name,
                    vec![],
                    vec![],
                    Options::default(),
                    "A definition 1".to_string(),
                )],
            }],
            default: 0,
        })
    }

    fn live(set: &IndexSet) -> u64 {
        set.read(0).unwrap().view().live_items()
    }

    fn tree(files: &[&str]) -> MemTree {
        let mut t = MemTree::new();
        for f in files {
            t.file(f);
        }
        t
    }

    fn run(set: &IndexSet, req: &ScanRequest, t: &MemTree, bag: &mut DiagBag) -> RunReport {
        run_request(
            set,
            req,
            &mut t.clone(),
            &mut t.clone(),
            &AtomicBool::new(false),
            bag,
        )
    }

    #[test]
    fn watcher_scanner_3_7_full_build_populates_the_index_and_asks_for_a_verifying_diff_scan() {
        let s = set();
        let t = tree(&["C:\\r\\a", "C:\\r\\d\\b"]);
        let mut bag = DiagBag::new();
        let r = run(&s, &ScanRequest::FullBuild { index: 0 }, &t, &mut bag);
        assert_eq!(live(&s), 2);
        assert_eq!(r.followups, vec![ScanRequest::DiffScan { index: 0 }]);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_4_3_rebuild_replaces_the_items_and_asks_for_a_verifying_diff_scan() {
        let s = set();
        let mut bag = DiagBag::new();
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &tree(&["C:\\r\\old.txt"]),
            &mut bag,
        );
        let r = run(
            &s,
            &ScanRequest::Rebuild { index: 0 },
            &tree(&["C:\\r\\a", "C:\\r\\b", "C:\\r\\c"]),
            &mut bag,
        );
        assert_eq!(live(&s), 3);
        assert_eq!(r.followups, vec![ScanRequest::DiffScan { index: 0 }]);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn watcher_scanner_3_1_diff_scan_after_a_restore_picks_up_changes_made_while_stopped() {
        let s = set();
        let mut bag = DiagBag::new();
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &tree(&["C:\\r\\old.txt", "C:\\r\\keep.txt"]),
            &mut bag,
        );
        let now = tree(&["C:\\r\\keep.txt", "C:\\r\\new.txt", "C:\\r\\sub\\more.txt"]);
        let r = run(&s, &ScanRequest::DiffScan { index: 0 }, &now, &mut bag);
        assert!(!r.cancelled);
        let g = s.read(0).unwrap();
        let v = g.view();
        assert!(v.find("C:\\r\\new.txt").is_some() && v.find("C:\\r\\sub\\more.txt").is_some());
        assert!(v.find("C:\\r\\old.txt").is_none() && v.find("C:\\r\\keep.txt").is_some());
    }

    #[test]
    fn watcher_scanner_3_1_enumerate_replaces_the_scope() {
        let s = set();
        let mut bag = DiagBag::new();
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &tree(&["C:\\r\\d\\a", "C:\\r\\d\\b", "C:\\r\\other"]),
            &mut bag,
        );
        let now = tree(&["C:\\r\\d\\b", "C:\\r\\d\\c", "C:\\r\\other"]);
        run(
            &s,
            &ScanRequest::Enumerate {
                index: 0,
                scope: "C:\\r\\d".to_string(),
                replace: true,
            },
            &now,
            &mut bag,
        );
        let g = s.read(0).unwrap();
        assert!(g.view().find("C:\\r\\d\\a").is_none() && g.view().find("C:\\r\\d\\c").is_some());
        assert_eq!(g.view().live_items(), 3);
    }

    #[test]
    fn watcher_scanner_4_1_skipped_directories_are_counted_and_reported_by_the_tracker() {
        let s = set();
        let mut t = tree(&["C:\\r\\ok\\a", "C:\\r\\l1\\x", "C:\\r\\l2\\y"]);
        t.fail_listing("C:\\r\\l1", ListError::AccessDenied);
        t.fail_listing("C:\\r\\l2", ListError::AccessDenied);
        let mut bag = DiagBag::new();
        let req = ScanRequest::FullBuild { index: 0 };
        let r = run(&s, &req, &t, &mut bag);
        assert_eq!(r.skipped_dirs, 2);
        assert!(
            bag.all().iter().all(|d| d.id != "scan.access_denied"),
            "警告は、`SkipTracker` が出す"
        );
        let warns =
            crate::watch::skipped::SkipTracker::new().record(&req, r.skipped_dirs, r.cancelled);
        assert_eq!(warns.len(), 1);
        assert_eq!(warns[0].id, "scan.access_denied");
        assert_eq!(warns[0].detail, Detail::Count(2));
    }

    /// 読めなかったディレクトリのパスは、4 種類の要求のすべてで、数と同じ数だけ控える。 消えたディレクトリ（`NotFound`）は、控えない。
    #[test]
    fn watcher_scanner_4_5_every_request_kind_records_the_paths_of_the_skipped_directories() {
        let mut t = tree(&[
            "C:\\r\\ok\\a",
            "C:\\r\\l1\\x",
            "C:\\r\\l2\\y",
            "C:\\r\\gone\\z",
        ]);
        t.fail_listing("C:\\r\\l1", ListError::AccessDenied);
        t.fail_listing("C:\\r\\l2", ListError::Other(5));
        t.fail_listing("C:\\r\\gone", ListError::NotFound);
        let requests = [
            ScanRequest::FullBuild { index: 0 },
            ScanRequest::Rebuild { index: 0 },
            ScanRequest::Enumerate {
                index: 0,
                scope: "C:\\r".to_string(),
                replace: true,
            },
            ScanRequest::DiffScan { index: 0 },
        ];
        for req in &requests {
            let s = set();
            let mut bag = DiagBag::new();
            // 差分走査は、索引がある状態から始める。
            run(
                &s,
                &ScanRequest::FullBuild { index: 0 },
                &tree(&["C:\\r\\ok\\a"]),
                &mut bag,
            );
            let r = run(&s, req, &t, &mut bag);
            let mut paths = r.skipped_paths.clone();
            paths.sort();
            assert_eq!(paths, vec!["C:\\r\\l1", "C:\\r\\l2"], "{req:?}");
            assert_eq!(r.skipped_dirs, 2, "{req:?}");
        }
    }

    /// 控えるパスは、`SKIPPED_PATH_LOG_MAX` 件まで。 数は、上限を超えても、全体を数える。
    #[test]
    fn watcher_scanner_4_5_the_recorded_paths_stop_at_the_limit_but_the_count_does_not() {
        use crate::watch::skipped::SKIPPED_PATH_LOG_MAX;
        let total = SKIPPED_PATH_LOG_MAX + 5;
        let mut t = tree(&["C:\\r\\ok\\a"]);
        for i in 0..total {
            let dir = format!("C:\\r\\d{i:02}");
            t.file(&format!("{dir}\\x"));
            t.fail_listing(&dir, ListError::AccessDenied);
        }
        let s = set();
        let r = run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &t,
            &mut DiagBag::new(),
        );
        assert_eq!(r.skipped_dirs, total as u64);
        assert_eq!(r.skipped_paths.len(), SKIPPED_PATH_LOG_MAX);
    }

    #[test]
    fn watcher_scanner_3_1_events_arriving_during_a_diff_scan_are_applied_idempotently() {
        let s = set();
        let mut bag = DiagBag::new();
        let t = tree(&["C:\\r\\a.txt"]);
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &MemTree::new(),
            &mut bag,
        );
        // 差分走査の前に、同じファイルの通知が先に届いて、反映される。
        let ev = ChangeEvent::Added {
            path: EventPath::new("C:\\r\\a.txt"),
            kind: Some(EntryKind::File),
            attrs: Default::default(),
        };
        s.apply(&[ev], &mut t.clone(), &mut bag);
        run(&s, &ScanRequest::DiffScan { index: 0 }, &t, &mut bag);
        assert_eq!(live(&s), 1);
    }

    /// 同じ範囲を覆う 2 つの索引で、片方の差分走査が見つけたディレクトリの配下は、もう片方にも登録される
    /// （差分走査のイベントは全索引に適用され、配下の全項目のイベントを含む。 レビューの I28）。
    #[test]
    fn watcher_scanner_3_1_diff_scan_registers_a_new_directory_in_every_index_covering_it() {
        let def = |n: &str| {
            Definition::new(
                "C:\\r".to_string(),
                MatchTarget::Name,
                vec![],
                vec![],
                Options::default(),
                n.to_string(),
            )
        };
        let cfg = |name: &str| IndexConfig {
            name: name.to_string(),
            search_target: SearchTarget::Name,
            definitions: vec![def(name)],
        };
        let s = IndexSet::new(&IndexConfigSet {
            indexes: vec![cfg("A"), cfg("B")],
            default: 0,
        });
        let mut bag = DiagBag::new();
        let before = tree(&["C:\\r\\keep.txt"]);
        run(&s, &ScanRequest::FullBuild { index: 0 }, &before, &mut bag);
        run(&s, &ScanRequest::FullBuild { index: 1 }, &before, &mut bag);
        let now = tree(&["C:\\r\\keep.txt", "C:\\r\\x\\a.txt", "C:\\r\\x\\y\\b.txt"]);
        run(&s, &ScanRequest::DiffScan { index: 0 }, &now, &mut bag);
        for i in 0..2 {
            let g = s.read(i).unwrap();
            let v = g.view();
            assert!(v.find("C:\\r\\x\\a.txt").is_some(), "index {i}");
            assert!(v.find("C:\\r\\x\\y\\b.txt").is_some(), "index {i}");
        }
    }

    /// 列挙の前に控えた版より後に追加された項目は、結果になくても、置き換えで削除されない
    /// （列挙の後に、監視が追加した項目を消さない）。
    #[test]
    fn watcher_scanner_3_1_replace_keeps_items_added_after_the_listing_began() {
        let s = set();
        let mut bag = DiagBag::new();
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &tree(&["C:\\r\\d\\old.txt", "C:\\r\\d\\keep.txt"]),
            &mut bag,
        );
        let now = tree(&["C:\\r\\d\\keep.txt"]);
        let listed_at = s.version_of(0).unwrap();
        let listing = enumerate_scope(&mut now.clone(), s.definitions(0), "C:\\r\\d");
        // 列挙の後に、監視が、新しいファイルを追加する。
        let ev = ChangeEvent::Added {
            path: EventPath::new("C:\\r\\d\\late.txt"),
            kind: Some(EntryKind::File),
            attrs: Default::default(),
        };
        let mut probe = tree(&["C:\\r\\d\\keep.txt", "C:\\r\\d\\late.txt"]);
        s.apply(&[ev], &mut probe, &mut bag);
        let _ = s.reconcile(0, "C:\\r\\d", true, listed_at, &listing, &mut bag);
        let g = s.read(0).unwrap();
        assert!(
            g.view().find("C:\\r\\d\\late.txt").is_some(),
            "列挙の後の追加は残る"
        );
        assert!(
            g.view().find("C:\\r\\d\\old.txt").is_none(),
            "列挙の前からあり、結果にない項目は消える"
        );
        assert!(g.view().find("C:\\r\\d\\keep.txt").is_some());
    }

    /// 追加のみの取り込み（新しく作られたフォルダー）は、既存の項目を削除しない。
    #[test]
    fn watcher_scanner_3_1_merge_only_enumerate_adds_without_deleting() {
        let s = set();
        let mut bag = DiagBag::new();
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &tree(&["C:\\r\\d\\a.txt"]),
            &mut bag,
        );
        run(
            &s,
            &ScanRequest::Enumerate {
                index: 0,
                scope: "C:\\r\\d".to_string(),
                replace: false,
            },
            &tree(&["C:\\r\\d\\b.txt"]),
            &mut bag,
        );
        let g = s.read(0).unwrap();
        assert!(
            g.view().find("C:\\r\\d\\a.txt").is_some()
                && g.view().find("C:\\r\\d\\b.txt").is_some()
        );
    }

    /// 差分走査のイベントは、走査の全体が終わる前に、1,000 件ずつ適用される。
    #[test]
    fn watcher_scanner_3_1_diff_scan_applies_events_in_chunks_while_walking() {
        struct Spy<'a> {
            tree: MemTree,
            set: &'a IndexSet,
            seen: Vec<u64>,
        }
        impl Lister for Spy<'_> {
            fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
                self.seen
                    .push(self.set.read(0).unwrap().view().live_items());
                self.tree.list(dir, out)
            }
        }
        let s = set();
        let mut bag = DiagBag::new();
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &MemTree::new(),
            &mut bag,
        );
        let mut t = MemTree::new();
        for dir in ["x", "y"] {
            for n in 0..1_200 {
                t.file(&format!("C:\\r\\{dir}\\f{n}.txt"));
            }
        }
        let mut spy = Spy {
            tree: t.clone(),
            set: &s,
            seen: Vec::new(),
        };
        run_request(
            &s,
            &ScanRequest::DiffScan { index: 0 },
            &mut spy,
            &mut t.clone(),
            &AtomicBool::new(false),
            &mut bag,
        );
        assert_eq!(live(&s), 2_400);
        assert!(
            spy.seen.last().copied().unwrap_or(0) >= 1_000,
            "最後のディレクトリの列挙の時点で、先のディレクトリの結果が適用済み: {:?}",
            spy.seen
        );
    }

    #[test]
    fn watcher_scanner_3_1_scope_helpers_pick_matching_indexes_and_pruned_paths() {
        let s = set();
        assert_eq!(super::super::indexes_for_scope(&s, "C:\\r\\sub"), vec![0]);
        assert_eq!(super::super::indexes_for_scope(&s, "C:\\"), vec![0]);
        assert!(super::super::indexes_for_scope(&s, "D:\\x").is_empty());
        assert!(!super::super::is_pruned_by_all(&s, "C:\\r\\sub\\f"));
        assert!(!super::super::is_pruned_by_all(&s, "D:\\x"));
    }

    /// 中断を要求する `Lister`（常に中断を返す）。
    struct Stopped(MemTree);

    impl crate::index::event::Lister for Stopped {
        fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
            self.0.list(dir, out)
        }

        fn should_stop(&self) -> bool {
            true
        }
    }

    /// 中断された再構築と列挙は、不完全な結果で、古いデータを置き換えない（全体レビュー W7）。
    #[test]
    fn watcher_scanner_3_1_a_cancelled_rebuild_or_enumeration_keeps_the_old_items() {
        let s = set();
        let mut bag = DiagBag::new();
        run(
            &s,
            &ScanRequest::FullBuild { index: 0 },
            &tree(&["C:\\r\\a", "C:\\r\\b", "C:\\r\\c"]),
            &mut bag,
        );
        let t = tree(&["C:\\r\\a"]);
        let mut stopped = Stopped(t.clone());
        let r = run_request(
            &s,
            &ScanRequest::Rebuild { index: 0 },
            &mut stopped,
            &mut t.clone(),
            &AtomicBool::new(false),
            &mut bag,
        );
        assert!(r.followups.is_empty());
        assert_eq!(live(&s), 3, "再構築が差し替えなかった");
        let r = run_request(
            &s,
            &ScanRequest::Enumerate {
                index: 0,
                scope: "C:\\r".to_string(),
                replace: true,
            },
            &mut stopped,
            &mut t.clone(),
            &AtomicBool::new(false),
            &mut bag,
        );
        assert!(r.cancelled);
        assert_eq!(live(&s), 3, "列挙の結果で置き換えなかった");
    }

    /// 起動の流れ（全体の作成と、その検証の差分走査）で、読めないフォルダーの警告が、1 件のまま残る。
    /// 差分走査が、全体の作成と同じ数を報告するため、解消の通知は出ない（実機で、警告が出なくなったとの報告があり、確認した）。
    #[test]
    fn watcher_scanner_4_1_full_build_then_diff_scan_keeps_one_warning() {
        use crate::watch::skipped::SkipTracker;
        let s = set();
        let mut t = tree(&["C:\\r\\ok\\a", "C:\\r\\l1\\x", "C:\\r\\l2\\y"]);
        t.fail_listing("C:\\r\\l1", ListError::AccessDenied);
        t.fail_listing("C:\\r\\l2", ListError::AccessDenied);
        let mut bag = DiagBag::new();
        let mut tracker = SkipTracker::new();
        let mut all = Vec::new();
        let mut queue = vec![ScanRequest::FullBuild { index: 0 }];
        while let Some(req) = queue.pop() {
            let r = run(&s, &req, &t, &mut bag);
            all.extend(tracker.record(&req, r.skipped_dirs, r.cancelled));
            queue.extend(r.followups);
        }
        let ids: Vec<_> = all.iter().map(|d| d.id).collect();
        assert_eq!(ids, vec!["scan.access_denied"], "{ids:?}");
        assert_eq!(all[0].detail, Detail::Count(2));
    }

    /// 差分走査で飛ばしたディレクトリの数は、アクセス拒否と、その他の失敗の合計。
    #[test]
    fn watcher_scanner_4_1_a_diff_scan_counts_denied_and_failed_directories_as_skipped() {
        let s = set();
        let mut t = tree(&["C:\\r\\ok\\a", "C:\\r\\l1\\x", "C:\\r\\e1\\y"]);
        let mut bag = DiagBag::new();
        run(&s, &ScanRequest::FullBuild { index: 0 }, &t, &mut bag);
        t.fail_listing("C:\\r\\l1", ListError::AccessDenied);
        t.fail_listing("C:\\r\\e1", ListError::Other(21));
        let r = run(&s, &ScanRequest::DiffScan { index: 0 }, &t, &mut bag);
        assert_eq!(r.skipped_dirs, 2);
    }

    /// 通知を捨てるのは、そのパスを含むすべての定義が、除外しているときだけ。
    #[test]
    fn watcher_scanner_3_6_a_path_is_pruned_only_when_every_covering_definition_excludes_it() {
        use crate::rules::pattern::{Pattern, PatternKind, PatternLimits};
        let def = |exclude: &[&str]| {
            Definition::new(
                "C:\\r".to_string(),
                MatchTarget::Name,
                vec![],
                exclude
                    .iter()
                    .map(|p| {
                        Pattern::compile(PatternKind::Wildcard, p, &PatternLimits::default())
                            .unwrap()
                    })
                    .collect(),
                Options::default(),
                "A definition 1".to_string(),
            )
        };
        let set_of = |definitions: Vec<Definition>| {
            IndexSet::new(&IndexConfigSet {
                indexes: vec![IndexConfig {
                    name: "A".to_string(),
                    search_target: SearchTarget::Name,
                    definitions,
                }],
                default: 0,
            })
        };
        let excluding = set_of(vec![def(&["sub"])]);
        assert!(super::super::is_pruned_by_all(&excluding, "C:\\r\\sub\\f"));
        assert!(!super::super::is_pruned_by_all(
            &excluding,
            "C:\\r\\other\\f"
        ));
        let mixed = set_of(vec![def(&["sub"]), def(&[])]);
        assert!(!super::super::is_pruned_by_all(&mixed, "C:\\r\\sub\\f"));
    }
}
