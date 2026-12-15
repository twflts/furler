//! フックで受け取る呼び出しキーの判定（`keybindings-modes/6.8`）。
//!
//! OS を呼ばない状態機械である。 低レベル キーボード フックの手続き（`furler-win`）が、1 つの入力ごとに
//! [`HookMatcher::on_event`] を呼び、結果に従って、入力を飲み込む、画面へ通知する、マスク キーを注入する。
//! 修飾キーの状態は、呼び出し側が OS から求めて渡す（左右は区別しない）。

use super::chord::Mods;

/// フックで受け取るキー。 `vk` は仮想キー コード。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HookKey {
    /// 仮想キー コード。
    pub vk: u32,
    /// 押されていなければならない修飾キー（完全に一致する必要がある）。
    pub mods: Mods,
}

/// フックに届いた入力。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// 仮想キー コード。
    pub vk: u32,
    /// 押下なら真、離しなら偽。
    pub down: bool,
    /// プログラムが注入した入力（Furler のマスク キーを含む）なら真。
    pub injected: bool,
}

/// 判定の結果。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HookDecision {
    /// 真なら、OS と他のアプリケーションへ渡さない。
    pub swallow: bool,
    /// 呼び出しキーが成立したとき、その番号（`HookMatcher::new` に渡した順）。 繰り返しの押下では `None`。
    pub fire: Option<usize>,
    /// 真なら、マスク キーを注入する（Win を離したとき、スタート メニューを開かせないため。 要件 6.7）。
    pub mask: bool,
}

/// 呼び出しキーの判定。
#[derive(Clone, Debug, Default)]
pub struct HookMatcher {
    keys: Vec<HookKey>,
    /// 押下を飲み込み、離しをまだ見ていないキーの仮想キー コード。
    swallowed: Vec<u32>,
}

impl HookMatcher {
    /// 受け取るキーの表で作る。
    #[must_use]
    pub fn new(keys: &[HookKey]) -> Self {
        Self {
            keys: keys.to_vec(),
            swallowed: Vec::new(),
        }
    }

    /// 受け取るキーの表を替える。 飲み込み中の状態は、捨てる。
    pub fn set_keys(&mut self, keys: &[HookKey]) {
        self.keys = keys.to_vec();
        self.swallowed.clear();
    }

    /// 呼び出しキーの判定に使う修飾キーを求める。 `os` は OS の状態、`tracked` は `ModTracker` の記録。
    /// 記録は、呼び出しキーが必要とする修飾キーの不足を補うためだけに使う。 次の順に判定する（記録が残った、不要な修飾キーが、
    /// 一致を妨げず、登録の順に、結果が変わらないようにする。 全体レビュー KEY-04）。
    /// (1) `os` に、ちょうど一致する呼び出しキーがあれば、`os`。 (2) `os` に記録を足した結果に、ちょうど一致する呼び出しキーが
    /// あれば、その結果。 (3) 記録の一部を足して、ちょうど一致する呼び出しキーのうち、修飾キーの数が最も少ないものの修飾キー。
    /// どれもなければ `os`。
    #[must_use]
    pub fn complete(&self, vk: u32, os: Mods, tracked: Mods) -> Mods {
        let candidates = || self.keys.iter().filter(|k| k.vk == vk);
        if candidates().any(|k| k.mods == os) {
            return os;
        }
        let all = os.with(tracked);
        if candidates().any(|k| k.mods == all) {
            return all;
        }
        candidates()
            .filter(|k| os.with(tracked.intersect(k.mods)) == k.mods)
            .min_by_key(|k| k.mods.count())
            .map_or(os, |k| k.mods)
    }

    /// 修飾キーの状態を求める価値がある入力か（呼び出しキーの仮想キーか、飲み込み中のキー）。
    /// 偽なら、`on_event` は渡す結果を返す。 キー入力のたびに OS へ問い合わせないために使う。
    #[must_use]
    pub fn watches(&self, vk: u32) -> bool {
        self.swallowed.contains(&vk) || self.keys.iter().any(|k| k.vk == vk)
    }

    /// 1 つの入力を判定する。 `mods` は、この入力の時点で押されている修飾キー。
    pub fn on_event(&mut self, ev: KeyEvent, mods: Mods) -> HookDecision {
        // 注入された入力（Furler のマスク キーなど）は、判定しない。
        if ev.injected {
            return HookDecision::default();
        }
        if !ev.down {
            return match self.swallowed.iter().position(|v| *v == ev.vk) {
                Some(i) => {
                    self.swallowed.swap_remove(i);
                    HookDecision {
                        swallow: true,
                        ..HookDecision::default()
                    }
                }
                None => HookDecision::default(),
            };
        }
        let held = self.swallowed.iter().position(|v| *v == ev.vk);
        let matched = self
            .keys
            .iter()
            .position(|k| k.vk == ev.vk && k.mods == mods);
        match (matched, held) {
            // 繰り返しの押下: 飲み込むだけで、再び通知しない（`MOD_NOREPEAT` と同じ）。
            (Some(_), Some(_)) => HookDecision {
                swallow: true,
                ..HookDecision::default()
            },
            (Some(index), None) => {
                self.swallowed.push(ev.vk);
                HookDecision {
                    swallow: true,
                    fire: Some(index),
                    mask: mods.contains(Mods::WIN),
                }
            }
            // 修飾キーが違う押下。 離しを取りこぼして残った記録は、ここで捨てる。
            (None, Some(i)) => {
                self.swallowed.swap_remove(i);
                HookDecision::default()
            }
            (None, None) => HookDecision::default(),
        }
    }
}

/// Furler が注入するマスク キーの、拡張情報（`dwExtraInfo`）の印（"FURL"）。 0 でない値にして、Emacs などの再送（拡張情報が 0）
/// と区別する。
pub const EXTRA_MASK: usize = 0x4655_524C;

/// 再送の Win の押下から、再送のキーの押下までの時間の上限（ミリ秒）。 実機のログでは、1 ミリ秒だった。
pub const RESEND_WINDOW_MS: u32 = 50;

/// 他のアプリケーションのフックが、Win と呼び出しキーを注入し直した入力（再送）の検出器（`keybindings-modes/6.14`）。
///
/// Emacs のフックは、前面のとき、Win の押下を飲み込み、他のキーが届くと、Win とそのキーを `SendInput` で注入し直し、元のキーを
/// 飲み込む。 Emacs のフックが Furler のフックより先に呼ばれる（Windows は、後に設置したフックを先に呼ぶ。 Emacs が後に起動
/// した場合）と、Furler には、実際の入力が届かず、注入された Win とキーだけが届く。 注入された入力は、呼び出しキーとして判定しない
/// （`HookMatcher::on_event`）ため、成立しない。 この検出器は、注入された Win の押下の直後に、注入されたキーが届く形を、再送と
/// みなす。 注入したプログラムが、拡張情報（`dwExtraInfo`）に値を付けた入力（AutoHotkey など）は、再送とみなさない。
/// Emacs の注入は、拡張情報が 0 だった。 OS を呼ばない状態機械で、時刻は、呼び出し側が渡す。
#[derive(Clone, Debug, Default)]
pub struct ResendDetector {
    /// 注入された Win の押下を受け取った時刻。
    win_down_at: Option<u32>,
    /// 再送とみなした押下のキー。 対応する注入された離しを、再送とみなすため。
    resent_vk: Option<u32>,
}

/// 修飾キー（Shift、Ctrl、Alt、Win）の仮想キー コードか。
fn is_modifier_vk(vk: u32) -> bool {
    matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C)
}

impl ResendDetector {
    /// 何も受け取っていない状態で作る（静的な変数の初期化にも使える）。
    #[must_use]
    pub const fn new() -> Self {
        Self {
            win_down_at: None,
            resent_vk: None,
        }
    }

    /// 入力 1 つを受け取り、再送された呼び出しキー（の候補）なら真を返す。 `extra_zero` は、拡張情報が 0 か。 `time_ms` は入力の時刻。
    /// 修飾キーは、真にしない。
    pub fn observe(
        &mut self,
        vk: u32,
        down: bool,
        injected: bool,
        extra_zero: bool,
        time_ms: u32,
    ) -> bool {
        let plain = injected && extra_zero;
        if matches!(vk, 0x5B | 0x5C) {
            if plain && down {
                self.win_down_at = Some(time_ms);
            }
            return false;
        }
        if is_modifier_vk(vk) {
            return false;
        }
        if down {
            let resent = plain
                && self
                    .win_down_at
                    .is_some_and(|t| time_ms.wrapping_sub(t) <= RESEND_WINDOW_MS);
            self.resent_vk = resent.then_some(vk);
            resent
        } else if plain && self.resent_vk == Some(vk) {
            self.resent_vk = None;
            true
        } else {
            false
        }
    }

    /// `observe` に、拡張情報の値そのものを渡す版。 Furler 自身が注入した入力（`EXTRA_MASK`。 マスク キー）は、再送の
    /// 判定にも、状態にも使わない（使うと、直前の再送の記録が上書きされ、次の呼び出しが不発になる。 全体レビュー KEY-01）。
    pub fn observe_input(
        &mut self,
        vk: u32,
        down: bool,
        injected: bool,
        extra: usize,
        time_ms: u32,
    ) -> bool {
        if injected && extra == EXTRA_MASK {
            return false;
        }
        self.observe(vk, down, injected, extra == 0, time_ms)
    }

    /// 覚えている状態を、すべて捨てる（フックの設置と解除のとき）。
    pub fn clear(&mut self) {
        *self = Self::new();
    }
}

/// 修飾キーの押下を、覚えておく時間（ミリ秒）。 離しを取り逃がしたとき（画面のロック、昇格したウィンドウへの移動）に、
/// 押されたままの状態が残り続けないようにする。 実機のログでは、Win の押下から呼び出しキーまでが 0.2〜1.3 秒だった。
/// ほかに、修飾キーでない入力があれば、記録を捨てる（`ModTracker::on_input`）。
pub const TRACK_VALID_MS: u32 = 3_000;

/// フックが受け取った修飾キーの押下と離しから、押されている修飾キーを求める（`keybindings-modes/6.12`）。
///
/// 他のアプリケーションのキーボード フック（例: Emacs）が、修飾キーの押下を飲み込むと、OS のキー状態
/// （`GetAsyncKeyState`）に、押下が反映されない。 OS の状態だけで判定すると、そのアプリケーションの前面で、
/// 呼び出しキーの 1 回目が成立しない。 フックは、自分に届いた入力から、修飾キーを覚えて、OS の状態に足す。
/// 左右は区別しない（`Mods` は、左右を持たない）。 注入された入力も、実際のキーと同じに数える。
#[derive(Clone, Debug, Default)]
pub struct ModTracker {
    /// 押されている修飾キーの、仮想キー コードと、押下を受け取った時刻（`KBDLLHOOKSTRUCT::time`。 ミリ秒）。
    held: Vec<(u32, u32)>,
}

/// 修飾キーの仮想キー コードを、`Mods` にする。 修飾キーでなければ `None`。
fn modifier_of(vk: u32) -> Option<Mods> {
    match vk {
        0x10 | 0xA0 | 0xA1 => Some(Mods::SHIFT),
        0x11 | 0xA2 | 0xA3 => Some(Mods::CTRL),
        0x12 | 0xA4 | 0xA5 => Some(Mods::ALT),
        0x5B | 0x5C => Some(Mods::WIN),
        _ => None,
    }
}

impl ModTracker {
    /// 何も押されていない状態で作る（静的な変数の初期化にも使える）。
    #[must_use]
    pub const fn new() -> Self {
        Self { held: Vec::new() }
    }

    /// 入力 1 つを受け取る。 修飾キー以外は、無視する。 `time_ms` は、入力の時刻（ミリ秒。 1 周する値でよい）。
    pub fn observe(&mut self, vk: u32, down: bool, time_ms: u32) {
        if modifier_of(vk).is_none() {
            return;
        }
        self.held.retain(|(v, _)| *v != vk);
        if down {
            self.held.push((vk, time_ms));
        }
    }

    /// 入力 1 つを受け取り、記録を更新する。 呼び出しキーの判定の後に呼ぶ（判定は、この入力より前の記録で行う）。
    /// 修飾キーは、`observe` で覚える。 修飾キーでない、実際の入力（注入でない）の押下は、記録を捨てる。
    /// 離しを取り逃がして残った記録を、次のキーで解消するため。 注入された入力と、離しは、捨てる契機にしない。
    /// `fired` は、その入力が呼び出しキーとして成立したことを表す。 成立した押下は、修飾キーが押されたままの操作の
    /// 一部なので、記録を捨てずに、時刻を更新する（Win を押したまま `A` を続けて押す操作で、押下から 3 秒を過ぎても、
    /// 成立した押下の 3 秒後まで、成立させるため）。
    pub fn on_input(&mut self, vk: u32, down: bool, injected: bool, fired: bool, time_ms: u32) {
        if modifier_of(vk).is_some() {
            self.observe(vk, down, time_ms);
        } else if fired {
            if down {
                // 期限が切れた記録（離しを取り逃がしたもの）は、時刻を更新して復活させず、捨てる（全体レビュー KEY-03）。
                self.held
                    .retain(|(_, t)| time_ms.wrapping_sub(*t) <= TRACK_VALID_MS);
                for (_, t) in &mut self.held {
                    *t = time_ms;
                }
            }
        } else if down && !injected {
            self.held.clear();
        }
    }

    /// `now_ms` の時点で、覚えている修飾キー。 `TRACK_VALID_MS` を過ぎた押下は、数えない。
    #[must_use]
    pub fn mods(&self, now_ms: u32) -> Mods {
        self.held
            .iter()
            .filter(|(_, t)| now_ms.wrapping_sub(*t) <= TRACK_VALID_MS)
            .filter_map(|(v, _)| modifier_of(*v))
            .fold(Mods::NONE, Mods::with)
    }

    /// 覚えている状態を、すべて捨てる（フックの設置と解除のとき）。
    pub fn clear(&mut self) {
        self.held.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u32 = 0x41;
    const B: u32 = 0x42;
    const WIN_A: HookKey = HookKey {
        vk: A,
        mods: Mods::WIN,
    };
    const CTRL_ALT_B: HookKey = HookKey {
        vk: B,
        mods: Mods::CTRL.with(Mods::ALT),
    };

    fn down(vk: u32) -> KeyEvent {
        KeyEvent {
            vk,
            down: true,
            injected: false,
        }
    }

    fn up(vk: u32) -> KeyEvent {
        KeyEvent {
            vk,
            down: false,
            injected: false,
        }
    }

    fn swallow() -> HookDecision {
        HookDecision {
            swallow: true,
            ..HookDecision::default()
        }
    }

    /// Emacs の再送: 注入された Win の押下の直後に、注入された呼び出しキーが届く形を、再送とみなす（`6.14`）。
    #[test]
    fn keybindings_modes_6_14_an_injected_key_right_after_an_injected_win_down_is_a_resend() {
        let mut d = ResendDetector::new();
        assert!(
            !d.observe(LWIN, true, true, true, 1_000),
            "Win 自体は再送のキーでない"
        );
        assert!(d.observe(A, true, true, true, 1_001));
        // 対応する注入された離しも、再送とみなす（1 回だけ）。
        assert!(d.observe(A, false, true, true, 1_100));
        assert!(!d.observe(A, false, true, true, 1_101));
        // 時間窓の境界（含む）と、超えたとき。
        for (dt, want) in [(RESEND_WINDOW_MS, true), (RESEND_WINDOW_MS + 1, false)] {
            let mut d = ResendDetector::new();
            d.observe(LWIN, true, true, true, 5_000);
            assert_eq!(d.observe(A, true, true, true, 5_000 + dt), want, "{dt} ms");
        }
    }

    /// 再送とみなさない入力: 実際の入力、Win の押下がない、実際の Win、拡張情報つきの注入（AutoHotkey）、修飾キー、時刻の周回。
    /// 全体レビュー KEY-01: Furler 自身のマスク キーの注入は、再送の記録を上書きしない。 次の呼び出しも、成立する。
    #[test]
    fn keybindings_modes_6_14_the_own_mask_key_does_not_disturb_the_resend_state() {
        let mut d = ResendDetector::new();
        // Emacs の再送: 注入された Win の押下、続けて、注入された呼び出しキーの押下。
        assert!(!d.observe_input(LWIN, true, true, 0, 1_000));
        assert!(d.observe_input(A, true, true, 0, 1_001));
        // 成立の直後に、Furler がマスク キー（0xE8）の押下と離しを注入する（拡張情報は EXTRA_MASK）。
        assert!(!d.observe_input(0xE8, true, true, EXTRA_MASK, 1_002));
        assert!(!d.observe_input(0xE8, false, true, EXTRA_MASK, 1_003));
        // 続く再送の離しは、再送として扱う（飲み込まれる）。
        assert!(d.observe_input(A, false, true, 0, 1_100));
        // 次の呼び出しも、同じように成立する。
        assert!(!d.observe_input(LWIN, true, true, 0, 3_000));
        assert!(d.observe_input(A, true, true, 0, 3_001));
        // 拡張情報が EXTRA_MASK でも、注入でない入力（実際のキー）は、従来どおり判定する（再送ではない）。
        assert!(!d.observe_input(B, true, false, EXTRA_MASK, 3_002));
    }

    #[test]
    fn keybindings_modes_6_14_other_inputs_are_not_resends() {
        // 実際の A は、再送でない（Win の注入が先にあっても）。
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, true, true, 1_000);
        assert!(!d.observe(A, true, false, true, 1_001));
        // Win の注入がない。
        let mut d = ResendDetector::new();
        assert!(!d.observe(A, true, true, true, 1_001));
        // 実際の Win の押下は、再送の前触れにならない。
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, false, true, 1_000);
        assert!(!d.observe(A, true, true, true, 1_001));
        // 拡張情報つきの注入された Win、または注入されたキーは、再送とみなさない。
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, true, false, 1_000);
        assert!(!d.observe(A, true, true, true, 1_001));
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, true, true, 1_000);
        assert!(!d.observe(A, true, true, false, 1_001));
        // 修飾キーは、真にしない。
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, true, true, 1_000);
        for vk in [0x10, 0x11, 0x12, 0xA0, 0xA5, 0x5C] {
            assert!(!d.observe(vk, true, true, true, 1_001), "{vk:#x}");
        }
        // 注入された離しだけでは、再送とみなさない。 `clear` で、状態を捨てる。
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, true, true, 1_000);
        d.clear();
        assert!(!d.observe(A, true, true, true, 1_001));
        // 時刻が周回しても、窓の中なら再送とみなす。
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, true, true, u32::MAX - 5);
        assert!(d.observe(A, true, true, true, 10));
        // 再送の後の、別のキーの注入は、窓の外なら再送とみなさない。 離しの記録は、次の押下で更新する。
        let mut d = ResendDetector::new();
        d.observe(LWIN, true, true, true, 1_000);
        assert!(d.observe(A, true, true, true, 1_001));
        assert!(!d.observe(B, true, true, true, 1_500));
        assert!(
            !d.observe(A, false, true, true, 1_501),
            "別のキーの押下で、A の記録は消える"
        );
    }

    #[test]
    fn keybindings_modes_6_8_a_matching_press_fires_swallows_and_asks_for_the_mask_when_win_is_held()
     {
        let mut m = HookMatcher::new(&[WIN_A, CTRL_ALT_B]);
        assert_eq!(
            m.on_event(down(A), Mods::WIN),
            HookDecision {
                swallow: true,
                fire: Some(0),
                mask: true
            }
        );
        // 離しも飲み込む（OS に、押下のない離しを渡さない）
        assert_eq!(m.on_event(up(A), Mods::WIN), swallow());
        // Win を含まない指定では、マスク キーは要らない
        assert_eq!(
            m.on_event(down(B), Mods::CTRL.with(Mods::ALT)),
            HookDecision {
                swallow: true,
                fire: Some(1),
                mask: false
            }
        );
    }

    #[test]
    fn keybindings_modes_6_8_the_modifiers_must_match_exactly() {
        let mut m = HookMatcher::new(&[WIN_A]);
        for mods in [
            Mods::default(),
            Mods::CTRL,
            Mods::SHIFT,
            Mods::WIN.with(Mods::SHIFT),
            Mods::WIN.with(Mods::CTRL),
        ] {
            assert_eq!(m.on_event(down(A), mods), HookDecision::default());
            assert_eq!(m.on_event(up(A), mods), HookDecision::default());
        }
        assert!(!m.watches(B));
    }

    #[test]
    fn keybindings_modes_6_8_a_repeated_press_is_swallowed_without_firing_again() {
        let mut m = HookMatcher::new(&[WIN_A]);
        assert_eq!(m.on_event(down(A), Mods::WIN).fire, Some(0));
        for _ in 0..3 {
            assert_eq!(m.on_event(down(A), Mods::WIN), swallow());
        }
        assert_eq!(m.on_event(up(A), Mods::WIN), swallow());
        // 離した後の押下は、もう一度成立する
        assert_eq!(m.on_event(down(A), Mods::WIN).fire, Some(0));
    }

    #[test]
    fn keybindings_modes_6_8_other_input_and_injected_input_pass_through() {
        let mut m = HookMatcher::new(&[WIN_A]);
        // 修飾キーの単独の押下と離し（LWIN = 0x5B）、別のキー
        for ev in [down(0x5B), up(0x5B), down(B), up(B)] {
            assert_eq!(m.on_event(ev, Mods::WIN), HookDecision::default());
        }
        // Furler が注入したマスク キー（`VK_E8`）と、注入された A は判定しない
        let injected = KeyEvent {
            vk: A,
            down: true,
            injected: true,
        };
        assert_eq!(m.on_event(injected, Mods::WIN), HookDecision::default());
        assert!(!m.watches(0xE8));
        // 飲み込んでいないキーの離しは、渡す
        assert_eq!(m.on_event(up(A), Mods::WIN), HookDecision::default());
    }

    #[test]
    fn keybindings_modes_6_8_a_stale_record_is_dropped_when_the_modifiers_differ() {
        let mut m = HookMatcher::new(&[WIN_A]);
        assert_eq!(m.on_event(down(A), Mods::WIN).fire, Some(0));
        // 離しを取りこぼした（管理者のウィンドウが前面だったときなど）後の、修飾キーなしの A は、渡す
        assert_eq!(
            m.on_event(down(A), Mods::default()),
            HookDecision::default()
        );
        assert!(m.watches(A), "呼び出しキーの仮想キーは、常に見る");
        // 記録が消えているため、次の Win+A は、成立する
        assert_eq!(m.on_event(down(A), Mods::WIN).fire, Some(0));
    }

    #[test]
    fn keybindings_modes_6_8_replacing_the_keys_discards_the_swallowed_state() {
        let mut m = HookMatcher::new(&[WIN_A]);
        assert_eq!(m.on_event(down(A), Mods::WIN).fire, Some(0));
        m.set_keys(&[CTRL_ALT_B]);
        assert!(!m.watches(A));
        assert_eq!(m.on_event(up(A), Mods::WIN), HookDecision::default());
    }

    const LWIN: u32 = 0x5B;
    const RWIN: u32 = 0x5C;
    const LCTRL: u32 = 0xA2;

    #[test]
    fn keybindings_modes_6_12_a_tracked_win_press_completes_a_chord_the_os_state_misses() {
        // Emacs のようなフックが Win の押下を飲み込み、OS の状態は、Win を押下中としない（`mods` が空）。
        let mut tracker = ModTracker::default();
        tracker.observe(LWIN, true, 1_000);
        let os_state = Mods::NONE;
        let mods = os_state.with(tracker.mods(1_150));
        assert_eq!(mods, Mods::WIN);
        let mut m = HookMatcher::new(&[HookKey {
            vk: A,
            mods: Mods::WIN,
        }]);
        let d = m.on_event(
            KeyEvent {
                vk: A,
                down: true,
                injected: false,
            },
            mods,
        );
        assert_eq!(d.fire, Some(0));
        assert!(d.swallow && d.mask);
    }

    #[test]
    fn keybindings_modes_6_12_release_expiry_and_clear_stop_the_tracking() {
        let mut t = ModTracker::default();
        t.observe(LWIN, true, 0);
        t.observe(LCTRL, true, 0);
        assert_eq!(t.mods(0), Mods::WIN.with(Mods::CTRL));
        // 離しで、そのキーだけが外れる。 左右は区別しない（右の Win も Win）。
        t.observe(LWIN, false, 10);
        assert_eq!(t.mods(10), Mods::CTRL);
        t.observe(RWIN, true, 20);
        assert_eq!(t.mods(20), Mods::CTRL.with(Mods::WIN));
        // 左右の両方を押して、片方を離しても、もう片方が残る。
        t.observe(LWIN, true, 20);
        t.observe(RWIN, false, 30);
        assert_eq!(t.mods(30), Mods::CTRL.with(Mods::WIN));
        // 期限: 押下から TRACK_VALID_MS ちょうどまでは数え、過ぎると数えない（離しを取り逃がしたときの残留を防ぐ）。
        // この時点の記録は、Ctrl（時刻 0）と、左の Win（時刻 20）。
        assert_eq!(t.mods(TRACK_VALID_MS), Mods::CTRL.with(Mods::WIN));
        assert_eq!(
            t.mods(TRACK_VALID_MS + 1),
            Mods::WIN,
            "Ctrl だけが、期限切れ"
        );
        assert_eq!(t.mods(20 + TRACK_VALID_MS), Mods::WIN);
        assert_eq!(t.mods(21 + TRACK_VALID_MS), Mods::NONE);
        t.clear();
        assert_eq!(t.mods(30), Mods::NONE);
    }

    #[test]
    fn keybindings_modes_6_12_every_modifier_key_code_maps_to_its_modifier() {
        // 左右を区別しない仮想キー コード（Shift、Ctrl、Alt）と、左右のそれぞれ。
        let table = [
            (0x10, Mods::SHIFT),
            (0xA0, Mods::SHIFT),
            (0xA1, Mods::SHIFT),
            (0x11, Mods::CTRL),
            (0xA2, Mods::CTRL),
            (0xA3, Mods::CTRL),
            (0x12, Mods::ALT),
            (0xA4, Mods::ALT),
            (0xA5, Mods::ALT),
            (0x5B, Mods::WIN),
            (0x5C, Mods::WIN),
        ];
        for (vk, expected) in table {
            let mut t = ModTracker::default();
            t.observe(vk, true, 0);
            assert_eq!(t.mods(0), expected, "vk={vk:#x}");
        }
    }

    #[test]
    fn keybindings_modes_6_12_repeated_presses_refresh_the_time_and_other_keys_are_ignored() {
        let mut t = ModTracker::default();
        let second = TRACK_VALID_MS - 1_000;
        t.observe(LCTRL, true, 0);
        t.observe(LCTRL, true, second);
        assert_eq!(
            t.mods(second + TRACK_VALID_MS),
            Mods::CTRL,
            "繰り返しの押下で、時刻が更新される"
        );
        assert_eq!(t.mods(second + TRACK_VALID_MS + 1), Mods::NONE);
        // 修飾キーでない入力は、数えず、記録にも残さない（記録が増え続けない）。
        let before = t.held.len();
        t.observe(A, true, 0);
        t.observe(0xE8, true, 0);
        assert_eq!(t.held.len(), before);
        assert_eq!(t.mods(second), Mods::CTRL, "Ctrl は、有効なまま");
    }

    #[test]
    fn keybindings_modes_6_12_the_time_counter_wraps_without_a_false_expiry_or_a_stale_hold() {
        let mut t = ModTracker::default();
        let near_wrap = u32::MAX - 100;
        t.observe(LWIN, true, near_wrap);
        assert_eq!(t.mods(50), Mods::WIN, "1 周しても、時間の差で数える");
        assert_eq!(t.mods(TRACK_VALID_MS), Mods::NONE);
    }

    #[test]
    fn keybindings_modes_6_12_a_real_key_press_drops_the_record_after_it_was_used() {
        let mut t = ModTracker::default();
        t.on_input(LWIN, true, false, false, 0);
        // 判定は、この入力より前の記録で行う（呼び出し側が、`mods` を先に求める）。
        assert_eq!(t.mods(100), Mods::WIN);
        // 実際の、修飾キーでない入力の押下で、記録を捨てる（離しを取り逃がした残りを、次のキーで解消する）。
        t.on_input(A, true, false, false, 100);
        assert_eq!(t.mods(100), Mods::NONE);
    }

    #[test]
    fn keybindings_modes_6_12_a_fired_key_press_keeps_the_record_for_the_next_press() {
        // Win を押したまま `A` を続けて押す操作（Emacs の前面では、OS の状態に Win がない）。
        let mut t = ModTracker::default();
        t.on_input(LWIN, true, false, false, 0);
        t.on_input(A, true, false, true, 100); // 成立した押下。
        assert_eq!(t.mods(500), Mods::WIN, "2 回目の押下の判定に、Win が残る");
        // 成立した押下ごとに時刻が更新され、Win の押下から 3 秒を過ぎても、続けて押せる（実機のログ E5_2）。
        t.on_input(A, true, false, true, 2_500);
        t.on_input(A, true, false, true, 4_000);
        assert_eq!(
            t.mods(7_000),
            Mods::WIN,
            "最後の成立から 3 秒ちょうどまで有効"
        );
        assert_eq!(
            t.mods(7_001),
            Mods::NONE,
            "最後の成立から 3 秒を過ぎたら無効"
        );
        // 成立しなかった実際の押下は、従来どおり、記録を捨てる。
        t.on_input(A, true, false, true, 8_000);
        t.on_input(A, true, false, false, 8_100);
        assert_eq!(t.mods(8_100), Mods::NONE);
        // 成立した離しは、時刻を更新しない。
        t.on_input(LWIN, true, false, false, 9_000);
        t.on_input(A, false, false, true, 11_500);
        assert_eq!(t.mods(12_001), Mods::NONE);
    }

    #[test]
    fn keybindings_modes_6_12_injected_inputs_key_releases_and_other_modifiers_do_not_drop_the_record()
     {
        let mut t = ModTracker::default();
        t.on_input(LWIN, true, false, false, 0);
        t.on_input(A, true, true, false, 10); // Emacs が再送した入力（注入）。
        t.on_input(A, false, false, false, 20); // 離し。
        t.on_input(LCTRL, true, false, false, 30); // 別の修飾キー。
        assert_eq!(t.mods(40), Mods::WIN.with(Mods::CTRL));
        t.on_input(LWIN, false, false, false, 50);
        assert_eq!(t.mods(60), Mods::CTRL, "離しで、そのキーだけが外れる");
    }

    #[test]
    fn keybindings_modes_6_12_tracked_keys_only_complete_what_the_chord_requires() {
        let m = HookMatcher::new(&[WIN_A]);
        // OS の状態に Win がなく、記録に Win がある: Win を補う。
        assert_eq!(m.complete(A, Mods::NONE, Mods::WIN), Mods::WIN);
        // 記録に残った不要な修飾キー（Shift）は、足さない。 OS の状態だけで一致するときは、そのまま。
        assert_eq!(
            m.complete(A, Mods::WIN, Mods::WIN.with(Mods::SHIFT)),
            Mods::WIN
        );
        assert_eq!(m.complete(A, Mods::NONE, Mods::SHIFT), Mods::NONE);
        // 実際に Shift も押されているとき（OS の状態）は、補っても一致しないため、OS の状態のまま（成立しない）。
        assert_eq!(
            m.complete(A, Mods::SHIFT, Mods::WIN),
            Mods::SHIFT,
            "Win を補うと Win+Shift になり、呼び出しキー（Win+A）と一致しない"
        );
        // OS の状態に Win がなく、記録に Win と、残った Shift がある: 必要な Win だけを補い、Shift は足さない。
        assert_eq!(
            m.complete(A, Mods::NONE, Mods::WIN.with(Mods::SHIFT)),
            Mods::WIN
        );
        // 呼び出しキーでないキー、記録がない場合は、OS の状態のまま。
        assert_eq!(m.complete(B, Mods::NONE, Mods::WIN), Mods::NONE);
        assert_eq!(m.complete(A, Mods::NONE, Mods::NONE), Mods::NONE);
    }

    #[test]
    fn keybindings_modes_6_12_the_record_expires_three_seconds_after_the_press() {
        let mut t = ModTracker::default();
        t.on_input(LWIN, true, false, false, 5_000);
        assert_eq!(t.mods(8_000), Mods::WIN, "3 秒ちょうどまでは、有効");
        assert_eq!(t.mods(8_001), Mods::NONE, "3 秒を過ぎたら、無効");
    }

    /// 成立した呼び出しキーの押下は、期限が切れた記録を復活させない（全体レビュー KEY-03）。
    #[test]
    fn keybindings_modes_6_fired_hotkey_does_not_revive_an_expired_modifier() {
        let mut t = ModTracker::new();
        t.observe(0x11, true, 0); // Ctrl（離しを取り逃がす）
        t.observe(0x5B, true, 10_000); // Win
        t.on_input(0x41, true, false, true, 10_100); // A が成立
        assert_eq!(t.mods(10_200), Mods::WIN, "期限切れの Ctrl は復活しない");
        assert_eq!(
            t.mods(14_000),
            Mods::NONE,
            "成立した押下から 3 秒で、Win も切れる"
        );
    }

    fn hk(vk: u32, mods: Mods) -> HookKey {
        HookKey { vk, mods }
    }

    /// OS の状態に一致する呼び出しキーが、登録の順や、残った記録に、負けない（全体レビュー KEY-04）。
    #[test]
    fn keybindings_modes_6_complete_prefers_an_exact_os_match_over_stale_tracked_mods() {
        let keys = [hk(0x41, Mods::WIN.with(Mods::SHIFT)), hk(0x41, Mods::WIN)];
        let m = HookMatcher::new(&keys);
        let stale = Mods::WIN.with(Mods::SHIFT);
        assert_eq!(m.complete(0x41, Mods::WIN, stale), Mods::WIN);
        // OS に Win だけ、記録に Shift（離しを取り逃がした）だけ: (3) 補う。
        let only_shift = [hk(0x41, Mods::WIN.with(Mods::SHIFT))];
        let m = HookMatcher::new(&only_shift);
        assert_eq!(
            m.complete(0x41, Mods::WIN, Mods::SHIFT),
            Mods::WIN.with(Mods::SHIFT)
        );
        // 補っても一致しないときは、OS の状態。
        assert_eq!(m.complete(0x42, Mods::WIN, Mods::SHIFT), Mods::WIN);
        assert_eq!(m.complete(0x41, Mods::CTRL, Mods::SHIFT), Mods::CTRL);
    }

    /// (2) OS に記録を足した全体が一致する呼び出しキーを、部分の補完より優先する。 (3) は、修飾キーの数が最小のもの。
    #[test]
    fn keybindings_modes_6_complete_orders_full_then_minimal_completion() {
        let ctrl_shift = Mods::CTRL.with(Mods::SHIFT);
        let keys = [
            hk(0x41, Mods::WIN.with(Mods::SHIFT)),
            hk(0x41, Mods::WIN.with(ctrl_shift)),
        ];
        let m = HookMatcher::new(&keys);
        // 記録が Ctrl と Shift、OS が Win: 全体（Win+Ctrl+Shift）に一致する 2 番目を、先頭の部分補完より優先する。
        assert_eq!(
            m.complete(0x41, Mods::WIN, ctrl_shift),
            Mods::WIN.with(ctrl_shift)
        );
        // 全体に一致するものがなければ、補う数が最小のもの（登録の順でなく）。
        let keys = [
            hk(0x41, Mods::WIN.with(Mods::SHIFT).with(Mods::ALT)),
            hk(0x41, Mods::WIN.with(Mods::SHIFT)),
        ];
        let m = HookMatcher::new(&keys);
        let tracked = Mods::SHIFT.with(Mods::ALT).with(Mods::CTRL);
        assert_eq!(
            m.complete(0x41, Mods::WIN, tracked),
            Mods::WIN.with(Mods::SHIFT)
        );
    }
}
