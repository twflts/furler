//! 警告の保持（`ui/5.1`、`5.2`、`5.7`）。 最新の警告と総数を持ち、非表示の間の警告を、次の表示で示す。
//! 原因が解消した警告（保存の再開など）は、種類（`id`）を指定して外せる。

use crate::common::diag::{Diag, Severity};
use std::time::Duration;

/// 保持する警告の上限。 超えた分は、古いものから捨てる（総数には含める）。
const MAX_ENTRIES: usize = 256;

/// 保持する警告 1 件と、画面に表示した時間。
#[derive(Clone, Debug)]
struct Entry {
    diag: Diag,
    /// 画面に表示した時間の合計（自動で外す警告だけが使う）。
    shown: Duration,
}

/// 警告の保持。
#[derive(Clone, Debug, Default)]
pub struct NoticeCenter {
    /// 古い順。 最新が末尾。
    entries: Vec<Entry>,
    /// 上限を超えて捨てた件数。
    dropped: usize,
    unseen: bool,
}

impl NoticeCenter {
    /// 空で作る。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 警告を加える。 未表示の印を立てる。 ログ専用の診断（`Diag::log_only`）と、通知（`Severity::Info`。
    /// 原因の解消など、利用者の対応を要しない出来事）は、加えない。
    pub fn push(&mut self, d: Diag) {
        if d.log_only || d.severity == Severity::Info {
            return;
        }
        if self.entries.len() >= MAX_ENTRIES {
            self.entries.remove(0);
            self.dropped += 1;
        }
        self.entries.push(Entry {
            diag: d,
            shown: Duration::ZERO,
        });
        self.unseen = true;
    }

    /// ウィンドウを表示している間に、時間（`dt`）が経った。 自動で外す警告のうち、表示した時間が `limit` に達したものを外す。
    /// `limit` が 0 のときは、外さない。 外したとき真。 表示していない間は、呼ばない（数えない）。
    pub fn tick(&mut self, dt: Duration, limit: Duration) -> bool {
        if limit.is_zero() {
            return false;
        }
        let before = self.entries.len();
        for e in &mut self.entries {
            if e.diag.auto_dismiss {
                e.shown += dt;
            }
        }
        self.entries
            .retain(|e| !(e.diag.auto_dismiss && e.shown >= limit));
        self.forget_dropped_when_empty();
        self.entries.len() != before
    }

    /// 自動で外す警告が、残っているか（時間を数える必要があるか）。
    #[must_use]
    pub fn has_auto_dismiss(&self) -> bool {
        self.entries.iter().any(|e| e.diag.auto_dismiss)
    }

    /// 原因が解消した警告を、種類（`id`）で外す。 外したとき真。 総数と最新の警告は、残りから求める。
    pub fn resolve(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.diag.id != id);
        self.forget_dropped_when_empty();
        self.entries.len() != before
    }

    /// 保持する警告がなくなったら、捨てた件数も 0 に戻す（外した後も、総数が残らないように）。
    fn forget_dropped_when_empty(&mut self) {
        if self.entries.is_empty() {
            self.dropped = 0;
        }
    }

    /// 最新の警告。
    #[must_use]
    pub fn latest(&self) -> Option<&Diag> {
        self.entries.last().map(|e| &e.diag)
    }

    /// 総数。
    #[must_use]
    pub fn count(&self) -> usize {
        self.entries.len() + self.dropped
    }

    /// 未表示の警告があるか。 呼ぶと、印を下ろす（ウィンドウを表示するときに呼ぶ）。
    pub fn take_unseen(&mut self) -> bool {
        std::mem::take(&mut self.unseen)
    }

    /// 表示した。 未表示の印を下ろす。
    pub fn mark_seen(&mut self) {
        self.unseen = false;
    }

    /// 設定の再読み込みの前に、警告を消す（読み直した結果の警告だけを示す）。
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// 状態の行の表示。 最新の警告の定型文と、2 件以上のときの総数。 警告がなければ `None`。
    #[must_use]
    pub fn summary_text(&self) -> Option<String> {
        let d = &self.entries.last()?.diag;
        let head = d.render();
        let count = self.count();
        Some(if count > 1 {
            format!("{head} ({count} warnings)")
        } else {
            head
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::diag::{CommonDiag, Detail};

    fn diag() -> Diag {
        Diag::new(CommonDiag::ConfigSyntax, Detail::Line(3))
    }

    #[test]
    fn ui_5_1_latest_and_count_track_pushes() {
        let mut n = NoticeCenter::new();
        assert!(n.latest().is_none() && n.count() == 0 && n.summary_text().is_none());
        n.push(diag());
        assert_eq!(n.count(), 1);
        let one = n.summary_text().unwrap();
        assert!(!one.contains("warnings"), "{one}");
        n.push(Diag::new(CommonDiag::ConfigNotUtf8, Detail::None));
        assert_eq!(n.count(), 2);
        assert_eq!(n.latest().unwrap().id, "config.not_utf8");
        assert!(n.summary_text().unwrap().ends_with("(2 warnings)"));
    }

    /// ログ専用の診断は、画面の警告に加えない。
    #[test]
    fn watcher_scanner_4_5_log_only_diags_are_not_added_to_the_warnings() {
        use crate::common::diag::SafeText;
        use crate::watch::WatchDiag;
        let mut n = NoticeCenter::new();
        n.push(Diag::new(
            WatchDiag::SkippedFolder,
            Detail::Path(SafeText::from_path("C:\\x")),
        ));
        assert_eq!(n.count(), 0);
        assert!(!n.take_unseen());
        n.push(Diag::new(WatchDiag::AccessDenied, Detail::Count(1)));
        assert_eq!(n.count(), 1, "同じ種類の警告は、加える");
    }

    #[test]
    fn ui_5_2_warnings_pushed_while_hidden_are_unseen_until_the_next_show() {
        let mut n = NoticeCenter::new();
        assert!(!n.take_unseen());
        n.push(diag());
        n.push(diag());
        assert!(n.take_unseen(), "次の表示で、未表示として提示する");
        assert!(!n.take_unseen(), "提示後は、下ろす");
        assert_eq!(n.count(), 2, "総数は保つ");
        n.push(diag());
        n.mark_seen();
        assert!(!n.take_unseen());
    }

    /// 原因が解消した警告だけを外す。 ほかの警告と、総数、最新は、残りから求める。
    #[test]
    fn ui_5_7_a_resolved_warning_is_removed_and_the_rest_is_kept() {
        let mut n = NoticeCenter::new();
        n.push(Diag::new(CommonDiag::StoreWriteFailed, Detail::OsError(5)));
        n.push(diag());
        n.push(Diag::new(CommonDiag::StoreWriteFailed, Detail::OsError(5)));
        assert_eq!(n.count(), 3);
        assert!(n.resolve("store.write_failed"));
        assert_eq!(n.count(), 1);
        assert_eq!(n.latest().unwrap().id, "config.syntax");
        assert!(!n.resolve("store.write_failed"), "外すものがなければ、偽");
        assert!(n.resolve("config.syntax"));
        assert!(n.latest().is_none() && n.summary_text().is_none());
    }

    /// 上限を超えても、総数は保つ。
    #[test]
    fn ui_5_1_the_count_includes_dropped_entries() {
        let mut n = NoticeCenter::new();
        for _ in 0..(MAX_ENTRIES + 10) {
            n.push(diag());
        }
        assert_eq!(n.count(), MAX_ENTRIES + 10);
        assert_eq!(n.entries.len(), MAX_ENTRIES);
    }

    fn dismissible() -> Diag {
        Diag::new(crate::watch::WatchDiag::AccessDenied, Detail::Count(3))
    }

    /// 全件を外したら、捨てた件数も 0 に戻る（外した後も、総数が残らない。 全体レビュー UIR-12）。
    #[test]
    fn ui_5_1_the_dropped_count_is_cleared_when_every_warning_is_resolved() {
        let mut n = NoticeCenter::new();
        for _ in 0..(MAX_ENTRIES + 3) {
            n.push(diag());
        }
        assert!(n.resolve("config.syntax"));
        assert_eq!(n.count(), 0);
        assert!(n.latest().is_none() && n.summary_text().is_none());
    }

    /// 時間で外して空になったときも、同じ。
    #[test]
    fn ui_5_8_the_dropped_count_is_cleared_when_the_last_dismissible_warning_expires() {
        let (sec, limit) = (Duration::from_secs(1), Duration::from_secs(2));
        let mut n = NoticeCenter::new();
        for _ in 0..(MAX_ENTRIES + 3) {
            n.push(dismissible());
        }
        assert!(n.tick(sec, limit) || n.tick(sec, limit));
        assert_eq!(n.count(), 0);
    }

    /// 通知（`Severity::Info`）は、画面の警告に加えない（ログには残る）。
    #[test]
    fn ui_5_1_an_info_diag_is_not_added_to_the_warnings() {
        use crate::watch::WatchDiag;
        let mut n = NoticeCenter::new();
        n.push(Diag::new(WatchDiag::AccessDeniedCleared, Detail::None));
        assert_eq!(n.count(), 0);
        assert!(!n.take_unseen());
    }

    /// 自動で外す警告は、表示した時間が上限に達したときだけ外す。 ほかの警告は、時間では外さない。
    #[test]
    fn ui_5_8_a_dismissible_warning_is_removed_after_it_was_shown_for_the_limit() {
        let (sec, limit) = (Duration::from_secs(1), Duration::from_secs(10));
        let mut n = NoticeCenter::new();
        n.push(diag());
        n.push(dismissible());
        assert!(n.has_auto_dismiss());
        for _ in 0..9 {
            assert!(!n.tick(sec, limit));
        }
        assert_eq!(n.count(), 2);
        assert!(n.tick(sec, limit), "10 秒目で外す");
        assert_eq!(n.count(), 1);
        assert_eq!(n.latest().unwrap().id, "config.syntax");
        assert!(!n.has_auto_dismiss());
        assert!(!n.tick(Duration::from_secs(100), limit), "ほかの警告は残る");
    }

    /// 上限が 0 のとき、自動では外さない。 新しい警告は、0 秒から数える。
    #[test]
    fn ui_5_8_a_zero_limit_disables_dismissal_and_each_warning_counts_from_its_own_start() {
        let mut n = NoticeCenter::new();
        n.push(dismissible());
        assert!(!n.tick(Duration::from_secs(1000), Duration::ZERO));
        assert_eq!(n.count(), 1);
        let (sec, limit) = (Duration::from_secs(1), Duration::from_secs(10));
        let mut n = NoticeCenter::new();
        n.push(dismissible());
        for _ in 0..6 {
            n.tick(sec, limit);
        }
        n.push(dismissible());
        for _ in 0..4 {
            n.tick(sec, limit);
        }
        assert_eq!(n.count(), 1, "先の警告は 10 秒で外れ、後の警告は 4 秒");
    }

    #[test]
    fn ui_5_1_clear_resets_everything_before_a_reload() {
        let mut n = NoticeCenter::new();
        n.push(diag());
        n.clear();
        assert!(n.latest().is_none() && n.count() == 0 && !n.take_unseen());
    }
}
