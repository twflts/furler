//! 実行の結果と、履歴への通知（`actions/2.7`、`5.3`、`5.5`〜`5.8`、`6.6`）。
//!
//! 成功した対象だけを履歴へ通知する（引数と、失敗と取り消しの対象は通知しない）。 存在しない対象は、索引からの削除を要求する。
//! 利用者向けの失敗の表示は、英語の定型文と、件数、エラー番号だけである（パスと OS のメッセージを含めない）。

use super::Fs;
use super::lnk;
use super::plan::LaunchStep;
use super::target::AbsPath;
use crate::common::diag::{Detail, Diag, DiagKind, Severity};

/// 実行の失敗の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchError {
    /// 対象が存在しない。
    NotFound,
    /// 関連付けがない。
    NoAssociation,
    /// アクセスが拒否された。
    AccessDenied,
    /// 共有違反（他のプロセスが使用中）。
    SharingViolation,
    /// 必要な DLL が見つからない。
    DllNotFound,
    /// その他の OS のエラー（エラー番号）。
    Other(u32),
    /// クリップボードへの設定に失敗した。
    ClipboardFailed,
}

use super::lnk::LNK_READ_LIMIT;

/// 昇格の確認が取り消された（`ERROR_CANCELLED`）。 エラーにしない。
pub const ERROR_CANCELLED: u32 = 1223;

/// `ShellExecuteExW` のエラー番号を分類する。 取り消し（1223）は `None`。
#[must_use]
pub fn classify_shell_error(code: u32) -> Option<LaunchError> {
    match code {
        ERROR_CANCELLED => None,
        2 | 3 => Some(LaunchError::NotFound),
        1155 => Some(LaunchError::NoAssociation),
        5 => Some(LaunchError::AccessDenied),
        32 => Some(LaunchError::SharingViolation),
        1157 => Some(LaunchError::DllNotFound),
        other => Some(LaunchError::Other(other)),
    }
}

/// 失敗した 1 件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedItem {
    /// 対象のパス（実行モードの入力など、パスでないときは `None`）。
    pub path: Option<AbsPath>,
    /// 失敗の種類。
    pub error: LaunchError,
}

/// 段階の対象が存在するか。 `exact`（孤立したサロゲートを含む名前）があるときは、元の UTF-16 で確かめる。
fn step_exists(step: &LaunchStep, fs: &dyn Fs) -> bool {
    match &step.exact {
        Some(name) => {
            let parent = step.file.rsplit_once('\\').map_or("", |(p, _)| p);
            fs.exists_exact(parent, name)
        }
        None => fs.exists(&step.file),
    }
}

/// 末尾が `.lnk`（大文字小文字を区別しない）か。
fn ends_with_lnk(path: &str) -> bool {
    let b = path.as_bytes();
    b.len()
        .checked_sub(4)
        .and_then(|start| b.get(start..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(b".lnk"))
}

/// 段階を、OS の画面（確認とエラーのダイアログ）を許して実行するか（`actions/5.9`）。
///
/// `.lnk` を開く段階で、ファイルに書かれたリンク先（ローカルの固定ドライブ）が存在しないと判定できたときだけ、真。
/// 既定の実行（`SEE_MASK_FLAG_NO_UI`）では、OS は、リンク先のない `.lnk` で何も示さずに終わる。
/// 画面を許すと、OS が、リンクの追跡（移動したリンク先の検索）を行い、見つからなければ、利用者に示す。
/// 判定の誤り（環境変数や既知のフォルダーによる読み替え）は、画面が出るだけで、実行は止まらない。
/// 判定できない場合（読めない、形式が想定外、固定ドライブでない）は、偽。
#[must_use]
pub fn wants_shell_ui(step: &LaunchStep, fs: &dyn Fs) -> bool {
    if !step.opens_target() || step.exact.is_some() || !ends_with_lnk(&step.file) {
        return false;
    }
    let Some(bytes) = fs.read_prefix(&step.file, LNK_READ_LIMIT) else {
        return false;
    };
    let Some(target) = lnk::local_target(&bytes) else {
        return false;
    };
    fs.on_fixed_drive(&target) && !fs.exists(&target)
}

/// 実行の結果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchReport {
    /// 成功した対象（履歴への通知の対象）。
    pub succeeded: Vec<AbsPath>,
    /// 失敗した対象。
    pub failed: Vec<FailedItem>,
    /// 昇格の確認が取り消された件数。
    pub cancelled: u32,
    /// 存在しなかった対象（索引からの削除を要求する）。
    pub remove_from_index: Vec<AbsPath>,
}

impl LaunchReport {
    /// 実行の前に、対象の存在を確認する。 存在しなければ、実行せずに、失敗と、索引からの削除として記録し、`false`。
    pub fn precheck(&mut self, step: &LaunchStep, fs: &dyn Fs) -> bool {
        if step.opens_target() {
            if step_exists(step, fs) {
                return true;
            }
            self.record_not_found(step);
            return false;
        }
        // 外部アプリケーションなどに渡す対象（`file` は実行ファイル）。 1 件でも存在しなければ、起動せず、存在しなかった対象を、
        // 索引からの削除として記録する（`actions/5.2`、`5.3`。 全体レビュー ACT-04）。
        let missing: Vec<AbsPath> = step
            .notify
            .iter()
            .filter(|p| !fs.exists(p.as_str()))
            .cloned()
            .collect();
        if missing.is_empty() {
            return true;
        }
        self.failed.push(FailedItem {
            path: missing.first().cloned(),
            error: LaunchError::NotFound,
        });
        self.remove_from_index.extend(missing);
        false
    }

    fn record_not_found(&mut self, step: &LaunchStep) {
        if step.opens_target() {
            self.remove_from_index.extend(step.notify.iter().cloned());
        }
        self.failed.push(FailedItem {
            path: step.notify.first().cloned(),
            error: LaunchError::NotFound,
        });
    }

    /// 段階の実行の結果を記録する。 `Err` は、`ShellExecuteExW` のエラー番号。
    /// エラー 2・3 でも、対象が存在するなら（関連付けの実行ファイルや `.lnk` のリンク先がない場合）、索引から削除しない。
    pub fn record(&mut self, step: &LaunchStep, result: Result<(), u32>, fs: &dyn Fs) {
        match result {
            Ok(()) => self.succeeded.extend(step.notify.iter().cloned()),
            Err(code) => match classify_shell_error(code) {
                None => self.cancelled += 1,
                Some(LaunchError::NotFound) if step.opens_target() && step_exists(step, fs) => {
                    self.failed.push(FailedItem {
                        path: step.notify.first().cloned(),
                        error: LaunchError::Other(code),
                    });
                }
                Some(LaunchError::NotFound) => self.record_not_found(step),
                Some(error) => self.failed.push(FailedItem {
                    path: step.notify.first().cloned(),
                    error,
                }),
            },
        }
    }

    /// 失敗の件数（取り消しを含まない）。
    #[must_use]
    pub fn failure_count(&self) -> usize {
        self.failed.len()
    }
}

/// 履歴への通知先（`history-ranking` が実装する）。
pub trait HistorySink {
    /// 実行に成功した対象のパス。 引数を含まない。
    fn executed(&self, path: &AbsPath);
}

/// 成功した対象だけを、履歴に通知する。 失敗と取り消しの対象は、通知しない。
pub fn finish(report: &LaunchReport, history: &dyn HistorySink) {
    for p in &report.succeeded {
        history.executed(p);
    }
}

/// 利用者に示す、実行の失敗の診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchDiag {
    /// 対象が存在しない。
    NotFound,
    /// 関連付けがない。
    NoAssociation,
    /// アクセスが拒否された。
    AccessDenied,
    /// 他のプロセスが使用中。
    SharingViolation,
    /// 必要な DLL が見つからない。
    DllNotFound,
    /// その他のエラー。
    Other,
    /// クリップボードへの設定の失敗。
    ClipboardFailed,
}

impl DiagKind for LaunchDiag {
    fn id(self) -> &'static str {
        match self {
            Self::NotFound => "launch.not_found",
            Self::NoAssociation => "launch.no_association",
            Self::AccessDenied => "launch.access_denied",
            Self::SharingViolation => "launch.sharing_violation",
            Self::DllNotFound => "launch.dll_not_found",
            Self::Other => "launch.failed",
            Self::ClipboardFailed => "launch.clipboard_failed",
        }
    }

    fn severity(self) -> Severity {
        Severity::Error
    }

    fn message(self) -> &'static str {
        match self {
            Self::NotFound => {
                "The item was not found. An item that no longer exists is removed from the list."
            }
            Self::NoAssociation => "No program is associated with this file type.",
            Self::AccessDenied => "Access to the item was denied.",
            Self::SharingViolation => "The item is in use by another program.",
            Self::DllNotFound => "A file required by the program was not found.",
            Self::Other => "The item could not be started.",
            Self::ClipboardFailed => "The path could not be copied to the clipboard.",
        }
    }
}

/// 失敗の種類ごとに、件数つきの診断を作る。 パス、OS のメッセージを含めない（`Other` だけ、エラー番号を含める）。
#[must_use]
pub fn diags(report: &LaunchReport) -> Vec<Diag> {
    let mut out: Vec<Diag> = Vec::new();
    let kinds: [(LaunchError, LaunchDiag); 6] = [
        (LaunchError::NotFound, LaunchDiag::NotFound),
        (LaunchError::NoAssociation, LaunchDiag::NoAssociation),
        (LaunchError::AccessDenied, LaunchDiag::AccessDenied),
        (LaunchError::SharingViolation, LaunchDiag::SharingViolation),
        (LaunchError::DllNotFound, LaunchDiag::DllNotFound),
        (LaunchError::ClipboardFailed, LaunchDiag::ClipboardFailed),
    ];
    for (err, diag) in kinds {
        let n = report.failed.iter().filter(|f| f.error == err).count();
        if n > 0 {
            out.push(Diag::new(diag, Detail::Count(n as u64)));
        }
    }
    if let Some(code) = report.failed.iter().find_map(|f| {
        if let LaunchError::Other(c) = f.error {
            Some(c)
        } else {
            None
        }
    }) {
        out.push(Diag::new(LaunchDiag::Other, Detail::OsError(code)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::args_policy::ArgsMethod;
    use crate::actions::plan::{plan_args, plan_open, plan_run};
    use crate::actions::runmode::RunInput;
    use crate::actions::target::Target;
    use std::cell::RefCell;
    use std::collections::HashSet;

    struct SetFs(HashSet<String>);

    impl Fs for SetFs {
        fn exists(&self, p: &str) -> bool {
            self.0.contains(p)
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            false
        }
    }

    /// 何も存在しないファイル システム。
    struct Gone;

    impl Fs for Gone {
        fn exists(&self, _: &str) -> bool {
            false
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            false
        }
    }

    /// 通常の名前は `exists`、元の UTF-16 の名前は `exact_present` で答えるファイル システム。
    struct WideFs {
        plain: bool,
        exact_present: bool,
    }

    impl Fs for WideFs {
        fn exists(&self, _: &str) -> bool {
            self.plain
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            self.exact_present
        }
    }

    struct Recorder(RefCell<Vec<String>>);

    impl HistorySink for Recorder {
        fn executed(&self, path: &AbsPath) {
            self.0.borrow_mut().push(path.as_str().to_string());
        }
    }

    fn t(p: &str) -> Target {
        Target::new(p).unwrap()
    }

    #[test]
    fn actions_5_5_shell_error_numbers_are_classified_and_1223_is_not_an_error() {
        assert_eq!(classify_shell_error(2), Some(LaunchError::NotFound));
        assert_eq!(classify_shell_error(3), Some(LaunchError::NotFound));
        assert_eq!(classify_shell_error(1155), Some(LaunchError::NoAssociation));
        assert_eq!(classify_shell_error(5), Some(LaunchError::AccessDenied));
        assert_eq!(
            classify_shell_error(32),
            Some(LaunchError::SharingViolation)
        );
        assert_eq!(classify_shell_error(1157), Some(LaunchError::DllNotFound));
        assert_eq!(classify_shell_error(193), Some(LaunchError::Other(193)));
        assert_eq!(classify_shell_error(ERROR_CANCELLED), None);
    }

    #[test]
    fn actions_2_7_a_mix_of_success_and_failure_continues_and_counts() {
        let plan = plan_open(&[
            t("C:\\ok1"),
            t("C:\\noassoc"),
            t("C:\\ok2"),
            t("C:\\denied"),
        ])
        .unwrap();
        let mut r = LaunchReport::default();
        for (step, code) in plan.steps.iter().zip([0, 1155, 0, 5]) {
            r.record(step, if code == 0 { Ok(()) } else { Err(code) }, &Gone);
        }
        assert_eq!(
            r.succeeded.iter().map(AbsPath::as_str).collect::<Vec<_>>(),
            vec!["C:\\ok1", "C:\\ok2"]
        );
        assert_eq!(r.failure_count(), 2);
        assert_eq!((r.cancelled, r.remove_from_index.len()), (0, 0));
    }

    #[test]
    fn actions_5_6_and_5_7_only_successful_targets_reach_the_history() {
        let plan = plan_open(&[t("C:\\ok"), t("C:\\bad"), t("C:\\cancel")]).unwrap();
        let mut r = LaunchReport::default();
        r.record(&plan.steps[0], Ok(()), &Gone);
        r.record(&plan.steps[1], Err(5), &Gone);
        r.record(&plan.steps[2], Err(1223), &Gone);
        let h = Recorder(RefCell::new(Vec::new()));
        finish(&r, &h);
        assert_eq!(*h.0.borrow(), vec!["C:\\ok"]);
        assert_eq!((r.failure_count(), r.cancelled), (1, 1));
    }

    #[test]
    fn actions_5_8_a_cancelled_elevation_prompt_is_neither_an_error_nor_a_history_entry() {
        let plan = plan_open(&[t("C:\\admin.exe")]).unwrap();
        let mut r = LaunchReport::default();
        r.record(&plan.steps[0], Err(1223), &Gone);
        assert_eq!(
            (r.failure_count(), r.cancelled, r.succeeded.len()),
            (0, 1, 0)
        );
        assert!(diags(&r).is_empty());
    }

    /// 全体レビュー ACT-04: 外部アプリケーションに渡す対象も、存在を確認する。 存在しない対象を渡して起動せず、索引から外す。
    #[test]
    fn actions_5_3_missing_targets_of_an_external_step_are_not_passed_and_are_removed() {
        let step = |notify: &[&str]| LaunchStep {
            file: "C:\\Prog\\ed.exe".to_string(),
            params: Some("x".to_string()),
            dir: "C:\\here".to_string(),
            notify: notify.iter().map(|p| t(p).path).collect(),
            exact: None,
        };
        let fs = SetFs(
            ["C:\\here\\a.txt", "C:\\here\\b.txt"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        );
        // 全部あれば、起動する。 対象を受け取らない起動（通知なし）も、起動する。
        let mut r = LaunchReport::default();
        assert!(r.precheck(&step(&["C:\\here\\a.txt", "C:\\here\\b.txt"]), &fs));
        assert!(r.precheck(&step(&[]), &fs));
        assert!(r.failed.is_empty() && r.remove_from_index.is_empty());
        // 1 件でもなければ、起動しない。 存在しなかった対象だけを、索引から外す。
        let mut r = LaunchReport::default();
        assert!(!r.precheck(
            &step(&["C:\\here\\a.txt", "C:\\gone\\x.txt", "C:\\gone\\y.txt"]),
            &fs
        ));
        assert_eq!(
            r.remove_from_index
                .iter()
                .map(AbsPath::as_str)
                .collect::<Vec<_>>(),
            vec!["C:\\gone\\x.txt", "C:\\gone\\y.txt"]
        );
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].error, LaunchError::NotFound);
        assert_eq!(
            r.failed[0].path.as_ref().map(AbsPath::as_str),
            Some("C:\\gone\\x.txt")
        );
        assert!(r.succeeded.is_empty());
    }

    #[test]
    fn actions_5_3_missing_targets_are_not_run_and_are_removed_from_the_index() {
        let plan = plan_open(&[t("C:\\here"), t("C:\\gone")]).unwrap();
        let fs = SetFs(["C:\\here".to_string()].into_iter().collect());
        let mut r = LaunchReport::default();
        let runnable: Vec<bool> = plan.steps.iter().map(|s| r.precheck(s, &fs)).collect();
        assert_eq!(runnable, vec![true, false]);
        assert_eq!(
            r.remove_from_index
                .iter()
                .map(AbsPath::as_str)
                .collect::<Vec<_>>(),
            vec!["C:\\gone"]
        );
        assert_eq!(r.failed[0].error, LaunchError::NotFound);
        // 実行の直前の競合で `ShellExecuteExW` が見つからないと返した場合も、同じ扱い。
        let mut r2 = LaunchReport::default();
        r2.record(&plan.steps[0], Err(2), &Gone);
        assert_eq!(r2.remove_from_index.len(), 1);
    }

    #[test]
    fn actions_5_3_external_application_not_found_does_not_remove_the_targets_from_the_index() {
        use crate::actions::external::ExternalApp;
        use crate::actions::plan::plan_external;
        struct Yes;
        impl Fs for Yes {
            fn exists(&self, _: &str) -> bool {
                true
            }

            fn is_dir(&self, _: &str) -> bool {
                false
            }

            fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
                true
            }
        }
        let app = ExternalApp {
            name: "X".into(),
            exe: "C:\\e.exe".into(),
            args: vec!["{path}".into()],
            dir: None,
            accepts: crate::actions::external::Accepts::One,
            kinds: crate::actions::external::AcceptedKinds::Any,
        };
        let plan = plan_external(&app, &[t("C:\\doc.txt")], &Yes).unwrap();
        let mut r = LaunchReport::default();
        r.record(&plan.steps[0], Err(2), &Gone);
        assert!(r.remove_from_index.is_empty());
        assert_eq!(r.failed[0].error, LaunchError::NotFound);
    }

    #[test]
    fn actions_6_6_arguments_never_reach_the_history_and_run_mode_notifies_nothing() {
        let plan = plan_args(
            &ArgsMethod::Open,
            &t("C:\\tool.exe"),
            "--secret-token abc",
            &Gone,
        )
        .unwrap();
        let mut r = LaunchReport::default();
        r.record(&plan.steps[0], Ok(()), &Gone);
        let h = Recorder(RefCell::new(Vec::new()));
        finish(&r, &h);
        assert_eq!(*h.0.borrow(), vec!["C:\\tool.exe"]);
        let run = plan_run(
            &RunInput {
                target: "notepad".into(),
                params: "x".into(),
            },
            "C:\\u",
        );
        let mut r2 = LaunchReport::default();
        r2.record(&run.steps[0], Ok(()), &Gone);
        finish(&r2, &h);
        assert_eq!(h.0.borrow().len(), 1);
    }

    #[test]
    fn actions_5_5_user_facing_diagnostics_have_fixed_english_text_counts_and_no_paths() {
        let mut r = LaunchReport::default();
        for p in ["C:\\secret\\a.txt", "C:\\secret\\b.txt"] {
            r.failed.push(FailedItem {
                path: Some(AbsPath::new(p).unwrap()),
                error: LaunchError::AccessDenied,
            });
        }
        r.failed.push(FailedItem {
            path: None,
            error: LaunchError::Other(193),
        });
        r.failed.push(FailedItem {
            path: None,
            error: LaunchError::ClipboardFailed,
        });
        let d = diags(&r);
        assert_eq!(
            d.iter().map(|x| x.id).collect::<Vec<_>>(),
            vec![
                "launch.access_denied",
                "launch.clipboard_failed",
                "launch.failed"
            ]
        );
        assert_eq!(d[0].detail, Detail::Count(2));
        assert_eq!(d[2].detail, Detail::OsError(193));
        for x in &d {
            let line = x.render();
            assert!(!line.contains("secret") && line.is_ascii(), "{line}");
        }
    }

    #[test]
    fn actions_5_3_an_existing_target_is_not_removed_when_the_shell_reports_not_found() {
        // 関連付けの実行ファイルや `.lnk` のリンク先がないときも、`ShellExecuteExW` は 2 または 3 を返す（レビューの A5）。
        let plan = plan_open(&[t("C:\\here.lnk")]).unwrap();
        let fs = WideFs {
            plain: true,
            exact_present: false,
        };
        for code in [2, 3] {
            let mut r = LaunchReport::default();
            r.record(&plan.steps[0], Err(code), &fs);
            assert!(r.remove_from_index.is_empty(), "code {code}");
            assert_eq!(r.failed[0].error, LaunchError::Other(code));
        }
    }

    #[test]
    fn actions_5_3_a_name_with_a_lone_surrogate_is_checked_by_its_exact_utf16() {
        // `file` は U+FFFD に置換済みで、`fs.exists` では存在しない（レビューの A2）。
        let mut target = t("C:\\d\\a\u{FFFD}");
        target.exact = Some(vec![0x61, 0xD800].into_boxed_slice());
        let plan = plan_open(&[target]).unwrap();
        let present = WideFs {
            plain: false,
            exact_present: true,
        };
        let mut r = LaunchReport::default();
        assert!(r.precheck(&plan.steps[0], &present));
        assert!(r.remove_from_index.is_empty());
        let absent = WideFs {
            plain: false,
            exact_present: false,
        };
        assert!(!r.precheck(&plan.steps[0], &absent));
        assert_eq!(r.remove_from_index.len(), 1);
    }

    /// `.lnk` を持つファイル システム。 `target_exists` と `fixed` で、リンク先の状態を変える。
    struct LnkFs {
        lnk_path: &'static str,
        bytes: Option<Vec<u8>>,
        target: &'static str,
        target_exists: bool,
        fixed: bool,
    }

    impl Fs for LnkFs {
        fn exists(&self, p: &str) -> bool {
            p == self.lnk_path || (p == self.target && self.target_exists)
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            false
        }

        /// 実際の読み取りと同じく、先頭の `max_bytes` バイトだけを返す。
        fn read_prefix(&self, path: &str, max_bytes: usize) -> Option<Vec<u8>> {
            let mut bytes = (path == self.lnk_path)
                .then(|| self.bytes.clone())
                .flatten()?;
            bytes.truncate(max_bytes);
            Some(bytes)
        }

        fn on_fixed_drive(&self, _: &str) -> bool {
            self.fixed
        }
    }

    fn lnk_fs(target_exists: bool, fixed: bool, bytes: Option<Vec<u8>>) -> LnkFs {
        LnkFs {
            lnk_path: "C:\\m\\a.lnk",
            bytes,
            target: "C:\\gone\\x.exe",
            target_exists,
            fixed,
        }
    }

    fn lnk_bytes() -> Vec<u8> {
        use crate::actions::lnk::tests::{FLAGS, IDLIST, sample};
        sample(FLAGS, &IDLIST, b"C:\\gone\\x.exe", None)
    }

    /// リンク先のない `.lnk` は、止めずに、OS の画面を許して実行する（OS が、追跡と、見つからないときの表示を行う）。
    #[test]
    fn actions_5_9_a_shortcut_whose_target_is_gone_is_run_with_the_shell_ui_allowed() {
        let plan = plan_open(&[t("C:\\m\\a.lnk")]).unwrap();
        let fs = lnk_fs(false, true, Some(lnk_bytes()));
        let mut r = LaunchReport::default();
        assert!(r.precheck(&plan.steps[0], &fs), "実行を止めない");
        assert!(wants_shell_ui(&plan.steps[0], &fs));
        assert!(r.failed.is_empty());
        assert!(r.remove_from_index.is_empty());
    }

    /// 判定できない、または、リンク先が存在するときは、従来どおり（画面を許さずに）実行する。
    #[test]
    fn actions_5_9_a_shortcut_that_cannot_be_judged_or_whose_target_exists_keeps_the_ui_suppressed()
    {
        let plan = plan_open(&[t("C:\\m\\a.lnk")]).unwrap();
        let cases = [
            ("リンク先が存在する", lnk_fs(true, true, Some(lnk_bytes()))),
            (
                "固定ドライブでない",
                lnk_fs(false, false, Some(lnk_bytes())),
            ),
            ("読めない", lnk_fs(false, true, None)),
            ("形式が想定外", lnk_fs(false, true, Some(vec![1, 2, 3]))),
        ];
        for (name, fs) in cases {
            assert!(!wants_shell_ui(&plan.steps[0], &fs), "{name}");
        }
    }

    /// 末尾の `.lnk` は、大文字小文字を区別しない。
    #[test]
    fn actions_5_9_the_lnk_extension_is_matched_case_insensitively() {
        assert!(ends_with_lnk("C:\\m\\a.LnK"));
        assert!(!ends_with_lnk("C:\\m\\a.lnk.txt"));
        assert!(!ends_with_lnk(".ln"));
    }

    /// `.lnk` 以外の対象は、ファイルを読まない。
    #[test]
    fn actions_5_9_only_lnk_files_are_inspected() {
        let plan = plan_open(&[t("C:\\m\\a.txt")]).unwrap();
        let fs = LnkFs {
            lnk_path: "C:\\m\\a.txt",
            bytes: Some(lnk_bytes()),
            target: "C:\\gone\\x.exe",
            target_exists: false,
            fixed: true,
        };
        assert!(!wants_shell_ui(&plan.steps[0], &fs));
    }

    /// `LinkTargetIDList` が最大（64 KiB）でも、その後ろの `LinkInfo` まで読んで、判定する。
    #[test]
    fn actions_5_9_a_shortcut_with_the_largest_id_list_is_still_judged() {
        use crate::actions::lnk::tests::{FLAGS, sample};
        let id_list = vec![0u8; usize::from(u16::MAX)];
        let bytes = sample(FLAGS, &id_list, b"C:\\gone\\x.exe", None);
        let plan = plan_open(&[t("C:\\m\\a.lnk")]).unwrap();
        assert!(wants_shell_ui(
            &plan.steps[0],
            &lnk_fs(false, true, Some(bytes))
        ));
    }

    /// 孤立したサロゲートを含む名前の `.lnk` は、元の UTF-16 で読めないため、読まない（画面を許さない）。
    #[test]
    fn actions_5_9_a_shortcut_with_a_lone_surrogate_name_is_not_inspected() {
        let mut target = t("C:\\m\\a\u{FFFD}.lnk");
        target.exact = Some(vec![0x61, 0xD800, 0x2E, 0x6C, 0x6E, 0x6B].into_boxed_slice());
        let plan = plan_open(&[target]).unwrap();
        let fs = LnkFs {
            lnk_path: "C:\\m\\a\u{FFFD}.lnk",
            bytes: Some(lnk_bytes()),
            target: "C:\\gone\\x.exe",
            target_exists: false,
            fixed: true,
        };
        assert!(!wants_shell_ui(&plan.steps[0], &fs));
    }

    /// `.lnk` を読めると答えるだけの `Fs`（固定ドライブの判定は、既定のまま）。
    struct ReadOnlyLnk(Vec<u8>);

    impl Fs for ReadOnlyLnk {
        fn exists(&self, _: &str) -> bool {
            false
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            false
        }

        fn read_prefix(&self, _: &str, _: usize) -> Option<Vec<u8>> {
            Some(self.0.clone())
        }
    }

    /// `Fs` の既定は、`.lnk` を読まず、固定ドライブとも答えない（リンク先を確認しない）。
    #[test]
    fn actions_5_9_the_file_system_defaults_never_allow_the_shell_ui() {
        assert_eq!(Gone.read_prefix("C:\\m\\a.lnk", LNK_READ_LIMIT), None);
        assert!(!Gone.on_fixed_drive("C:\\gone\\x.exe"));
        let plan = plan_open(&[t("C:\\m\\a.lnk")]).unwrap();
        assert!(!wants_shell_ui(&plan.steps[0], &ReadOnlyLnk(lnk_bytes())));
    }

    /// 診断の種類ごとに、英語の定型文が異なる（利用者が、失敗の種類を区別できる）。
    #[test]
    fn actions_5_5_each_launch_diagnostic_has_its_own_english_message() {
        let kinds = [
            LaunchDiag::NotFound,
            LaunchDiag::NoAssociation,
            LaunchDiag::AccessDenied,
            LaunchDiag::SharingViolation,
            LaunchDiag::DllNotFound,
            LaunchDiag::Other,
            LaunchDiag::ClipboardFailed,
        ];
        let messages: HashSet<&str> = kinds.iter().map(|k| k.message()).collect();
        assert_eq!(messages.len(), kinds.len());
        assert!(messages.iter().all(|m| !m.is_empty() && m.is_ascii()));
    }
}
