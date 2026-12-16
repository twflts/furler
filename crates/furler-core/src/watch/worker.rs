//! 索引のワーカーの処理（`watcher-scanner/3.1`、`3.3`）。
//!
//! 監視のスレッドからのメッセージを、索引に適用し、走査の要求にする。 スレッドの起動は、`furler-win` が持つ。

use super::plan::{RootSpec, WatchSpec, plan_watches};
use super::scan::ScanRequest;
use super::{WatchMessage, indexes_for_scope};
use crate::common::diag::{Detail, Diag, DiagBag, SafeText};
use crate::index::event::Probe;
use crate::index::set::IndexSet;

/// 走査の待ち行列に入れる要求。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanEnqueue {
    /// 通常の要求。
    Request(ScanRequest),
    /// 溢れによる再走査（同じ対象への 10 秒の間隔を空ける）。
    Overflow {
        /// インデックスの番号。
        index: usize,
        /// 範囲。
        scope: String,
    },
}

/// 監視のメッセージを 1 件処理する。 変更イベントは、すべてのインデックスに適用し、列挙を要するものは、
/// 該当するインデックスの走査の要求にする。 診断は、`bag` に入れる。
pub fn handle_message(
    set: &IndexSet,
    msg: WatchMessage,
    probe: &mut dyn Probe,
    bag: &mut DiagBag,
) -> Vec<ScanEnqueue> {
    let mut out = Vec::new();
    match msg {
        WatchMessage::Events(events) => {
            let applied = set.apply(&events, probe, bag);
            for req in applied.enumerate {
                for index in indexes_for_scope(set, &req.path.text) {
                    out.push(ScanEnqueue::Request(ScanRequest::Enumerate {
                        index,
                        scope: req.path.text.clone(),
                        replace: req.replace,
                    }));
                }
            }
        }
        WatchMessage::Rescan { scope } => {
            for index in indexes_for_scope(set, &scope) {
                out.push(ScanEnqueue::Overflow {
                    index,
                    scope: scope.clone(),
                });
            }
        }
        WatchMessage::Diag(d) => {
            bag.push(d);
        }
        WatchMessage::ScopedDiag { scope, diag } => {
            let names: Vec<&str> = indexes_for_scope(set, &scope)
                .into_iter()
                .filter_map(|i| set.name(i))
                .collect();
            bag.push(with_index_names(diag, &names));
        }
    }
    out
}

/// 警告の詳細に、インデックスの名前を加える（複数あるときは、`, ` で並べる）。 どのインデックスを作り直すか、利用者が分かるようにする。
/// 名前がない、または、詳細が名前を加えられない種類のときは、そのまま返す。
fn with_index_names(mut diag: Diag, names: &[&str]) -> Diag {
    if names.is_empty() {
        return diag;
    }
    let name = SafeText::from_config(&names.join(", "));
    diag.detail = match diag.detail {
        Detail::None => Detail::Name(name),
        Detail::OsError(code) => Detail::NameOsError { name, code },
        other => other,
    };
    diag
}

/// すべてのインデックスの定義から、監視の計画を求める。
#[must_use]
pub fn build_watch_plan(set: &IndexSet) -> Vec<WatchSpec> {
    let mut roots = Vec::new();
    for i in 0..set.len() {
        for def in set.definitions(i) {
            // 共通の除外リストが根に一致する定義は、何も登録しないため、監視しない（`path-rules/10.5`）。
            if def.is_root_excluded() {
                continue;
            }
            roots.push(RootSpec {
                path: def.root().to_string(),
                recurse: def.options().recurse,
                link_target: None,
            });
        }
    }
    plan_watches(&roots)
}

/// 監視を始めるときの、インデックスごとの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartMode {
    /// データがない。 全体の作成を始める。
    Build,
    /// スナップショットから復元した。 差分走査を始める。
    Diff,
    /// 設定の再読み込みで、メモリのデータを引き継いだ。 走査しない（`keybindings-modes/4.3`）。
    Keep,
}

/// 起動時の走査の要求。 スナップショットから復元できたインデックスは差分走査、できなかったものは全体の作成にする。
/// 引き継いだインデックスは、走査しない。
#[must_use]
pub fn startup_requests(modes: &[StartMode]) -> Vec<ScanRequest> {
    modes
        .iter()
        .enumerate()
        .filter_map(|(index, mode)| match mode {
            StartMode::Diff => Some(ScanRequest::DiffScan { index }),
            StartMode::Build => Some(ScanRequest::FullBuild { index }),
            StartMode::Keep => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::diag::{Detail, Diag};
    use crate::index::config::{IndexConfig, IndexConfigSet, SearchTarget};
    use crate::index::event::{ChangeEvent, EntryKind, EventPath};
    use crate::index::memtree::MemTree;
    use crate::rules::definition::{Definition, MatchTarget, Options};
    use crate::watch::WatchDiag;

    fn set() -> IndexSet {
        let def = |root: &str, o: Options| {
            Definition::new(
                root.to_string(),
                MatchTarget::Name,
                vec![],
                vec![],
                o,
                "t".to_string(),
            )
        };
        IndexSet::new(&IndexConfigSet {
            indexes: vec![
                IndexConfig {
                    name: "A".into(),
                    search_target: SearchTarget::Name,
                    definitions: vec![
                        def("C:\\a", Options::default()),
                        def("C:\\a\\inner", Options::default()),
                    ],
                },
                IndexConfig {
                    name: "B".into(),
                    search_target: SearchTarget::Name,
                    definitions: vec![def(
                        "D:\\b",
                        Options {
                            recurse: false,
                            ..Options::default()
                        },
                    )],
                },
            ],
            default: 0,
        })
    }

    #[test]
    fn watcher_scanner_3_1_startup_requests_pick_diff_scan_or_full_build_per_index() {
        assert_eq!(
            startup_requests(&[StartMode::Diff, StartMode::Build]),
            vec![
                ScanRequest::DiffScan { index: 0 },
                ScanRequest::FullBuild { index: 1 }
            ]
        );
        assert!(startup_requests(&[]).is_empty());
    }

    #[test]
    fn keybindings_modes_4_3_a_kept_index_is_not_scanned_at_start() {
        assert_eq!(
            startup_requests(&[
                StartMode::Keep,
                StartMode::Build,
                StartMode::Keep,
                StartMode::Diff
            ]),
            vec![
                ScanRequest::FullBuild { index: 1 },
                ScanRequest::DiffScan { index: 3 }
            ]
        );
        assert!(startup_requests(&[StartMode::Keep, StartMode::Keep]).is_empty());
    }

    #[test]
    fn watcher_scanner_1_4_watch_plan_merges_nested_roots_across_indexes() {
        let plan = build_watch_plan(&set());
        let paths: Vec<(&str, bool)> = plan
            .iter()
            .map(|s| (s.open_path.as_str(), s.subtree))
            .collect();
        assert_eq!(paths, vec![("C:\\a", true), ("D:\\b", false)]);
    }

    #[test]
    fn watcher_scanner_3_3_events_are_applied_and_added_directories_request_enumeration() {
        let s = set();
        let mut tree = MemTree::new();
        tree.file("C:\\a\\new\\f.txt");
        let mut bag = DiagBag::new();
        let msg = WatchMessage::Events(vec![ChangeEvent::Added {
            path: EventPath::new("C:\\a\\new"),
            kind: Some(EntryKind::Dir),
            attrs: Default::default(),
        }]);
        let out = handle_message(&s, msg, &mut tree, &mut bag);
        assert_eq!(
            out,
            vec![ScanEnqueue::Request(ScanRequest::Enumerate {
                index: 0,
                scope: "C:\\a\\new".to_string(),
                replace: false,
            })]
        );
    }

    #[test]
    fn watcher_scanner_2_1_rescan_messages_become_throttled_requests_for_matching_indexes_only() {
        let s = set();
        let mut tree = MemTree::new();
        let mut bag = DiagBag::new();
        let out = handle_message(
            &s,
            WatchMessage::Rescan {
                scope: "C:\\a".to_string(),
            },
            &mut tree,
            &mut bag,
        );
        assert_eq!(
            out,
            vec![ScanEnqueue::Overflow {
                index: 0,
                scope: "C:\\a".to_string()
            }]
        );
        let none = handle_message(
            &s,
            WatchMessage::Rescan {
                scope: "E:\\x".to_string(),
            },
            &mut tree,
            &mut bag,
        );
        assert!(none.is_empty());
    }

    #[test]
    fn watcher_scanner_2_2_diag_messages_go_to_the_bag() {
        let s = set();
        let mut tree = MemTree::new();
        let mut bag = DiagBag::new();
        let d = Diag::new(WatchDiag::Disabled, Detail::OsError(5));
        assert!(handle_message(&s, WatchMessage::Diag(d), &mut tree, &mut bag).is_empty());
        assert_eq!(
            bag.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["watch.disabled"]
        );
    }

    fn scoped(scope: &str, d: Diag) -> WatchMessage {
        WatchMessage::ScopedDiag {
            scope: scope.to_string(),
            diag: d,
        }
    }

    fn rendered(s: &IndexSet, msg: WatchMessage) -> Vec<String> {
        let mut bag = DiagBag::new();
        let mut tree = MemTree::new();
        let _ = handle_message(s, msg, &mut tree, &mut bag);
        bag.all().iter().map(Diag::render).collect()
    }

    /// 警告の詳細に、対象を含むインデックスの名前を加える（WATCH-18）。
    #[test]
    fn watcher_scanner_2_2_scoped_diags_name_the_index_that_contains_the_folder() {
        let s = set();
        let gone = Diag::new(WatchDiag::RootGone, Detail::None);
        assert_eq!(
            rendered(&s, scoped("D:\\b", gone.clone())),
            vec![format!("{} [name: B]", gone.message)]
        );
        let off = Diag::new(WatchDiag::Disabled, Detail::OsError(5));
        assert_eq!(
            rendered(&s, scoped("C:\\a\\inner", off.clone())),
            vec![format!("{} [name: A, os error 5]", off.message)]
        );
    }

    #[test]
    fn watcher_scanner_2_2_a_scope_in_several_indexes_lists_all_names() {
        let s = set();
        // `C:` は、A の根の祖先。 `D:` は、B の根の祖先。 両方に重なる範囲はないため、祖先で確かめる。
        let gone = Diag::new(WatchDiag::RootBack, Detail::None);
        assert_eq!(
            rendered(&s, scoped("C:\\", gone.clone())),
            vec![format!("{} [name: A]", gone.message)]
        );
        assert_eq!(
            with_index_names(gone.clone(), &["A", "B"]).render(),
            format!("{} [name: A, B]", gone.message)
        );
    }

    #[test]
    fn watcher_scanner_2_2_a_scope_without_an_index_or_a_detail_that_cannot_hold_a_name_is_unchanged()
     {
        let s = set();
        let gone = Diag::new(WatchDiag::RootGone, Detail::None);
        assert_eq!(
            rendered(&s, scoped("E:\\x", gone.clone())),
            vec![gone.render()]
        );
        let counted = Diag::new(WatchDiag::AccessDenied, Detail::Count(3));
        assert_eq!(with_index_names(counted.clone(), &["A"]), counted);
    }

    #[test]
    fn path_rules_10_5_a_root_excluded_definition_is_not_watched() {
        let def = |root: &str, excluded: bool| {
            let d = Definition::new(
                root.to_string(),
                MatchTarget::Name,
                vec![],
                vec![],
                Options::default(),
                "t".to_string(),
            );
            if excluded {
                let p = crate::rules::pattern::Pattern::compile(
                    crate::rules::pattern::PatternKind::Wildcard,
                    root,
                    &crate::rules::pattern::PatternLimits::default(),
                )
                .unwrap();
                d.with_global_exclude(vec![p])
            } else {
                d
            }
        };
        let set = IndexSet::new(&IndexConfigSet {
            indexes: vec![IndexConfig {
                name: "A".into(),
                search_target: SearchTarget::Name,
                definitions: vec![def("C:\\skip", true), def("D:\\keep", false)],
            }],
            default: 0,
        });
        let paths: Vec<String> = build_watch_plan(&set)
            .into_iter()
            .map(|s| s.open_path)
            .collect();
        assert_eq!(paths, vec!["D:\\keep".to_string()]);
    }
}
