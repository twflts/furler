//! 列挙の結果から、インデックスを作る（`index/2.1`、`2.5`、`2.6`、`8.1`、`8.2`）。
//!
//! 列挙は、定義ごとに、ディレクトリを深さ優先に辿り、各項目を `Definition::judge` で判定する。
//! 再走査（`4.7`）と再構築（`8.1`）も、同じ列挙を使う。

use super::cap::CapCounter;
use super::data::{AddResult, IndexData};
use super::event::{Attrs, EntryKind, ListError, Lister, RawEntry};
use super::flags::ItemFlags;
use crate::common::limits::EXPANDED_PATH_MAX_UNITS;
use crate::rules::definition::Definition;
use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::Arc;

/// 列挙で、登録の対象になった項目。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedEntry {
    /// 名前（孤立したサロゲートは U+FFFD に置換済み）。
    pub name: String,
    /// 孤立したサロゲートを含む場合の、元の UTF-16。
    pub exact: Option<Box<[u16]>>,
    /// 種別（ディレクトリは、フォルダー自体を対象にする設定のとき）。
    pub kind: EntryKind,
    /// 列挙の結果の属性（項目の種類と属性の印を作る。 `index/9.1`）。
    pub attrs: Attrs,
}

impl ListedEntry {
    /// 項目の種類と属性の印。
    #[must_use]
    pub fn flags(&self) -> ItemFlags {
        ItemFlags::from_entry(self.kind, self.attrs)
    }
}

/// 1 つのディレクトリの直下の、登録の対象。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedDir {
    /// ディレクトリの絶対パス。
    pub path: String,
    /// 直下の登録の対象（1 件以上）。
    pub entries: Vec<ListedEntry>,
}

/// 範囲（`scope`）の列挙の結果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeListing {
    /// 列挙した範囲。
    pub scope: String,
    /// 登録の対象があったディレクトリ。
    pub dirs: Vec<ListedDir>,
    /// 列挙できずに飛ばしたディレクトリの数（アクセス拒否、消えたディレクトリなど）。
    pub failed_dirs: u32,
}

/// `parent` が `child` の祖先、または同じパスか（ASCII の大文字小文字を区別しない）。
#[must_use]
pub fn is_same_or_ancestor(parent: &str, child: &str) -> bool {
    let p = parent.trim_end_matches('\\');
    let Some(head) = child.get(..p.len()) else {
        return false;
    };
    head.eq_ignore_ascii_case(p)
        && (child.len() == p.len() || child.as_bytes().get(p.len()) == Some(&b'\\'))
}

fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('\\') {
        format!("{dir}{name}")
    } else {
        format!("{dir}\\{name}")
    }
}

/// `start` から `path` の親までの、ディレクトリの実体を、`lister` に記録する（記録済みは、飛ばす）。
/// 戻り値は使わない（祖先は、訪れたことにするだけ。 循環の判定は、リンクのパスだけで行う）。
pub(crate) fn record_ancestors(
    lister: &mut dyn Lister,
    start: &str,
    path: &str,
    recorded: &mut HashSet<String>,
) {
    let mut cur = path;
    while let Some((parent, _)) = cur.rsplit_once('\\') {
        if !is_same_or_ancestor(start, parent) {
            break;
        }
        if !recorded.insert(parent.to_ascii_lowercase()) {
            break;
        }
        let _ = lister.first_visit(parent);
        cur = parent;
    }
}

/// 1 つの定義について、`scope` と重なる部分を辿る。 ディレクトリごとに、登録の対象を `sink` に渡す。
/// `sink` が `Break` を返したら、走査を終える（件数の上限に達したとき、以降の列挙を行わない。 全体レビュー IDX-09）。
/// 飛ばしたディレクトリの数を返す。
pub fn walk_definition(
    lister: &mut dyn Lister,
    def: &Definition,
    scope: &str,
    sink: &mut dyn FnMut(ListedDir) -> ControlFlow<()>,
) -> u32 {
    // 共通の除外リストが、根または祖先に一致する定義は、何も登録しない。 根の列挙（I/O と、読めない警告）も行わない（`path-rules/10.5`）。
    if def.is_root_excluded() {
        return 0;
    }
    let root = def.root();
    // 開始位置: `scope` が対象ディレクトリの配下なら `scope`、`scope` が祖先なら対象ディレクトリ。
    let start = if is_same_or_ancestor(root, scope) {
        scope
    } else if is_same_or_ancestor(scope, root) {
        root
    } else {
        return 0;
    };
    // 再帰しない定義は、根の直下だけを登録する。 根より深い範囲は、列挙しない（読み取りの失敗も、数えない。 全体レビュー IDX-06）。
    if start.len() > root.len() && !def.options().recurse {
        return 0;
    }
    if start.len() > root.len()
        && (def.is_pruned(start)
            || !def
                .judge(start, EntryKind::Dir, Attrs::default())
                .descends())
    {
        return 0;
    }
    let recurse = def.options().recurse;
    let follow = def.options().follow_links;
    lister.begin_walk();
    if follow {
        lister.first_visit(start);
    }
    let mut failed = 0u32;
    let mut stack = vec![start.to_string()];
    // 開始位置は、上で記録する（`first_visit(start)`）。 祖先の記録の対象にしない。
    let mut recorded: HashSet<String> = HashSet::from([start.to_ascii_lowercase()]);
    let mut raw: Vec<RawEntry> = Vec::new();
    while let Some(dir) = stack.pop() {
        if lister.should_stop() {
            break;
        }
        raw.clear();
        match lister.list(&dir, &mut raw) {
            Ok(()) => {}
            // 走査の間に消えたディレクトリは、アクセスの失敗ではない。 数えず、警告しない（全体レビュー W22）。
            Err(ListError::NotFound) => continue,
            Err(ListError::AccessDenied | ListError::Other(_)) => {
                failed += 1;
                continue;
            }
        }
        let mut entries = Vec::new();
        for e in raw.drain(..) {
            let path = join(&dir, &e.name);
            if path.encode_utf16().count() > EXPANDED_PATH_MAX_UNITS {
                continue;
            }
            let judged = def.judge(&path, e.kind, e.attrs);
            if e.kind == EntryKind::Dir && recurse && judged.descends() {
                // リンクを辿る定義: 同じ実体を再び訪れる循環は、辿らない。 リンクへ着いたときだけ、ここまでの祖先の実体を
                // 記録する（通常のディレクトリごとには調べない。 祖先を指すリンクを、循環と判定するため。 全体レビュー WATCH-10）。
                let is_cycle = e.attrs.reparse && follow && {
                    record_ancestors(lister, start, &path, &mut recorded);
                    !lister.first_visit(&path)
                };
                if !is_cycle {
                    stack.push(path.clone());
                }
            }
            if judged.registers() {
                entries.push(ListedEntry {
                    name: e.name,
                    exact: e.exact,
                    kind: e.kind,
                    attrs: e.attrs,
                });
            }
        }
        if !entries.is_empty() && sink(ListedDir { path: dir, entries }).is_break() {
            break;
        }
    }
    failed
}

/// 範囲の列挙の結果を作る。 すべての定義を辿る。
pub fn enumerate_scope(lister: &mut dyn Lister, defs: &[Definition], scope: &str) -> ScopeListing {
    let mut listing = ScopeListing {
        scope: scope.to_string(),
        ..ScopeListing::default()
    };
    let mut dirs = Vec::new();
    for def in defs {
        listing.failed_dirs += walk_definition(lister, def, scope, &mut |d| {
            dirs.push(d);
            ControlFlow::Continue(())
        });
    }
    listing.dirs = dirs;
    listing
}

/// 列挙の結果を、データに登録する。 件数の上限に達した場合は `false`（それ以上は登録しない）。
pub fn register_listing(data: &mut IndexData, dir: &ListedDir) -> bool {
    let Some(dir_id) = data.ensure_dir(&dir.path, None) else {
        return false;
    };
    for e in &dir.entries {
        match data.add_item(dir_id, &e.name, e.exact.as_deref(), e.flags()) {
            AddResult::CapReached => return false,
            // 再構築の途中で同じ項目が再び列挙された場合も、最新の列挙の印にする（`index/9.4`）。
            AddResult::Exists(id) => data.set_item_flags(id, e.flags()),
            AddResult::Added(_) => {}
        }
    }
    true
}

/// 列挙の結果から、新しいデータを作る（再構築と、試験の期待値の作成）。
/// 作成の完了時に、余った容量を返す。 上限に達した場合は、登録できた分だけで返す。
#[must_use]
pub fn build_index(listing: &ScopeListing, path_target: bool, cap: Arc<CapCounter>) -> IndexData {
    let mut data = IndexData::new(cap, path_target);
    for d in &listing.dirs {
        if !register_listing(&mut data, d) {
            break;
        }
    }
    data.shrink_to_fit();
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::memtree::{IdentityTree, MemTree};
    use crate::rules::definition::{MatchTarget, Options};
    use crate::rules::pattern::{Pattern, PatternKind, PatternLimits};

    fn w(s: &str) -> Pattern {
        Pattern::compile(PatternKind::Wildcard, s, &PatternLimits::default()).unwrap()
    }

    fn def(root: &str, include: &[&str], exclude: &[&str], options: Options) -> Definition {
        Definition::new(
            root.to_string(),
            MatchTarget::Name,
            include.iter().map(|s| w(s)).collect(),
            exclude.iter().map(|s| w(s)).collect(),
            options,
            "t definition 1".to_string(),
        )
    }

    fn paths(data: &IndexData) -> Vec<String> {
        let mut v: Vec<String> = data
            .alive_items()
            .filter_map(|i| data.item_full_path(i))
            .collect();
        v.sort();
        v
    }

    fn tree() -> MemTree {
        let mut t = MemTree::new();
        for f in [
            "C:\\r\\a.txt",
            "C:\\r\\b.doc",
            "C:\\r\\sub\\c.txt",
            "C:\\r\\sub\\deep\\d.txt",
            "C:\\r\\node_modules\\e.txt",
            "C:\\r\\node_modules\\x\\f.txt",
        ] {
            t.file(f);
        }
        t
    }

    fn build(t: &mut MemTree, defs: &[Definition]) -> IndexData {
        let listing = enumerate_scope(t, defs, "C:\\r");
        build_index(&listing, false, Arc::new(CapCounter::standard()))
    }

    #[test]
    fn index_2_1_include_then_exclude_and_pruned_directories_are_not_walked() {
        let mut t = tree();
        let d = def("C:\\r", &["*.txt"], &["node_modules"], Options::default());
        let data = build(&mut t, &[d]);
        assert_eq!(
            paths(&data),
            vec![
                "C:\\r\\a.txt",
                "C:\\r\\sub\\c.txt",
                "C:\\r\\sub\\deep\\d.txt"
            ]
        );
    }

    #[test]
    fn path_rules_10_4_global_exclude_keeps_files_directories_and_excluded_roots_out_of_the_index()
    {
        let global = |ps: &[&str]| ps.iter().map(|s| w(s)).collect::<Vec<_>>();
        // ファイルのフルパス、ディレクトリ（配下のすべて）
        let mut t = tree();
        let d = def("C:\\r", &[], &[], Options::default())
            .with_global_exclude(global(&["C:\\r\\a.txt", "C:\\r\\sub"]));
        assert_eq!(
            paths(&build(&mut t, &[d])),
            vec![
                "C:\\r\\b.doc",
                "C:\\r\\node_modules\\e.txt",
                "C:\\r\\node_modules\\x\\f.txt"
            ]
        );
        // glob（含めるパターンに優先する）
        let mut t = tree();
        let d = def("C:\\r", &["*.txt"], &[], Options::default())
            .with_global_exclude(global(&["C:\\r\\*\\*.txt"]));
        assert_eq!(paths(&build(&mut t, &[d])), vec!["C:\\r\\a.txt"]);
        // 定義の根、または祖先が一致する定義は、何も登録しない
        for excluded in ["C:\\r", "C:\\r\\sub"] {
            let mut t = tree();
            let d = def("C:\\r\\sub", &[], &[], Options::default())
                .with_global_exclude(global(&[excluded]));
            assert_eq!(build(&mut t, &[d]).live_items(), 0, "{excluded}");
        }
        // 別の定義は、影響を受けない（除外は、パターンに一致したパスだけ）
        let mut t = tree();
        let a =
            def("C:\\r\\sub", &[], &[], Options::default()).with_global_exclude(global(&["C:\\r"]));
        let b = def("C:\\r\\node_modules", &[], &[], Options::default());
        assert_eq!(
            build(&mut t, &[a, b]).live_items(),
            2,
            "除外された定義は 0 件、もう一方は、node_modules の 2 件"
        );
    }

    #[test]
    fn index_2_1_no_include_pattern_registers_every_file() {
        let mut t = tree();
        let data = build(&mut t, &[def("C:\\r", &[], &[], Options::default())]);
        assert_eq!(data.live_items(), 6);
    }

    #[test]
    fn index_2_2_overlapping_definitions_register_a_path_once() {
        let mut t = tree();
        let a = def("C:\\r", &["*.txt"], &[], Options::default());
        let b = def("C:\\r\\sub", &[], &[], Options::default());
        let data = build(&mut t, &[a, b]);
        let p = paths(&data);
        assert_eq!(p.iter().filter(|s| s.ends_with("c.txt")).count(), 1);
        assert_eq!(data.live_items(), p.len() as u64);
    }

    #[test]
    fn index_2_1_same_file_can_be_in_several_indexes() {
        let mut t = tree();
        let d1 = def("C:\\r", &["*.txt"], &[], Options::default());
        let d2 = def("C:\\r", &["*.doc"], &[], Options::default());
        let cap = Arc::new(CapCounter::standard());
        let i1 = build_index(
            &enumerate_scope(&mut t, std::slice::from_ref(&d1), "C:\\r"),
            false,
            Arc::clone(&cap),
        );
        let i2 = build_index(
            &enumerate_scope(&mut t, &[d2], "C:\\r"),
            false,
            Arc::clone(&cap),
        );
        let i3 = build_index(
            &enumerate_scope(&mut t, &[d1], "C:\\r"),
            false,
            Arc::clone(&cap),
        );
        assert_eq!(paths(&i1), paths(&i3));
        assert_eq!(paths(&i2), vec!["C:\\r\\b.doc"]);
        assert_eq!(
            cap.count(),
            i1.live_items() + i2.live_items() + i3.live_items()
        );
    }

    #[test]
    fn index_2_4_lone_surrogate_names_are_registered_with_their_exact_utf16() {
        let mut t = MemTree::new();
        let exact: Box<[u16]> = vec![0x61, 0xD800].into_boxed_slice();
        t.add_exact(
            "C:\\r\\a\u{FFFD}",
            EntryKind::File,
            Attrs::default(),
            Some(exact.clone()),
        );
        let data = build(&mut t, &[def("C:\\r", &[], &[], Options::default())]);
        let id = data.alive_items().next().unwrap();
        assert_eq!(data.item_exact(id), Some(&exact[..]));
    }

    #[test]
    fn index_2_1_scope_limits_the_walk_and_access_errors_skip_only_that_branch() {
        let mut t = tree();
        t.fail_listing("C:\\r\\sub", crate::index::event::ListError::AccessDenied);
        let defs = [def("C:\\r", &[], &["node_modules"], Options::default())];
        let all = enumerate_scope(&mut t, &defs, "C:\\r");
        assert_eq!(all.failed_dirs, 1);
        assert_eq!(all.dirs.len(), 1);
        let scoped = enumerate_scope(&mut t, &defs, "C:\\r\\sub\\deep");
        assert_eq!(scoped.scope, "C:\\r\\sub\\deep");
        assert_eq!(scoped.failed_dirs, 0);
        assert_eq!(scoped.dirs.len(), 1);
        let none = enumerate_scope(&mut t, &defs, "C:\\elsewhere");
        assert!(none.dirs.is_empty());
        let excluded = enumerate_scope(&mut t, &defs, "C:\\r\\node_modules\\x");
        assert!(excluded.dirs.is_empty());
    }

    #[test]
    fn index_2_1_include_dirs_registers_directories_and_recurse_false_stays_shallow() {
        let mut t = tree();
        let o = Options {
            include_dirs: true,
            ..Options::default()
        };
        let data = build(&mut t, &[def("C:\\r", &[], &["node_modules"], o)]);
        let p = paths(&data);
        assert!(
            p.contains(&"C:\\r\\sub".to_string()) && p.contains(&"C:\\r\\sub\\deep".to_string())
        );
        let shallow = Options {
            recurse: false,
            ..Options::default()
        };
        let data = build(&mut t, &[def("C:\\r", &[], &[], shallow)]);
        assert_eq!(paths(&data), vec!["C:\\r\\a.txt", "C:\\r\\b.doc"]);
    }

    /// 再帰しない定義は、根より深い範囲を列挙しない（読めない場合の失敗も数えない。 全体レビュー IDX-06）。
    #[test]
    fn index_2_1_a_non_recursive_definition_does_not_list_a_scope_below_its_root() {
        let mut t = tree();
        t.fail_listing("C:\\r\\sub", ListError::AccessDenied);
        let shallow = Options {
            recurse: false,
            include_dirs: true,
            ..Options::default()
        };
        let d = def("C:\\r", &[], &[], shallow);
        let mut seen = 0;
        assert_eq!(
            walk_definition(&mut t, &d, "C:\\r\\sub", &mut |_| {
                seen += 1;
                ControlFlow::Continue(())
            }),
            0
        );
        assert_eq!(seen, 0);
        // 対照: 再帰する定義は、列挙して、失敗を数える。
        let o = Options {
            include_dirs: true,
            ..Options::default()
        };
        let deep = def("C:\\r", &[], &[], o);
        assert_eq!(
            walk_definition(&mut t, &deep, "C:\\r\\sub", &mut |_| {
                seen += 1;
                ControlFlow::Continue(())
            }),
            1
        );
    }

    #[test]
    fn index_2_1_hidden_directories_are_not_walked_when_hidden_is_off() {
        let mut t = tree();
        t.set_attrs(
            "C:\\r\\sub",
            Attrs {
                hidden: true,
                ..Attrs::default()
            },
        );
        let o = Options {
            hidden: false,
            ..Options::default()
        };
        let data = build(&mut t, &[def("C:\\r", &[], &[], o)]);
        assert!(paths(&data).iter().all(|p| !p.contains("\\sub\\")));
    }

    #[test]
    fn index_7_1_build_stops_registering_at_the_cap() {
        let mut t = tree();
        let d = def("C:\\r", &[], &[], Options::default());
        let listing = enumerate_scope(&mut t, &[d], "C:\\r");
        let cap = Arc::new(CapCounter::new(4));
        let data = build_index(&listing, false, Arc::clone(&cap));
        assert_eq!(data.live_items(), 4);
        assert_eq!(cap.count(), 4);
    }

    #[test]
    fn path_rules_10_5_a_root_excluded_definition_does_not_list_its_root() {
        // 根の列挙が失敗する木。 列挙すると、読めないディレクトリとして 1 件が数えられる。
        let mut t = tree();
        t.fail_listing("C:\\r", ListError::AccessDenied);
        let plain = def("C:\\r", &[], &[], Options::default());
        let mut seen = 0;
        assert_eq!(
            walk_definition(&mut t, &plain, "C:\\r", &mut |_| {
                seen += 1;
                ControlFlow::Continue(())
            }),
            1,
            "対照: 除外がなければ、根を列挙して、失敗が 1 件"
        );
        let excluded = plain.with_global_exclude(vec![w("C:\\r")]);
        assert!(excluded.is_root_excluded());
        let failed = walk_definition(&mut t, &excluded, "C:\\r", &mut |_| {
            seen += 1;
            ControlFlow::Continue(())
        });
        assert_eq!(failed, 0, "根を列挙しない");
        assert_eq!(seen, 0);
    }

    #[test]
    fn watcher_scanner_4_4_paths_up_to_the_maximum_length_are_registered() {
        let mut t = MemTree::new();
        // `C:\r\` の 5 単位に、名前を足して、上限ちょうどと、1 単位超えのパスを作る。
        let fits = format!("C:\\r\\{}", "a".repeat(EXPANDED_PATH_MAX_UNITS - 5));
        let over = format!("C:\\r\\{}", "b".repeat(EXPANDED_PATH_MAX_UNITS - 4));
        t.file(&fits);
        t.file(&over);
        let data = build(&mut t, &[def("C:\\r", &[], &[], Options::default())]);
        assert_eq!(paths(&data), vec![fits]);
    }

    /// 辿らない設定のリンクのディレクトリは、ディレクトリを登録する定義なら、リンク自体を登録し、配下を辿らない
    /// （`path-rules/4.4`、`ui/8.10`）。 辿る設定では、配下も登録する。
    #[test]
    fn path_rules_4_4_an_unfollowed_link_directory_is_listed_without_its_contents() {
        let mut t = MemTree::new();
        t.file("C:\\r\\plain\\p.txt");
        t.file("C:\\r\\link\\l.txt");
        t.set_attrs(
            "C:\\r\\link",
            Attrs {
                reparse: true,
                ..Attrs::default()
            },
        );
        for (follow, expected) in [
            (
                false,
                vec!["C:\\r\\link", "C:\\r\\plain", "C:\\r\\plain\\p.txt"],
            ),
            (
                true,
                vec![
                    "C:\\r\\link",
                    "C:\\r\\link\\l.txt",
                    "C:\\r\\plain",
                    "C:\\r\\plain\\p.txt",
                ],
            ),
        ] {
            let o = Options {
                follow_links: follow,
                include_dirs: true,
                ..Options::default()
            };
            let data = build(&mut t.clone(), &[def("C:\\r", &[], &[], o)]);
            let mut got = paths(&data);
            got.sort();
            assert_eq!(got, expected, "{follow}");
        }
    }

    /// `first_visit` が偽を返すディレクトリを記録する `Lister`（同じ実体を再び訪れる循環を模す）。
    struct Revisits {
        tree: MemTree,
        revisited: Vec<&'static str>,
        asked: Vec<String>,
    }

    impl Lister for Revisits {
        fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
            self.tree.list(dir, out)
        }

        fn first_visit(&mut self, dir: &str) -> bool {
            self.asked.push(dir.to_string());
            !self.revisited.contains(&dir)
        }
    }

    /// 循環の確認は、リンクを辿る定義の、リンクのディレクトリ（と開始位置）だけで行う。 通常のディレクトリは、確認せずに辿る。
    #[test]
    fn path_rules_4_5_only_link_directories_are_checked_for_a_revisit() {
        let mut t = MemTree::new();
        t.file("C:\\r\\plain\\p.txt");
        t.file("C:\\r\\link\\l.txt");
        t.set_attrs(
            "C:\\r\\link",
            Attrs {
                reparse: true,
                ..Attrs::default()
            },
        );
        // (リンクを辿るか, 確認したディレクトリ)
        for (follow, asked) in [(true, vec!["C:\\r", "C:\\r\\link"]), (false, vec![])] {
            let mut lister = Revisits {
                tree: t.clone(),
                // 通常のディレクトリも偽にして、確認すれば辿らなくなることで、確認の有無を結果に表す。
                revisited: vec!["C:\\r\\link", "C:\\r\\plain"],
                asked: Vec::new(),
            };
            let o = Options {
                follow_links: follow,
                ..Options::default()
            };
            let listing = enumerate_scope(&mut lister, &[def("C:\\r", &[], &[], o)], "C:\\r");
            let data = build_index(&listing, false, Arc::new(CapCounter::standard()));
            assert_eq!(paths(&data), vec!["C:\\r\\plain\\p.txt"], "{follow}");
            assert_eq!(lister.asked, asked, "{follow}");
        }
    }

    #[test]
    fn path_rules_4_5_a_link_to_an_ancestor_in_a_plain_subdirectory_is_a_cycle() {
        let mut t = MemTree::new();
        t.file("C:\\r\\sub\\f.txt");
        // `loop` は、`sub` を指す。 一覧は、`sub` と同じ内容（実体が同じ）。
        t.file("C:\\r\\sub\\loop\\f.txt");
        t.set_attrs(
            "C:\\r\\sub\\loop",
            Attrs {
                reparse: true,
                ..Attrs::default()
            },
        );
        // `loop` は、`sub` と同じ実体である。
        let mut lister = IdentityTree::new(
            t,
            vec![("C:\\r", 1), ("C:\\r\\sub", 2), ("C:\\r\\sub\\loop", 2)],
        );
        let o = Options {
            follow_links: true,
            ..Options::default()
        };
        let listing = enumerate_scope(&mut lister, &[def("C:\\r", &[], &[], o)], "C:\\r");
        let data = build_index(&listing, false, Arc::new(CapCounter::standard()));
        assert_eq!(paths(&data), vec!["C:\\r\\sub\\f.txt"]);
    }
}
