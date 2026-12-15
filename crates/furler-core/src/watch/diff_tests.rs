//! 差分走査の試験（T-diff。 `watcher-scanner/3.2`、`3.6`、`4.2`）。

use super::diff::{DiffStats, diff_walk};
use crate::common::diag::DiagBag;
use crate::index::build::{build_index, enumerate_scope};
use crate::index::cap::CapCounter;
use crate::index::config::{IndexConfig, IndexConfigSet, SearchTarget};
use crate::index::event::{Attrs, ChangeEvent, EntryKind, ListError};
use crate::index::memtree::MemTree;
use crate::index::set::IndexSet;
use crate::rules::definition::{Definition, MatchTarget, Options};
use crate::rules::pattern::{Pattern, PatternKind, PatternLimits};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

fn w(s: &str) -> Pattern {
    Pattern::compile(PatternKind::Wildcard, s, &PatternLimits::default()).unwrap()
}

fn def(include: &[&str], exclude: &[&str], options: Options) -> Definition {
    Definition::new(
        "C:\\r".to_string(),
        MatchTarget::Name,
        include.iter().map(|s| w(s)).collect(),
        exclude.iter().map(|s| w(s)).collect(),
        options,
        "t definition 1".to_string(),
    )
}

fn set_with(defs: Vec<Definition>, path_target: bool) -> IndexSet {
    IndexSet::new(&IndexConfigSet {
        indexes: vec![IndexConfig {
            name: "A".to_string(),
            search_target: if path_target {
                SearchTarget::Path
            } else {
                SearchTarget::Name
            },
            definitions: defs,
        }],
        default: 0,
    })
}

fn paths(set: &IndexSet) -> BTreeSet<String> {
    let g = set.read(0).unwrap();
    let v = g.view();
    (0..v.names().len() as u32)
        .filter(|&i| v.alive().get(i as usize))
        .map(|i| v.full_path(i))
        .collect()
}

fn expected(tree: &mut MemTree, defs: &[Definition]) -> BTreeSet<String> {
    let listing = enumerate_scope(tree, defs, "C:\\r");
    let d = build_index(&listing, false, Arc::new(CapCounter::new(u64::MAX)));
    d.alive_items()
        .filter_map(|i| d.item_full_path(i))
        .collect()
}

struct Run {
    events: Vec<ChangeEvent>,
    stats: DiffStats,
}

/// 索引を `before` から作り、`after` との差分走査を行い、イベントを索引に適用する。
fn diff_and_apply(set: &IndexSet, before: &MemTree, after: &MemTree) -> Run {
    let mut bag = DiagBag::new();
    set.populate(0, &mut before.clone(), &mut bag);
    set.begin_diff_scan(0);
    let mut events: Vec<ChangeEvent> = Vec::new();
    let cancel = AtomicBool::new(false);
    let stats = diff_walk(
        &mut after.clone(),
        set,
        0,
        &mut after.clone(),
        &mut events,
        &cancel,
    );
    set.end_diff_scan(0);
    let mut probe = after.clone();
    let out = set.apply(&events, &mut probe, &mut bag);
    for req in out.enumerate {
        let listed_at = set.version_of(0).unwrap();
        let listing = enumerate_scope(&mut after.clone(), set.definitions(0), &req.path.text);
        let _ = set.reconcile(
            0,
            &req.path.text,
            req.replace,
            listed_at,
            &listing,
            &mut bag,
        );
    }
    Run { events, stats }
}

fn tree(files: &[&str]) -> MemTree {
    let mut t = MemTree::new();
    for f in files {
        t.file(f);
    }
    t
}

#[test]
fn watcher_scanner_3_2_added_and_removed_files_become_events_and_the_index_matches() {
    let before = tree(&["C:\\r\\keep.txt", "C:\\r\\gone.txt", "C:\\r\\d\\old.txt"]);
    let after = tree(&["C:\\r\\keep.txt", "C:\\r\\new.txt", "C:\\r\\d\\new2.txt"]);
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let run = diff_and_apply(&set, &before, &after);
    let added = run
        .events
        .iter()
        .filter(|e| matches!(e, ChangeEvent::Added { .. }))
        .count();
    let removed = run
        .events
        .iter()
        .filter(|e| matches!(e, ChangeEvent::Removed { .. }))
        .count();
    assert_eq!((added, removed), (2, 2));
    let mut t = after.clone();
    assert_eq!(paths(&set), expected(&mut t, set.definitions(0)));
}

#[test]
fn watcher_scanner_3_2_identical_trees_produce_no_events() {
    let t = tree(&["C:\\r\\a.txt", "C:\\r\\d\\b.txt", "C:\\r\\d\\e\\c.txt"]);
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let run = diff_and_apply(&set, &t, &t);
    assert!(run.events.is_empty(), "{:?}", run.events);
    assert_eq!(run.stats.dirs, 3);
}

#[test]
fn watcher_scanner_3_2_removed_directory_is_one_event_and_names_differing_only_in_case_are_the_same()
 {
    let before = tree(&[
        "C:\\r\\Dir\\a.txt",
        "C:\\r\\Dir\\sub\\b.txt",
        "C:\\r\\Keep.TXT",
    ]);
    let after = tree(&["C:\\r\\keep.txt"]);
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let run = diff_and_apply(&set, &before, &after);
    let removed: Vec<&ChangeEvent> = run
        .events
        .iter()
        .filter(|e| matches!(e, ChangeEvent::Removed { .. }))
        .collect();
    assert_eq!(removed.len(), 1, "{:?}", run.events);
    // 削除のイベントは、索引の元の綴りで出す。
    assert!(
        matches!(removed[0], ChangeEvent::Removed { path } if path.text == "C:\\r\\Dir"),
        "{removed:?}"
    );
    assert!(
        run.events
            .iter()
            .all(|e| !matches!(e, ChangeEvent::Added { .. })),
        "大文字小文字だけの違いは、同じ項目"
    );
    assert_eq!(paths(&set).len(), 1);
}

#[test]
fn watcher_scanner_3_6_excluded_directories_are_not_walked_and_stale_nodes_are_removed() {
    let before = tree(&["C:\\r\\a.txt", "C:\\r\\node_modules\\x.js"]);
    let after = tree(&[
        "C:\\r\\a.txt",
        "C:\\r\\node_modules\\x.js",
        "C:\\r\\node_modules\\deep\\y.js",
        "C:\\r\\b.txt",
    ]);
    let set = set_with(vec![def(&[], &["node_modules"], Options::default())], false);
    let run = diff_and_apply(&set, &before, &after);
    // 除外されたフォルダーの配下は、列挙されない（根と、直下の 1 つだけ）。
    assert_eq!(run.stats.dirs, 1);
    assert_eq!(
        paths(&set),
        BTreeSet::from(["C:\\r\\a.txt".to_string(), "C:\\r\\b.txt".to_string()])
    );
}

#[test]
fn watcher_scanner_4_2_access_denied_and_vanished_directories_are_skipped_and_counted() {
    let before = tree(&[
        "C:\\r\\ok\\a.txt",
        "C:\\r\\locked\\b.txt",
        "C:\\r\\x\\c.txt",
        "C:\\r\\e\\d.txt",
    ]);
    let mut after = before.clone();
    after.file("C:\\r\\ok\\new.txt");
    after.fail_listing("C:\\r\\locked", ListError::AccessDenied);
    after.fail_listing("C:\\r\\x", ListError::NotFound);
    after.fail_listing("C:\\r\\e", ListError::Other(21));
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let run = diff_and_apply(&set, &before, &after);
    assert_eq!(
        (run.stats.denied, run.stats.vanished, run.stats.failed),
        (1, 1, 1)
    );
    // 飛ばしたディレクトリの項目は、削除しない。
    let p = paths(&set);
    assert!(
        p.contains("C:\\r\\locked\\b.txt")
            && p.contains("C:\\r\\x\\c.txt")
            && p.contains("C:\\r\\e\\d.txt")
            && p.contains("C:\\r\\ok\\new.txt")
    );
}

/// 登録済みの項目の種類と属性の印（なければ `None`）。
fn flags_at(set: &IndexSet, path: &str) -> Option<crate::index::flags::ItemFlags> {
    let g = set.read(0).unwrap();
    let v = g.view();
    v.find(path).map(|id| v.item_flags(id))
}

fn reparse() -> Attrs {
    Attrs {
        reparse: true,
        ..Attrs::default()
    }
}

fn dirs_included() -> Options {
    Options {
        include_dirs: true,
        follow_links: false,
        ..Options::default()
    }
}

/// 全体レビュー WATCH-02 (a): 同名のファイルが、ディレクトリに置き換わったとき、項目の印が、ディレクトリになる。
#[test]
fn watcher_scanner_3_2_a_file_replaced_by_a_directory_gets_the_directory_flag() {
    let before = tree(&["C:\\r\\foo"]);
    let mut after = MemTree::new();
    after.dir("C:\\r\\foo");
    after.file("C:\\r\\foo\\in.txt");
    let set = set_with(vec![def(&[], &[], dirs_included())], false);
    diff_and_apply(&set, &before, &after);
    assert!(flags_at(&set, "C:\\r\\foo").is_some_and(|f| f.is_dir()));
    assert!(
        flags_at(&set, "C:\\r\\foo\\in.txt").is_some(),
        "配下も取り込む"
    );
}

/// 全体レビュー WATCH-02 (b): 空のディレクトリが、ファイルに置き換わったとき、項目の印が、ファイルになる。
#[test]
fn watcher_scanner_3_2_an_empty_directory_replaced_by_a_file_loses_the_directory_flag() {
    let mut before = MemTree::new();
    before.dir("C:\\r\\bar");
    let after = tree(&["C:\\r\\bar"]);
    let set = set_with(vec![def(&[], &[], dirs_included())], false);
    diff_and_apply(&set, &before, &after);
    assert!(flags_at(&set, "C:\\r\\bar").is_some_and(|f| !f.is_dir()));
}

/// 全体レビュー WATCH-02 (c): 配下を持つ通常のディレクトリが、辿らないジャンクションに置き換わったとき、旧配下を削除し、
/// 印を `REPARSE` にする。
#[test]
fn watcher_scanner_3_2_a_directory_replaced_by_an_unfollowed_junction_drops_its_old_children() {
    let before = tree(&["C:\\r\\sub\\a.txt"]);
    let mut after = MemTree::new();
    after.add("C:\\r\\sub", EntryKind::Dir, reparse());
    let set = set_with(vec![def(&[], &[], dirs_included())], false);
    diff_and_apply(&set, &before, &after);
    assert!(
        flags_at(&set, "C:\\r\\sub\\a.txt").is_none(),
        "旧配下が残らない"
    );
    assert!(flags_at(&set, "C:\\r\\sub").is_some_and(|f| f.is_dir() && f.attrs(false).reparse));
}

/// 全体レビュー WATCH-02 (d): 既存の項目の属性（クラウド）が変わったとき、印を更新する。
#[test]
fn watcher_scanner_3_2_an_attribute_change_updates_the_item_flags() {
    let before = tree(&["C:\\r\\cloud.txt"]);
    let mut after = before.clone();
    after.set_attrs(
        "C:\\r\\cloud.txt",
        Attrs {
            online_only: true,
            ..Attrs::default()
        },
    );
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    diff_and_apply(&set, &before, &after);
    assert!(flags_at(&set, "C:\\r\\cloud.txt").is_some_and(|f| f.attrs(false).online_only));
}

/// 全体レビュー WATCH-02: 変化のない通常のディレクトリ（ディレクトリも登録する定義）は、登録し直さない。
#[test]
fn watcher_scanner_3_2_unchanged_directories_are_not_registered_again() {
    let before = tree(&["C:\\r\\d\\a.txt", "C:\\r\\d\\e\\b.txt"]);
    let set = set_with(vec![def(&[], &[], dirs_included())], false);
    let run = diff_and_apply(&set, &before, &before.clone());
    assert!(run.events.is_empty(), "{:?}", run.events);
}

/// 全体レビュー WATCH-02: 辿らない定義になった（印は同じ）ジャンクションの旧配下を、削除する。
#[test]
fn watcher_scanner_3_2_children_left_under_an_unfollowed_junction_are_removed() {
    let mut t = MemTree::new();
    t.add("C:\\r\\sub", EntryKind::Dir, reparse());
    t.file("C:\\r\\sub\\a.txt");
    // 辿る定義で作った索引（配下を持つ）を、辿らない定義の索引集合に入れる（設定を変えて、再起動した状況）。
    let follow = Options {
        follow_links: true,
        ..dirs_included()
    };
    let listing = enumerate_scope(&mut t.clone(), &[def(&[], &[], follow)], "C:\\r");
    let data = build_index(&listing, false, Arc::new(CapCounter::new(u64::MAX)));
    let set = set_with(vec![def(&[], &[], dirs_included())], false);
    assert!(set.install(0, data));
    assert!(flags_at(&set, "C:\\r\\sub\\a.txt").is_some(), "前提");
    set.begin_diff_scan(0);
    let mut events: Vec<ChangeEvent> = Vec::new();
    diff_walk(
        &mut t.clone(),
        &set,
        0,
        &mut t.clone(),
        &mut events,
        &AtomicBool::new(false),
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChangeEvent::Removed { path } if path.text == "C:\\r\\sub")),
        "旧配下を、節ごと削除する: {events:?}"
    );
}

/// 全体レビュー WATCH-03: 共通の除外で根ごと除外された定義は、差分走査でも列挙しない（`path-rules/10.5`）。
#[test]
fn path_rules_10_5_a_root_excluded_definition_is_not_listed_by_the_diff_walk() {
    let before = tree(&["C:\\r\\a.txt"]);
    let mut after = before.clone();
    after.fail_listing("C:\\r", ListError::AccessDenied);
    let excluded = def(&[], &[], Options::default()).with_global_exclude(vec![w("C:\\r")]);
    assert!(excluded.is_root_excluded());
    let set = set_with(vec![excluded], false);
    let run = diff_and_apply(&set, &before, &after);
    assert_eq!(
        (run.stats.dirs, run.stats.denied),
        (0, 0),
        "根を列挙しない（警告も出さない）"
    );
    assert!(run.events.is_empty());
}

#[test]
fn watcher_scanner_3_2_an_item_that_vanished_before_the_event_is_not_emitted() {
    // 列挙には出るが、出す直前の確認で、存在しない（並行して消えた）。
    struct Gone;
    impl crate::index::event::Probe for Gone {
        fn probe(&mut self, _: &str) -> Option<(EntryKind, Attrs)> {
            None
        }
    }
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let mut bag = DiagBag::new();
    set.populate(0, &mut MemTree::new(), &mut bag);
    set.begin_diff_scan(0);
    let mut events: Vec<ChangeEvent> = Vec::new();
    let mut lister = tree(&["C:\\r\\a.txt"]);
    diff_walk(
        &mut lister,
        &set,
        0,
        &mut Gone,
        &mut events,
        &AtomicBool::new(false),
    );
    assert!(events.is_empty());
}

#[test]
fn watcher_scanner_3_2_an_index_item_that_still_exists_is_not_removed_by_a_stale_listing() {
    // 列挙になく、索引にあるが、確認の時点では存在する（並行して作られた）。
    struct Exists;
    impl crate::index::event::Probe for Exists {
        fn probe(&mut self, _: &str) -> Option<(EntryKind, Attrs)> {
            Some((EntryKind::File, Attrs::default()))
        }
    }
    let before = tree(&["C:\\r\\a.txt"]);
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let mut bag = DiagBag::new();
    set.populate(0, &mut before.clone(), &mut bag);
    set.begin_diff_scan(0);
    let mut events: Vec<ChangeEvent> = Vec::new();
    let mut lister = MemTree::new();
    lister.dir("C:\\r");
    diff_walk(
        &mut lister,
        &set,
        0,
        &mut Exists,
        &mut events,
        &AtomicBool::new(false),
    );
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn watcher_scanner_3_1_cancel_stops_the_walk() {
    let t = tree(&["C:\\r\\a\\1", "C:\\r\\b\\2", "C:\\r\\c\\3"]);
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let mut bag = DiagBag::new();
    set.populate(0, &mut MemTree::new(), &mut bag);
    set.begin_diff_scan(0);
    let cancel = AtomicBool::new(true);
    let mut events: Vec<ChangeEvent> = Vec::new();
    let stats = diff_walk(
        &mut t.clone(),
        &set,
        0,
        &mut t.clone(),
        &mut events,
        &cancel,
    );
    assert!(stats.cancelled && stats.dirs == 0 && events.is_empty());
}

/// 循環するリンクを、実体の識別子の代わりに、指定したパスで表す `Lister`。
struct LoopLister {
    tree: MemTree,
    looping: &'static str,
}

impl crate::index::event::Lister for LoopLister {
    fn list(
        &mut self,
        dir: &str,
        out: &mut Vec<crate::index::event::RawEntry>,
    ) -> Result<(), ListError> {
        self.tree.list(dir, out)
    }

    fn first_visit(&mut self, dir: &str) -> bool {
        !dir.eq_ignore_ascii_case(self.looping)
    }
}

#[test]
fn watcher_scanner_4_3_cycle_guard_stops_a_followed_link_that_was_already_visited() {
    let mut t = tree(&["C:\\r\\a.txt"]);
    t.add(
        "C:\\r\\loop",
        EntryKind::Dir,
        Attrs {
            reparse: true,
            ..Attrs::default()
        },
    );
    t.file("C:\\r\\loop\\inner.txt");
    let o = Options {
        follow_links: true,
        ..Options::default()
    };
    let set = set_with(vec![def(&[], &[], o)], false);
    let mut bag = DiagBag::new();
    set.populate(0, &mut MemTree::new(), &mut bag);
    set.begin_diff_scan(0);
    let mut events: Vec<ChangeEvent> = Vec::new();
    let mut lister = LoopLister {
        tree: t.clone(),
        looping: "C:\\r\\loop",
    };
    let stats = diff_walk(
        &mut lister,
        &set,
        0,
        &mut t.clone(),
        &mut events,
        &AtomicBool::new(false),
    );
    assert_eq!(stats.cycles, 1);
    assert_eq!(events.len(), 1, "リンクの先は辿らない: {events:?}");
    // 作成の列挙も、同じ判定で、循環を辿らない。
    let listing = enumerate_scope(
        &mut LoopLister {
            tree: t,
            looping: "C:\\r\\loop",
        },
        set.definitions(0),
        "C:\\r",
    );
    let files: usize = listing.dirs.iter().map(|d| d.entries.len()).sum();
    assert_eq!(files, 1);
}

/// 辿らないリンクのディレクトリ（ジャンクション）は、差分の走査でも、登録して配下を辿らない（作成と同じ）。 作成で
/// 登録したジャンクションを、差分の走査が削除しない（2026-12-01 の実機の確認で、復元の後の差分の走査が、作成で登録した
/// ジャンクションを削除していた。 `path-rules` の設計の judge の 2）。
#[test]
fn watcher_scanner_3_2_an_unfollowed_junction_is_kept_and_not_walked() {
    let mut t = tree(&["C:\\r\\a.txt"]);
    t.add(
        "C:\\r\\j",
        EntryKind::Dir,
        Attrs {
            reparse: true,
            ..Attrs::default()
        },
    );
    t.file("C:\\r\\j\\inner.txt");
    let o = Options {
        follow_links: false,
        include_dirs: true,
        ..Options::default()
    };
    let set = set_with(vec![def(&[], &[], o)], false);
    let want: BTreeSet<String> = ["C:\\r\\a.txt", "C:\\r\\j"]
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(expected(&mut t.clone(), set.definitions(0)), want, "作成");
    // 同じ木との差分: 作成で登録したジャンクションを、削除しない。
    let run = diff_and_apply(&set, &t, &t);
    assert!(run.events.is_empty(), "{:?}", run.events);
    assert_eq!(paths(&set), want);
    // 空の索引からの差分: ジャンクションを登録し、配下は辿らない。
    let set = set_with(vec![def(&[], &[], o)], false);
    let run = diff_and_apply(&set, &MemTree::new(), &t);
    assert_eq!(paths(&set), want, "{:?}", run.events);
}

/// 隠し属性が付いたフォルダーは、隠しを対象にしない定義では、配下ごと削除する（索引は、新しく作った場合と同じ）。
#[test]
fn watcher_scanner_3_2_a_directory_that_became_hidden_is_removed_with_its_subtree() {
    let before = tree(&["C:\\r\\a.txt", "C:\\r\\d\\b.txt"]);
    let mut after = before.clone();
    after.set_attrs(
        "C:\\r\\d",
        Attrs {
            hidden: true,
            ..Attrs::default()
        },
    );
    let o = Options {
        hidden: false,
        ..Options::default()
    };
    let set = set_with(vec![def(&[], &[], o)], false);
    let run = diff_and_apply(&set, &before, &after);
    assert!(
        matches!(run.events.as_slice(), [ChangeEvent::Removed { path }] if path.text == "C:\\r\\d"),
        "{:?}",
        run.events
    );
    assert_eq!(
        paths(&set),
        expected(&mut after.clone(), set.definitions(0))
    );
}

/// 再帰しない定義は、対象ディレクトリだけを列挙する。
#[test]
fn watcher_scanner_3_2_a_non_recursive_definition_lists_only_its_root() {
    let t = tree(&["C:\\r\\a.txt", "C:\\r\\d\\b.txt"]);
    let o = Options {
        recurse: false,
        ..Options::default()
    };
    let set = set_with(vec![def(&[], &[], o)], false);
    let run = diff_and_apply(&set, &MemTree::new(), &t);
    assert_eq!(run.stats.dirs, 1);
    assert_eq!(paths(&set), BTreeSet::from(["C:\\r\\a.txt".to_string()]));
}

/// 祖先を指すリンクは、通常のサブディレクトリの下にあっても、循環として辿らない（全体レビュー WATCH-10）。
#[test]
fn watcher_scanner_4_3_a_link_to_an_ancestor_in_a_plain_subdirectory_is_a_cycle() {
    let mut t = tree(&["C:\\r\\sub\\f.txt", "C:\\r\\sub\\loop\\f.txt"]);
    t.set_attrs(
        "C:\\r\\sub\\loop",
        Attrs {
            reparse: true,
            ..Attrs::default()
        },
    );
    let o = Options {
        follow_links: true,
        ..Options::default()
    };
    let set = set_with(vec![def(&[], &[], o)], false);
    let mut bag = DiagBag::new();
    set.populate(0, &mut MemTree::new(), &mut bag);
    set.begin_diff_scan(0);
    let mut events: Vec<ChangeEvent> = Vec::new();
    // `loop` は、`sub` と同じ実体である。
    let mut lister = crate::index::memtree::IdentityTree::new(
        t.clone(),
        vec![("C:\\r", 1), ("C:\\r\\sub", 2), ("C:\\r\\sub\\loop", 2)],
    );
    let stats = diff_walk(
        &mut lister,
        &set,
        0,
        &mut t.clone(),
        &mut events,
        &AtomicBool::new(false),
    );
    assert_eq!(stats.cycles, 1);
    assert_eq!(events.len(), 1, "{events:?}");
}

/// 循環の確認は、リンクだけに行う。 通常のフォルダーは、実体の識別子が既出でも辿る（リンクの先として先に訪れた実体など）。
#[test]
fn watcher_scanner_4_3_only_links_are_checked_for_cycles() {
    let t = tree(&["C:\\r\\real\\inner.txt"]);
    let o = Options {
        follow_links: true,
        ..Options::default()
    };
    let set = set_with(vec![def(&[], &[], o)], false);
    let mut bag = DiagBag::new();
    set.populate(0, &mut MemTree::new(), &mut bag);
    set.begin_diff_scan(0);
    let mut events: Vec<ChangeEvent> = Vec::new();
    let mut lister = LoopLister {
        tree: t.clone(),
        looping: "C:\\r\\real",
    };
    let stats = diff_walk(
        &mut lister,
        &set,
        0,
        &mut t.clone(),
        &mut events,
        &AtomicBool::new(false),
    );
    assert_eq!((stats.cycles, stats.dirs), (0, 2));
    assert_eq!(events.len(), 1, "{events:?}");
}

/// パスの長さが Win32 の上限（32,767 符号単位）ちょうどの項目は扱い、上限を超える項目は飛ばす。
#[test]
fn watcher_scanner_4_4_a_path_at_the_win32_limit_is_scanned_and_a_longer_one_is_skipped() {
    use crate::common::limits::EXPANDED_PATH_MAX_UNITS;
    let prefix = "C:\\r\\";
    let at_limit = format!(
        "{prefix}{}",
        "a".repeat(EXPANDED_PATH_MAX_UNITS - prefix.len())
    );
    let over = format!(
        "{prefix}{}",
        "b".repeat(EXPANDED_PATH_MAX_UNITS + 1 - prefix.len())
    );
    let t = tree(&[at_limit.as_str(), over.as_str()]);
    let set = set_with(vec![def(&[], &[], Options::default())], false);
    let run = diff_and_apply(&set, &MemTree::new(), &t);
    assert!(
        matches!(run.events.as_slice(), [ChangeEvent::Added { path, .. }] if path.text == at_limit),
        "{} events",
        run.events.len()
    );
}

// ---- 性質試験 ----

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        usize::try_from(self.0 >> 33).unwrap() % n
    }
}

const NAMES: [&str; 9] = [
    "a", "b", "c", "f1.txt", "f2.txt", "g.tmp", "sk1", "h1", "日本",
];

fn attrs_for(name: &str) -> Attrs {
    Attrs {
        hidden: name.starts_with('h'),
        ..Attrs::default()
    }
}

fn mutate(t: &mut MemTree, rng: &mut Rng, ops: usize) {
    for _ in 0..ops {
        let all: Vec<(String, EntryKind)> = t
            .all()
            .into_iter()
            .filter(|(p, _)| p.starts_with("C:\\r"))
            .collect();
        let dirs: Vec<String> = std::iter::once("C:\\r".to_string())
            .chain(
                all.iter()
                    .filter(|(_, k)| *k == EntryKind::Dir)
                    .map(|(p, _)| p.clone()),
            )
            .collect();
        match rng.next(3) {
            0 => {
                let parent = dirs[rng.next(dirs.len())].clone();
                let name = NAMES[rng.next(NAMES.len())];
                let path = format!("{parent}\\{name}");
                if !t.probe_exists(&path) {
                    let kind = if name.contains('.') || rng.next(3) == 0 {
                        EntryKind::File
                    } else {
                        EntryKind::Dir
                    };
                    t.add(&path, kind, attrs_for(name));
                }
            }
            1 if !all.is_empty() => {
                let (p, _) = all[rng.next(all.len())].clone();
                if p != "C:\\r" {
                    t.remove(&p);
                }
            }
            _ if !all.is_empty() => {
                let (from, _) = all[rng.next(all.len())].clone();
                let parent = dirs[rng.next(dirs.len())].clone();
                let to = format!("{parent}\\{}", NAMES[rng.next(NAMES.len())]);
                let inside = to
                    .to_ascii_lowercase()
                    .starts_with(&format!("{}\\", from.to_ascii_lowercase()));
                if from != "C:\\r" && !t.probe_exists(&to) && !inside {
                    t.rename(&from, &to);
                    t.set_attrs(
                        &to,
                        attrs_for(
                            NAMES
                                .iter()
                                .find(|n| to.ends_with(**n))
                                .copied()
                                .unwrap_or("a"),
                        ),
                    );
                }
            }
            _ => {}
        }
    }
}

#[test]
fn watcher_scanner_3_2_applying_the_diff_of_two_random_trees_gives_the_fresh_build_of_the_second() {
    for seed in 1..=1500u64 {
        let mut rng = Rng(seed * 7919);
        let o = Options {
            hidden: rng.next(2) == 0,
            include_dirs: rng.next(3) == 0,
            ..Options::default()
        };
        let sets: [(&[&str], &[&str]); 4] = [
            (&[], &[]),
            (&["*.txt"], &["sk*"]),
            (&[], &["*.tmp", "b"]),
            (&["f*", "a"], &[]),
        ];
        let defs: Vec<Definition> = (0..1 + rng.next(2))
            .map(|_| {
                let (i, e) = sets[rng.next(sets.len())];
                def(i, e, o)
            })
            .collect();
        let mut before = MemTree::new();
        before.dir("C:\\r");
        mutate(&mut before, &mut rng, 30);
        let mut after = before.clone();
        mutate(&mut after, &mut rng, 15);
        let set = set_with(defs.clone(), rng.next(2) == 0);
        let run = diff_and_apply(&set, &before, &after);
        let want = expected(&mut after.clone(), &defs);
        assert!(
            paths(&set) == want,
            "seed {seed}\nactual {:?}\nwant {want:?}\nbefore {:?}\nafter {:?}\nevents {:?}\ndefs {:?}",
            paths(&set),
            before.all(),
            after.all(),
            run.events,
            defs.iter().map(Definition::canonical).collect::<Vec<_>>()
        );
    }
}
