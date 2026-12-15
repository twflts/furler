//! 利用者に示す定型文（`ui/5.3`、`5.4`）。 内部の情報（パス、検索語、OS のメッセージ）を含めない。

use crate::actions::external::AcceptedKinds;
use crate::actions::plan::PlanError;
use crate::keys::controller::UiMode;
use crate::search::query::QueryError;

/// 検索語の拒否の定型文（入力欄の近くに示す）。
#[must_use]
pub fn query_error_text(e: QueryError) -> &'static str {
    match e {
        QueryError::TooLong => "The search text is too long.",
        QueryError::TooManyTerms => "The search text has too many terms.",
        QueryError::InvalidPattern => "The search pattern is invalid or too complex.",
    }
}

/// 実行の計画の拒否の定型文。
#[must_use]
pub fn plan_error_text(e: PlanError) -> String {
    match e {
        PlanError::TooManyTargets { max } => format!("Too many items are selected (up to {max})."),
        PlanError::MultipleNotAccepted => "This application accepts only one item.".to_string(),
        PlanError::CommandLineTooLong => "The command line is too long.".to_string(),
        PlanError::CmdMeta(_) => {
            "A selected path or the arguments contain a character that a batch file cannot take safely."
                .to_string()
        }
        PlanError::TypedArgInvalid => {
            "The arguments contain a quote that cannot be passed as it is.".to_string()
        }
        PlanError::ArgsNotSupported => ARGS_NOT_SUPPORTED_TEXT.to_string(),
        PlanError::ExternalMissing => "The application was not found.".to_string(),
        PlanError::NothingToRun => "There is nothing to run.".to_string(),
        PlanError::UnrepresentableName => {
            "This item's name cannot be passed to an application.".to_string()
        }
        PlanError::KindNotAccepted { accepts } => match accepts {
            AcceptedKinds::Folders => "This application accepts only folders.",
            // 種類の分からない対象も、ファイルだけの定義は受け付けない。
            AcceptedKinds::Files | AcceptedKinds::Any => {
                "This application does not accept folders."
            }
        }
        .to_string(),
    }
}

/// 引数を渡せない対象の理由の文（`actions/6.4`）。
const ARGS_NOT_SUPPORTED_TEXT: &str = "This item cannot take arguments.";

/// 引数入力を開始する機能が、何も変えなかったときの理由（`actions/6.4`、`6.14`）。 通常のモードと、引数入力モード（別の
/// 行へ移るとき）で、対象が引数を渡せない（フォルダー、複数の選択、方法のない拡張子、`args_input = false`）ときに示す。
/// ほかのモードでは、この機能は別の意味を持つか、使えないため、示さない（`None`）。
#[must_use]
pub fn args_input_unavailable_text(mode: UiMode) -> Option<&'static str> {
    match mode {
        UiMode::Normal | UiMode::Args => Some(ARGS_NOT_SUPPORTED_TEXT),
        UiMode::Run | UiMode::ExternalLauncher => None,
    }
}

/// External Launcher モードを開始する機能が、何も変えなかったときの理由（`ui/5.9`）。 すでに External Launcher モードのときは、示さない（`None`）。
#[must_use]
pub fn external_launcher_unavailable_text(mode: UiMode) -> Option<&'static str> {
    match mode {
        UiMode::Normal | UiMode::Args => {
            Some("No application is available to start this item with.")
        }
        UiMode::Run => Some("The external launcher is not available in the run mode."),
        UiMode::ExternalLauncher => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 全体レビュー ACT-01: `Tab` が効かなかった理由を、通常のモードと引数入力モードで示す。
    #[test]
    fn actions_6_4_the_args_input_reason_is_shown_in_the_normal_and_args_modes() {
        for m in [UiMode::Normal, UiMode::Args] {
            assert_eq!(
                args_input_unavailable_text(m),
                Some("This item cannot take arguments.")
            );
        }
        assert_eq!(args_input_unavailable_text(UiMode::Run), None);
        assert_eq!(args_input_unavailable_text(UiMode::ExternalLauncher), None);
        assert_eq!(
            plan_error_text(PlanError::ArgsNotSupported),
            args_input_unavailable_text(UiMode::Normal).unwrap()
        );
    }

    #[test]
    fn ui_5_9_the_launcher_reason_depends_on_the_mode() {
        for m in [UiMode::Normal, UiMode::Args] {
            assert_eq!(
                external_launcher_unavailable_text(m),
                Some("No application is available to start this item with.")
            );
        }
        assert_eq!(
            external_launcher_unavailable_text(UiMode::Run),
            Some("The external launcher is not available in the run mode.")
        );
        assert_eq!(
            external_launcher_unavailable_text(UiMode::ExternalLauncher),
            None
        );
    }

    #[test]
    fn ui_5_3_every_query_error_has_a_fixed_text_without_the_query() {
        for e in [
            QueryError::TooLong,
            QueryError::TooManyTerms,
            QueryError::InvalidPattern,
        ] {
            let t = query_error_text(e);
            assert!(t.ends_with('.') && !t.is_empty());
        }
    }

    #[test]
    fn ui_5_4_plan_errors_do_not_leak_the_offending_character_or_path() {
        let t = plan_error_text(PlanError::CmdMeta('&'));
        assert!(!t.contains('&'));
        assert!(plan_error_text(PlanError::TooManyTargets { max: 10 }).contains("10"));
        assert_eq!(
            plan_error_text(PlanError::KindNotAccepted {
                accepts: AcceptedKinds::Files
            }),
            "This application does not accept folders."
        );
        assert_eq!(
            plan_error_text(PlanError::KindNotAccepted {
                accepts: AcceptedKinds::Folders
            }),
            "This application accepts only folders."
        );
        for e in [
            PlanError::MultipleNotAccepted,
            PlanError::CommandLineTooLong,
            PlanError::ArgsNotSupported,
            PlanError::ExternalMissing,
            PlanError::NothingToRun,
        ] {
            assert!(plan_error_text(e).ends_with('.'));
        }
    }
}
