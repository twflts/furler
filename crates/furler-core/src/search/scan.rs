//! インデックスの走査（`search/4.1`〜`4.3`、`5.3`、`5.6`）。
//!
//! 結果は、一致した項目の番号の列（昇順）である。 総数は、その長さ。 並べ替えと上位の選択は、`rank` が行う。
//! 名前の対象の部分一致は、小文字化した名前の領域の全体を `memmem` で走査する。 それ以外は、項目ごとに照合する。
//! 孤立したサロゲートを含む名前は、置換した名前で照合する（領域が、置換した名前を持つため）。
//! 種類の絞り込み（`search/6.1`）は、照合の前に、項目の印（1 バイト）を検査して、対象外の項目の照合を省く。

use super::matcher::Matcher;
use super::mode::KindFilter;
use crate::index::config::SearchTarget;
use crate::index::set::IndexView;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

/// 中断を確認する項目の間隔。
const CANCEL_CHECK_INTERVAL: usize = 4_096;
/// 並列に走査する項目数の下限。
const PARALLEL_MIN_ITEMS: usize = 100_000;
/// 並列のスレッド数の上限。
const PARALLEL_MAX_THREADS: usize = 4;

/// 項目ごとの照合に使う、走査の間だけ持つ作業領域。
struct ItemEval<'a> {
    view: IndexView<'a>,
    matcher: Matcher,
    target: SearchTarget,
    /// 部分一致で、パスを含む対象のとき: 語ごと（`\` を含まない語だけ）の、ディレクトリのパスに含まれるか。
    dir_hits: Vec<Option<Vec<bool>>>,
    /// 項目ごとに組み立てる、小文字のパスの作業領域。 項目ごとに確保しない（全体レビュー SRCH-14）。
    path_buf: RefCell<String>,
}

impl<'a> ItemEval<'a> {
    fn new(view: IndexView<'a>, matcher: Matcher, target: SearchTarget) -> Self {
        let mut dir_hits = Vec::new();
        if target == SearchTarget::Path
            && let (Some(needles), Some(finders), Some(paths)) = (
                matcher.substring_needles(),
                matcher.substring_finders(),
                view.dir_paths(),
            )
        {
            for (needle, finder) in needles.iter().zip(finders) {
                if needle.contains(&b'\\') {
                    dir_hits.push(None);
                } else {
                    let n_dirs = paths.len() as u32;
                    dir_hits.push(Some(
                        (0..n_dirs)
                            .map(|d| finder.find(paths.lower_bytes(d)).is_some())
                            .collect(),
                    ));
                }
            }
        }
        Self {
            view,
            matcher,
            target,
            dir_hits,
            path_buf: RefCell::new(String::new()),
        }
    }

    /// 項目（生存しているもの）が一致するか。
    fn matches(&self, id: u32) -> bool {
        let names = self.view.names();
        let name = names.lower_str(id);
        match self.target {
            SearchTarget::Name => self.matcher.matches_text(name),
            SearchTarget::Path => {
                let dir = self.view.item_dir().get(id as usize).copied().unwrap_or(0);
                if !self.dir_hits.is_empty()
                    && let Some(finders) = self.matcher.substring_finders()
                {
                    // 区切りを含む語は、項目ごとに 1 回だけパスを組み立てる（全体レビュー S7）。
                    let mut full = self.path_buf.borrow_mut();
                    let mut built = false;
                    return finders
                        .iter()
                        .zip(&self.dir_hits)
                        .all(|(f, hit)| match hit {
                            Some(per_dir)
                                if per_dir.get(dir as usize).copied().unwrap_or(false) =>
                            {
                                true
                            }
                            Some(_) => f.find(name.as_bytes()).is_some(),
                            None => {
                                if !built {
                                    self.fill_full_lower(&mut full, dir, name);
                                    built = true;
                                }
                                f.find(full.as_bytes()).is_some()
                            }
                        });
                }
                let mut full = self.path_buf.borrow_mut();
                self.fill_full_lower(&mut full, dir, name);
                self.matcher.matches_text(&full)
            }
        }
    }

    /// 項目の小文字のパス（ディレクトリのパス、区切り、名前）を、`buf` に組み立てる。
    fn fill_full_lower(&self, buf: &mut String, dir: u32, name: &str) {
        buf.clear();
        match self.view.dir_paths() {
            Some(paths) => {
                // 根（`c:\`）の直下は、区切りを足さない（`item_full_path` と同じ規則。 全体レビュー S2）。
                let d = paths.lower_str(dir);
                buf.push_str(d);
                if !d.ends_with('\\') {
                    buf.push('\\');
                }
                buf.push_str(name);
            }
            None => buf.push_str(name),
        }
    }
}

/// 種類の絞り込みの検査。 すべての種類なら、印を読まない。
#[derive(Clone, Copy)]
struct KindCheck<'a> {
    kind: KindFilter,
    flags: &'a [u8],
}

impl<'a> KindCheck<'a> {
    fn new(view: &IndexView<'a>, kind: KindFilter) -> Self {
        Self {
            kind,
            flags: view.item_flag_bytes(),
        }
    }

    fn accepts(self, id: usize) -> bool {
        self.kind == KindFilter::All || self.kind.accepts(self.flags.get(id).copied().unwrap_or(0))
    }
}

fn thread_count(items: usize) -> usize {
    if items < PARALLEL_MIN_ITEMS {
        return 1;
    }
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, PARALLEL_MAX_THREADS)
}

/// 項目の範囲を、項目ごとの照合で走査する。 中断されたら `None`。
fn scan_range(
    eval: &ItemEval<'_>,
    range: std::ops::Range<u32>,
    kind: KindCheck<'_>,
    cancel: &AtomicBool,
) -> Option<Vec<u32>> {
    let alive = eval.view.alive();
    let mut out = Vec::new();
    for (n, id) in range.enumerate() {
        if n.is_multiple_of(CANCEL_CHECK_INTERVAL) && cancel.load(Ordering::Relaxed) {
            return None;
        }
        if alive.get(id as usize) && kind.accepts(id as usize) && eval.matches(id) {
            out.push(id);
        }
    }
    Some(out)
}

/// 名前の領域の全体を、部分一致で走査する（名前の対象）。 最も長い語を主にして、項目の境界をまたぐ一致を除く。
fn scan_arena(
    view: &IndexView<'_>,
    m: &Matcher,
    kind: KindCheck<'_>,
    cancel: &AtomicBool,
) -> Option<Vec<u32>> {
    let (Some(needles), Some(finders)) = (m.substring_needles(), m.substring_finders()) else {
        return Some(Vec::new());
    };
    let main = needles
        .iter()
        .enumerate()
        .max_by_key(|(_, n)| n.len())
        .map_or(0, |(i, _)| i);
    let (Some(main_finder), Some(main_len)) = (finders.get(main), needles.get(main).map(Vec::len))
    else {
        return Some(Vec::new());
    };
    let names = view.names();
    let lower = names.lower_all();
    let starts = names.starts();
    let alive = view.alive();
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut hits = 0usize;
    let mut idx = 0usize;
    while let Some(rel) = lower.get(pos..).and_then(|rest| main_finder.find(rest)) {
        if hits.is_multiple_of(CANCEL_CHECK_INTERVAL) && cancel.load(Ordering::Relaxed) {
            return None;
        }
        hits += 1;
        let hit = pos + rel;
        // `hit` を含む項目: 開始位置が `hit` 以下の、最後の項目。 一致の位置は増えるため、前回の項目から前へ進める
        // （一致ごとの二分探索をやめる。 全体で項目の数を超えない。 全体レビュー S10）。
        while starts.get(idx + 1).is_some_and(|&s| (s as usize) <= hit) {
            idx += 1;
        }
        let item_start = starts.get(idx).map_or(0, |&s| s as usize);
        let item_end = starts.get(idx + 1).map_or(lower.len(), |&s| s as usize);
        if hit + main_len > item_end {
            // 項目の境界をまたぐ一致: その項目の一致としない。 同じ項目の中の後の位置は、終わりがさらに後ろになり、
            // 同じく境界をまたぐため、次の項目から探す。
            pos = item_end.max(hit + 1);
            continue;
        }
        // 種類が対象外の項目は、ほかの語の照合を省く。
        if !kind.accepts(idx) {
            pos = item_end.max(hit + 1);
            continue;
        }
        let slice = lower.get(item_start..item_end).unwrap_or(&[]);
        let others_found = finders
            .iter()
            .enumerate()
            .all(|(i, f)| i == main || f.find(slice).is_some());
        if others_found && alive.get(idx) {
            out.push(idx as u32);
        }
        pos = item_end.max(hit + 1);
    }
    Some(out)
}

/// 全項目を走査する。 一致した項目の番号（昇順）を返す。 中断されたら `None`。
pub fn scan_all(
    view: &IndexView<'_>,
    m: &Matcher,
    target: SearchTarget,
    kind: KindFilter,
    cancel: &AtomicBool,
) -> Option<Vec<u32>> {
    let len = view.names().len() as u32;
    let kind = KindCheck::new(view, kind);
    if m.is_empty() {
        let alive = view.alive();
        return Some(
            (0..len)
                .filter(|&i| alive.get(i as usize) && kind.accepts(i as usize))
                .collect(),
        );
    }
    let arena_ok = target == SearchTarget::Name && m.substring_needles().is_some();
    if arena_ok {
        return scan_arena(view, m, kind, cancel);
    }
    let threads = thread_count(len as usize);
    if threads <= 1 {
        let eval = ItemEval::new(*view, m.thread_local_clone(), target);
        return scan_range(&eval, 0..len, kind, cancel);
    }
    let chunk = len.div_ceil(threads as u32).max(1);
    let results: Vec<Option<Vec<u32>>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads as u32)
            .map(|t| {
                let (start, end) = (t * chunk, ((t + 1) * chunk).min(len));
                let matcher = m.thread_local_clone();
                let v = *view;
                s.spawn(move || {
                    let eval = ItemEval::new(v, matcher, target);
                    scan_range(&eval, start.min(end)..end, kind, cancel)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or(None))
            .collect()
    });
    let mut out = Vec::new();
    for r in results {
        out.extend(r?);
    }
    Some(out)
}

/// 候補の項目だけを照合する（絞り込み）。 生存しない項目は除く。 中断されたら `None`。
pub fn scan_candidates<I>(
    view: &IndexView<'_>,
    m: &Matcher,
    target: SearchTarget,
    kind: KindFilter,
    cancel: &AtomicBool,
    candidates: I,
) -> Option<Vec<u32>>
where
    I: IntoIterator<Item = u32>,
{
    let eval = ItemEval::new(*view, m.thread_local_clone(), target);
    let kind = KindCheck::new(view, kind);
    let alive = view.alive();
    let mut out = Vec::new();
    for (n, id) in candidates.into_iter().enumerate() {
        if n.is_multiple_of(CANCEL_CHECK_INTERVAL) && cancel.load(Ordering::Relaxed) {
            return None;
        }
        if alive.get(id as usize) && kind.accepts(id as usize) && (m.is_empty() || eval.matches(id))
        {
            out.push(id);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::cap::CapCounter;
    use crate::index::config::{IndexConfig, IndexConfigSet};
    use crate::index::data::{AddResult, IndexData, split_path};
    use crate::index::set::IndexSet;
    use crate::search::config::{KindOrder, SearchConfig};
    use crate::search::mode::Mode;
    use crate::search::query::parse_query;
    use std::sync::Arc;

    fn set_with(paths: &[&str], target: SearchTarget) -> IndexSet {
        let plain: Vec<(&str, u8)> = paths.iter().map(|p| (*p, 0)).collect();
        set_with_flags(&plain, target)
    }

    /// 項目ごとに、種類と属性の印を付けて作る。
    fn set_with_flags(paths: &[(&str, u8)], target: SearchTarget) -> IndexSet {
        use crate::index::flags::ItemFlags;
        let set = IndexSet::new(&IndexConfigSet {
            indexes: vec![IndexConfig {
                name: "A".into(),
                search_target: target,
                definitions: vec![],
            }],
            default: 0,
        });
        let mut d = IndexData::new(
            Arc::new(CapCounter::new(u64::MAX)),
            target == SearchTarget::Path,
        );
        for (p, bits) in paths {
            let (dir, name) = split_path(p).unwrap();
            let dir_id = d.ensure_dir(dir, None).unwrap();
            // 乱数で同じパスが重なっても、1 件になる（重複は、登録しない）。
            let _ = d.add_item(dir_id, name, None, ItemFlags::from_bits(*bits).unwrap());
        }
        set.install(0, d);
        set
    }

    fn q(raw: &str, mode: Mode, cfg: &SearchConfig) -> Matcher {
        Matcher::build(&parse_query(raw, mode, cfg).unwrap()).unwrap()
    }

    fn names(set: &IndexSet, ids: &[u32]) -> Vec<String> {
        let g = set.read(0).unwrap();
        ids.iter().map(|&i| g.view().name_of(i)).collect()
    }

    fn run(set: &IndexSet, raw: &str, mode: Mode, target: SearchTarget) -> Vec<String> {
        let g = set.read(0).unwrap();
        let ids = scan_all(
            &g.view(),
            &q(raw, mode, &SearchConfig::default()),
            target,
            KindFilter::All,
            &AtomicBool::new(false),
        )
        .unwrap();
        drop(g);
        names(set, &ids)
    }

    const NAME: SearchTarget = SearchTarget::Name;

    #[test]
    fn search_1_5_ascii_case_is_ignored_for_names_and_terms() {
        let s = set_with(&["C:\\d\\ReadMe.TXT", "C:\\d\\other.md"], NAME);
        assert_eq!(run(&s, "README", Mode::Substring, NAME), vec!["ReadMe.TXT"]);
        assert_eq!(
            run(&s, "txt readme", Mode::Substring, NAME),
            vec!["ReadMe.TXT"]
        );
        assert_eq!(run(&s, ".md", Mode::Substring, NAME), vec!["other.md"]);
    }

    #[test]
    fn search_1_6_width_kana_and_non_ascii_case_are_distinct() {
        let s = set_with(
            &[
                "C:\\d\\ａｂｃ.txt",
                "C:\\d\\abc.txt",
                "C:\\d\\あいう",
                "C:\\d\\アイウ",
                "C:\\d\\École",
            ],
            NAME,
        );
        assert_eq!(run(&s, "abc", Mode::Substring, NAME), vec!["abc.txt"]);
        assert_eq!(run(&s, "ａｂｃ", Mode::Substring, NAME), vec!["ａｂｃ.txt"]);
        assert_eq!(run(&s, "あ", Mode::Substring, NAME), vec!["あいう"]);
        assert!(run(&s, "école", Mode::Substring, NAME).is_empty());
        assert_eq!(run(&s, "École", Mode::Substring, NAME), vec!["École"]);
    }

    #[test]
    fn search_5_6_hits_never_cross_item_boundaries() {
        // 領域は、項目を NUL なしで連結する: `ab` + `cd` の連結 `abcd` に、語 `bc` は一致しない。
        let s = set_with(&["C:\\d\\ab", "C:\\d\\cd"], NAME);
        assert!(run(&s, "bc", Mode::Substring, NAME).is_empty());
        assert_eq!(run(&s, "b", Mode::Substring, NAME), vec!["ab"]);
        assert_eq!(run(&s, "cd ab", Mode::Substring, NAME).len(), 0);
    }

    #[test]
    fn search_1_1_overlapping_hits_and_repeated_terms_count_an_item_once() {
        let s = set_with(&["C:\\d\\aaaa", "C:\\d\\aXa", "C:\\d\\banana"], NAME);
        assert_eq!(run(&s, "aa", Mode::Substring, NAME), vec!["aaaa"]);
        assert_eq!(run(&s, "ana ana", Mode::Substring, NAME), vec!["banana"]);
        assert_eq!(run(&s, "a", Mode::Substring, NAME).len(), 3);
    }

    #[test]
    fn search_2_2_substring_stars_and_question_marks_are_literal() {
        let s = set_with(&["C:\\d\\a*b", "C:\\d\\axb", "C:\\d\\what?"], NAME);
        assert_eq!(run(&s, "a*b", Mode::Substring, NAME), vec!["a*b"]);
        assert_eq!(run(&s, "t?", Mode::Substring, NAME), vec!["what?"]);
    }

    #[test]
    fn search_1_4_no_terms_returns_every_live_item_and_deleted_items_are_skipped() {
        let set = set_with(&["C:\\d\\a", "C:\\d\\b", "C:\\d\\c"], NAME);
        let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
        let dir = d.ensure_dir("C:\\d", None).unwrap();
        let AddResult::Added(_) = d.add_plain_item(dir, "a", None) else {
            panic!()
        };
        let AddResult::Added(b) = d.add_plain_item(dir, "b", None) else {
            panic!()
        };
        d.add_plain_item(dir, "abc", None);
        d.remove_item(b);
        set.install(0, d);
        assert_eq!(run(&set, "", Mode::Substring, NAME), vec!["a", "abc"]);
        assert_eq!(
            run(&set, "b", Mode::Substring, NAME),
            vec!["abc"],
            "削除済みの項目は、領域に残っていても一致しない"
        );
    }

    #[test]
    fn search_2_3_wildcard_and_regex_scan_names_item_by_item() {
        let s = set_with(
            &[
                "C:\\d\\setup.exe",
                "C:\\d\\setup.exe.bak",
                "C:\\d\\Report_12.pdf",
            ],
            NAME,
        );
        assert_eq!(run(&s, "*.exe", Mode::Wildcard, NAME), vec!["setup.exe"]);
        assert_eq!(
            run(&s, "report_??.pdf *12*", Mode::Wildcard, NAME),
            vec!["Report_12.pdf"]
        );
        assert_eq!(
            run(&s, "^report_\\d+\\.pdf$", Mode::Regex, NAME),
            vec!["Report_12.pdf"]
        );
        assert_eq!(run(&s, "exe$", Mode::Regex, NAME), vec!["setup.exe"]);
    }

    #[test]
    fn search_4_3_path_target_combines_directory_path_and_name() {
        let s = set_with(
            &[
                "C:\\Users\\Docs\\a.txt",
                "C:\\Users\\Pics\\docs.txt",
                "C:\\Other\\b.txt",
            ],
            SearchTarget::Path,
        );
        let p = SearchTarget::Path;
        // ディレクトリだけに一致、名前だけに一致、両方。
        assert_eq!(run(&s, "users", Mode::Substring, p).len(), 2);
        assert_eq!(run(&s, "docs", Mode::Substring, p).len(), 2);
        assert_eq!(run(&s, "docs a.txt", Mode::Substring, p), vec!["a.txt"]);
        // `\` を含む語は、組み立てたパスの全体に照合する。
        assert_eq!(run(&s, "docs\\a", Mode::Substring, p), vec!["a.txt"]);
        assert!(run(&s, "users\\a", Mode::Substring, p).is_empty());
        assert_eq!(run(&s, "c:\\other\\b", Mode::Substring, p), vec!["b.txt"]);
        assert_eq!(
            run(&s, "c:\\users\\*\\a.txt", Mode::Wildcard, p),
            vec!["a.txt"]
        );
        assert_eq!(
            run(&s, "^c:\\\\users\\\\pics\\\\", Mode::Regex, p),
            vec!["docs.txt"]
        );
    }

    /// 根の直下の項目は、区切りが 2 つにならず、`\` を含む語、ワイルドカード、正規表現に一致する（全体レビュー S2）。
    #[test]
    fn search_4_3_path_target_matches_items_directly_under_a_root() {
        let s = set_with(&["D:\\a.txt", "D:\\sub\\b.txt"], SearchTarget::Path);
        let p = SearchTarget::Path;
        assert_eq!(run(&s, "d:\\a", Mode::Substring, p), vec!["a.txt"]);
        assert_eq!(run(&s, "d:\\a.txt", Mode::Wildcard, p), vec!["a.txt"]);
        assert_eq!(run(&s, "^d:\\\\a", Mode::Regex, p), vec!["a.txt"]);
        assert_eq!(run(&s, "d:\\sub\\b", Mode::Substring, p), vec!["b.txt"]);
    }

    /// パスの領域を持たないデータを、パスの対象で走査するときは、名前で照合する（どの語も一致とはしない）。
    #[test]
    fn search_4_3_path_target_without_directory_paths_matches_by_name() {
        let s = set_with(&["C:\\d\\abc"], NAME);
        let p = SearchTarget::Path;
        assert!(run(&s, "zzz", Mode::Substring, p).is_empty());
        assert_eq!(run(&s, "ab", Mode::Substring, p), vec!["abc"]);
    }

    /// 少ない項目は 1 本のスレッドで走査し、多い項目は、最大 4 本に分ける（少ない項目で、スレッドの生成の費用を払わない）。
    #[test]
    fn search_4_3_small_indexes_use_one_thread_and_large_ones_up_to_four() {
        assert_eq!(thread_count(0), 1);
        assert_eq!(thread_count(PARALLEL_MIN_ITEMS - 1), 1);
        let big = thread_count(PARALLEL_MIN_ITEMS);
        assert!((1..=PARALLEL_MAX_THREADS).contains(&big), "{big}");
        // 並列の可否は、実行する計算機の CPU の数による。 2 つ以上なら、分ける。
        if std::thread::available_parallelism().map_or(1, usize::from) >= 2 {
            assert!(big >= 2, "{big}");
        }
    }

    #[test]
    fn search_5_6_lone_surrogate_names_are_searched_by_the_replacement_name() {
        let set = set_with(&["C:\\d\\plain"], NAME);
        let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
        let dir = d.ensure_dir("C:\\d", None).unwrap();
        d.add_plain_item(dir, "a\u{FFFD}b", Some(&[0x61, 0xD800, 0x62]));
        d.add_plain_item(dir, "plain", None);
        set.install(0, d);
        assert_eq!(
            run(&set, "a\u{FFFD}b", Mode::Substring, NAME),
            vec!["a\u{FFFD}b"]
        );
        assert_eq!(run(&set, "a?b", Mode::Wildcard, NAME), vec!["a\u{FFFD}b"]);
        assert_eq!(run(&set, "plain", Mode::Substring, NAME), vec!["plain"]);
    }

    #[test]
    fn search_4_1_cancel_stops_the_scan_and_returns_nothing() {
        let set = set_with(&["C:\\d\\a", "C:\\d\\b"], NAME);
        let g = set.read(0).unwrap();
        let cancel = AtomicBool::new(true);
        for (raw, mode) in [("a", Mode::Substring), ("a*", Mode::Wildcard)] {
            assert!(
                scan_all(
                    &g.view(),
                    &q(raw, mode, &SearchConfig::default()),
                    NAME,
                    KindFilter::All,
                    &cancel
                )
                .is_none()
            );
        }
        assert!(
            scan_all(
                &g.view(),
                &q("", Mode::Substring, &SearchConfig::default()),
                NAME,
                KindFilter::All,
                &AtomicBool::new(true)
            )
            .is_some()
        );
    }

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

    /// 乱数のデータで、走査の結果が、項目ごとの単純な全件比較と一致する（領域の走査、項目ごとの走査、パスの対象）。
    #[test]
    fn search_5_3_scan_equals_a_naive_full_comparison_on_random_data() {
        let alphabet = ["a", "b", "ab", "A", "B", "あ", "ア", ".", "_", "x"];
        let mut rng = Rng(12345);
        for round in 0..40 {
            let target = if round % 2 == 0 {
                SearchTarget::Name
            } else {
                SearchTarget::Path
            };
            let mut paths: Vec<String> = Vec::new();
            for _ in 0..200 {
                let dir = (0..1 + rng.next(3))
                    .map(|_| alphabet[rng.next(alphabet.len())].repeat(1 + rng.next(2)))
                    .collect::<Vec<_>>()
                    .join("\\");
                let name: String = (0..1 + rng.next(5))
                    .map(|_| alphabet[rng.next(alphabet.len())])
                    .collect();
                paths.push(format!("C:\\{dir}\\{name}"));
            }
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            let set = set_with(&refs, target);
            for _ in 0..25 {
                let terms: Vec<String> = (0..rng.next(3))
                    .map(|_| {
                        (0..1 + rng.next(3))
                            .map(|_| alphabet[rng.next(alphabet.len())])
                            .collect()
                    })
                    .collect();
                let raw = terms.join(" ");
                let g = set.read(0).unwrap();
                let v = g.view();
                let m = q(&raw, Mode::Substring, &SearchConfig::default());
                let got =
                    scan_all(&v, &m, target, KindFilter::All, &AtomicBool::new(false)).unwrap();
                let want: Vec<u32> = (0..v.names().len() as u32)
                    .filter(|&i| v.alive().get(i as usize))
                    .filter(|&i| {
                        let text = if target == SearchTarget::Name {
                            v.name_of(i)
                        } else {
                            v.full_path(i)
                        }
                        .to_ascii_lowercase();
                        terms.iter().all(|t| text.contains(&t.to_ascii_lowercase()))
                    })
                    .collect();
                assert_eq!(got, want, "round {round} query {raw:?}");
                // 候補の走査（絞り込みで使う）も、同じ結果になる。
                let all: Vec<u32> = (0..v.names().len() as u32).collect();
                assert_eq!(
                    scan_candidates(
                        &v,
                        &m,
                        target,
                        KindFilter::All,
                        &AtomicBool::new(false),
                        all
                    )
                    .unwrap(),
                    want
                );
            }
        }
    }

    #[test]
    fn search_4_3_parallel_scan_equals_single_thread_scan() {
        let n = 120_000u32;
        let set = IndexSet::new(&IndexConfigSet {
            indexes: vec![IndexConfig {
                name: "A".into(),
                search_target: SearchTarget::Name,
                definitions: vec![],
            }],
            default: 0,
        });
        let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
        let dir = d.ensure_dir("C:\\bulk", None).unwrap();
        for i in 0..n {
            d.add_plain_item(dir, &format!("file_{i:06}.dat"), None);
        }
        set.install(0, d);
        let g = set.read(0).unwrap();
        let v = g.view();
        let m = q("*7?4*", Mode::Wildcard, &SearchConfig::default());
        let parallel = scan_all(
            &v,
            &m,
            SearchTarget::Name,
            KindFilter::All,
            &AtomicBool::new(false),
        )
        .unwrap();
        let eval = ItemEval::new(v, m.thread_local_clone(), SearchTarget::Name);
        let single = scan_range(
            &eval,
            0..v.names().len() as u32,
            KindCheck::new(&v, KindFilter::All),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(parallel, single);
        assert!(!parallel.is_empty());
        assert!(parallel.windows(2).all(|w| w[0] < w[1]), "昇順");
    }

    /// 実測（`cargo test --release -p furler-core --lib measure_search -- --ignored --nocapture`）。
    /// 50 万項目で、1 文字の検索、前回が空の検索語からの絞り込み、同名の多い検索、空の検索語の時間を測る
    /// （全体レビュー S4、S5、S14）。
    #[test]
    #[ignore = "実測用。 通常の試験に含めない"]
    #[allow(clippy::print_stderr)] // 実測の結果を、標準エラーに出す
    fn measure_search_on_500k_items() {
        use crate::search::rank::{ResolvedHistory, select_top};
        use std::time::Instant;
        let mut paths: Vec<String> = Vec::with_capacity(500_000);
        for dir_n in 0..50_000u32 {
            for i in 0..10u32 {
                let name = if i == 0 && dir_n % 2 == 0 {
                    "package.json".to_string()
                } else {
                    format!("file_{dir_n}_{i}_{}.txt", (dir_n * 7 + i) % 97)
                };
                paths.push(format!(
                    "C:\\r\\a{}\\b{}\\c{dir_n}\\{name}",
                    dir_n % 20,
                    dir_n % 500
                ));
            }
        }
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let set = set_with(&refs, NAME);
        let g = set.read(0).unwrap();
        let view = g.view();
        let cancel = AtomicBool::new(false);
        let cfg = SearchConfig::default();
        let hist = ResolvedHistory::empty();
        for term in ["e", "package.json", "file_1"] {
            let m = q(term, Mode::Substring, &cfg);
            let t = Instant::now();
            let all = scan_all(&view, &m, NAME, KindFilter::All, &cancel).unwrap();
            let t_scan = t.elapsed();
            let t = Instant::now();
            let top = select_top(&view, &all, &hist, 1000, KindOrder::None);
            eprintln!(
                "{term:?}: scan_all {t_scan:?} ({} hits), select_top {:?} ({})",
                all.len(),
                t.elapsed(),
                top.len()
            );
        }
        // S4: 前回が空の検索語のとき、全件を候補にして 1 文字で絞り込む。
        let m = q("e", Mode::Substring, &cfg);
        let len = view.names().len() as u32;
        let t = Instant::now();
        let refined = scan_candidates(&view, &m, NAME, KindFilter::All, &cancel, 0..len).unwrap();
        eprintln!(
            "refine from all ids: {:?} ({} hits)",
            t.elapsed(),
            refined.len()
        );
        // S14: 空の検索語。
        let m = q("", Mode::Substring, &cfg);
        let t = Instant::now();
        let all = scan_all(&view, &m, NAME, KindFilter::All, &cancel).unwrap();
        let top = select_top(&view, &all, &hist, 1000, KindOrder::None);
        eprintln!("empty query: {:?} ({})", t.elapsed(), top.len());
    }

    #[test]
    fn search_6_1_kind_filter_keeps_only_files_or_folders_in_every_scan_path() {
        use crate::index::flags::ItemFlags;
        const DIR: u8 = ItemFlags::DIR;
        // フォルダー、ジャンクション（フォルダーと再解析）、ファイル、ファイルのリンク（再解析）、システムのファイル。
        let items: [(&str, u8); 6] = [
            ("C:\\r\\note dir", DIR),
            ("C:\\r\\note link dir", DIR | ItemFlags::REPARSE),
            ("C:\\r\\note.txt", 0),
            ("C:\\r\\note link.txt", ItemFlags::REPARSE),
            ("C:\\r\\sub\\note.sys", ItemFlags::SYSTEM),
            ("C:\\r\\other", 0),
        ];
        let folder_names = ["note dir", "note link dir"];
        for target in [SearchTarget::Name, SearchTarget::Path] {
            let set = set_with_flags(&items, target);
            let g = set.read(0).unwrap();
            let v = g.view();
            // 名前の部分一致（領域の走査）、ワイルドカードと正規表現（項目ごと）、空の検索語。
            for (raw, mode) in [
                ("note", Mode::Substring),
                ("note li", Mode::Substring),
                // ワイルドカードは全体の一致のため、パスの対象でも一致する形にする。
                ("*note*", Mode::Wildcard),
                ("note", Mode::Regex),
                ("", Mode::Substring),
            ] {
                let m = q(raw, mode, &SearchConfig::default());
                let all =
                    scan_all(&v, &m, target, KindFilter::All, &AtomicBool::new(false)).unwrap();
                assert!(!all.is_empty(), "{raw}");
                for kind in [KindFilter::Files, KindFilter::Folders] {
                    let got = scan_all(&v, &m, target, kind, &AtomicBool::new(false)).unwrap();
                    let want: Vec<u32> = all
                        .iter()
                        .copied()
                        .filter(|&i| {
                            folder_names.contains(&v.name_of(i).as_str())
                                == (kind == KindFilter::Folders)
                        })
                        .collect();
                    assert!(!want.is_empty(), "{raw} {kind:?}");
                    assert_eq!(got, want, "{target:?} {raw} {kind:?}");
                    // 候補の走査（絞り込み）も、種類で絞る。
                    let candidates = scan_candidates(
                        &v,
                        &m,
                        target,
                        kind,
                        &AtomicBool::new(false),
                        0..v.names().len() as u32,
                    )
                    .unwrap();
                    assert_eq!(candidates, want, "{target:?} {raw} {kind:?} candidates");
                }
            }
        }
    }

    #[test]
    fn search_6_1_kind_filter_accepts_by_the_folder_bit_and_cycles() {
        use crate::index::flags::ItemFlags;
        let dir = ItemFlags::DIR;
        for (kind, file, folder) in [
            (KindFilter::All, true, true),
            (KindFilter::Files, true, false),
            (KindFilter::Folders, false, true),
        ] {
            assert_eq!(kind.accepts(0), file, "{kind:?}");
            assert_eq!(
                kind.accepts(ItemFlags::REPARSE | ItemFlags::SYSTEM),
                file,
                "{kind:?}"
            );
            assert_eq!(kind.accepts(dir), folder, "{kind:?}");
            assert_eq!(kind.accepts(dir | ItemFlags::REPARSE), folder, "{kind:?}");
        }
        assert_eq!(KindFilter::default(), KindFilter::All);
        assert_eq!(KindFilter::All.next(), KindFilter::Files);
        assert_eq!(KindFilter::Files.next(), KindFilter::Folders);
        assert_eq!(KindFilter::Folders.next(), KindFilter::All);
    }
}
