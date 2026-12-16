//! 上位 1,000 件の選択と順位（`search/5.4`、`5.5`）。
//!
//! 順位は、履歴の値が大きい項目が先、同じ値と、履歴にない項目は、名前の昇順、パスの昇順である。
//! 昇順は、ASCII の大文字小文字を区別せず、文字の値の順（UTF-8 のバイトの順は、コードポイントの順と一致する）。

use super::config::KindOrder;
use crate::index::data::Version;
use crate::index::set::IndexView;
use std::cmp::Ordering;
use std::time::{Duration, Instant};

/// 結果に返す項目の最大の数。
pub const RESULT_LIMIT: usize = 1_000;
/// 履歴の順位の解決を、作り直す間隔（順位の値が、時間とともに変わるため）。
pub const HISTORY_REFRESH: Duration = Duration::from_secs(3_600);

/// 履歴の順位の提供者（`history-ranking` が実装する）。 履歴が無効なら、空を返す。
pub trait HistoryRanks {
    /// 履歴が変わるたびに増える世代。
    fn generation(&self) -> u64;
    /// (パス、順位の値)。 値が大きいほど、上位。
    fn entries(&self) -> Vec<(String, u64)>;
}

/// 履歴がない提供者。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoHistory;

impl HistoryRanks for NoHistory {
    fn generation(&self) -> u64 {
        0
    }

    fn entries(&self) -> Vec<(String, u64)> {
        Vec::new()
    }
}

/// 履歴のパスを、現在のインデックスの項目の番号にしたもの。
#[derive(Clone, Debug)]
pub struct ResolvedHistory {
    /// 解決したインデックスの番号。 版（`epoch` など）は、別のインデックスと同じ値になりうる（全体レビュー S3）。
    index: Option<usize>,
    generation: u64,
    version: Option<Version>,
    resolved_at: Option<Instant>,
    /// (項目の番号、順位の値)。 番号の昇順。
    ranks: Vec<(u32, u64)>,
}

impl ResolvedHistory {
    /// 履歴のない状態。
    #[must_use]
    pub fn empty() -> Self {
        Self {
            index: None,
            generation: 0,
            version: None,
            resolved_at: None,
            ranks: Vec::new(),
        }
    }

    /// 履歴のパスを、インデックスの項目に解決する。 インデックスにないパス（削除されたファイル）は、飛ばす。
    #[must_use]
    pub fn resolve(
        index: usize,
        view: &IndexView<'_>,
        history: &dyn HistoryRanks,
        now: Instant,
    ) -> Self {
        // 世代を、データより先に読む。 後に読むと、取得の後に履歴が変わったとき、古いデータを新しい世代に結び付け、
        // 次に変わるまで（または 1 時間）更新されない。 先に読めば、変わった世代との差で、次の確認が作り直す。
        let generation = history.generation();
        let mut ranks: Vec<(u32, u64)> = history
            .entries()
            .into_iter()
            .filter_map(|(path, score)| view.find(&path).map(|id| (id, score)))
            .collect();
        // 同じ項目に解決した履歴は、値が最大のものを残す（全体レビュー S13）。
        ranks.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        ranks.dedup_by_key(|r| r.0);
        Self {
            index: Some(index),
            generation,
            version: Some(view.version()),
            resolved_at: Some(now),
            ranks,
        }
    }

    /// 作り直しが要るか（履歴の世代、インデックスの版、経過時間）。
    #[must_use]
    pub fn is_stale(&self, index: usize, generation: u64, version: Version, now: Instant) -> bool {
        self.index != Some(index)
            || self.version != Some(version)
            || self.generation != generation
            || self
                .resolved_at
                .is_none_or(|t| now.duration_since(t) >= HISTORY_REFRESH)
    }

    /// 履歴の項目の数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.ranks.len()
    }

    /// 履歴の項目がないか。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ranks.is_empty()
    }
}

/// 名前の昇順、パスの昇順。
fn cmp_items(view: &IndexView<'_>, a: u32, b: u32) -> Ordering {
    let names = view.names();
    names
        .lower_bytes(a)
        .cmp(names.lower_bytes(b))
        .then_with(|| {
            view.full_path(a)
                .to_ascii_lowercase()
                .cmp(&view.full_path(b).to_ascii_lowercase())
        })
        .then(a.cmp(&b))
}

/// 名前の昇順、パスの昇順（`cmp_items` の順）で、先頭の `need` 件を選ぶ（順序は不定）。
///
/// 名前だけで境界を決め、境界と同じ名前の項目（同名の項目が多いとき、数万件になる）だけ、小文字のパスを 1 回ずつ作って
/// 比べる。 比較のたびにパスを組み立てると、同名の項目の数 × 比較の回数だけ確保が起きる（全体レビュー S5）。
fn smallest_by_name_then_path(view: &IndexView<'_>, mut items: Vec<u32>, need: usize) -> Vec<u32> {
    let names = view.names();
    items.select_nth_unstable_by(need - 1, |a, b| {
        names.lower_bytes(*a).cmp(names.lower_bytes(*b))
    });
    let Some(&boundary_id) = items.get(need - 1) else {
        return items;
    };
    let boundary = names.lower_bytes(boundary_id);
    let mut chosen: Vec<u32> = Vec::with_capacity(need);
    let mut ties: Vec<u32> = Vec::new();
    for id in items {
        match names.lower_bytes(id).cmp(boundary) {
            Ordering::Less => chosen.push(id),
            Ordering::Equal => ties.push(id),
            Ordering::Greater => {}
        }
    }
    let room = need.saturating_sub(chosen.len());
    ties.sort_by_cached_key(|&id| (view.full_path(id).to_ascii_lowercase(), id));
    ties.truncate(room);
    chosen.extend(ties);
    chosen
}

/// 種類の順の比較（`search/5.5`）。 先にする種類が小さい。 `None` なら等しい。
fn cmp_kind(view: &IndexView<'_>, order: KindOrder, a: u32, b: u32) -> Ordering {
    let rank = |id: u32| match order {
        KindOrder::None => 0u8,
        KindOrder::FoldersFirst => u8::from(!is_folder(view, id)),
        KindOrder::FilesFirst => u8::from(is_folder(view, id)),
    };
    rank(a).cmp(&rank(b))
}

fn is_folder(view: &IndexView<'_>, id: u32) -> bool {
    view.item_flags(id).is_dir()
}

/// 一致した項目から、順位の上位 `limit` 件を選ぶ。 `matches` は、項目の番号の昇順。
///
/// 順は、履歴の値の降順、種類の順（`order`）、名前の昇順、パスの昇順である。 履歴の値が違う項目の間では、種類で並べない。
#[must_use]
pub fn select_top(
    view: &IndexView<'_>,
    matches: &[u32],
    history: &ResolvedHistory,
    limit: usize,
    order: KindOrder,
) -> Vec<u32> {
    // 履歴にある項目のうち、一致したもの: 値の降順、同じ値は種類の順、名前とパスの昇順。
    let mut hist: Vec<(u32, u64)> = history
        .ranks
        .iter()
        .copied()
        .filter(|(id, _)| matches.binary_search(id).is_ok())
        .collect();
    hist.sort_unstable_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| cmp_kind(view, order, a.0, b.0))
            .then_with(|| cmp_items(view, a.0, b.0))
    });
    let any_history_hit = !hist.is_empty();
    hist.truncate(limit);
    let need = limit - hist.len();
    // 履歴だけで上限に達したら、残りを選ばない（全体レビュー SRCH-12）。
    if need == 0 {
        return hist.into_iter().map(|(id, _)| id).collect();
    }

    // 履歴にない項目。 `matches` と履歴の番号は、どちらも昇順のため、2 本のポインタで求める（項目ごとの二分探索をしない）。
    // 一致した項目に、履歴の項目がなければ、そのまま使う。
    let rest: Vec<u32> = if any_history_hit {
        let mut ranked = history.ranks.iter().map(|r| r.0).peekable();
        matches
            .iter()
            .copied()
            .filter(|&id| {
                while ranked.next_if(|&r| r < id).is_some() {}
                ranked.peek() != Some(&id)
            })
            .collect()
    } else {
        matches.to_vec()
    };
    // 種類で並べる場合は、先にする種類から、名前とパスの順で選ぶ。
    let (first, second): (Vec<u32>, Vec<u32>) = match order {
        KindOrder::None => (rest, Vec::new()),
        KindOrder::FoldersFirst => rest.into_iter().partition(|&id| is_folder(view, id)),
        KindOrder::FilesFirst => rest.into_iter().partition(|&id| !is_folder(view, id)),
    };
    let first = top_by_name_then_path(view, first, need);
    let second = top_by_name_then_path(view, second, need - first.len());
    hist.into_iter()
        .map(|(id, _)| id)
        .chain(first)
        .chain(second)
        .collect()
}

/// 名前とパスの順で、先頭の `need` 件を、並べて返す。
fn top_by_name_then_path(view: &IndexView<'_>, mut items: Vec<u32>, need: usize) -> Vec<u32> {
    if items.len() > need {
        items = if need == 0 {
            Vec::new()
        } else {
            smallest_by_name_then_path(view, items, need)
        };
    }
    items.sort_unstable_by(|a, b| cmp_items(view, *a, *b));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::cap::CapCounter;
    use crate::index::config::{IndexConfig, IndexConfigSet, SearchTarget};
    use crate::index::data::{IndexData, split_path};
    use crate::index::set::IndexSet;
    use std::sync::Arc;

    fn set_with(paths: &[&str]) -> IndexSet {
        let set = IndexSet::new(&IndexConfigSet {
            indexes: vec![IndexConfig {
                name: "A".into(),
                search_target: SearchTarget::Name,
                definitions: vec![],
            }],
            default: 0,
        });
        let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
        for p in paths {
            let (dir, name) = split_path(p).unwrap();
            let dir_id = d.ensure_dir(dir, None).unwrap();
            // 名前の末尾が `/` の項目は、フォルダーの印を付ける（`/` は名前から除く）。
            match name.strip_suffix('/') {
                Some(folder) => {
                    let dir_flag = crate::index::flags::ItemFlags::from_bits(
                        crate::index::flags::ItemFlags::DIR,
                    )
                    .unwrap();
                    d.add_item(dir_id, folder, None, dir_flag);
                }
                None => {
                    d.add_plain_item(dir_id, name, None);
                }
            }
        }
        set.install(0, d);
        set
    }

    struct Fixed(Vec<(String, u64)>, u64);

    impl HistoryRanks for Fixed {
        fn generation(&self) -> u64 {
            self.1
        }

        fn entries(&self) -> Vec<(String, u64)> {
            self.0.clone()
        }
    }

    fn all(set: &IndexSet) -> Vec<u32> {
        let g = set.read(0).unwrap();
        (0..g.view().names().len() as u32).collect()
    }

    fn paths(set: &IndexSet, ids: &[u32]) -> Vec<String> {
        let g = set.read(0).unwrap();
        ids.iter().map(|&i| g.view().full_path(i)).collect()
    }

    #[test]
    fn search_5_5_order_is_name_then_path_ascending_ignoring_ascii_case() {
        let s = set_with(&[
            "C:\\z\\Beta.txt",
            "C:\\a\\alpha.txt",
            "C:\\b\\ALPHA.TXT",
            "C:\\a\\beta.txt",
            "C:\\a\\Éclair",
            "C:\\a\\zz",
        ]);
        let g = s.read(0).unwrap();
        let top = select_top(
            &g.view(),
            &all(&s),
            &ResolvedHistory::empty(),
            100,
            KindOrder::None,
        );
        assert_eq!(
            paths(&s, &top),
            vec![
                "C:\\a\\alpha.txt",
                "C:\\b\\ALPHA.TXT",
                "C:\\a\\beta.txt",
                "C:\\z\\Beta.txt",
                "C:\\a\\zz",
                "C:\\a\\Éclair"
            ]
        );
    }

    #[test]
    fn search_5_4_cuts_to_the_limit_and_keeps_the_smallest() {
        let names: Vec<String> = (0..3000)
            .rev()
            .map(|i| format!("C:\\d{}\\f{i:04}", i % 7))
            .collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let s = set_with(&refs);
        let g = s.read(0).unwrap();
        let top = select_top(
            &g.view(),
            &all(&s),
            &ResolvedHistory::empty(),
            RESULT_LIMIT,
            KindOrder::None,
        );
        assert_eq!(top.len(), 1000);
        let first = g.view().name_of(top[0]);
        let last = g.view().name_of(*top.last().unwrap());
        assert_eq!((first.as_str(), last.as_str()), ("f0000", "f0999"));
        // 少ない一致は、そのまま。
        assert_eq!(
            select_top(
                &g.view(),
                &[0, 1],
                &ResolvedHistory::empty(),
                RESULT_LIMIT,
                KindOrder::None
            )
            .len(),
            2
        );
        assert!(
            select_top(
                &g.view(),
                &[],
                &ResolvedHistory::empty(),
                RESULT_LIMIT,
                KindOrder::None
            )
            .is_empty()
        );
        assert!(
            select_top(
                &g.view(),
                &all(&s),
                &ResolvedHistory::empty(),
                0,
                KindOrder::None
            )
            .is_empty()
        );
    }

    #[test]
    fn search_5_5_history_items_come_first_by_descending_value_and_do_not_get_pushed_out() {
        let names: Vec<String> = (0..2000).map(|i| format!("C:\\d\\f{i:04}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let s = set_with(&refs);
        let g = s.read(0).unwrap();
        let h = Fixed(
            vec![
                ("c:\\D\\f1999".into(), 50),
                ("C:\\d\\f1500".into(), 90),
                ("C:\\d\\f1000".into(), 50),
                ("C:\\gone\\x".into(), 999),
            ],
            1,
        );
        let resolved = ResolvedHistory::resolve(0, &g.view(), &h, Instant::now());
        assert_eq!(resolved.len(), 3, "インデックスにない履歴は、飛ばす");
        let top = select_top(
            &g.view(),
            &all(&s),
            &resolved,
            RESULT_LIMIT,
            KindOrder::None,
        );
        assert_eq!(top.len(), 1000);
        let p = paths(&s, &top[..5]);
        // 値の降順。 同じ値（50）は、名前の昇順。 その後に、履歴にない項目が、名前の昇順で続く。
        assert_eq!(
            p,
            vec![
                "C:\\d\\f1500",
                "C:\\d\\f1000",
                "C:\\d\\f1999",
                "C:\\d\\f0000",
                "C:\\d\\f0001"
            ]
        );
        assert_eq!(paths(&s, &top[top.len() - 1..]), vec!["C:\\d\\f0996"]);
    }

    /// 一致が上限より 1 件だけ多いとき、名前の小さい順に上限の件数を返す（入力の順は、名前の順と異なる）。
    #[test]
    fn search_5_4_one_match_over_the_limit_keeps_the_smallest_names() {
        let s = set_with(&["C:\\d\\c", "C:\\d\\a", "C:\\d\\b"]);
        let g = s.read(0).unwrap();
        let top = select_top(
            &g.view(),
            &all(&s),
            &ResolvedHistory::empty(),
            2,
            KindOrder::None,
        );
        assert_eq!(paths(&s, &top), vec!["C:\\d\\a", "C:\\d\\b"]);
    }

    #[test]
    fn search_5_5_no_history_provides_no_entries() {
        assert!(NoHistory.entries().is_empty());
        assert!(ResolvedHistory::empty().is_empty());
    }

    /// 履歴の項目が、名前の順でも上位に入るとき、結果に 1 回だけ現れる。
    #[test]
    fn search_5_5_a_history_item_is_listed_once_even_when_its_name_also_ranks_high() {
        let s = set_with(&["C:\\d\\a", "C:\\d\\b", "C:\\d\\c"]);
        let g = s.read(0).unwrap();
        let h = Fixed(vec![("C:\\d\\b".into(), 10)], 1);
        let resolved = ResolvedHistory::resolve(0, &g.view(), &h, Instant::now());
        assert!(!resolved.is_empty());
        assert_eq!(
            paths(
                &s,
                &select_top(&g.view(), &all(&s), &resolved, 10, KindOrder::None)
            ),
            vec!["C:\\d\\b", "C:\\d\\a", "C:\\d\\c"]
        );
    }

    #[test]
    fn search_5_5_only_matching_history_items_are_promoted() {
        let s = set_with(&["C:\\d\\a", "C:\\d\\b", "C:\\d\\c"]);
        let g = s.read(0).unwrap();
        let h = Fixed(vec![("C:\\d\\c".into(), 10)], 1);
        let resolved = ResolvedHistory::resolve(0, &g.view(), &h, Instant::now());
        // `c` は一致しない（候補が `a` と `b` だけ）: 履歴の項目として扱わない。
        let a = g.view().find("C:\\d\\a").unwrap();
        let b = g.view().find("C:\\d\\b").unwrap();
        let mut matches = vec![a, b];
        matches.sort_unstable();
        assert_eq!(
            paths(
                &s,
                &select_top(&g.view(), &matches, &resolved, 10, KindOrder::None)
            ),
            vec!["C:\\d\\a", "C:\\d\\b"]
        );
    }

    /// 全体レビュー SRCH-01: 履歴が `entries()` の最中に変わったとき、解決の結果を、変わる前の世代に結び付ける
    /// （変わった後の世代に結び付けると、古い履歴が、次の更新まで使われ続ける）。
    #[test]
    fn search_5_5_a_history_change_during_resolve_leaves_the_result_stale() {
        use std::sync::atomic::{AtomicU64, Ordering};
        struct ChangesWhileRead(AtomicU64);
        impl HistoryRanks for ChangesWhileRead {
            fn generation(&self) -> u64 {
                self.0.load(Ordering::SeqCst)
            }
            fn entries(&self) -> Vec<(String, u64)> {
                // データを渡した直後に、別のスレッドが、履歴を変えた（世代が進んだ）状況。
                let data = vec![("C:\\d\\b".to_string(), 10)];
                self.0.fetch_add(1, Ordering::SeqCst);
                data
            }
        }
        let s = set_with(&["C:\\d\\a", "C:\\d\\b"]);
        let g = s.read(0).unwrap();
        let now = Instant::now();
        let h = ChangesWhileRead(AtomicU64::new(1));
        let r = ResolvedHistory::resolve(0, &g.view(), &h, now);
        assert!(
            r.is_stale(0, h.generation(), g.view().version(), now),
            "古いデータを、新しい世代として保持しない"
        );
    }

    #[test]
    fn search_5_5_resolved_history_goes_stale_on_generation_version_and_age() {
        let s = set_with(&["C:\\d\\a"]);
        let g = s.read(0).unwrap();
        let now = Instant::now();
        let h = NoHistory;
        let r = ResolvedHistory::resolve(0, &g.view(), &h, now);
        let v = g.view().version();
        assert!(!r.is_stale(0, 0, v, now));
        assert!(r.is_stale(0, 1, v, now), "履歴の世代");
        let mut v2 = v;
        v2.len += 1;
        assert!(r.is_stale(0, 0, v2, now), "インデックスの版");
        assert!(r.is_stale(0, 0, v, now + HISTORY_REFRESH), "1 時間");
        assert!(!r.is_stale(0, 0, v, now + HISTORY_REFRESH - Duration::from_secs(1)));
        assert!(ResolvedHistory::empty().is_stale(0, 0, v, now));
    }

    #[test]
    fn search_5_5_resolved_history_is_not_reused_for_another_index_with_the_same_version() {
        // 作成の直後の 2 インデックスは、版が同じ値になりうる（全体レビュー S3）。
        let s = set_with(&["C:\\d\\a"]);
        let g = s.read(0).unwrap();
        let now = Instant::now();
        let r = ResolvedHistory::resolve(0, &g.view(), &NoHistory, now);
        let v = g.view().version();
        assert!(!r.is_stale(0, 0, v, now));
        assert!(r.is_stale(1, 0, v, now));
    }

    #[test]
    fn search_5_5_the_largest_score_is_kept_when_history_paths_resolve_to_one_item() {
        // 大文字小文字の違うパスは、同じ項目に解決する（全体レビュー S13）。
        let s = set_with(&["C:\\d\\a"]);
        let g = s.read(0).unwrap();
        for entries in [
            vec![("C:\\d\\a".to_string(), 5), ("c:\\D\\A".to_string(), 9)],
            vec![("c:\\D\\A".to_string(), 9), ("C:\\d\\a".to_string(), 5)],
        ] {
            let r = ResolvedHistory::resolve(0, &g.view(), &Fixed(entries, 1), Instant::now());
            assert_eq!(r.ranks, vec![(g.view().find("C:\\d\\a").unwrap(), 9)]);
        }
    }

    /// 同名の項目が多いとき、上位の選択が、全件を並べて切った結果と同じになる（全体レビュー S5）。
    #[test]
    fn search_5_5_top_selection_equals_a_full_sort_when_many_items_share_a_name() {
        let mut paths: Vec<String> = Vec::new();
        for d in 0..40 {
            for name in ["pkg.json", "Pkg.JSON", "a.txt", "b.txt"] {
                paths.push(format!("C:\\d{}\\{}\\{name}", d % 7, d));
            }
        }
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let s = set_with(&refs);
        let g = s.read(0).unwrap();
        let view = g.view();
        let matches = all(&s);
        let mut sorted = matches.clone();
        sorted.sort_unstable_by(|a, b| cmp_items(&view, *a, *b));
        for limit in [1, 2, 39, 40, 41, 80, 100, 159, 160, 500] {
            let top = select_top(
                &view,
                &matches,
                &ResolvedHistory::empty(),
                limit,
                KindOrder::None,
            );
            let want: Vec<u32> = sorted.iter().copied().take(limit).collect();
            assert_eq!(top, want, "limit {limit}");
        }
    }

    #[test]
    fn search_5_5_kind_order_puts_the_chosen_kind_first_after_history() {
        // フォルダー（`/`）: b、d。 ファイル: a、c。
        let s = set_with(&["C:\\r\\a", "C:\\r\\b/", "C:\\r\\c", "C:\\r\\d/"]);
        let g = s.read(0).unwrap();
        let none = ResolvedHistory::empty();
        let names = |order, limit| {
            paths(&s, &select_top(&g.view(), &all(&s), &none, limit, order))
                .into_iter()
                .map(|p| p.trim_start_matches("C:\\r\\").to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(KindOrder::None, 10), ["a", "b", "c", "d"]);
        assert_eq!(names(KindOrder::FoldersFirst, 10), ["b", "d", "a", "c"]);
        assert_eq!(names(KindOrder::FilesFirst, 10), ["a", "c", "b", "d"]);
        // 上位の切り出しでも、種類の順が保たれる（先の種類が足りなければ、後の種類で埋める）。
        assert_eq!(names(KindOrder::FoldersFirst, 1), ["b"]);
        assert_eq!(names(KindOrder::FoldersFirst, 3), ["b", "d", "a"]);
        assert_eq!(names(KindOrder::FilesFirst, 2), ["a", "c"]);
        assert!(names(KindOrder::FoldersFirst, 0).is_empty());
    }

    #[test]
    fn search_5_5_kind_order_does_not_reorder_items_with_different_history_values() {
        let s = set_with(&["C:\\r\\a", "C:\\r\\b/", "C:\\r\\c", "C:\\r\\d/", "C:\\r\\e"]);
        let g = s.read(0).unwrap();
        // ファイル a の値が最も大きい。 同じ値（10）の c（ファイル）と d（フォルダー）は、種類の順で並ぶ。
        let h = Fixed(
            vec![
                ("C:\\r\\a".into(), 90),
                ("C:\\r\\c".into(), 10),
                ("C:\\r\\d".into(), 10),
            ],
            1,
        );
        let resolved = ResolvedHistory::resolve(0, &g.view(), &h, Instant::now());
        let top = select_top(&g.view(), &all(&s), &resolved, 10, KindOrder::FoldersFirst);
        let got: Vec<String> = paths(&s, &top)
            .into_iter()
            .map(|p| p.trim_start_matches("C:\\r\\").to_string())
            .collect();
        assert_eq!(got, ["a", "d", "c", "b", "e"]);
        let top = select_top(&g.view(), &all(&s), &resolved, 10, KindOrder::None);
        assert_eq!(paths(&s, &top[1..3]), ["C:\\r\\c", "C:\\r\\d"]);
    }
}
