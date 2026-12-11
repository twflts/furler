//! 走査で読めなかったフォルダーの数の追跡（`watcher-scanner/4.1`）。
//!
//! 「読めないフォルダーがある」は、走査 1 回の出来事でなく、インデックスの状態である。 そのため、警告は、状態が変わったときだけ出す。
//! - 走査のたびに同じ警告を重ねない（起動の全体の作成と、その検証の差分走査で、2 回出ていた）
//! - すべてのインデックスで読めないフォルダーがなくなったとき、解消を知らせ、画面の警告を外す
//!
//! インデックスごとの、最新の走査の結果を持つ。 インデックス全体の走査（`FullBuild`、`Rebuild`、`DiffScan`）は、その値を置き換える。
//! 範囲の列挙（`Enumerate`）と、中断された走査は、増やすだけで、減らさない（一部の結果のため）。

use super::WatchDiag;
use super::scan::ScanRequest;
use crate::common::diag::{Detail, Diag, SafeText};
use crate::index::event::{ListError, Lister, RawEntry};

/// 1 回の走査で、パスをログに残す、読めなかったフォルダーの数の上限（`watcher-scanner/4.5`）。
/// ログが、数千件の行で埋まらないための上限である。 件数の全体は、警告（`scan.access_denied`）が示す。
pub const SKIPPED_PATH_LOG_MAX: usize = 20;

/// `Lister` を包み、列挙に失敗したディレクトリのパスを、上限まで控える（`watcher-scanner/4.5`）。
///
/// 控えるのは、数える対象と同じ失敗（`AccessDenied`、`Other`）だけである。 走査の間に消えたディレクトリ（`NotFound`）は、
/// アクセスの失敗ではなく、数えないため、控えない。
#[allow(
    missing_debug_implementations,
    reason = "`dyn Lister` への参照を持つ。 表示する値がない"
)]
pub struct RecordingLister<'a> {
    inner: &'a mut dyn Lister,
    paths: Vec<String>,
}

impl<'a> RecordingLister<'a> {
    /// `inner` を包む。
    pub fn new(inner: &'a mut dyn Lister) -> Self {
        Self {
            inner,
            paths: Vec::new(),
        }
    }

    /// 控えたパスを取り出す（失敗した順。 `SKIPPED_PATH_LOG_MAX` 件まで）。
    #[must_use]
    pub fn into_paths(self) -> Vec<String> {
        self.paths
    }
}

impl Lister for RecordingLister<'_> {
    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
        let result = self.inner.list(dir, out);
        let failed = matches!(result, Err(ListError::AccessDenied | ListError::Other(_)));
        if failed && self.paths.len() < SKIPPED_PATH_LOG_MAX {
            self.paths.push(dir.to_string());
        }
        result
    }

    fn begin_walk(&mut self) {
        self.inner.begin_walk();
    }

    fn first_visit(&mut self, dir: &str) -> bool {
        self.inner.first_visit(dir)
    }

    fn should_stop(&self) -> bool {
        self.inner.should_stop()
    }
}

/// 読めなかったフォルダーのパスを、ログ専用の診断にする。
#[must_use]
pub fn skipped_folder_diags(paths: &[String]) -> Vec<Diag> {
    paths
        .iter()
        .map(|p| {
            Diag::new(
                WatchDiag::SkippedFolder,
                Detail::Path(SafeText::from_path(p)),
            )
        })
        .collect()
}

/// 読めなかったフォルダーの数の追跡。
#[derive(Clone, Debug, Default)]
pub struct SkipTracker {
    per_index: Vec<u64>,
    reported: u64,
}

impl SkipTracker {
    /// 空で作る。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 走査 1 回の結果を記録する。 状態が変わったときだけ、診断を返す（解消の通知、新しい警告。 数が変わったときは、両方）。
    pub fn record(&mut self, req: &ScanRequest, skipped: u64, cancelled: bool) -> Vec<Diag> {
        let (index, whole) = match req {
            ScanRequest::FullBuild { index }
            | ScanRequest::Rebuild { index }
            | ScanRequest::DiffScan { index } => (*index, !cancelled),
            ScanRequest::Enumerate { index, .. } => (*index, false),
        };
        if self.per_index.len() <= index {
            self.per_index.resize(index + 1, 0);
        }
        if let Some(slot) = self.per_index.get_mut(index) {
            *slot = if whole { skipped } else { (*slot).max(skipped) };
        }
        let total: u64 = self.per_index.iter().sum();
        if total == self.reported {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.reported > 0 {
            out.push(Diag::new(WatchDiag::AccessDeniedCleared, Detail::None));
        }
        if total > 0 {
            out.push(Diag::new(WatchDiag::AccessDenied, Detail::Count(total)));
        }
        self.reported = total;
        out
    }

    /// `record` と同じ。 警告（`scan.access_denied`）を出すときだけ、続けて、その走査で読めなかったフォルダーのパスの
    /// 診断（ログ専用）を返す。 同じ数の再走査（起動の全体の作成と、検証の差分走査）で、同じパスを重ねて書かないためである。
    pub fn record_with_paths(
        &mut self,
        req: &ScanRequest,
        skipped: u64,
        cancelled: bool,
        paths: &[String],
    ) -> Vec<Diag> {
        let mut out = self.record(req, skipped, cancelled);
        if out.iter().any(|d| d.id == "scan.access_denied") {
            out.extend(skipped_folder_diags(paths));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(index: usize) -> ScanRequest {
        ScanRequest::FullBuild { index }
    }

    fn diff(index: usize) -> ScanRequest {
        ScanRequest::DiffScan { index }
    }

    fn ids(v: &[Diag]) -> Vec<&'static str> {
        v.iter().map(|d| d.id).collect()
    }

    /// 起動の全体の作成と、検証の差分走査が、同じ数を報告しても、警告は 1 回だけ。
    #[test]
    fn watcher_scanner_4_1_the_same_count_is_reported_once() {
        let mut t = SkipTracker::new();
        let first = t.record(&full(0), 12, false);
        assert_eq!(ids(&first), vec!["scan.access_denied"]);
        assert_eq!(first[0].detail, Detail::Count(12));
        assert!(t.record(&diff(0), 12, false).is_empty());
    }

    /// 読めないフォルダーがなくなったら、解消を知らせる。 その後、同じ状態では、何も出さない。
    #[test]
    fn watcher_scanner_4_1_clearing_all_skipped_folders_resolves_the_warning() {
        let mut t = SkipTracker::new();
        t.record(&full(0), 3, false);
        let cleared = t.record(&diff(0), 0, false);
        assert_eq!(ids(&cleared), vec!["scan.access_denied_cleared"]);
        assert_eq!(cleared[0].resolves, Some("scan.access_denied"));
        assert!(t.record(&diff(0), 0, false).is_empty());
    }

    /// 数が変わったら、古い警告の解消と、新しい数の警告を、この順に出す（画面の警告が、置き換わる）。
    #[test]
    fn watcher_scanner_4_1_a_changed_count_replaces_the_warning() {
        let mut t = SkipTracker::new();
        t.record(&full(0), 3, false);
        let changed = t.record(&diff(0), 5, false);
        assert_eq!(
            ids(&changed),
            vec!["scan.access_denied_cleared", "scan.access_denied"]
        );
        assert_eq!(changed[1].detail, Detail::Count(5));
    }

    /// 別のインデックスの読めないフォルダーが残る間は、解消しない。 合計の数で報告する。
    #[test]
    fn watcher_scanner_4_1_the_total_of_all_indexes_decides() {
        let mut t = SkipTracker::new();
        t.record(&full(0), 2, false);
        let both = t.record(&full(1), 3, false);
        assert_eq!(both[1].detail, Detail::Count(5));
        let one = t.record(&diff(0), 0, false);
        assert_eq!(
            ids(&one),
            vec!["scan.access_denied_cleared", "scan.access_denied"]
        );
        assert_eq!(one[1].detail, Detail::Count(3));
        let none = t.record(&diff(1), 0, false);
        assert_eq!(ids(&none), vec!["scan.access_denied_cleared"]);
    }

    /// 範囲の列挙と、中断された走査は、一部の結果のため、減らさない。
    #[test]
    fn watcher_scanner_4_1_partial_results_never_lower_the_count() {
        let mut t = SkipTracker::new();
        t.record(&full(0), 4, false);
        let scope = ScanRequest::Enumerate {
            index: 0,
            scope: "C:\\r".to_string(),
            replace: true,
        };
        assert!(t.record(&scope, 0, false).is_empty(), "列挙は、減らさない");
        assert!(t.record(&diff(0), 0, true).is_empty(), "中断は、減らさない");
        let up = t.record(&scope, 6, false);
        assert_eq!(up[1].detail, Detail::Count(6), "列挙は、増やす");
        assert_eq!(
            ids(&t.record(&diff(0), 0, false)),
            vec!["scan.access_denied_cleared"]
        );
    }

    /// 結果を決めておける `Lister`。 `list` の呼び出しと、委譲の呼び出しを数える。
    struct Scripted {
        results: std::collections::HashMap<&'static str, Result<(), ListError>>,
        begun: u32,
        visited: Vec<String>,
        stop: bool,
    }

    impl Scripted {
        fn new(results: &[(&'static str, Result<(), ListError>)]) -> Self {
            Self {
                results: results.iter().cloned().collect(),
                begun: 0,
                visited: Vec::new(),
                stop: false,
            }
        }
    }

    impl Lister for Scripted {
        fn list(&mut self, dir: &str, _out: &mut Vec<RawEntry>) -> Result<(), ListError> {
            self.results.get(dir).cloned().unwrap_or(Ok(()))
        }

        fn begin_walk(&mut self) {
            self.begun += 1;
        }

        fn first_visit(&mut self, dir: &str) -> bool {
            self.visited.push(dir.to_string());
            false
        }

        fn should_stop(&self) -> bool {
            self.stop
        }
    }

    /// 控えるのは、アクセス拒否とその他のエラーだけ。 成功と消えたディレクトリは、控えない。 結果は、そのまま返す。
    #[test]
    fn watcher_scanner_4_5_the_recording_lister_keeps_only_failed_directories_and_passes_results_through()
     {
        let mut inner = Scripted::new(&[
            ("C:\\denied", Err(ListError::AccessDenied)),
            ("C:\\other", Err(ListError::Other(5))),
            ("C:\\gone", Err(ListError::NotFound)),
        ]);
        let mut rec = RecordingLister::new(&mut inner);
        let mut out = Vec::new();
        assert_eq!(rec.list("C:\\ok", &mut out), Ok(()));
        assert_eq!(
            rec.list("C:\\denied", &mut out),
            Err(ListError::AccessDenied)
        );
        assert_eq!(rec.list("C:\\gone", &mut out), Err(ListError::NotFound));
        assert_eq!(rec.list("C:\\other", &mut out), Err(ListError::Other(5)));
        assert_eq!(rec.into_paths(), vec!["C:\\denied", "C:\\other"]);
    }

    /// どのディレクトリも、アクセス拒否にする `Lister`。
    struct AlwaysDenied;

    impl Lister for AlwaysDenied {
        fn list(&mut self, _dir: &str, _out: &mut Vec<RawEntry>) -> Result<(), ListError> {
            Err(ListError::AccessDenied)
        }
    }

    /// 上限ちょうどまで控え、超えた分は控えない。
    #[test]
    fn watcher_scanner_4_5_the_recording_lister_stops_at_the_limit() {
        let mut inner = AlwaysDenied;
        let mut rec = RecordingLister::new(&mut inner);
        let mut out = Vec::new();
        for i in 0..=SKIPPED_PATH_LOG_MAX {
            let _ = rec.list(&format!("C:\\d{i}"), &mut out);
        }
        let paths = rec.into_paths();
        assert_eq!(paths.len(), SKIPPED_PATH_LOG_MAX);
        assert_eq!(
            paths.last().map(String::as_str),
            Some(format!("C:\\d{}", SKIPPED_PATH_LOG_MAX - 1).as_str())
        );
    }

    /// 走査の開始、リンクの再訪の判定、中断の要求は、包んだ `Lister` に委ねる。
    #[test]
    fn watcher_scanner_4_5_the_recording_lister_delegates_the_other_methods() {
        let mut inner = Scripted::new(&[]);
        inner.stop = true;
        let mut rec = RecordingLister::new(&mut inner);
        rec.begin_walk();
        assert!(!rec.first_visit("C:\\v"), "委譲先の返り値（偽）を返す");
        assert!(rec.should_stop(), "委譲先の返り値（真）を返す");
        drop(rec);
        assert_eq!(inner.begun, 1);
        assert_eq!(inner.visited, vec!["C:\\v"]);
    }

    /// パスの診断は、警告を出すときだけ付く。 ログ専用で、情報で、パスを含む。
    #[test]
    fn watcher_scanner_4_5_path_diags_follow_the_warning_only() {
        let paths = vec!["C:\\r\\l1".to_string(), "C:\\r\\l2".to_string()];
        let mut t = SkipTracker::new();
        let first = t.record_with_paths(&full(0), 2, false, &paths);
        assert_eq!(
            ids(&first),
            vec![
                "scan.access_denied",
                "scan.skipped_folder",
                "scan.skipped_folder"
            ]
        );
        assert!(!first[0].log_only && first[1].log_only && first[2].log_only);
        assert_eq!(first[1].severity, crate::common::diag::Severity::Info);
        assert_eq!(
            first[1].log_text(),
            "INFO scan.skipped_folder A folder could not be read and was skipped. [path: C:\\r\\l1]"
        );
        assert!(
            t.record_with_paths(&diff(0), 2, false, &paths).is_empty(),
            "同じ数の再走査は、重ねて書かない"
        );
        let changed = t.record_with_paths(&diff(0), 1, false, &paths[..1]);
        assert_eq!(
            ids(&changed),
            vec![
                "scan.access_denied_cleared",
                "scan.access_denied",
                "scan.skipped_folder"
            ]
        );
        let cleared = t.record_with_paths(&diff(0), 0, false, &paths);
        assert_eq!(
            ids(&cleared),
            vec!["scan.access_denied_cleared"],
            "解消には、パスを付けない"
        );
    }

    /// パスは、制御文字を除き、上限の文字数までにする。
    #[test]
    fn watcher_scanner_4_5_the_path_diag_text_is_sanitized_and_limited() {
        let long = format!("C:\\{}", "あ".repeat(400));
        let d = skipped_folder_diags(&[format!("C:\\a\nb\u{202E}c{long}")]);
        let text = d[0].render();
        assert!(!text.chars().any(char::is_control), "{text:?}");
        assert!(!text.contains('\u{202E}'));
        let Detail::Path(p) = &d[0].detail else {
            panic!("{:?}", d[0].detail)
        };
        assert_eq!(
            p.as_str().chars().count(),
            crate::common::limits::DIAG_PATH_MAX_CHARS
        );
        assert!(p.as_str().starts_with("C:\\abc"));
    }

    /// 自動で外すのは、読めないフォルダーの警告だけ。 解消の通知は、情報（警告でない）。 定型文は、種類ごとに異なる。
    #[test]
    fn watcher_scanner_4_1_only_the_unreadable_folder_warning_auto_dismisses_and_messages_differ() {
        use crate::common::diag::{DiagKind, Severity};
        let kinds = [
            WatchDiag::Disabled,
            WatchDiag::RootGone,
            WatchDiag::RootBack,
            WatchDiag::AccessDenied,
            WatchDiag::AccessDeniedCleared,
        ];
        let dismissed: Vec<WatchDiag> = kinds.into_iter().filter(|k| k.auto_dismiss()).collect();
        assert_eq!(dismissed, vec![WatchDiag::AccessDenied]);
        assert_eq!(WatchDiag::AccessDenied.severity(), Severity::Warn);
        assert_eq!(WatchDiag::AccessDeniedCleared.severity(), Severity::Info);
        let messages: std::collections::HashSet<&str> = kinds.iter().map(|k| k.message()).collect();
        assert_eq!(messages.len(), kinds.len());
        assert!(messages.iter().all(|m| !m.is_empty() && m.is_ascii()));
    }
}
