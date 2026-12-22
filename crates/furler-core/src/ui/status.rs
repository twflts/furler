//! 状態の表示の内容（`ui/3.8`〜`3.10`）。 状態の書式の要素に対応する文字列を作る。

use super::listmodel::CountSummary;
use crate::keys::config::NO_CALL_KEY_HINT;
use crate::keys::controller::UiMode;
use crate::search::mode::{KindFilter, Mode};

/// インデックスの作業の状態。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    /// 作業なし。
    #[default]
    Idle,
    /// 全体を作成している。
    Indexing,
    /// 差分の走査をしている。
    Scanning,
    /// 作り直している。
    Rebuilding,
}

impl Activity {
    /// 表示する文字列。 作業なしは `None`（前後の文字列も表示しない）。
    #[must_use]
    pub fn text(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Indexing => Some("Indexing..."),
            Self::Scanning => Some("Scanning..."),
            Self::Rebuilding => Some("Rebuilding..."),
        }
    }
}

/// 状態の行の要素の値の元になる情報。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusInfo {
    /// 画面のモード。
    pub ui_mode: UiMode,
    /// 検索モード。
    pub search_mode: Mode,
    /// 検索するインデックスの名前。
    pub index_name: String,
    /// 一致の件数。
    pub count: CountSummary,
    /// インデックスの作業の状態。
    pub activity: Activity,
    /// 選択した件数。
    pub selected: usize,
    /// 警告の表示の文字列（最新と総数。 なければ `None`）。
    pub notice: Option<String>,
    /// 種類の絞り込み（`ui/8.11`）。
    pub kind_filter: KindFilter,
}

/// 状態の行の要素の種類（値をもつもの）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    /// 検索モード。 実行モードは `Run`、引数入力モードは `Args`。
    Mode,
    /// インデックスの名前。
    Index,
    /// 一致の件数。
    Count,
    /// インデックスの作業の状態。
    State,
    /// 選択した件数。
    Selection,
    /// 警告。
    Notice,
    /// 種類の絞り込み。 すべての間は値がない。
    Filter,
}

/// 要素の値。 値がないとき `None`（前後の文字列を表示しない）。
#[must_use]
pub fn status_value(kind: StatusKind, info: &StatusInfo) -> Option<String> {
    match kind {
        StatusKind::Mode => Some(match info.ui_mode {
            UiMode::Run => "Run".to_string(),
            UiMode::Args => "Args".to_string(),
            UiMode::ExternalLauncher => "External Launcher".to_string(),
            UiMode::Normal => info.search_mode.name().to_string(),
        }),
        StatusKind::Index => Some(info.index_name.clone()),
        StatusKind::Count => Some(info.count.text()),
        StatusKind::State => info.activity.text().map(str::to_string),
        StatusKind::Selection => (info.selected > 0).then(|| format!("{} selected", info.selected)),
        StatusKind::Notice => info.notice.clone(),
        StatusKind::Filter => match info.kind_filter {
            KindFilter::All => None,
            KindFilter::Files => Some("Files".to_string()),
            KindFilter::Folders => Some("Folders".to_string()),
        },
    }
}

/// 実行の開始から 500 ミリ秒たっても完了しないときの文（`ui/5.11`）。
pub const STARTING_TEXT: &str = "Starting...";

/// 状態の行の 1 行目に、書式の代わりに出す一時の文（`ui/5.10`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusMessage<'a> {
    /// 文。
    pub text: &'a str,
    /// 強調の色（`mark`）で描くか。 実行中の表示は、状態の文字色で描く。
    pub alert: bool,
}

/// 一時の文を選ぶ。 実行の失敗（`launch`）、実行中（`starting`）、検索語のエラー（`error`）、呼び出しキーの案内（`hint`）の順に
/// 優先する。 状態の領域を表示しない設定（`status_visible` が偽）では、実行中の表示のために、領域を開かない（`ui/5.12`）。
#[must_use]
pub fn select_message<'a>(
    launch: Option<&'a str>,
    starting: bool,
    error: Option<&'a str>,
    hint: bool,
    status_visible: bool,
) -> Option<StatusMessage<'a>> {
    let alert = |text| StatusMessage { text, alert: true };
    if let Some(text) = launch {
        return Some(alert(text));
    }
    if starting && status_visible {
        return Some(StatusMessage {
            text: STARTING_TEXT,
            alert: false,
        });
    }
    error.or(hint.then_some(NO_CALL_KEY_HINT)).map(alert)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> StatusInfo {
        StatusInfo {
            ui_mode: UiMode::Normal,
            search_mode: Mode::Wildcard,
            index_name: "Start Menu".into(),
            count: CountSummary {
                total: 1_234,
                shown: 1_000,
                limited: true,
            },
            activity: Activity::Idle,
            selected: 0,
            notice: None,
            kind_filter: KindFilter::All,
        }
    }

    #[test]
    fn ui_3_10_mode_shows_the_search_mode_or_run_or_args_or_method() {
        let mut i = info();
        assert_eq!(
            status_value(StatusKind::Mode, &i).as_deref(),
            Some("wildcard")
        );
        i.ui_mode = UiMode::Run;
        assert_eq!(status_value(StatusKind::Mode, &i).as_deref(), Some("Run"));
        i.ui_mode = UiMode::Args;
        assert_eq!(status_value(StatusKind::Mode, &i).as_deref(), Some("Args"));
        i.ui_mode = UiMode::ExternalLauncher;
        assert_eq!(
            status_value(StatusKind::Mode, &i).as_deref(),
            Some("External Launcher")
        );
        assert_eq!(
            status_value(StatusKind::Index, &i).as_deref(),
            Some("Start Menu")
        );
    }

    #[test]
    fn ui_3_8_count_shows_the_total_and_the_top_limit() {
        let mut i = info();
        assert_eq!(
            status_value(StatusKind::Count, &i).as_deref(),
            Some("1234 (top 1000)")
        );
        i.count = CountSummary {
            total: 1_000,
            shown: 1_000,
            limited: false,
        };
        assert_eq!(status_value(StatusKind::Count, &i).as_deref(), Some("1000"));
    }

    #[test]
    fn ui_3_9_state_selection_and_notice_have_no_value_when_empty() {
        let mut i = info();
        assert_eq!(status_value(StatusKind::State, &i), None);
        assert_eq!(status_value(StatusKind::Selection, &i), None);
        assert_eq!(status_value(StatusKind::Notice, &i), None);
        i.activity = Activity::Indexing;
        i.selected = 3;
        i.notice = Some("! Invalid key (2)".into());
        assert_eq!(
            status_value(StatusKind::State, &i).as_deref(),
            Some("Indexing...")
        );
        assert_eq!(
            status_value(StatusKind::Selection, &i).as_deref(),
            Some("3 selected")
        );
        assert_eq!(
            status_value(StatusKind::Notice, &i).as_deref(),
            Some("! Invalid key (2)")
        );
        for (a, t) in [
            (Activity::Scanning, "Scanning..."),
            (Activity::Rebuilding, "Rebuilding..."),
        ] {
            i.activity = a;
            assert_eq!(status_value(StatusKind::State, &i).as_deref(), Some(t));
        }
    }

    const HINT: &str = crate::keys::config::NO_CALL_KEY_HINT;

    fn picked(
        launch: Option<&str>,
        starting: bool,
        error: Option<&str>,
        hint: bool,
        visible: bool,
    ) -> Option<(String, bool)> {
        select_message(launch, starting, error, hint, visible)
            .map(|m| (m.text.to_string(), m.alert))
    }

    #[test]
    fn ui_5_10_the_launch_message_comes_before_the_query_error_and_the_hint() {
        let shows = |t: &str, alert| Some((t.to_string(), alert));
        for visible in [true, false] {
            assert_eq!(
                picked(Some("failed"), true, Some("bad query"), true, visible),
                shows("failed", true)
            );
            assert_eq!(
                picked(None, false, Some("bad query"), true, visible),
                shows("bad query", true)
            );
            assert_eq!(picked(None, false, None, true, visible), shows(HINT, true));
            assert_eq!(picked(None, false, None, false, visible), None);
        }
    }

    #[test]
    fn ui_5_11_starting_comes_before_the_query_error_and_is_not_an_alert() {
        assert_eq!(
            picked(None, true, Some("bad query"), true, true),
            Some((STARTING_TEXT.to_string(), false))
        );
        assert_eq!(STARTING_TEXT, "Starting...");
    }

    #[test]
    fn ui_5_12_a_hidden_status_area_is_not_opened_for_starting() {
        assert_eq!(picked(None, true, None, false, false), None);
        assert_eq!(
            picked(None, true, Some("bad query"), false, false),
            Some(("bad query".to_string(), true))
        );
    }
}
