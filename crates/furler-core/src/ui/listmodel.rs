//! 候補の一覧の状態（`ui/3.5`、`3.7`、`3.8`）。 現在の候補、先頭の行、移動、スクロール。

use crate::keys::controller::MoveKind;
use crate::search::engine::ResultSet;
use std::ops::Range;

/// 一致の件数の表示用の情報。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CountSummary {
    /// 一致の総数。
    pub total: u64,
    /// 表示対象の件数（上位の件数）。
    pub shown: usize,
    /// 総数が、表示対象の件数を超えている（上位だけを表示している）。
    pub limited: bool,
}

impl CountSummary {
    /// 状態の表示の文字列。 上位の件数に収まるときは総数、超えるときは `1234 (top 1000)`。
    #[must_use]
    pub fn text(&self) -> String {
        if self.limited {
            format!("{} (top {})", self.total, self.shown)
        } else {
            self.total.to_string()
        }
    }
}

/// 候補の一覧の状態。
#[derive(Clone, Debug)]
pub struct ListModel {
    ids: Vec<u32>,
    current: usize,
    top: usize,
    rows: usize,
    seq: u64,
    total: u64,
    has_result: bool,
}

impl ListModel {
    /// 空の状態で作る。 `rows` は表示する行数（1 以上）。
    #[must_use]
    pub fn new(rows: usize) -> Self {
        Self {
            ids: Vec::new(),
            current: 0,
            top: 0,
            rows: rows.max(1),
            seq: 0,
            total: 0,
            has_result: false,
        }
    }

    /// 検索の結果によらない、件数だけの一覧を作る（方法の一覧。 `actions/6.17`）。 行の番号は 0 から。 `current` が範囲外なら、末尾にする。
    /// 移動とスクロールは、検索の結果の一覧と同じ実装を使う。
    #[must_use]
    pub fn with_count(rows: usize, count: usize, current: usize) -> Self {
        let mut m = Self::new(rows);
        m.ids = (0..u32::try_from(count).unwrap_or(u32::MAX)).collect();
        m.total = m.ids.len() as u64;
        m.has_result = true;
        m.current = current.min(m.ids.len().saturating_sub(1));
        m.scroll_to_current();
        m
    }

    /// 表示する行数を変える（設定の再読み込み）。 現在の候補が見える位置に、先頭の行を直す。
    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows.max(1);
        self.scroll_to_current();
    }

    /// 表示する行数。
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// 新しい結果を採用する。 `seq` が、すでに採用したものより古い結果は、捨てて `false` を返す。
    /// 同じ `seq` の結果（インデックスの変更による再実行）は、現在の候補が残っていれば、その位置を保つ。
    /// 新しい `seq` の結果は、現在の位置を先頭にする。
    pub fn set_results(&mut self, rs: &ResultSet) -> bool {
        // 結果を捨てた（`clear`）後も、`seq` は保つため、古い結果は、いつでも捨てる（全体レビュー UIR-11）。
        if rs.seq < self.seq {
            return false;
        }
        let keep = (self.has_result && rs.seq == self.seq)
            .then(|| self.current())
            .flatten();
        self.ids = rs.ids.clone();
        self.total = rs.total;
        self.seq = rs.seq;
        self.has_result = true;
        self.current = keep
            .and_then(|id| self.ids.iter().position(|x| *x == id))
            .unwrap_or(0);
        self.top = if keep.is_some() { self.top } else { 0 };
        self.scroll_to_current();
        true
    }

    /// 結果を捨てて、初期の状態に戻す（ウィンドウを表示するとき）。 `seq` は、古い結果の混入を防ぐため、保つ。
    pub fn clear(&mut self) {
        self.ids.clear();
        self.current = 0;
        self.top = 0;
        self.total = 0;
        self.has_result = false;
    }

    /// 候補の移動。 端で止まる。
    pub fn apply_move(&mut self, kind: MoveKind) {
        if self.ids.is_empty() {
            return;
        }
        let last = self.ids.len() - 1;
        self.current = match kind {
            MoveKind::Up => self.current.saturating_sub(1),
            MoveKind::Down => (self.current + 1).min(last),
            MoveKind::First => 0,
            MoveKind::Last => last,
            MoveKind::PageUp => self.current.saturating_sub(self.rows),
            MoveKind::PageDown => (self.current + self.rows).min(last),
        };
        self.scroll_to_current();
    }

    /// 現在の候補が見える最小の量だけ、先頭の行を動かす。
    fn scroll_to_current(&mut self) {
        if self.current < self.top {
            self.top = self.current;
        } else if self.current >= self.top + self.rows {
            self.top = self.current + 1 - self.rows;
        }
        self.top = self.top.min(self.max_top());
    }

    fn max_top(&self) -> usize {
        self.ids.len().saturating_sub(self.rows)
    }

    /// 表示する行の範囲（結果の添字）。
    #[must_use]
    pub fn visible(&self) -> Range<usize> {
        self.top..(self.top + self.rows).min(self.ids.len())
    }

    /// 表示中の行の位置（0 から）をクリックして、現在の候補にする。 候補の添字を返す。 候補のない行は `None`。
    pub fn click(&mut self, row: usize) -> Option<usize> {
        // 表示している行の外（表示の行数以上）は、候補があっても選ばない。
        if row >= self.rows {
            return None;
        }
        let index = self.top.checked_add(row).filter(|i| *i < self.ids.len())?;
        self.current = index;
        Some(index)
    }

    /// ホイールで、先頭の行を `rows` 行ぶん動かす（正は下へ）。 現在の候補は変えない。
    pub fn scroll_by(&mut self, rows: i32) {
        let moved = i64::try_from(self.top).unwrap_or(0) + i64::from(rows);
        let max = i64::try_from(self.max_top()).unwrap_or(0);
        self.top = usize::try_from(moved.clamp(0, max)).unwrap_or(0);
    }

    /// 先頭の行を直接指定する（スクロールバーの操作。 `list-scrollbar/3.4`）。 0 から最大の先頭の行に収め、
    /// 現在の候補は変えない（`scroll_by` と同じ）。
    pub fn scroll_to(&mut self, top: usize) {
        self.top = top.min(self.max_top());
    }

    /// 一覧の項目の件数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// 一覧が空か。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// 先頭に表示している行の添字。
    #[must_use]
    pub fn top(&self) -> usize {
        self.top
    }

    /// 現在の候補の添字。
    #[must_use]
    pub fn current_index(&self) -> Option<usize> {
        (!self.ids.is_empty()).then_some(self.current)
    }

    /// 現在の候補の項目の番号。 0 件なら `None`。
    #[must_use]
    pub fn current(&self) -> Option<u32> {
        self.ids.get(self.current).copied()
    }

    /// 結果の項目の番号。
    #[must_use]
    pub fn ids(&self) -> &[u32] {
        &self.ids
    }

    /// 採用した結果の `seq`。
    #[must_use]
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// 「No matches」を表示するか（結果を受け取っていて、0 件）。
    #[must_use]
    pub fn shows_no_matches(&self) -> bool {
        self.has_result && self.total == 0
    }

    /// 一致の件数の表示用の情報。
    #[must_use]
    pub fn summary(&self) -> CountSummary {
        CountSummary {
            total: self.total,
            shown: self.ids.len(),
            limited: self.total > self.ids.len() as u64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::data::Version;

    fn rs(seq: u64, n: u32, total: u64) -> ResultSet {
        ResultSet {
            seq,
            index: 0,
            version: Version {
                epoch: 0,
                len: 0,
                dir_gen: 0,
            },
            total,
            ids: (0..n).map(|i| i + 100).collect(),
        }
    }

    fn model(rows: usize, n: u32) -> ListModel {
        let mut m = ListModel::new(rows);
        assert!(m.set_results(&rs(1, n, u64::from(n))));
        m
    }

    /// 方法の一覧（件数だけの一覧）: 現在の行が見える位置から始まり、端で止まり、ページで動く。
    #[test]
    fn actions_6_17_a_count_only_list_moves_scrolls_and_clamps() {
        let mut m = ListModel::with_count(3, 5, 4);
        assert_eq!((m.current_index(), m.visible()), (Some(4), 2..5));
        assert_eq!(m.current(), Some(4));
        m.apply_move(MoveKind::Down);
        assert_eq!(m.current_index(), Some(4), "末尾で止まる");
        m.apply_move(MoveKind::Up);
        assert_eq!((m.current_index(), m.visible()), (Some(3), 2..5));
        m.apply_move(MoveKind::PageUp);
        assert_eq!((m.current_index(), m.visible()), (Some(0), 0..3));
        m.apply_move(MoveKind::Last);
        assert_eq!(m.current_index(), Some(4));
        // 範囲外の現在の行は、末尾にする。 件数 0 の一覧は、空で、移動しても動かない。
        assert_eq!(ListModel::with_count(3, 2, 9).current_index(), Some(1));
        let mut empty = ListModel::with_count(3, 0, 0);
        empty.apply_move(MoveKind::Down);
        assert_eq!(empty.visible(), 0..0);
        assert_eq!(empty.current(), None);
        // 1 行だけ見える設定でも、2 件の一覧を選べる。
        let mut one = ListModel::with_count(1, 2, 0);
        one.apply_move(MoveKind::Down);
        assert_eq!((one.current_index(), one.visible()), (Some(1), 1..2));
    }

    #[test]
    fn ui_3_5_moves_stop_at_both_ends() {
        let mut m = model(5, 12);
        m.apply_move(MoveKind::Up);
        assert_eq!(m.current_index(), Some(0));
        for _ in 0..20 {
            m.apply_move(MoveKind::Down);
        }
        assert_eq!(m.current_index(), Some(11));
        m.apply_move(MoveKind::First);
        assert_eq!(m.current_index(), Some(0));
        m.apply_move(MoveKind::Last);
        assert_eq!((m.current_index(), m.current()), (Some(11), Some(111)));
    }

    #[test]
    fn ui_3_5_scrolling_moves_the_window_by_the_minimum_amount() {
        let mut m = model(5, 12);
        for step in 1..=4 {
            m.apply_move(MoveKind::Down);
            assert_eq!(m.visible(), 0..5, "step {step}: 範囲内は動かない");
        }
        m.apply_move(MoveKind::Down);
        assert_eq!((m.current_index(), m.visible()), (Some(5), 1..6));
        m.apply_move(MoveKind::Down);
        assert_eq!(m.visible(), 2..7);
        m.apply_move(MoveKind::Up);
        assert_eq!(
            m.visible(),
            2..7,
            "見える範囲の中の上への移動は、動かさない"
        );
        for _ in 0..3 {
            m.apply_move(MoveKind::Up);
        }
        assert_eq!((m.current_index(), m.visible()), (Some(2), 2..7));
        m.apply_move(MoveKind::Up);
        assert_eq!(m.visible(), 1..6);
    }

    #[test]
    fn ui_3_5_page_moves_use_the_row_count_and_stop_at_the_ends() {
        let mut m = model(5, 12);
        m.apply_move(MoveKind::PageDown);
        assert_eq!((m.current_index(), m.visible()), (Some(5), 1..6));
        m.apply_move(MoveKind::PageDown);
        m.apply_move(MoveKind::PageDown);
        assert_eq!((m.current_index(), m.visible()), (Some(11), 7..12));
        m.apply_move(MoveKind::PageUp);
        assert_eq!(m.current_index(), Some(6));
        for _ in 0..5 {
            m.apply_move(MoveKind::PageUp);
        }
        assert_eq!((m.current_index(), m.visible()), (Some(0), 0..5));
    }

    #[test]
    fn ui_3_5_fewer_results_than_rows_show_everything_without_scrolling() {
        let mut m = model(10, 3);
        assert_eq!(m.visible(), 0..3);
        m.apply_move(MoveKind::PageDown);
        assert_eq!((m.current_index(), m.visible()), (Some(2), 0..3));
        m.scroll_by(5);
        assert_eq!(m.visible(), 0..3);
    }

    #[test]
    fn ui_3_5_new_results_start_at_the_top_and_stale_ones_are_discarded() {
        let mut m = model(5, 12);
        m.apply_move(MoveKind::Last);
        assert!(m.set_results(&rs(2, 7, 7)));
        assert_eq!(
            (m.current_index(), m.visible(), m.seq()),
            (Some(0), 0..5, 2)
        );
        assert!(!m.set_results(&rs(1, 50, 50)), "古い seq は捨てる");
        assert_eq!(m.ids().len(), 7);
        assert!(m.set_results(&rs(3, 0, 0)));
        assert_eq!(m.current(), None);
    }

    /// 新しい `seq` の結果は、現在の候補が新しい結果に残っていても、先頭から始める。
    #[test]
    fn ui_3_5_a_new_seq_starts_at_the_top_even_if_the_current_item_remains() {
        let mut m = model(5, 12);
        for _ in 0..6 {
            m.apply_move(MoveKind::Down);
        }
        assert_eq!(m.current(), Some(106));
        assert!(m.set_results(&rs(2, 12, 12)));
        assert_eq!((m.current_index(), m.visible()), (Some(0), 0..5));
    }

    #[test]
    fn ui_3_5_a_rerun_with_the_same_seq_keeps_the_current_item() {
        let mut m = model(5, 12);
        m.apply_move(MoveKind::PageDown);
        m.apply_move(MoveKind::Down);
        let (cur, top) = (m.current(), m.visible().start);
        assert!(m.set_results(&rs(1, 12, 12)));
        assert_eq!((m.current(), m.visible().start), (cur, top));
        // 現在の候補が消えた場合は、先頭に戻る。
        let mut shorter = rs(1, 4, 4);
        shorter.ids = vec![100, 101, 102, 103];
        assert!(m.set_results(&shorter));
        assert_eq!((m.current_index(), m.visible()), (Some(0), 0..4));
    }

    #[test]
    fn ui_3_7_zero_results_show_no_matches_only_after_a_result_arrived() {
        let mut m = ListModel::new(5);
        assert!(!m.shows_no_matches(), "結果の受け取り前は、表示しない");
        assert!(m.set_results(&rs(1, 0, 0)));
        assert!(m.shows_no_matches());
        assert_eq!(
            (m.current(), m.current_index(), m.visible()),
            (None, None, 0..0)
        );
        m.apply_move(MoveKind::Down);
        m.apply_move(MoveKind::Last);
        assert_eq!(m.current(), None);
        assert_eq!(m.click(0), None);
        m.clear();
        assert!(!m.shows_no_matches());
    }

    #[test]
    fn ui_3_8_count_summary_text_for_below_exactly_and_above_the_limit() {
        let one = |total: u64, ids: u32| {
            let mut m = ListModel::new(10);
            m.set_results(&rs(1, ids, total));
            m.summary()
        };
        assert_eq!(one(0, 0).text(), "0");
        assert_eq!(one(999, 999).text(), "999");
        let exact = one(1_000, 1_000);
        assert!(!exact.limited);
        assert_eq!(exact.text(), "1000");
        let over = one(1_001, 1_000);
        assert!(over.limited);
        assert_eq!(over.text(), "1001 (top 1000)");
        assert_eq!(one(1_234_567, 1_000).text(), "1234567 (top 1000)");
    }

    #[test]
    fn ui_3_11_click_selects_a_visible_row_and_ignores_empty_rows() {
        let mut m = model(5, 12);
        for _ in 0..7 {
            m.apply_move(MoveKind::Down);
        }
        assert_eq!(m.visible(), 3..8);
        assert_eq!(m.click(1), Some(4));
        assert_eq!(m.current_index(), Some(4));
        assert_eq!(m.click(9), None);
        assert_eq!(m.current_index(), Some(4));
        let mut s = model(5, 3);
        assert_eq!(s.click(3), None);
        assert_eq!(s.click(2), Some(2));
    }

    #[test]
    fn ui_3_5_wheel_scroll_moves_the_window_without_changing_the_current_item() {
        let mut m = model(5, 12);
        m.scroll_by(3);
        assert_eq!((m.visible(), m.current_index()), (3..8, Some(0)));
        // 現在の候補が表示の範囲の外にある。 呼び出し側は、その 1 件を結果から引く必要がある（レビューの U1）。
        assert!(!m.visible().contains(&0));
        m.scroll_by(100);
        assert_eq!(m.visible(), 7..12);
        m.scroll_by(-100);
        assert_eq!(m.visible(), 0..5);
        m.scroll_by(i32::MIN);
        m.scroll_by(i32::MAX);
        assert_eq!(m.visible(), 7..12);
    }

    #[test]
    fn ui_3_4_changing_the_row_count_keeps_the_current_item_visible() {
        let mut m = model(10, 30);
        for _ in 0..9 {
            m.apply_move(MoveKind::Down);
        }
        m.set_rows(3);
        assert_eq!(m.rows(), 3);
        assert_eq!((m.current_index(), m.visible()), (Some(9), 7..10));
        m.set_rows(0);
        assert_eq!(m.rows(), 1);
        assert_eq!(m.visible(), 9..10);
        m.set_rows(30);
        assert_eq!(m.visible(), 0..30);
    }

    /// 全体レビュー UIR-11: 結果を捨てた後も、古い `seq` の結果は採用しない。 表示している行の外は、クリックしても選ばない。
    #[test]
    fn ui_16_4_clear_keeps_the_stale_guard_and_click_stays_within_the_visible_rows() {
        let rs = |seq, n: u32| self::rs(seq, n, u64::from(n));
        let mut m = ListModel::new(3);
        assert!(m.set_results(&rs(5, 10)));
        m.clear();
        assert!(!m.set_results(&rs(3, 10)), "クリアの後の古い結果");
        assert!(m.ids().is_empty());
        assert!(m.set_results(&rs(5, 10)), "同じ seq は採用する");
        assert!(m.set_results(&rs(6, 10)));
        // 表示の行数 3 の外は、候補（10 件）があっても、選ばない。
        assert_eq!(m.click(2), Some(2));
        assert_eq!(m.click(3), None);
        assert_eq!(m.click(9), None);
    }

    /// list-scrollbar/2.7、3.4: `scroll_to` は、先頭の行を直接指定し、0 から最大に収める。 現在の候補は変えない。
    #[test]
    fn list_scrollbar_3_4_scroll_to_clamps_and_keeps_the_current_item() {
        let mut m = model(10, 25);
        assert_eq!((m.len(), m.top(), m.current_index()), (25, 0, Some(0)));
        m.scroll_to(7);
        assert_eq!(m.top(), 7);
        assert_eq!(m.current_index(), Some(0), "現在の候補は変わらない");
        m.scroll_to(15);
        assert_eq!(m.top(), 15, "最大（件数 - 行数）");
        m.scroll_to(16);
        assert_eq!(m.top(), 15, "最大を超えると、最大にする");
        m.scroll_to(usize::MAX);
        assert_eq!(m.top(), 15);
        m.scroll_to(0);
        assert_eq!(m.top(), 0);
        assert_eq!(m.visible(), 0..10);
        // 件数が行数以下: 動かない。 空: 動かない。
        let mut few = model(10, 4);
        few.scroll_to(3);
        assert_eq!(few.top(), 0);
        let mut empty = ListModel::new(10);
        empty.scroll_to(5);
        assert_eq!((empty.top(), empty.len(), empty.is_empty()), (0, 0, true));
        assert!(!m.is_empty());
    }
}
