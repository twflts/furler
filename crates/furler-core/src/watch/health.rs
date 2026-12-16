//! 監視の状態遷移（`watcher-scanner/2.1`〜`2.6`）。
//!
//! 遷移は、状態と入力と時刻から、新しい状態と動作を返す関数である。 OS のハンドルと時計には触れない。

use std::time::{Duration, Instant};

/// 再試行の間隔と、対象の存在の確認の間隔。
pub const RETRY_INTERVAL: Duration = Duration::from_secs(10);
/// 再試行の回数の上限（最初の失敗の後）。
pub const MAX_RETRIES: u8 = 3;

/// 監視 1 つの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootState {
    /// 開こうとしている。 `retries` は、これまでの再試行の回数。 `rescan` が真なら、開けた後に再走査を要求する。
    Starting {
        /// 開けた後に再走査を要求するか（回復の場合）。
        rescan: bool,
        /// これまでの再試行の回数。
        retries: u8,
    },
    /// 監視している。 `retries` は、データを受け取れていない間の、読み取りの失敗の回数（データを受け取ると 0）。
    Watching {
        /// 読み取りの失敗の回数。
        retries: u8,
    },
    /// 一時的な失敗の後の待機。 `attempt` は、次の再試行の番号（1 から）。
    Retrying {
        /// 次の再試行の番号。
        attempt: u8,
        /// 再試行の時刻。
        due: Instant,
    },
    /// 対象が存在しない。 `next_check` に、存在を確認する。
    Gone {
        /// 次の存在の確認の時刻。
        next_check: Instant,
    },
    /// 自動反映を止めた（永続的な失敗、または再試行の上限）。
    Disabled,
}

impl RootState {
    /// 起動時の状態。
    #[must_use]
    pub fn initial() -> Self {
        Self::Starting {
            rescan: false,
            retries: 0,
        }
    }

    /// 自動反映が止まっている（または、再試行を待っている）か。 この間の変更は、拾われていない。
    #[must_use]
    pub fn is_degraded(&self) -> bool {
        matches!(
            self,
            Self::Retrying { .. } | Self::Gone { .. } | Self::Disabled
        )
    }

    /// 次に起きるべき時刻（待機の期限）。 なければ、無期限に待つ。
    #[must_use]
    pub fn due(&self) -> Option<Instant> {
        match self {
            Self::Retrying { due, .. } => Some(*due),
            Self::Gone { next_check } => Some(*next_check),
            _ => None,
        }
    }
}

/// OS のエラーの分類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    /// 再試行しても直らない。
    Permanent,
    /// 対象が見つからない。
    Gone,
    /// 一時的。
    Transient,
}

/// 状態遷移への入力。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthInput {
    /// 監視を開けた。
    Opened,
    /// 監視を開けなかった。 `root_exists` は、直後に確認した対象の存在。
    OpenFailed {
        /// OS のエラー番号。
        code: u32,
        /// 対象ディレクトリが存在するか。
        root_exists: bool,
    },
    /// 読み取りが失敗した。
    ReadFailed {
        /// OS のエラー番号。
        code: u32,
        /// 対象ディレクトリが存在するか。
        root_exists: bool,
    },
    /// 通知が溢れた（0 バイトの成功、または `ERROR_NOTIFY_ENUM_DIR`）。
    Overflow,
    /// 通知のデータ（1 バイト以上）を受け取った。 読み取りが回復したため、再試行の回数を戻す。
    DataReceived,
    /// 存在の確認の結果（`CheckRoot` への応答）。
    RootExists(bool),
    /// 時間が経った（待機の期限）。
    TimerDue,
}

/// 状態遷移が求める動作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthAction {
    /// 監視を（再び）開く。
    OpenWatch,
    /// ハンドルを閉じる。
    CloseWatch,
    /// 対象の再走査を要求する。
    StartRescan,
    /// 自動反映を止めたことを警告する（OS のエラー番号）。
    WarnDisabled(u32),
    /// 対象が存在しないことを警告する。
    WarnGone,
    /// 対象が戻ったことを知らせる。
    NoteBack,
    /// 対象の配下の削除を、索引に通知する。
    RemoveRoot,
    /// 対象の存在を確認し、結果を `RootExists` で入力する。
    CheckRoot,
    /// 期限を設定する（待機のタイムアウト）。
    ArmTimer(Instant),
}

/// OS のエラー番号を分類する。 永続: アクセス拒否（5）、機能なし（1）、不正なパラメーター（87）、不正な名前（123）。
/// 消失: ファイルまたはパスが見つからない（2、3）。 それ以外は一時的。
#[must_use]
pub fn classify_os_error(code: u32) -> ErrorClass {
    match code {
        1 | 5 | 87 | 123 => ErrorClass::Permanent,
        2 | 3 => ErrorClass::Gone,
        _ => ErrorClass::Transient,
    }
}

/// 失敗への対応を決める。 対象が存在しなければ、エラーの番号に依らず、消失とする（削除時の番号に依存しないため）。
fn on_failure(
    code: u32,
    root_exists: bool,
    retries: u8,
    now: Instant,
) -> (RootState, Vec<HealthAction>) {
    if !root_exists {
        let next = now + RETRY_INTERVAL;
        return (
            RootState::Gone { next_check: next },
            vec![
                HealthAction::CloseWatch,
                HealthAction::RemoveRoot,
                HealthAction::WarnGone,
                HealthAction::ArmTimer(next),
            ],
        );
    }
    match classify_os_error(code) {
        ErrorClass::Permanent => (
            RootState::Disabled,
            vec![HealthAction::CloseWatch, HealthAction::WarnDisabled(code)],
        ),
        ErrorClass::Gone | ErrorClass::Transient => {
            if retries >= MAX_RETRIES {
                (
                    RootState::Disabled,
                    vec![HealthAction::CloseWatch, HealthAction::WarnDisabled(code)],
                )
            } else {
                let due = now + RETRY_INTERVAL;
                (
                    RootState::Retrying {
                        attempt: retries + 1,
                        due,
                    },
                    vec![HealthAction::CloseWatch, HealthAction::ArmTimer(due)],
                )
            }
        }
    }
}

/// 状態遷移。 該当しない入力は、状態を変えず、動作もない。
#[must_use]
pub fn step(state: RootState, input: HealthInput, now: Instant) -> (RootState, Vec<HealthAction>) {
    use HealthAction::{ArmTimer, CheckRoot, NoteBack, OpenWatch, StartRescan};
    match (state, input) {
        (RootState::Starting { rescan, retries }, HealthInput::Opened) => (
            RootState::Watching { retries },
            if rescan { vec![StartRescan] } else { vec![] },
        ),
        (RootState::Starting { retries, .. }, HealthInput::OpenFailed { code, root_exists }) => {
            on_failure(code, root_exists, retries, now)
        }
        // 開けても、読み取りが毎回失敗する場合に、再試行の回数を数える（`DataReceived` で 0 に戻る。 全体レビュー W6）。
        (RootState::Watching { retries }, HealthInput::ReadFailed { code, root_exists }) => {
            on_failure(code, root_exists, retries, now)
        }
        (RootState::Watching { .. }, HealthInput::DataReceived) => {
            (RootState::Watching { retries: 0 }, vec![])
        }
        (RootState::Watching { retries }, HealthInput::Overflow) => {
            (RootState::Watching { retries }, vec![StartRescan])
        }
        (RootState::Retrying { attempt, due }, HealthInput::TimerDue) if now >= due => (
            RootState::Starting {
                rescan: true,
                retries: attempt,
            },
            vec![OpenWatch],
        ),
        (RootState::Gone { next_check }, HealthInput::TimerDue) if now >= next_check => {
            (state, vec![CheckRoot])
        }
        (RootState::Gone { .. }, HealthInput::RootExists(true)) => (
            RootState::Starting {
                rescan: true,
                retries: 0,
            },
            vec![NoteBack, OpenWatch],
        ),
        (RootState::Gone { .. }, HealthInput::RootExists(false)) => {
            let next = now + RETRY_INTERVAL;
            (RootState::Gone { next_check: next }, vec![ArmTimer(next)])
        }
        _ => (state, vec![]),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn watcher_2_6_only_retrying_gone_and_disabled_are_degraded() {
        let now = Instant::now();
        assert!(!RootState::initial().is_degraded());
        assert!(!RootState::Watching { retries: 2 }.is_degraded());
        assert!(
            RootState::Retrying {
                attempt: 1,
                due: now
            }
            .is_degraded()
        );
        assert!(RootState::Gone { next_check: now }.is_degraded());
        assert!(RootState::Disabled.is_degraded());
    }

    use super::*;

    fn t0() -> Instant {
        Instant::now()
    }

    fn fail(code: u32, exists: bool) -> HealthInput {
        HealthInput::OpenFailed {
            code,
            root_exists: exists,
        }
    }

    #[test]
    fn watcher_scanner_2_3_error_classification() {
        for c in [5, 1, 123, 87] {
            assert_eq!(classify_os_error(c), ErrorClass::Permanent, "{c}");
        }
        for c in [2, 3] {
            assert_eq!(classify_os_error(c), ErrorClass::Gone, "{c}");
        }
        for c in [0, 4, 21, 1450, 1117] {
            assert_eq!(classify_os_error(c), ErrorClass::Transient, "{c}");
        }
    }

    #[test]
    fn watcher_scanner_2_1_open_success_and_recovery_rescan() {
        let now = t0();
        let (s, a) = step(RootState::initial(), HealthInput::Opened, now);
        assert_eq!((s, a), (RootState::Watching { retries: 0 }, vec![]));
        let (s, a) = step(
            RootState::Starting {
                rescan: true,
                retries: 2,
            },
            HealthInput::Opened,
            now,
        );
        assert_eq!(
            (s, a),
            (
                RootState::Watching { retries: 2 },
                vec![HealthAction::StartRescan]
            )
        );
    }

    #[test]
    fn watcher_scanner_2_1_overflow_keeps_watching_and_requests_a_rescan() {
        let now = t0();
        let (s, a) = step(
            RootState::Watching { retries: 0 },
            HealthInput::Overflow,
            now,
        );
        assert_eq!(
            (s, a),
            (
                RootState::Watching { retries: 0 },
                vec![HealthAction::StartRescan]
            )
        );
    }

    #[test]
    fn watcher_scanner_2_3_transient_failures_retry_every_10_seconds_and_disable_after_three_retries()
     {
        let mut now = t0();
        let mut state = RootState::initial();
        for expected_attempt in 1..=3u8 {
            let (s, a) = step(state, fail(21, true), now);
            let due = now + RETRY_INTERVAL;
            assert_eq!(
                s,
                RootState::Retrying {
                    attempt: expected_attempt,
                    due
                }
            );
            assert_eq!(
                a,
                vec![HealthAction::CloseWatch, HealthAction::ArmTimer(due)]
            );
            // 期限の前は、何も起きない。
            assert_eq!(step(s, HealthInput::TimerDue, now), (s, vec![]));
            now = due;
            let (s2, a2) = step(s, HealthInput::TimerDue, now);
            assert_eq!(
                s2,
                RootState::Starting {
                    rescan: true,
                    retries: expected_attempt
                }
            );
            assert_eq!(a2, vec![HealthAction::OpenWatch]);
            state = s2;
        }
        let (s, a) = step(state, fail(21, true), now);
        assert_eq!(s, RootState::Disabled);
        assert_eq!(
            a,
            vec![HealthAction::CloseWatch, HealthAction::WarnDisabled(21)]
        );
    }

    #[test]
    fn watcher_scanner_2_4_permanent_errors_disable_immediately() {
        let now = t0();
        for code in [5u32, 1, 123, 87] {
            let (s, a) = step(RootState::initial(), fail(code, true), now);
            assert_eq!(s, RootState::Disabled);
            assert_eq!(
                a,
                vec![HealthAction::CloseWatch, HealthAction::WarnDisabled(code)]
            );
        }
        let (s, _) = step(
            RootState::Watching { retries: 0 },
            HealthInput::ReadFailed {
                code: 5,
                root_exists: true,
            },
            now,
        );
        assert_eq!(s, RootState::Disabled);
    }

    #[test]
    fn watcher_scanner_2_5_a_missing_root_is_gone_regardless_of_the_error_number() {
        let now = t0();
        for code in [5u32, 2, 3, 21, 0] {
            for input in [
                fail(code, false),
                HealthInput::ReadFailed {
                    code,
                    root_exists: false,
                },
            ] {
                let state = if matches!(input, HealthInput::ReadFailed { .. }) {
                    RootState::Watching { retries: 0 }
                } else {
                    RootState::initial()
                };
                let (s, a) = step(state, input, now);
                let next = now + RETRY_INTERVAL;
                assert_eq!(s, RootState::Gone { next_check: next }, "{code}");
                assert_eq!(
                    a,
                    vec![
                        HealthAction::CloseWatch,
                        HealthAction::RemoveRoot,
                        HealthAction::WarnGone,
                        HealthAction::ArmTimer(next)
                    ]
                );
            }
        }
    }

    #[test]
    fn watcher_scanner_2_6_gone_checks_every_10_seconds_and_resumes_with_a_rescan() {
        let now = t0();
        let gone = RootState::Gone {
            next_check: now + RETRY_INTERVAL,
        };
        assert_eq!(step(gone, HealthInput::TimerDue, now), (gone, vec![]));
        let later = now + RETRY_INTERVAL;
        assert_eq!(
            step(gone, HealthInput::TimerDue, later),
            (gone, vec![HealthAction::CheckRoot])
        );
        let (s, a) = step(gone, HealthInput::RootExists(false), later);
        assert_eq!(
            s,
            RootState::Gone {
                next_check: later + RETRY_INTERVAL
            }
        );
        assert_eq!(a, vec![HealthAction::ArmTimer(later + RETRY_INTERVAL)]);
        let (s, a) = step(gone, HealthInput::RootExists(true), later);
        assert_eq!(
            s,
            RootState::Starting {
                rescan: true,
                retries: 0
            }
        );
        assert_eq!(a, vec![HealthAction::NoteBack, HealthAction::OpenWatch]);
        // 戻った後に開けると、再走査を要求する。
        let (s, a) = step(s, HealthInput::Opened, later);
        assert_eq!(
            (s, a),
            (
                RootState::Watching { retries: 0 },
                vec![HealthAction::StartRescan]
            )
        );
    }

    #[test]
    fn watcher_scanner_2_2_disabled_ignores_every_input() {
        let now = t0();
        for input in [
            HealthInput::Opened,
            fail(21, true),
            HealthInput::ReadFailed {
                code: 1,
                root_exists: true,
            },
            HealthInput::Overflow,
            HealthInput::RootExists(true),
            HealthInput::TimerDue,
        ] {
            assert_eq!(
                step(RootState::Disabled, input, now),
                (RootState::Disabled, vec![])
            );
        }
    }

    #[test]
    fn watcher_scanner_2_1_every_state_input_pair_is_total_and_unrelated_inputs_change_nothing() {
        let now = t0();
        let states = [
            RootState::initial(),
            RootState::Starting {
                rescan: true,
                retries: 3,
            },
            RootState::Watching { retries: 0 },
            RootState::Retrying {
                attempt: 2,
                due: now,
            },
            RootState::Gone { next_check: now },
            RootState::Disabled,
        ];
        let inputs = [
            HealthInput::Opened,
            fail(21, true),
            fail(21, false),
            HealthInput::ReadFailed {
                code: 21,
                root_exists: true,
            },
            HealthInput::ReadFailed {
                code: 21,
                root_exists: false,
            },
            HealthInput::Overflow,
            HealthInput::RootExists(true),
            HealthInput::RootExists(false),
            HealthInput::TimerDue,
        ];
        for s in states {
            for i in inputs {
                let _ = step(s, i, now);
            }
        }
        // 溢れは、監視中だけが再走査を起こす。
        assert!(
            step(RootState::initial(), HealthInput::Overflow, now)
                .1
                .is_empty()
        );
        assert!(
            step(
                RootState::Retrying {
                    attempt: 1,
                    due: now
                },
                HealthInput::Overflow,
                now
            )
            .1
            .is_empty()
        );
        assert_eq!(RootState::Watching { retries: 0 }.due(), None);
        assert_eq!(RootState::Gone { next_check: now }.due(), Some(now));
        assert_eq!(
            RootState::Retrying {
                attempt: 1,
                due: now
            }
            .due(),
            Some(now)
        );
    }

    /// 開くのは成功し、読み取りが毎回失敗するとき、再試行の回数を数えて、上限で止める（全体レビュー W6）。
    #[test]
    fn watcher_scanner_2_3_repeated_read_failures_after_a_successful_open_disable_the_watch() {
        let mut now = t0();
        let mut state = RootState::initial();
        let read_failed = HealthInput::ReadFailed {
            code: 1450,
            root_exists: true,
        };
        for attempt in 1..=MAX_RETRIES {
            state = step(state, HealthInput::Opened, now).0;
            let (s, _) = step(state, read_failed, now);
            assert!(
                matches!(s, RootState::Retrying { attempt: a, .. } if a == attempt),
                "{s:?}"
            );
            now += RETRY_INTERVAL;
            state = step(s, HealthInput::TimerDue, now).0;
        }
        state = step(state, HealthInput::Opened, now).0;
        assert_eq!(step(state, read_failed, now).0, RootState::Disabled);
    }

    /// データを受け取ると、読み取りの失敗の回数を戻す。
    #[test]
    fn watcher_scanner_2_3_receiving_data_resets_the_read_failure_count() {
        let now = t0();
        let (s, a) = step(
            RootState::Watching { retries: 2 },
            HealthInput::DataReceived,
            now,
        );
        assert_eq!((s, a), (RootState::Watching { retries: 0 }, vec![]));
    }
}
