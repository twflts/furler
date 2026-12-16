//! ディレクトリの監視、列挙、差分走査の判断（`watcher-scanner` の設計）。
//!
//! OS の呼び出し（ハンドル、完了ポート、列挙）は、`furler-win` が持つ。 ここは、OS に依存しない判断だけを持つ。

pub mod diff;
pub mod health;
pub mod notify;
pub mod plan;
pub mod runner;
pub mod scan;
pub mod skipped;
pub mod worker;

use crate::common::diag::{DiagKind, Severity};
use crate::index::build::is_same_or_ancestor;
use crate::index::event::ChangeEvent;
use crate::index::set::IndexSet;

/// 監視のスレッドが、索引のワーカーへ送るメッセージ。
#[derive(Clone, Debug)]
pub enum WatchMessage {
    /// 変更イベントの塊。 索引のワーカーが、すべてのインデックスに適用する。
    Events(Vec<ChangeEvent>),
    /// `scope` 配下の再走査の要求（溢れ、回復）。 ワーカーが、該当するインデックスの走査の要求にする。
    Rescan {
        /// 範囲（報告用のパス）。
        scope: String,
    },
    /// 利用者に示す警告。
    Diag(crate::common::diag::Diag),
    /// 監視の対象（`scope`）に起きた警告。 ワーカーが、対象を含むインデックスの名前を、詳細に加える（WATCH-18）。
    ScopedDiag {
        /// 対象のパス（報告用）。
        scope: String,
        /// 警告。
        diag: crate::common::diag::Diag,
    },
}

/// 監視と走査が発行する診断の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchDiag {
    /// 自動反映を止めた（永続的な失敗、または再試行の上限）。 詳細は OS のエラー番号。
    Disabled,
    /// 対象ディレクトリが存在しない。
    RootGone,
    /// 対象ディレクトリが戻った。
    RootBack,
    /// アクセスできないフォルダーがある（件数。 すべてのインデックスの、最新の走査の合計）。
    AccessDenied,
    /// アクセスできないフォルダーが、なくなった（`AccessDenied` の解消）。
    AccessDeniedCleared,
    /// 読めずに飛ばしたフォルダー 1 件（詳細はパス。 ログ専用。 `watcher-scanner/4.5`）。
    SkippedFolder,
}

impl DiagKind for WatchDiag {
    fn id(self) -> &'static str {
        match self {
            Self::Disabled => "watch.disabled",
            Self::RootGone => "watch.root_gone",
            Self::RootBack => "watch.root_back",
            Self::AccessDenied => "scan.access_denied",
            Self::AccessDeniedCleared => "scan.access_denied_cleared",
            Self::SkippedFolder => "scan.skipped_folder",
        }
    }

    fn severity(self) -> Severity {
        match self {
            Self::AccessDeniedCleared | Self::SkippedFolder => Severity::Info,
            _ => Severity::Warn,
        }
    }

    fn resolves(self) -> Option<&'static str> {
        match self {
            Self::AccessDeniedCleared => Some("scan.access_denied"),
            _ => None,
        }
    }

    /// 読めないフォルダーは、権限の問題で、利用者が対応できないことが多い（どのフォルダーかは、画面に示さず、ログに残す）。 一度示せば、外す。
    fn auto_dismiss(self) -> bool {
        matches!(self, Self::AccessDenied)
    }

    fn log_only(self) -> bool {
        matches!(self, Self::SkippedFolder)
    }

    fn message(self) -> &'static str {
        match self {
            Self::Disabled => {
                "Automatic updates are off for a folder. Use the rebuild command to refresh it."
            }
            Self::RootGone => {
                "A watched folder does not exist. Its files were removed from the index."
            }
            Self::RootBack => "A watched folder is back. It is being scanned again.",
            Self::AccessDenied => "Some folders could not be read and were skipped.",
            Self::AccessDeniedCleared => "All folders can be read now.",
            Self::SkippedFolder => "A folder could not be read and was skipped.",
        }
    }
}

/// 除外されたフォルダーの配下か（すべての、そのパスを含む定義が、除外している場合だけ真）。
/// 通知を捨てる判定に使う。 1 つでも除外していない定義があれば、通知を渡す。
#[must_use]
pub fn is_pruned_by_all(set: &IndexSet, path: &str) -> bool {
    let mut any_cover = false;
    for i in 0..set.len() {
        for def in set.definitions(i) {
            if def.covers(path) {
                any_cover = true;
                if !def.is_pruned(path) {
                    return false;
                }
            }
        }
    }
    any_cover
}

/// 範囲に重なる定義を持つインデックスの番号。
#[must_use]
pub fn indexes_for_scope(set: &IndexSet, scope: &str) -> Vec<usize> {
    (0..set.len())
        .filter(|&i| {
            set.definitions(i).iter().any(|d| {
                is_same_or_ancestor(d.root(), scope) || is_same_or_ancestor(scope, d.root())
            })
        })
        .collect()
}

#[cfg(test)]
mod diff_tests;
