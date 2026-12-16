//! 変更イベントの適用の試験（T-apply。 `index/4.1`〜`4.9`）。

use super::apply::{ApplyOutcome, apply_batch, reconcile_scope};
use super::build::{build_index, enumerate_scope};
use super::cap::CapCounter;
use super::data::IndexData;
use super::event::{Attrs, ChangeEvent, EntryKind, EventPath};
use super::memtree::MemTree;
use crate::rules::definition::{Definition, MatchTarget, Options};
use crate::rules::pattern::{Pattern, PatternKind, PatternLimits};
use std::collections::BTreeSet;
use std::sync::Arc;

fn w(s: &str) -> Pattern {
    Pattern::compile(PatternKind::Wildcard, s, &PatternLimits::default()).unwrap()
}

fn def(target: MatchTarget, include: &[&str], exclude: &[&str], options: Options) -> Definition {
    Definition::new(
        "C:\\r".to_string(),
        target,
        include.iter().map(|s| w(s)).collect(),
        exclude.iter().map(|s| w(s)).collect(),
        options,
        "t definition 1".to_string(),
    )
}

fn path_set(data: &IndexData) -> BTreeSet<String> {
    data.alive_items()
        .filter_map(|i| data.item_full_path(i))
        .collect()
}

fn ev_added(p: &str, kind: EntryKind, attrs: Attrs) -> ChangeEvent {
    ChangeEvent::Added {
        path: EventPath::new(p),
        kind: Some(kind),
        attrs,
    }
}

fn ev_removed(p: &str) -> ChangeEvent {
    ChangeEvent::Removed {
        path: EventPath::new(p),
    }
}

fn ev_renamed(from: &str, to: &str, kind: Option<EntryKind>, attrs: Attrs) -> ChangeEvent {
    ChangeEvent::Renamed {
        from: EventPath::new(from),
        to: EventPath::new(to),
        kind,
        attrs,
    }
}

/// 木、定義、インデックスを持ち、イベントの適用と、列挙の要求への応答を行う。
struct Harness {
    tree: MemTree,
    defs: Vec<Definition>,
    data: IndexData,
    cap: Arc<CapCounter>,
    log: Vec<String>,
}

impl Harness {
    fn new(defs: Vec<Definition>, path_target: bool, mut tree: MemTree) -> Self {
        let cap = Arc::new(CapCounter::standard());
        let listing = enumerate_scope(&mut tree, &defs, "C:\\r");
        let data = build_index(&listing, path_target, Arc::clone(&cap));
        Self {
            tree,
            defs,
            data,
            cap,
            log: Vec::new(),
        }
    }

    fn apply(&mut self, events: &[ChangeEvent]) -> ApplyOutcome {
        self.log.extend(events.iter().map(|e| format!("{e:?}")));
        let mut out = apply_batch(
            &mut self.data,
            &self.cap,
            &self.defs,
            events,
            &mut self.tree,
        );
        let requests = std::mem::take(&mut out.enumerate);
        for req in &requests {
            let listed_at = self.data.version();
            let listing = enumerate_scope(&mut self.tree, &self.defs, &req.path.text);
            reconcile_scope(
                &mut self.data,
                &self.cap,
                &req.path.text,
                req.replace,
                listed_at,
                &listing,
                &mut out,
            );
        }
        out.enumerate = requests;
        out
    }

    fn expected(&mut self) -> BTreeSet<String> {
        let listing = enumerate_scope(&mut self.tree, &self.defs, "C:\\r");
        let fresh = build_index(&listing, false, Arc::new(CapCounter::new(u64::MAX)));
        path_set(&fresh)
    }

    fn assert_consistent(&mut self, context: &str) {
        let expected = self.expected();
        let actual = path_set(&self.data);
        assert!(
            actual == expected,
            "{context}\nactual:   {actual:?}\nexpected: {expected:?}\ndefs: {:?}\nevents:\n{}",
            self.defs
                .iter()
                .map(Definition::canonical)
                .collect::<Vec<_>>(),
            self.log.join("\n")
        );
    }
}

const NONE: Attrs = Attrs {
    hidden: false,
    system: false,
    reparse: false,
    online_only: false,
    pinned: false,
};
const HIDDEN: Attrs = Attrs {
    hidden: true,
    system: false,
    reparse: false,
    online_only: false,
    pinned: false,
};

#[test]
fn index_4_1_added_file_is_registered_only_when_a_definition_includes_it() {
    let mut h = Harness::new(
        vec![def(
            MatchTarget::Name,
            &["*.txt"],
            &["skip*"],
            Options::default(),
        )],
        false,
        MemTree::new(),
    );
    h.tree.file("C:\\r\\a.txt");
    h.tree.file("C:\\r\\b.doc");
    h.tree.file("C:\\r\\skip.txt");
    h.apply(&[
        ev_added("C:\\r\\a.txt", EntryKind::File, NONE),
        ev_added("C:\\r\\b.doc", EntryKind::File, NONE),
        ev_added("C:\\r\\skip.txt", EntryKind::File, NONE),
        ev_added("C:\\other\\z.txt", EntryKind::File, NONE),
        ev_added("relative.txt", EntryKind::File, NONE),
    ]);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\a.txt".to_string()])
    );
    h.assert_consistent("added");
}

#[test]
fn index_4_1_added_in_an_unknown_directory_checks_ancestor_attributes() {
    let o = Options {
        hidden: false,
        ..Options::default()
    };
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], o)],
        false,
        MemTree::new(),
    );
    h.tree.add("C:\\r\\h", EntryKind::Dir, HIDDEN);
    h.tree.file("C:\\r\\h\\inner\\f.txt");
    h.tree.dir("C:\\r\\ok\\sub");
    h.tree.file("C:\\r\\ok\\sub\\g.txt");
    h.apply(&[
        ev_added("C:\\r\\h\\inner\\f.txt", EntryKind::File, NONE),
        ev_added("C:\\r\\ok\\sub\\g.txt", EntryKind::File, NONE),
        ev_added("C:\\r\\gone\\x.txt", EntryKind::File, NONE),
    ]);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\ok\\sub\\g.txt".to_string()])
    );
    h.assert_consistent("ancestors");
}

#[test]
fn index_4_8_duplicate_and_reversed_events_are_harmless() {
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        MemTree::new(),
    );
    h.tree.file("C:\\r\\a.txt");
    let add = ev_added("C:\\r\\a.txt", EntryKind::File, NONE);
    h.apply(&[add.clone(), add.clone()]);
    assert_eq!(h.data.live_items(), 1);
    // 存在しない削除は、無視する。
    h.apply(&[
        ev_removed("C:\\r\\none.txt"),
        ev_removed("C:\\elsewhere\\x"),
    ]);
    assert_eq!(h.data.live_items(), 1);
    // 順序の逆転: 削除、追加の順で届き、ファイルは存在する。
    h.apply(&[ev_removed("C:\\r\\a.txt"), add.clone()]);
    assert_eq!(h.data.live_items(), 1);
    // 追加、削除の順で届き、ファイルはすでにない。
    h.tree.remove("C:\\r\\a.txt");
    h.apply(&[add, ev_removed("C:\\r\\a.txt")]);
    assert_eq!(h.data.live_items(), 0);
    h.assert_consistent("reversed");
}

#[test]
fn index_4_2_removed_file_and_directory() {
    let mut t = MemTree::new();
    for f in ["C:\\r\\a.txt", "C:\\r\\d\\b.txt", "C:\\r\\d\\e\\c.txt"] {
        t.file(f);
    }
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    assert_eq!(h.data.live_items(), 3);
    h.tree.remove("C:\\r\\a.txt");
    h.apply(&[ev_removed("C:\\r\\A.TXT")]);
    assert_eq!(h.data.live_items(), 2);
    h.tree.remove("C:\\r\\d");
    h.apply(&[ev_removed("C:\\r\\d")]);
    assert_eq!(h.data.live_items(), 0);
    h.assert_consistent("removed");
}

#[test]
fn index_4_3_renamed_file_removes_the_old_item_and_judges_the_new_name() {
    let mut t = MemTree::new();
    t.file("C:\\r\\a.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &["*.txt"], &[], Options::default())],
        false,
        t,
    );
    h.tree.rename("C:\\r\\a.txt", "C:\\r\\b.txt");
    h.apply(&[ev_renamed(
        "C:\\r\\a.txt",
        "C:\\r\\b.txt",
        Some(EntryKind::File),
        NONE,
    )]);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\b.txt".to_string()])
    );
    h.tree.rename("C:\\r\\b.txt", "C:\\r\\b.bak");
    h.apply(&[ev_renamed("C:\\r\\b.txt", "C:\\r\\b.bak", None, NONE)]);
    assert!(path_set(&h.data).is_empty());
    h.assert_consistent("renamed file");
}

#[test]
fn index_4_4_renamed_directory_updates_one_node_for_name_based_definitions() {
    let mut t = MemTree::new();
    for f in ["C:\\r\\old\\a.txt", "C:\\r\\old\\sub\\b.txt"] {
        t.file(f);
    }
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    let before = h.data.version();
    h.tree.rename("C:\\r\\old", "C:\\r\\new");
    let out = h.apply(&[ev_renamed(
        "C:\\r\\old",
        "C:\\r\\new",
        Some(EntryKind::Dir),
        NONE,
    )]);
    assert!(
        out.enumerate.is_empty(),
        "名前だけの定義は、再判定を要さない"
    );
    assert_eq!(h.data.version().len, before.len, "項目は増えない");
    assert!(h.data.version().dir_gen > before.dir_gen);
    assert!(path_set(&h.data).contains("C:\\r\\new\\sub\\b.txt"));
    h.assert_consistent("renamed dir");
}

#[test]
fn index_4_9_renamed_directory_into_an_excluded_path_is_rejudged() {
    let mut t = MemTree::new();
    t.file("C:\\r\\d\\a.txt");
    t.file("C:\\r\\d\\sub\\b.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &["skip*"], Options::default())],
        false,
        t,
    );
    assert_eq!(h.data.live_items(), 2);
    h.tree.rename("C:\\r\\d", "C:\\r\\skipped");
    h.apply(&[ev_renamed(
        "C:\\r\\d",
        "C:\\r\\skipped",
        Some(EntryKind::Dir),
        NONE,
    )]);
    assert_eq!(h.data.live_items(), 0);
    h.tree.rename("C:\\r\\skipped", "C:\\r\\back");
    h.apply(&[ev_renamed(
        "C:\\r\\skipped",
        "C:\\r\\back",
        Some(EntryKind::Dir),
        NONE,
    )]);
    assert_eq!(
        h.data.live_items(),
        2,
        "除外から外れた配下は、再判定で登録される"
    );
    h.assert_consistent("rejudge");
}

/// 別の定義の根が、改名したディレクトリの配下にあるとき、その根の外になった項目を判定し直す（全体レビュー IDX-04）。
#[test]
fn index_4_9_renaming_a_parent_of_another_definitions_root_rejudges_its_items() {
    let mut t = MemTree::new();
    t.file("C:\\r\\sub\\inner\\a.txt");
    t.file("C:\\r\\sub\\inner\\b.doc");
    let d1 = def(MatchTarget::Name, &["*.doc"], &[], Options::default());
    let d2 = Definition::new(
        "C:\\r\\sub\\inner".to_string(),
        MatchTarget::Name,
        vec![w("*.txt")],
        Vec::new(),
        Options::default(),
        "t definition 2".to_string(),
    );
    let mut h = Harness::new(vec![d1, d2], false, t);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from([
            "C:\\r\\sub\\inner\\a.txt".to_string(),
            "C:\\r\\sub\\inner\\b.doc".to_string()
        ])
    );
    h.tree.rename("C:\\r\\sub", "C:\\r\\sub2");
    h.apply(&[ev_renamed(
        "C:\\r\\sub",
        "C:\\r\\sub2",
        Some(EntryKind::Dir),
        NONE,
    )]);
    // 改名の後、`a.txt` は、どちらの定義にも一致しない（`def2` の根は、`C:\r\sub\inner` のまま）。
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\sub2\\inner\\b.doc".to_string()])
    );
    h.assert_consistent("rename above a definition root");
}

#[test]
fn index_4_9_path_target_definition_rejudges_children_after_a_rename() {
    let mut t = MemTree::new();
    t.file("C:\\r\\a\\x.txt");
    t.file("C:\\r\\b\\y.txt");
    let d = def(MatchTarget::Path, &["C:\\r\\a\\*"], &[], Options::default());
    let mut h = Harness::new(vec![d], true, t);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\a\\x.txt".to_string()])
    );
    h.tree.rename("C:\\r\\b", "C:\\r\\tmp");
    h.tree.rename("C:\\r\\a", "C:\\r\\b");
    h.tree.rename("C:\\r\\tmp", "C:\\r\\a");
    h.apply(&[
        ev_renamed("C:\\r\\b", "C:\\r\\tmp", Some(EntryKind::Dir), NONE),
        ev_renamed("C:\\r\\a", "C:\\r\\b", Some(EntryKind::Dir), NONE),
        ev_renamed("C:\\r\\tmp", "C:\\r\\a", Some(EntryKind::Dir), NONE),
    ]);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\a\\y.txt".to_string()])
    );
    h.assert_consistent("path target");
}

#[test]
fn path_rules_4_4_an_added_unfollowed_link_directory_is_registered_without_its_contents() {
    let o = Options {
        include_dirs: true,
        ..Options::default()
    };
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], o)],
        false,
        MemTree::new(),
    );
    let link = Attrs {
        reparse: true,
        ..NONE
    };
    h.tree.file("C:\\r\\link\\a.txt");
    h.tree.set_attrs("C:\\r\\link", link);
    let out = h.apply(&[ev_added("C:\\r\\link", EntryKind::Dir, link)]);
    // リンク自体は登録し、配下の取り込みは求めない。
    assert!(out.enumerate.is_empty());
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\link".to_string()])
    );
    h.assert_consistent("added link dir");
}

#[test]
fn index_4_5_added_directory_requests_enumeration_and_registers_children() {
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        MemTree::new(),
    );
    h.tree.file("C:\\r\\new\\a.txt");
    h.tree.file("C:\\r\\new\\s\\b.txt");
    let out = h.apply(&[ev_added("C:\\r\\new", EntryKind::Dir, NONE)]);
    assert_eq!(out.enumerate.len(), 1);
    assert!(
        !out.enumerate[0].replace,
        "新しく作る節の取り込みは、追加のみ"
    );
    assert_eq!(h.data.live_items(), 2);
    h.assert_consistent("added dir");
}

#[test]
fn index_4_7_rescan_replaces_the_scope_with_the_listing() {
    let mut t = MemTree::new();
    t.file("C:\\r\\d\\keep.txt");
    t.file("C:\\r\\d\\gone.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    h.tree.remove("C:\\r\\d\\gone.txt");
    h.tree.file("C:\\r\\d\\fresh.txt");
    let out = h.apply(&[ChangeEvent::Rescan {
        scope: EventPath::new("C:\\r\\d"),
    }]);
    assert_eq!(out.enumerate.len(), 1);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from([
            "C:\\r\\d\\keep.txt".to_string(),
            "C:\\r\\d\\fresh.txt".to_string()
        ])
    );
    h.assert_consistent("rescan");
}

#[test]
fn index_4_6_modified_does_nothing() {
    let mut t = MemTree::new();
    t.file("C:\\r\\a.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    let v = h.data.version();
    h.apply(&[ChangeEvent::Modified {
        path: EventPath::new("C:\\r\\a.txt"),
    }]);
    assert_eq!(h.data.version(), v);
    assert_eq!(h.data.live_items(), 1);
}

#[test]
fn index_7_1_limit_reached_warns_once_and_removals_still_apply() {
    let cap = Arc::new(CapCounter::new(2));
    let mut tree = MemTree::new();
    let mut data = IndexData::new(Arc::clone(&cap), false);
    let defs = vec![def(MatchTarget::Name, &[], &[], Options::default())];
    for n in ["a", "b", "c", "d"] {
        tree.file(&format!("C:\\r\\{n}"));
    }
    let events: Vec<ChangeEvent> = ["a", "b", "c", "d"]
        .iter()
        .map(|n| ev_added(&format!("C:\\r\\{n}"), EntryKind::File, NONE))
        .collect();
    let out = apply_batch(&mut data, &cap, &defs, &events, &mut tree);
    assert_eq!(data.live_items(), 2);
    assert_eq!(out.warnings.len(), 1);
    let out = apply_batch(&mut data, &cap, &defs, &[ev_removed("C:\\r\\a")], &mut tree);
    assert!(out.warnings.is_empty());
    assert_eq!(data.live_items(), 1);
    let again = apply_batch(
        &mut data,
        &cap,
        &defs,
        &[ev_added("C:\\r\\c", EntryKind::File, NONE)],
        &mut tree,
    );
    assert_eq!(data.live_items(), 2);
    assert!(again.warnings.is_empty());
}

// ---- 性質試験（4.9）----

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

const NAMES: [&str; 10] = [
    "a", "b", "c", "f1.txt", "f2.txt", "g.tmp", "sk1", "sk2", "h1", "日本",
];

fn attrs_for(name: &str) -> Attrs {
    Attrs {
        hidden: name.starts_with('h'),
        ..Attrs::default()
    }
}

fn random_defs(rng: &mut Rng) -> (Vec<Definition>, bool) {
    // 属性のオプションは、すべての定義で同じにする（祖先の属性の確認は、節がないときだけ行う設計のため）。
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
    let n = 1 + rng.next(2);
    let mut defs = Vec::new();
    for _ in 0..n {
        let (inc, exc) = sets[rng.next(sets.len())];
        defs.push(def(MatchTarget::Name, inc, exc, o));
    }
    if rng.next(3) == 0 {
        defs.push(def(MatchTarget::Path, &[], &["C:\\r\\sk*", "*\\sk1\\*"], o));
    }
    let path_target = rng.next(2) == 0;
    (defs, path_target)
}

/// 乱数の木と、乱数の操作の列で、イベントの適用の結果が、最終の木から作成した結果と一致する。
fn run_property(seed: u64, delayed: bool) {
    let mut rng = Rng(seed);
    let (defs, path_target) = random_defs(&mut rng);
    let mut h = Harness::new(defs, path_target, MemTree::new());
    let mut pending: Vec<ChangeEvent> = Vec::new();
    for step in 0..60 {
        let existing: Vec<(String, EntryKind)> = h
            .tree
            .all()
            .into_iter()
            .filter(|(p, _)| p.starts_with("C:\\r"))
            .collect();
        let dirs: Vec<String> = std::iter::once("C:\\r".to_string())
            .chain(
                existing
                    .iter()
                    .filter(|(_, k)| *k == EntryKind::Dir)
                    .map(|(p, _)| p.clone()),
            )
            .collect();
        let mut events = Vec::new();
        match rng.next(4) {
            0 | 1 => {
                let parent = dirs[rng.next(dirs.len())].clone();
                let name = NAMES[rng.next(NAMES.len())];
                let path = format!("{parent}\\{name}");
                if h.tree.probe_exists(&path) {
                    continue;
                }
                let kind = if name.contains('.') || rng.next(3) == 0 {
                    EntryKind::File
                } else {
                    EntryKind::Dir
                };
                let attrs = attrs_for(name);
                h.tree.add(&path, kind, attrs);
                events.push(ev_added(&path, kind, attrs));
            }
            2 => {
                if existing.is_empty() {
                    continue;
                }
                let (path, _) = existing[rng.next(existing.len())].clone();
                h.tree.remove(&path);
                events.push(ev_removed(&path));
            }
            _ => {
                if existing.is_empty() {
                    continue;
                }
                let (from, kind) = existing[rng.next(existing.len())].clone();
                let parent = dirs[rng.next(dirs.len())].clone();
                let name = NAMES[rng.next(NAMES.len())];
                let to = format!("{parent}\\{name}");
                let inside_itself = to
                    .to_ascii_lowercase()
                    .starts_with(&format!("{}\\", from.to_ascii_lowercase()));
                if h.tree.probe_exists(&to) || inside_itself {
                    continue;
                }
                h.tree.rename(&from, &to);
                let attrs = attrs_for(name);
                h.tree.set_attrs(&to, attrs);
                let k = if rng.next(2) == 0 { Some(kind) } else { None };
                events.push(ev_renamed(&from, &to, k, attrs));
            }
        }
        if delayed {
            pending.extend(events);
            if step % 7 == 6 {
                let batch = std::mem::take(&mut pending);
                h.apply(&batch);
            }
        } else {
            h.apply(&events);
            h.assert_consistent(&format!("seed {seed} step {step}"));
        }
    }
    let batch = std::mem::take(&mut pending);
    h.apply(&batch);
    h.assert_consistent(&format!("seed {seed} final"));
}

#[test]
fn index_4_9_applying_events_equals_building_from_the_final_tree_immediate() {
    for seed in 1..=150 {
        run_property(seed, false);
    }
}

#[test]
fn index_4_9_applying_events_in_delayed_batches_converges_to_the_final_tree() {
    for seed in 1000..1150 {
        run_property(seed, true);
    }
}

#[test]
fn index_4_9_many_more_immediate_seeds() {
    for seed in 5000..5600 {
        run_property(seed, false);
    }
}

/// 移動先が、移動元の祖先のとき、移動元の節も一緒に削除され、削除済みの節を変更しない（全体レビュー I10）。
#[test]
fn index_4_4_renaming_a_directory_onto_its_own_ancestor_rebuilds_the_ancestor() {
    let mut t = MemTree::new();
    for f in ["C:\\r\\a\\b\\x.txt", "C:\\r\\a\\y.txt", "C:\\r\\keep.txt"] {
        t.file(f);
    }
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    // 実際の木: `a` の中身が消え、`a\b` が `a` に置き換わった（`x.txt` は `a\x.txt` になる）。
    h.tree.remove("C:\\r\\a");
    h.tree.file("C:\\r\\a\\x.txt");
    h.apply(&[ev_renamed(
        "C:\\r\\a\\b",
        "C:\\r\\a",
        Some(EntryKind::Dir),
        NONE,
    )]);
    h.assert_consistent("rename onto an ancestor");
    assert!(path_set(&h.data).contains("C:\\r\\a\\x.txt"));
}

/// 定義をまたぐディレクトリの移動は、名前の変更だけで済ませず、移動先を再列挙する（全体レビュー I5）。
#[test]
fn index_4_9_moving_a_directory_between_definitions_rejudges_its_children() {
    let def_in = |root: &str, include: &str| {
        Definition::new(
            root.to_string(),
            MatchTarget::Name,
            vec![w(include)],
            vec![],
            Options::default(),
            "t definition 1".to_string(),
        )
    };
    let defs = vec![def_in("C:\\x", "*.txt"), def_in("C:\\y", "*.doc")];
    let mut tree = MemTree::new();
    for f in ["C:\\x\\d\\a.txt", "C:\\x\\d\\b.doc"] {
        tree.file(f);
    }
    tree.dir("C:\\y");
    let cap = Arc::new(CapCounter::standard());
    let listing = enumerate_scope(&mut tree, &defs, "C:\\");
    let mut data = build_index(&listing, false, Arc::clone(&cap));
    assert_eq!(
        path_set(&data),
        BTreeSet::from(["C:\\x\\d\\a.txt".to_string()])
    );
    tree.rename("C:\\x\\d", "C:\\y\\d");
    let mut out = apply_batch(
        &mut data,
        &cap,
        &defs,
        &[ev_renamed(
            "C:\\x\\d",
            "C:\\y\\d",
            Some(EntryKind::Dir),
            NONE,
        )],
        &mut tree,
    );
    let requests = std::mem::take(&mut out.enumerate);
    assert!(!requests.is_empty(), "移動先の再列挙を要求する");
    for req in &requests {
        let listed_at = data.version();
        let listing = enumerate_scope(&mut tree, &defs, &req.path.text);
        reconcile_scope(
            &mut data,
            &cap,
            &req.path.text,
            req.replace,
            listed_at,
            &listing,
            &mut out,
        );
    }
    assert_eq!(
        path_set(&data),
        BTreeSet::from(["C:\\y\\d\\b.doc".to_string()])
    );
}

/// 絶対パス（`C:\…`）でない範囲の要再走査は、列挙を要求しない（ドライブ文字、`:`、`\` の各位置を崩す）。
#[test]
fn index_4_7_rescan_of_a_scope_that_is_not_an_absolute_path_is_ignored() {
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        MemTree::new(),
    );
    for (scope, requested) in [
        ("C:\\r", 1),
        ("1:\\r", 0),
        ("C;\\r", 0),
        ("C:/r", 0),
        ("C:", 0),
        ("r\\x", 0),
    ] {
        let out = h.apply(&[ChangeEvent::Rescan {
            scope: EventPath::new(scope),
        }]);
        assert_eq!(out.enumerate.len(), requested, "{scope}");
    }
}

#[test]
fn index_4_3_rename_to_a_path_that_is_not_absolute_is_ignored() {
    let mut t = MemTree::new();
    t.file("C:\\r\\a.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    h.apply(&[ev_renamed(
        "C:\\r\\a.txt",
        "b.txt",
        Some(EntryKind::File),
        NONE,
    )]);
    assert_eq!(
        path_set(&h.data),
        BTreeSet::from(["C:\\r\\a.txt".to_string()])
    );
}

/// 範囲を置き換える列挙で、消えたディレクトリの節も、残らない（全体レビュー IDX-12）。
#[test]
fn index_4_7_reconcile_replace_retires_the_nodes_of_removed_directories() {
    let mut t = MemTree::new();
    t.file("C:\\r\\d\\gone\\deep\\a.txt");
    t.file("C:\\r\\d\\keep\\b.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    let before = h.data.live_dirs();
    h.tree.remove("C:\\r\\d\\gone\\deep\\a.txt");
    h.tree.remove("C:\\r\\d\\gone\\deep");
    h.tree.remove("C:\\r\\d\\gone");
    let listed_at = h.data.version();
    let listing = enumerate_scope(&mut h.tree, &h.defs, "C:\\r\\d");
    let mut out = ApplyOutcome::default();
    reconcile_scope(
        &mut h.data,
        &h.cap,
        "C:\\r\\d",
        true,
        listed_at,
        &listing,
        &mut out,
    );
    assert_eq!(h.data.live_dirs(), before - 2);
    assert!(h.data.find_dir("C:\\r\\d\\gone").is_none());
    assert!(h.data.find_dir("C:\\r\\d\\keep").is_some());
    h.assert_consistent("retire dirs");
}

#[test]
fn index_4_7_reconcile_returns_the_numbers_of_added_and_removed_items() {
    let mut t = MemTree::new();
    t.file("C:\\r\\d\\a.txt");
    t.file("C:\\r\\d\\b.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    h.tree.remove("C:\\r\\d\\a.txt");
    h.tree.file("C:\\r\\d\\c.txt");
    h.tree.file("C:\\r\\d\\d.txt");
    let listed_at = h.data.version();
    let listing = enumerate_scope(&mut h.tree, &h.defs, "C:\\r\\d");
    let mut out = ApplyOutcome::default();
    let counts = reconcile_scope(
        &mut h.data,
        &h.cap,
        "C:\\r\\d",
        true,
        listed_at,
        &listing,
        &mut out,
    );
    assert_eq!(counts, (2, 1));
    h.assert_consistent("reconcile");
}

/// 全体レビュー IDX-05: 列挙の最中に圧縮（`epoch` の変化）が起きたら、列挙の後に追加された項目を削除しない。
/// 項目の番号で、列挙の後の追加を見分けられないため、削除を行わず、再列挙を求める（`index/4.9`）。
#[test]
fn index_4_9_an_epoch_change_during_enumeration_keeps_items_added_after_it() {
    let mut t = MemTree::new();
    t.file("C:\\r\\d\\a.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    // 列挙を開始する（版を控え、列挙し、結果を持つ）。 その後に、監視が新しいファイルを追加し、圧縮が起きる。
    let listed_at = h.data.version();
    let listing = enumerate_scope(&mut h.tree, &h.defs, "C:\\r\\d");
    h.tree.file("C:\\r\\d\\new.txt");
    h.apply(&[ev_added("C:\\r\\d\\new.txt", EntryKind::File, NONE)]);
    let epoch = h.data.version().epoch;
    h.data.bump_epoch(epoch);
    let mut out = ApplyOutcome::default();
    reconcile_scope(
        &mut h.data,
        &h.cap,
        "C:\\r\\d",
        true,
        listed_at,
        &listing,
        &mut out,
    );
    assert!(
        path_set(&h.data).contains("C:\\r\\d\\new.txt"),
        "列挙の後に追加された項目を、削除しない"
    );
    assert!(out.rescan_needed, "版が変わったため、再列挙を求める");
    h.assert_consistent("reconcile after epoch change");
}

/// 版が変わらない通常の列挙は、再列挙を求めない。
#[test]
fn index_4_9_an_enumeration_without_an_epoch_change_does_not_ask_for_a_rescan() {
    let mut t = MemTree::new();
    t.file("C:\\r\\d\\a.txt");
    let mut h = Harness::new(
        vec![def(MatchTarget::Name, &[], &[], Options::default())],
        false,
        t,
    );
    let listed_at = h.data.version();
    let listing = enumerate_scope(&mut h.tree, &h.defs, "C:\\r\\d");
    let mut out = ApplyOutcome::default();
    reconcile_scope(
        &mut h.data,
        &h.cap,
        "C:\\r\\d",
        true,
        listed_at,
        &listing,
        &mut out,
    );
    assert!(!out.rescan_needed);
}

// ---- 項目の種類と属性（`index/9.1`、`9.2`、`9.4`） ----

/// 確認の処理を呼んだ回数を数える（呼ばないことの検査）。
struct CountingProbe<'a> {
    tree: &'a mut MemTree,
    calls: usize,
}

impl super::event::Probe for CountingProbe<'_> {
    fn probe(&mut self, path: &str) -> Option<(EntryKind, Attrs)> {
        self.calls += 1;
        super::event::Probe::probe(self.tree, path)
    }
}

fn flags_at(data: &IndexData, path: &str) -> super::flags::ItemFlags {
    data.item_flags(data.find_item_by_path(path).expect(path))
}

fn flag_defs() -> Vec<Definition> {
    let o = Options {
        include_dirs: true,
        system: true,
        ..Options::default()
    };
    vec![def(MatchTarget::Name, &[], &[], o)]
}

const SYS: Attrs = Attrs {
    hidden: false,
    system: true,
    reparse: false,
    online_only: false,
    pinned: false,
};

const CLOUD: Attrs = Attrs {
    hidden: false,
    system: false,
    reparse: false,
    online_only: true,
    pinned: false,
};

#[test]
fn index_9_1_build_and_added_events_record_kind_and_attributes() {
    use super::flags::ItemFlags;
    let mut tree = MemTree::new();
    tree.add("C:\\r\\sys.dat", EntryKind::File, SYS);
    tree.dir("C:\\r\\Folder");
    tree.file("C:\\r\\plain.txt");
    let mut h = Harness::new(flag_defs(), false, tree);
    assert_eq!(
        flags_at(&h.data, "C:\\r\\sys.dat").bits(),
        ItemFlags::SYSTEM
    );
    assert_eq!(flags_at(&h.data, "C:\\r\\Folder").bits(), ItemFlags::DIR);
    assert_eq!(flags_at(&h.data, "C:\\r\\plain.txt").bits(), 0);
    h.tree.add("C:\\r\\new.exe", EntryKind::File, CLOUD);
    h.apply(&[ev_added("C:\\r\\new.exe", EntryKind::File, CLOUD)]);
    assert_eq!(
        flags_at(&h.data, "C:\\r\\new.exe").bits(),
        ItemFlags::ONLINE_ONLY
    );
}

#[test]
fn index_9_4_an_added_event_for_a_registered_item_keeps_its_flags_and_a_rescan_updates_them() {
    use super::flags::ItemFlags;
    let mut tree = MemTree::new();
    tree.file("C:\\r\\a.txt");
    let mut h = Harness::new(flag_defs(), false, tree);
    assert_eq!(flags_at(&h.data, "C:\\r\\a.txt").bits(), 0);
    h.tree.set_attrs("C:\\r\\a.txt", SYS);
    // 登録済みの項目の追加のイベントは、印を変えない（`index/4.8`）。
    h.apply(&[ev_added("C:\\r\\a.txt", EntryKind::File, SYS)]);
    assert_eq!(flags_at(&h.data, "C:\\r\\a.txt").bits(), 0);
    // 要再走査は、列挙の結果で更新する。
    h.apply(&[ChangeEvent::Rescan {
        scope: EventPath::new("C:\\r"),
    }]);
    assert_eq!(flags_at(&h.data, "C:\\r\\a.txt").bits(), ItemFlags::SYSTEM);
}

#[test]
fn index_9_2_renaming_keeps_the_flags_and_needs_no_probe_without_a_kind() {
    use super::flags::ItemFlags;
    let mut tree = MemTree::new();
    tree.add("C:\\r\\cloud.exe", EntryKind::File, CLOUD);
    // フォルダーの項目（`include_dirs`）。 `recurse` で節もできる。
    tree.dir("C:\\r\\Box");
    tree.add("C:\\r\\Box\\s.dat", EntryKind::File, SYS);
    let mut h = Harness::new(flag_defs(), false, tree);
    h.tree.rename("C:\\r\\cloud.exe", "C:\\r\\renamed.exe");
    let mut probe = CountingProbe {
        tree: &mut h.tree,
        calls: 0,
    };
    let _ = apply_batch(
        &mut h.data,
        &h.cap,
        &h.defs,
        &[ev_renamed(
            "C:\\r\\cloud.exe",
            "C:\\r\\renamed.exe",
            None,
            Attrs::default(),
        )],
        &mut probe,
    );
    assert_eq!(probe.calls, 0, "印で種類が分かれば、確認の処理を呼ばない");
    assert_eq!(
        flags_at(&h.data, "C:\\r\\renamed.exe").bits(),
        ItemFlags::ONLINE_ONLY
    );
    assert!(h.data.find_item_by_path("C:\\r\\cloud.exe").is_none());
    // 種類のある名前の変更でも、元の印を引き継ぐ。
    h.tree.rename("C:\\r\\renamed.exe", "C:\\r\\again.exe");
    h.apply(&[ev_renamed(
        "C:\\r\\renamed.exe",
        "C:\\r\\again.exe",
        Some(EntryKind::File),
        Attrs::default(),
    )]);
    assert_eq!(
        flags_at(&h.data, "C:\\r\\again.exe").bits(),
        ItemFlags::ONLINE_ONLY
    );
    // フォルダーの移動: フォルダーの項目の印を引き継ぎ、配下の項目の印は変わらない。
    h.tree.rename("C:\\r\\Box", "C:\\r\\Moved");
    h.apply(&[ev_renamed(
        "C:\\r\\Box",
        "C:\\r\\Moved",
        None,
        Attrs::default(),
    )]);
    assert_eq!(flags_at(&h.data, "C:\\r\\Moved").bits(), ItemFlags::DIR);
    assert_eq!(
        flags_at(&h.data, "C:\\r\\Moved\\s.dat").bits(),
        ItemFlags::SYSTEM
    );
}

#[test]
fn index_9_2_a_folder_item_without_a_directory_node_is_known_from_its_flags() {
    use super::flags::ItemFlags;
    // `recurse = false` の定義では、フォルダーの項目に節がない。
    let o = Options {
        include_dirs: true,
        recurse: false,
        ..Options::default()
    };
    let mut tree = MemTree::new();
    tree.dir("C:\\r\\Python3.12");
    let mut h = Harness::new(vec![def(MatchTarget::Name, &[], &[], o)], false, tree);
    assert!(h.data.find_dir("C:\\r\\Python3.12").is_none());
    assert_eq!(
        flags_at(&h.data, "C:\\r\\Python3.12").bits(),
        ItemFlags::DIR
    );
    h.tree.rename("C:\\r\\Python3.12", "C:\\r\\Python3.13");
    let mut probe = CountingProbe {
        tree: &mut h.tree,
        calls: 0,
    };
    let _ = apply_batch(
        &mut h.data,
        &h.cap,
        &h.defs,
        &[ev_renamed(
            "C:\\r\\Python3.12",
            "C:\\r\\Python3.13",
            None,
            Attrs::default(),
        )],
        &mut probe,
    );
    assert_eq!(probe.calls, 0);
    assert_eq!(
        flags_at(&h.data, "C:\\r\\Python3.13").bits(),
        ItemFlags::DIR
    );
}

#[test]
fn index_9_2_a_move_across_definitions_judges_with_the_inherited_attributes() {
    // 定義 a はシステム属性のファイルを含め、定義 b は含めない。 種類のない名前の変更で、印から得たシステム属性で
    // 判定し、b への移動では登録しない。
    let with_system = |root: &str, system: bool| {
        Definition::new(
            root.to_string(),
            MatchTarget::Name,
            Vec::new(),
            Vec::new(),
            Options {
                system,
                ..Options::default()
            },
            format!("t {root}"),
        )
    };
    let mut tree = MemTree::new();
    tree.add("C:\\r\\a\\s.dat", EntryKind::File, SYS);
    tree.dir("C:\\r\\b");
    let mut h = Harness::new(
        vec![
            with_system("C:\\r\\a", true),
            with_system("C:\\r\\b", false),
        ],
        false,
        tree,
    );
    assert!(h.data.find_item_by_path("C:\\r\\a\\s.dat").is_some());
    h.tree.rename("C:\\r\\a\\s.dat", "C:\\r\\b\\s.dat");
    h.apply(&[ev_renamed(
        "C:\\r\\a\\s.dat",
        "C:\\r\\b\\s.dat",
        None,
        Attrs::default(),
    )]);
    assert!(h.data.find_item_by_path("C:\\r\\a\\s.dat").is_none());
    assert!(h.data.find_item_by_path("C:\\r\\b\\s.dat").is_none());
    h.assert_consistent("move across definitions");
}

// ---- 孤立したサロゲートを含む名前の種別の確認（IDX-10） ----

/// 確認の処理の呼び出しを記録する。 `probe_exact` だけが、ディレクトリを返す。
#[derive(Default)]
struct ExactProbe {
    probe_calls: usize,
    exact_seen: Vec<Vec<u16>>,
}

impl super::event::Probe for ExactProbe {
    fn probe(&mut self, _path: &str) -> Option<(EntryKind, Attrs)> {
        self.probe_calls += 1;
        None
    }

    fn probe_exact(&mut self, _path: &str, exact: &[u16]) -> Option<(EntryKind, Attrs)> {
        self.exact_seen.push(exact.to_vec());
        Some((EntryKind::Dir, Attrs::default()))
    }
}

fn lone_surrogate_path(text: &str) -> EventPath {
    EventPath {
        text: text.to_string(),
        exact: Some(vec![0x61, 0xD800].into_boxed_slice()),
    }
}

#[test]
fn index_10_an_added_event_without_a_kind_probes_the_exact_name() {
    let cap = Arc::new(CapCounter::new(1_000));
    let mut data = IndexData::new(Arc::clone(&cap), false);
    let mut probe = ExactProbe::default();
    let o = Options {
        include_dirs: true,
        ..Options::default()
    };
    let _ = apply_batch(
        &mut data,
        &cap,
        &[def(MatchTarget::Name, &[], &[], o)],
        &[ChangeEvent::Added {
            path: lone_surrogate_path("C:\\r\\a\u{FFFD}"),
            kind: None,
            attrs: Attrs::default(),
        }],
        &mut probe,
    );
    assert_eq!(probe.exact_seen, vec![vec![0x61, 0xD800]]);
    assert_eq!(probe.probe_calls, 0);
}

#[test]
fn index_10_a_renamed_event_without_a_kind_probes_the_exact_new_name() {
    let cap = Arc::new(CapCounter::new(1_000));
    let mut data = IndexData::new(Arc::clone(&cap), false);
    let mut probe = ExactProbe::default();
    let _ = apply_batch(
        &mut data,
        &cap,
        &[def(MatchTarget::Name, &[], &[], Options::default())],
        &[ChangeEvent::Renamed {
            from: EventPath::new("C:\\r\\old"),
            to: lone_surrogate_path("C:\\r\\a\u{FFFD}"),
            kind: None,
            attrs: Attrs::default(),
        }],
        &mut probe,
    );
    assert_eq!(probe.exact_seen, vec![vec![0x61, 0xD800]]);
    assert_eq!(probe.probe_calls, 0);
}
