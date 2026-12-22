//! スナップショットの保存と復元の試験（T-snapshot の保存先を使う部分。 `index/6.1`〜`6.9`）。

use super::config::{IndexConfig, IndexConfigSet, SearchTarget};
use super::event::{Attrs, ChangeEvent, EntryKind, EventPath};
use super::memtree::MemTree;
use super::set::IndexSet;
use super::snapshot::SnapshotLimits;
use super::snapshot_mgr::{
    cleanup_orphans, fingerprint, restore_index, restore_index_with, save_all, save_due,
    save_index, snapshot_file_name,
};
use crate::common::diag::DiagBag;
use crate::common::store::{Dir, Storage, StorageLayout, StorageState};
use crate::rules::definition::{Definition, MatchTarget, Options};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

fn def(root: &str, exclude: &[&str]) -> Definition {
    let ex = exclude
        .iter()
        .map(|s| {
            crate::rules::pattern::Pattern::compile(
                crate::rules::pattern::PatternKind::Wildcard,
                s,
                &crate::rules::pattern::PatternLimits::default(),
            )
            .unwrap()
        })
        .collect();
    Definition::new(
        root.to_string(),
        MatchTarget::Name,
        vec![],
        ex,
        Options::default(),
        "t definition 1".to_string(),
    )
}

fn cfg(names: &[&str], exclude: &[&str]) -> IndexConfigSet {
    IndexConfigSet {
        indexes: names
            .iter()
            .map(|n| IndexConfig {
                name: (*n).to_string(),
                search_target: SearchTarget::Name,
                definitions: vec![def("C:\\r", exclude)],
            })
            .collect(),
        default: 0,
    }
}

fn storage(tag: &str) -> (Storage, PathBuf) {
    let root = std::env::temp_dir().join(format!("furler-snap-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut s = Storage::new(StorageLayout {
        config_dir: root.join("c"),
        config_file: None,
        local_dir: root.join("l"),
    });
    s.ensure_dirs(&mut DiagBag::new());
    (s, root)
}

fn populated(names: &[&str], exclude: &[&str]) -> IndexSet {
    let set = IndexSet::new(&cfg(names, exclude));
    let mut tree = MemTree::new();
    for f in [
        "C:\\r\\Docs\\a.txt",
        "C:\\r\\Docs\\B.TXT",
        "C:\\r\\x\\y\\z.bin",
    ] {
        tree.file(f);
    }
    let mut bag = DiagBag::new();
    for i in 0..set.len() {
        set.populate(i, &mut tree.clone(), &mut bag);
    }
    set
}

fn count(set: &IndexSet, i: usize) -> u64 {
    set.read(i).unwrap().view().live_items()
}

#[test]
fn index_6_1_file_names_are_hashed_and_case_insensitive() {
    let a = snapshot_file_name("Start Menu");
    assert!(
        a.starts_with("idx_") && a.ends_with(".snap") && a.len() == 25,
        "{a}"
    );
    assert_eq!(a, snapshot_file_name("start menu"));
    assert_ne!(a, snapshot_file_name("Start Menu 2"));
    assert!(
        a.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
    );
    assert_eq!(
        snapshot_file_name("日本語 / name: *"),
        snapshot_file_name("日本語 / name: *")
    );
}

#[test]
fn index_6_4_fingerprint_depends_on_definitions_target_and_not_on_their_order() {
    let a = def("C:\\r", &[]);
    let b = def("C:\\r", &["*.tmp"]);
    let f = |t, d: &[Definition]| fingerprint(t, d);
    assert_eq!(
        f(SearchTarget::Name, &[a.clone(), b.clone()]),
        f(SearchTarget::Name, &[b.clone(), a.clone()])
    );
    assert_ne!(
        f(SearchTarget::Name, std::slice::from_ref(&a)),
        f(SearchTarget::Name, &[b])
    );
    assert_ne!(
        f(SearchTarget::Name, std::slice::from_ref(&a)),
        f(SearchTarget::Path, &[a])
    );
}

#[test]
fn index_6_3_save_then_restore_returns_the_same_items_and_asks_for_a_diff_scan() {
    let (mut st, root) = storage("roundtrip");
    let set = populated(&["Docs"], &[]);
    let mut bag = DiagBag::new();
    assert!(save_index(&mut st, &set, 0, &mut bag));
    assert!(st.size(Dir::Local, &snapshot_file_name("Docs")).unwrap() > 48);

    let fresh = IndexSet::new(&cfg(&["Docs"], &[]));
    assert_eq!(count(&fresh, 0), 0);
    let restored = restore_index(&st, &fresh, 0, &mut bag);
    assert!(restored, "復元できたとき、呼び出し側は差分走査を要求する");
    assert!(bag.all().is_empty());
    let g = fresh.read(0).unwrap();
    assert_eq!(g.view().live_items(), 3);
    assert!(g.view().find("C:\\r\\docs\\b.txt").is_some());
    assert_eq!(
        g.view()
            .name_of(g.view().find("C:\\r\\Docs\\B.TXT").unwrap()),
        "B.TXT"
    );
    drop(g);
    assert!(
        fresh.next_save_due().is_none(),
        "復元した内容は、すぐには保存し直さない"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn index_6_4_missing_file_and_changed_definition_are_silent_and_not_used() {
    let (mut st, root) = storage("fp");
    let set = populated(&["Docs"], &[]);
    let mut bag = DiagBag::new();
    save_index(&mut st, &set, 0, &mut bag);
    let missing = IndexSet::new(&cfg(&["Other"], &[]));
    assert!(!restore_index(&st, &missing, 0, &mut bag));
    let changed = IndexSet::new(&cfg(&["Docs"], &["*.tmp"]));
    assert!(!restore_index(&st, &changed, 0, &mut bag));
    assert_eq!(count(&changed, 0), 0);
    assert!(bag.all().is_empty(), "警告しない: {:?}", bag.all());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn index_6_5_corrupt_oversized_and_wrong_version_files_warn_and_are_not_used() {
    let (mut st, root) = storage("corrupt");
    let set = populated(&["Docs"], &[]);
    let mut bag = DiagBag::new();
    save_index(&mut st, &set, 0, &mut bag);
    let path = root.join("l").join(snapshot_file_name("Docs"));
    let good = fs::read(&path).unwrap();

    let fresh = IndexSet::new(&cfg(&["Docs"], &[]));
    let mut damaged = good.clone();
    damaged[10] ^= 0xFF;
    fs::write(&path, &damaged).unwrap();
    let mut b1 = DiagBag::new();
    assert!(!restore_index(&st, &fresh, 0, &mut b1));
    assert_eq!(
        b1.all().iter().map(|d| d.id).collect::<Vec<_>>(),
        vec!["index.snapshot_corrupt"]
    );

    let mut versioned = good.clone();
    versioned[4] = 9;
    let c = crate::common::crc32::crc32(&versioned[..44]);
    versioned[44..48].copy_from_slice(&c.to_le_bytes());
    fs::write(&path, &versioned).unwrap();
    let mut b2 = DiagBag::new();
    assert!(!restore_index(&st, &fresh, 0, &mut b2));
    assert_eq!(
        b2.all().iter().map(|d| d.id).collect::<Vec<_>>(),
        vec!["index.snapshot_version"]
    );

    fs::write(&path, &good).unwrap();
    let tiny = SnapshotLimits {
        max_raw: 1,
        ..SnapshotLimits::default()
    };
    let mut b3 = DiagBag::new();
    assert!(!restore_index_with(&st, &fresh, 0, &mut b3, &tiny));
    assert_eq!(
        b3.all().iter().map(|d| d.id).collect::<Vec<_>>(),
        vec!["index.snapshot_too_large"]
    );
    assert_eq!(count(&fresh, 0), 0);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn index_6_1_save_all_writes_every_index_and_clears_the_dirty_marks() {
    let (mut st, root) = storage("all");
    let set = populated(&["A", "B"], &[]);
    assert!(set.next_save_due().is_some());
    let mut bag = DiagBag::new();
    save_all(&mut st, &set, &mut bag);
    assert!(set.next_save_due().is_none());
    for n in ["A", "B"] {
        assert!(st.size(Dir::Local, &snapshot_file_name(n)).is_some());
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn index_6_2_only_indexes_past_their_deadline_are_saved() {
    let (mut st, root) = storage("due");
    let set = populated(&["A"], &[]);
    let mut bag = DiagBag::new();
    save_due(&mut st, &set, Instant::now(), &mut bag);
    assert!(
        st.size(Dir::Local, &snapshot_file_name("A")).is_none(),
        "5 分前には保存しない"
    );
    let later = set.next_save_due().unwrap();
    save_due(&mut st, &set, later, &mut bag);
    assert!(st.size(Dir::Local, &snapshot_file_name("A")).is_some());
    assert!(set.next_save_due().is_none());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn index_6_2_a_failed_save_keeps_the_dirty_mark_and_a_read_only_storage_does_not_stop_the_caller() {
    let (mut st, root) = storage("ro");
    let set = populated(&["A"], &[]);
    // 保存先のフォルダーを消して、書き込みを失敗させる（一時的な失敗）。
    let _ = fs::remove_dir_all(root.join("l"));
    let mut bag = DiagBag::new();
    assert!(!save_index(&mut st, &set, 0, &mut bag));
    assert!(
        set.next_save_due().is_some(),
        "失敗した保存は、変更の印を戻す"
    );
    let _ = fs::remove_dir_all(&root);
    // 読み取り専用: 書かずに、失敗を返す。
    let (mut ro, root2) = storage("ro2");
    let blocker = root2.join("l");
    let _ = fs::remove_dir_all(&blocker);
    fs::write(&blocker, b"file in place of the directory").unwrap();
    let mut b2 = DiagBag::new();
    ro.ensure_dirs(&mut b2);
    assert_eq!(ro.state(), StorageState::ReadOnly);
    assert!(!save_index(&mut ro, &set, 0, &mut b2));
    let _ = fs::remove_dir_all(root2);
}

#[test]
fn index_6_8_orphan_snapshots_are_removed_only_when_the_configuration_is_valid() {
    let (mut st, root) = storage("orphan");
    let set = populated(&["Keep", "Gone"], &[]);
    let mut bag = DiagBag::new();
    save_all(&mut st, &set, &mut bag);
    let local = root.join("l");
    fs::write(local.join("history.bin"), b"h").unwrap();
    fs::write(local.join("idx_notahash.txt"), b"x").unwrap();

    // 設定が空（読み込みの失敗を含む）では、何も削除しない。
    cleanup_orphans(&st, &IndexConfigSet::default());
    assert!(local.join(snapshot_file_name("Gone")).exists());

    cleanup_orphans(&st, &cfg(&["Keep"], &[]));
    assert!(local.join(snapshot_file_name("Keep")).exists());
    assert!(!local.join(snapshot_file_name("Gone")).exists());
    assert!(local.join("history.bin").exists() && local.join("idx_notahash.txt").exists());

    // 保存先が読み取り専用なら、削除しない。
    fs::write(local.join(snapshot_file_name("Orphan")), b"o").unwrap();
    let mut blocked = Storage::new(StorageLayout {
        config_dir: root.join("c"),
        config_file: None,
        local_dir: local.clone(),
    });
    // 権限の失敗を起こせないため、`write_atomic` の失敗の代わりに、空の書き込みで状態を `ReadOnly` にはできない。
    // 状態が `Writable` の間は削除し、`remove_file` が `ReadOnly` で拒否することは、store の試験が確認する。
    cleanup_orphans(&blocked, &cfg(&["Keep"], &[]));
    assert!(!local.join(snapshot_file_name("Orphan")).exists());
    let _ = &mut blocked;
    let _ = fs::remove_dir_all(root);
}

#[test]
fn index_6_3_restored_data_is_followed_by_events_and_a_diff_scan_request_can_reconcile_it() {
    let (mut st, root) = storage("flow");
    let set = populated(&["Docs"], &[]);
    let mut bag = DiagBag::new();
    save_index(&mut st, &set, 0, &mut bag);

    // 保存の後に、ファイルが増えて、減った状態から起動する。
    let fresh = IndexSet::new(&cfg(&["Docs"], &[]));
    assert!(restore_index(&st, &fresh, 0, &mut bag));
    let mut tree = MemTree::new();
    tree.file("C:\\r\\Docs\\a.txt");
    tree.file("C:\\r\\Docs\\new.txt");
    let ev = ChangeEvent::Rescan {
        scope: EventPath::new("C:\\r"),
    };
    let out = fresh.apply(&[ev], &mut tree, &mut bag);
    assert_eq!(out.enumerate.len(), 1);
    let listing = super::build::enumerate_scope(&mut tree, fresh.definitions(0), "C:\\r");
    let listed_at = fresh.version_of(0).unwrap();
    let _ = fresh.reconcile(0, "C:\\r", true, listed_at, &listing, &mut bag);
    let g = fresh.read(0).unwrap();
    let v = g.view();
    assert_eq!(v.live_items(), 2);
    assert!(v.find("C:\\r\\Docs\\new.txt").is_some() && v.find("C:\\r\\Docs\\B.TXT").is_none());
    let _ = (Attrs::default(), EntryKind::File);
    let _ = fs::remove_dir_all(root);
}

/// ファイル名は、版をまたいで同じ名前から同じ値になる（既存のスナップショットを見つけるため）。
/// 期待値は、FNV-1a（64 ビット）と部品の境界の印（0xff）を、別の実装（Python）で計算した値。
#[test]
fn index_6_1_file_names_stay_the_same_across_versions() {
    assert_eq!(
        snapshot_file_name("Start Menu"),
        "idx_b794c63d41117807.snap"
    );
    assert_eq!(snapshot_file_name(""), "idx_af64724c8602eb6e.snap");
}

/// 圧縮で、本体の上限より少し大きくなったファイルも読み、内容で判定する（大きさの超過として扱わない）。
#[test]
fn index_6_5_a_file_slightly_over_the_body_limit_is_read_and_judged_by_its_content() {
    let (st, root) = storage("margin");
    let set = IndexSet::new(&cfg(&["Docs"], &[]));
    fs::write(
        root.join("l").join(snapshot_file_name("Docs")),
        vec![0u8; 4096],
    )
    .unwrap();
    let small = SnapshotLimits {
        max_raw: 1,
        ..SnapshotLimits::default()
    };
    let mut bag = DiagBag::new();
    assert!(!restore_index_with(&st, &set, 0, &mut bag, &small));
    assert_eq!(
        bag.all().iter().map(|d| d.id).collect::<Vec<_>>(),
        vec!["index.snapshot_corrupt"]
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn index_6_3_a_path_target_index_is_restored_with_its_directory_paths() {
    let (mut st, root) = storage("pathtarget");
    let mut c = cfg(&["Docs"], &[]);
    c.indexes[0].search_target = SearchTarget::Path;
    let set = IndexSet::new(&c);
    let mut tree = MemTree::new();
    tree.file("C:\\r\\Docs\\a.txt");
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree, &mut bag);
    assert!(save_index(&mut st, &set, 0, &mut bag));
    let fresh = IndexSet::new(&c);
    assert!(restore_index(&st, &fresh, 0, &mut bag));
    let g = fresh.read(0).unwrap();
    let v = g.view();
    let id = v.find("C:\\r\\Docs\\a.txt").unwrap();
    let dir = v.item_dir()[id as usize];
    assert_eq!(v.dir_paths().unwrap().original(dir), "C:\\r\\Docs");
    drop(g);
    let _ = fs::remove_dir_all(root);
}
