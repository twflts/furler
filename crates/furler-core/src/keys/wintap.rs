//! Win の単独押しの再送への対処（`keybindings-modes/6.13`）。
//!
//! Emacs のキーボード フックは、前面のとき Win の押下を飲み込む。 Win を押して離すまでの間に、他のキーが Emacs へ届かないと、
//! Emacs は、離した直後に、Win の押下と離しを `SendInput` で再送する（スタート メニューを開くため）。 Furler が呼び出しキー
//! （`Win+A`）を飲み込むと、この再送が起き、スタート メニューが開く。 本モジュールは、再送の検出と、対処の判定を行う。
//! OS を呼ばない純粋な状態機械で、注入と時刻は、呼び出し側が渡す。

/// Win の仮想キー コード（左、右）。
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;

/// 実際の Win の離しの後、再送された Win の押下を、再送とみなす時間（ミリ秒）の既定。 実機のログでは、同じミリ秒に届いた。
/// 再送する側（Emacs）が、処理で遅れると、離しから再送までが延びる。 設定 `[hotkey] win_tap_window_ms` で変えられる。
pub const WIN_TAP_WINDOW_MS: u32 = 200;
/// `win_tap_window_ms` の範囲（ミリ秒）。 下限は、同じミリ秒の再送を取り逃がさない値、上限は、利用者が次に Win を押す
/// 操作を、再送と取り違えないための値。
pub const WIN_TAP_WINDOW_RANGE_MS: std::ops::RangeInclusive<i64> = 10..=2000;

/// 対処の方式（設定 `[hotkey] win_tap_guard`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WinTapMode {
    /// 何もしない。
    #[default]
    Off,
    /// 再送された Win の押下と離しを、飲み込む。
    Swallow,
    /// 再送された Win の押下のとき、マスク キーを注入する。 順序は保証できない（実験的）。
    Mask,
}

impl WinTapMode {
    /// 設定の値から作る。 大文字小文字を区別しない。 未知の値は `None`。
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "swallow" => Some(Self::Swallow),
            "mask" => Some(Self::Mask),
            _ => None,
        }
    }
}

/// 入力 1 つに対する、対処の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardAction {
    /// 何もしない（そのまま渡す）。
    Pass,
    /// この入力を飲み込む。
    Swallow,
    /// この入力は渡し、マスク キーを注入する。
    Mask,
}

/// Win の単独押しの再送の検出器。
#[derive(Clone, Debug, Default)]
pub struct WinTapGuard {
    mode: WinTapMode,
    /// 再送とみなす時間（ミリ秒）。
    window_ms: u32,
    /// Win を押している間に、呼び出しキーが成立した。
    fired_in_hold: bool,
    /// 成立した Win の押下の後、実際の Win の離しを受け取った時刻。
    armed_at: Option<u32>,
    /// 飲み込んだ再送の押下に対応する離しを、待っている。
    swallowing_up: bool,
}

impl WinTapGuard {
    /// 方式を指定して作る。 再送とみなす時間は、既定（`WIN_TAP_WINDOW_MS`）。
    #[must_use]
    pub const fn new(mode: WinTapMode) -> Self {
        Self {
            mode,
            window_ms: WIN_TAP_WINDOW_MS,
            fired_in_hold: false,
            armed_at: None,
            swallowing_up: false,
        }
    }

    /// 方式と、再送とみなす時間（ミリ秒）を替え、途中の状態を捨てる。
    pub fn configure(&mut self, mode: WinTapMode, window_ms: u32) {
        *self = Self::new(mode);
        self.window_ms = window_ms;
    }

    /// Win を押している間に、呼び出しキーが成立したことを知らせる。
    pub fn on_fire_with_win(&mut self) {
        self.fired_in_hold = true;
    }

    /// Win のキーの入力 1 つを判定する。 Win 以外のキーは、`Pass`。
    /// `injected` は、プログラムが注入した入力。 `time_ms` は、入力の時刻（`KBDLLHOOKSTRUCT::time`）。
    pub fn on_win_event(
        &mut self,
        vk: u32,
        down: bool,
        injected: bool,
        time_ms: u32,
    ) -> GuardAction {
        if self.mode == WinTapMode::Off || !matches!(vk, VK_LWIN | VK_RWIN) {
            return GuardAction::Pass;
        }
        match (injected, down) {
            // 実際の離し: 成立した押下の後なら、再送を待つ。
            (false, false) => {
                self.armed_at = self.fired_in_hold.then_some(time_ms);
                self.fired_in_hold = false;
                self.swallowing_up = false;
                GuardAction::Pass
            }
            // 新しい実際の押下: 前の押下の状態（離しを取り逃がして残ったもの）を捨てる。 離しの取りこぼしで、後の単独の
            // Win の押下が、再送と取り違えられない（全体レビュー KEY-05）。
            (false, true) => {
                self.fired_in_hold = false;
                self.armed_at = None;
                self.swallowing_up = false;
                GuardAction::Pass
            }
            // 再送された押下: 待っている間に届いたものだけを対象にする。
            (true, true) => {
                let in_window = self
                    .armed_at
                    .is_some_and(|t| time_ms.wrapping_sub(t) <= self.window_ms);
                self.armed_at = None;
                if !in_window {
                    return GuardAction::Pass;
                }
                if self.mode == WinTapMode::Swallow {
                    self.swallowing_up = true;
                    GuardAction::Swallow
                } else {
                    GuardAction::Mask
                }
            }
            (true, false) => {
                if self.swallowing_up {
                    self.swallowing_up = false;
                    GuardAction::Swallow
                } else {
                    GuardAction::Pass
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LWIN: u32 = 0x5B;
    const RWIN: u32 = 0x5C;
    const A: u32 = 0x41;

    fn armed(mode: WinTapMode) -> WinTapGuard {
        let mut g = WinTapGuard::new(mode);
        g.on_fire_with_win();
        assert_eq!(g.on_win_event(LWIN, false, false, 1_000), GuardAction::Pass);
        g
    }

    #[test]
    fn keybindings_modes_6_13_parse_accepts_three_values_case_insensitively() {
        assert_eq!(WinTapMode::parse("off"), Some(WinTapMode::Off));
        assert_eq!(WinTapMode::parse(" Swallow "), Some(WinTapMode::Swallow));
        assert_eq!(WinTapMode::parse("MASK"), Some(WinTapMode::Mask));
        assert_eq!(WinTapMode::parse(""), None);
        assert_eq!(WinTapMode::parse("on"), None);
        assert_eq!(WinTapMode::default(), WinTapMode::Off);
    }

    #[test]
    fn keybindings_modes_6_13_swallow_drops_the_resent_win_down_and_up() {
        let mut g = armed(WinTapMode::Swallow);
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_000),
            GuardAction::Swallow
        );
        assert_eq!(
            g.on_win_event(LWIN, false, true, 1_001),
            GuardAction::Swallow
        );
        // 対応する離しは 1 回だけ。 次の注入された離しは、渡す。
        assert_eq!(g.on_win_event(LWIN, false, true, 1_002), GuardAction::Pass);
    }

    #[test]
    fn keybindings_modes_6_13_mask_injects_on_the_resent_down_and_passes_the_events() {
        let mut g = armed(WinTapMode::Mask);
        assert_eq!(g.on_win_event(RWIN, true, true, 1_000), GuardAction::Mask);
        assert_eq!(g.on_win_event(RWIN, false, true, 1_001), GuardAction::Pass);
    }

    #[test]
    fn keybindings_modes_6_13_off_and_other_keys_never_act() {
        let mut g = WinTapGuard::new(WinTapMode::Off);
        g.on_fire_with_win();
        assert_eq!(g.on_win_event(LWIN, false, false, 0), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, true, true, 0), GuardAction::Pass);
        let mut g = armed(WinTapMode::Swallow);
        assert_eq!(g.on_win_event(A, true, true, 1_000), GuardAction::Pass);
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_000),
            GuardAction::Swallow
        );
    }

    #[test]
    fn keybindings_modes_6_13_without_a_fire_in_the_hold_the_resend_passes() {
        // 呼び出しキーが成立していない Win の単独押し（利用者が、スタート メニューを開く操作）は、妨げない。
        let mut g = WinTapGuard::new(WinTapMode::Swallow);
        assert_eq!(g.on_win_event(LWIN, false, false, 1_000), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, true, true, 1_000), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, false, true, 1_001), GuardAction::Pass);
    }

    #[test]
    fn keybindings_modes_6_13_the_window_is_200_ms_and_a_resend_is_handled_once() {
        let mut g = armed(WinTapMode::Swallow);
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_000 + WIN_TAP_WINDOW_MS),
            GuardAction::Swallow
        );
        let mut g = armed(WinTapMode::Swallow);
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_000 + WIN_TAP_WINDOW_MS + 1),
            GuardAction::Pass
        );
        // 2 回目の注入された押下は、待ちが解けているため、渡す。
        let mut g = armed(WinTapMode::Mask);
        assert_eq!(g.on_win_event(LWIN, true, true, 1_000), GuardAction::Mask);
        assert_eq!(g.on_win_event(LWIN, true, true, 1_001), GuardAction::Pass);
    }

    #[test]
    fn keybindings_modes_6_13_the_fire_flag_is_consumed_by_the_release() {
        let mut g = armed(WinTapMode::Swallow);
        // 再送を処理した後、成立なしの Win の押下と離しは、対象にしない。
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_000),
            GuardAction::Swallow
        );
        assert_eq!(
            g.on_win_event(LWIN, false, true, 1_000),
            GuardAction::Swallow
        );
        assert_eq!(g.on_win_event(LWIN, true, false, 5_000), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, false, false, 5_100), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, true, true, 5_100), GuardAction::Pass);
    }

    #[test]
    fn keybindings_modes_6_13_time_wraps_and_set_mode_clears_the_state() {
        let mut g = WinTapGuard::new(WinTapMode::Swallow);
        g.on_fire_with_win();
        assert_eq!(
            g.on_win_event(LWIN, false, false, u32::MAX - 10),
            GuardAction::Pass
        );
        assert_eq!(g.on_win_event(LWIN, true, true, 20), GuardAction::Swallow);
        let mut g = armed(WinTapMode::Swallow);
        g.configure(WinTapMode::Swallow, WIN_TAP_WINDOW_MS);
        assert_eq!(g.on_win_event(LWIN, true, true, 1_000), GuardAction::Pass);
    }

    /// 再送とみなす時間は、設定で変えられる。 境界は含む（`<=`）。 設定の時間より遅い再送は、渡す。 `configure` は、状態を捨てる。
    #[test]
    fn keybindings_modes_6_13_the_window_is_configurable() {
        for window in [10u32, 200, 500, 2_000] {
            let mut g = WinTapGuard::new(WinTapMode::Swallow);
            g.configure(WinTapMode::Swallow, window);
            g.on_fire_with_win();
            assert_eq!(g.on_win_event(LWIN, false, false, 1_000), GuardAction::Pass);
            assert_eq!(
                g.on_win_event(LWIN, true, true, 1_000 + window),
                GuardAction::Swallow,
                "{window} ms: 境界は含む"
            );
            let mut g = WinTapGuard::new(WinTapMode::Swallow);
            g.configure(WinTapMode::Swallow, window);
            g.on_fire_with_win();
            g.on_win_event(LWIN, false, false, 1_000);
            assert_eq!(
                g.on_win_event(LWIN, true, true, 1_000 + window + 1),
                GuardAction::Pass,
                "{window} ms: 超えたら渡す"
            );
        }
        // 既定より長くすると、既定の 200 ms を超えた再送も飲み込む。
        let mut g = WinTapGuard::new(WinTapMode::Swallow);
        g.configure(WinTapMode::Swallow, 500);
        g.on_fire_with_win();
        g.on_win_event(LWIN, false, false, 1_000);
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_400),
            GuardAction::Swallow
        );
        assert_eq!(WIN_TAP_WINDOW_MS, 200);
        assert!(WIN_TAP_WINDOW_RANGE_MS.contains(&i64::from(WIN_TAP_WINDOW_MS)));
    }

    #[test]
    fn keybindings_modes_6_13_a_lost_resent_up_does_not_leak_into_the_next_hold() {
        let mut g = armed(WinTapMode::Swallow);
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_000),
            GuardAction::Swallow
        );
        // 再送された離しが届かないまま、次の Win の押下と、実際の離しが来る。
        assert_eq!(g.on_win_event(LWIN, true, false, 9_000), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, false, false, 9_100), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, false, true, 9_101), GuardAction::Pass);
    }

    /// 実際の Win の離しを取り逃がしても、後の単独の押しと離しは、再送の待ちにならない（全体レビュー KEY-05）。
    #[test]
    fn keybindings_modes_6_13_a_missed_win_release_does_not_make_a_later_lone_tap_armed() {
        let mut g = WinTapGuard::new(WinTapMode::Swallow);
        g.on_fire_with_win(); // Win+A が成立。 実際の離しは、取り逃がす。
        assert_eq!(g.on_win_event(LWIN, true, false, 60_000), GuardAction::Pass);
        assert_eq!(
            g.on_win_event(LWIN, false, false, 60_050),
            GuardAction::Pass
        );
        // 単独の押しの直後に届いた、注入された押下は、再送でないため、渡す。
        assert_eq!(g.on_win_event(LWIN, true, true, 60_060), GuardAction::Pass);
    }

    /// 飲み込んだ再送の離しの待ちも、新しい実際の押下で、捨てる。
    #[test]
    fn keybindings_modes_6_13_a_new_real_press_clears_the_wait_for_a_resent_release() {
        let mut g = armed(WinTapMode::Swallow);
        assert_eq!(
            g.on_win_event(LWIN, true, true, 1_000),
            GuardAction::Swallow
        );
        assert_eq!(g.on_win_event(LWIN, true, false, 5_000), GuardAction::Pass);
        assert_eq!(g.on_win_event(LWIN, false, true, 5_010), GuardAction::Pass);
    }
}
