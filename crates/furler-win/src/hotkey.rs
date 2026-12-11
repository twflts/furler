//! 呼び出しキーの登録（`keybindings-modes/1.2`、`1.3`、`1.5`、`4.4`）。
//!
//! `apply` は、現在の登録との差分を求め、不要なものを解除し、新しいものを登録する。 共通のものは、登録のままにする。
//! 登録と解除は [`HotkeyApi`] を介して行う（Windows では `RegisterHotKey` と `UnregisterHotKey`。 試験では模擬を使う）。

use crate::key_input::vk_of;
use furler_core::keys::chord::{KeyChord, Mods};

/// `MOD_ALT`、`MOD_CONTROL`、`MOD_SHIFT`、`MOD_WIN`、`MOD_NOREPEAT`（Microsoft の `RegisterHotKey` の定義）。
const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;
const MOD_NOREPEAT: u32 = 0x4000;

/// 登録の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyStatus {
    /// 登録している。
    Registered,
    /// 登録に失敗した（`GetLastError` の値。 他のアプリケーションが使用中なら 1409）。
    Failed(u32),
}

/// キーごとの結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotkeyResult {
    /// 対象のキー。
    pub chord: KeyChord,
    /// 結果。
    pub status: HotkeyStatus,
}

/// 登録と解除の実装。
pub trait HotkeyApi {
    /// `RegisterHotKey` 相当。 失敗は、OS のエラー番号。
    ///
    /// # Errors
    /// 登録に失敗した場合、OS のエラー番号。
    fn register(&mut self, id: i32, modifiers: u32, vk: u32) -> Result<(), u32>;
    /// `UnregisterHotKey` 相当。
    fn unregister(&mut self, id: i32);
}

/// `RegisterHotKey` に渡す修飾キー（`MOD_NOREPEAT` を併用する）。
#[must_use]
pub fn hotkey_modifiers(chord: &KeyChord) -> u32 {
    let mut m = MOD_NOREPEAT;
    for (bit, flag) in [
        (Mods::CTRL, MOD_CONTROL),
        (Mods::ALT, MOD_ALT),
        (Mods::SHIFT, MOD_SHIFT),
        (Mods::WIN, MOD_WIN),
    ] {
        if chord.mods.contains(bit) {
            m |= flag;
        }
    }
    m
}

/// 登録できた呼び出しキーが 1 つもないか（要件 1.5: 警告に加えて、ウィンドウを表示して設定の変更を促す）。
/// 一部だけ失敗した場合は、偽（登録できたキーで呼び出せる）。
#[must_use]
pub fn all_failed(results: &[HotkeyResult]) -> bool {
    !results.is_empty()
        && results
            .iter()
            .all(|r| matches!(r.status, HotkeyStatus::Failed(_)))
}

/// 呼び出しキーの登録の表。
#[derive(Debug)]
pub struct HotkeyService<A: HotkeyApi> {
    api: A,
    registered: Vec<(KeyChord, i32)>,
    next_id: i32,
}

impl<A: HotkeyApi> HotkeyService<A> {
    /// 何も登録していない状態で作る。
    #[must_use]
    pub fn new(api: A) -> Self {
        Self {
            api,
            registered: Vec::new(),
            next_id: 1,
        }
    }

    /// 登録している呼び出しキー。
    #[must_use]
    pub fn registered(&self) -> Vec<KeyChord> {
        self.registered.iter().map(|(c, _)| *c).collect()
    }

    /// 登録を `desired` に合わせる。 結果は、`desired` の順に、キーごとに返す。
    /// 失敗したキーは、登録しない（次の `apply` で、再度試す）。 登録の再試行は、自動では行わない。
    pub fn apply(&mut self, desired: &[KeyChord]) -> Vec<HotkeyResult> {
        let (keep, remove): (Vec<_>, Vec<_>) = std::mem::take(&mut self.registered)
            .into_iter()
            .partition(|(c, _)| desired.contains(c));
        for (_, id) in remove {
            self.api.unregister(id);
        }
        self.registered = keep;
        let mut results = Vec::with_capacity(desired.len());
        for chord in desired {
            if self.registered.iter().any(|(c, _)| c == chord) {
                results.push(HotkeyResult {
                    chord: *chord,
                    status: HotkeyStatus::Registered,
                });
                continue;
            }
            let id = self.next_id;
            match self
                .api
                .register(id, hotkey_modifiers(chord), vk_of(chord.key))
            {
                Ok(()) => {
                    self.registered.push((*chord, id));
                    self.next_id = self.next_unused_id(id);
                    results.push(HotkeyResult {
                        chord: *chord,
                        status: HotkeyStatus::Registered,
                    });
                }
                Err(code) => results.push(HotkeyResult {
                    chord: *chord,
                    status: HotkeyStatus::Failed(code),
                }),
            }
        }
        results
    }

    /// `id` の次の、登録に使われていない識別子（0xC000 の手前で 1 に戻る。 一周しても、使用中の識別子と衝突しない。 全体レビュー A22）。
    fn next_unused_id(&self, id: i32) -> i32 {
        let mut next = id;
        for _ in 0..0xC000 {
            next = next.checked_add(1).filter(|n| *n < 0xC000).unwrap_or(1);
            if !self.registered.iter().any(|(_, i)| *i == next) {
                return next;
            }
        }
        next
    }

    /// `WM_HOTKEY` の `wParam`（登録の識別子）が、登録している呼び出しキーのものか。
    #[must_use]
    pub fn owns(&self, id: i32) -> bool {
        self.registered.iter().any(|(_, i)| *i == id)
    }

    /// すべて解除する（終了時）。
    pub fn clear(&mut self) {
        for (_, id) in std::mem::take(&mut self.registered) {
            self.api.unregister(id);
        }
    }
}

impl<A: HotkeyApi> Drop for HotkeyService<A> {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(windows)]
mod native {
    use super::HotkeyApi;
    use windows_sys::Win32::Foundation::{GetLastError, HWND};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};

    /// ウィンドウに結びつけた登録。
    #[derive(Debug)]
    pub struct WinHotkeyApi {
        hwnd: HWND,
    }

    impl WinHotkeyApi {
        /// `WM_HOTKEY` を受け取るウィンドウで作る。
        #[must_use]
        pub fn new(hwnd: HWND) -> Self {
            Self { hwnd }
        }
    }

    impl HotkeyApi for WinHotkeyApi {
        fn register(&mut self, id: i32, modifiers: u32, vk: u32) -> Result<(), u32> {
            // SAFETY: `hwnd` は、呼び出し側が渡した、このスレッドが所有するウィンドウ。 他の引数は値である。
            let ok = unsafe { RegisterHotKey(self.hwnd, id, modifiers, vk) };
            if ok != 0 {
                return Ok(());
            }
            // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
            Err(unsafe { GetLastError() })
        }

        fn unregister(&mut self, id: i32) {
            // SAFETY: `hwnd` と `id` は、`register` が成功したものと同じ。 失敗しても（すでに解除済み）、続行できる。
            unsafe { UnregisterHotKey(self.hwnd, id) };
        }
    }
}

#[cfg(windows)]
pub use native::WinHotkeyApi;

/// 表の値が、`windows-sys` の定義と一致することを、コンパイル時に確認する。
#[cfg(windows)]
const _: () = {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse as k;
    assert!(
        k::MOD_ALT == MOD_ALT
            && k::MOD_CONTROL == MOD_CONTROL
            && k::MOD_SHIFT == MOD_SHIFT
            && k::MOD_WIN == MOD_WIN
            && k::MOD_NOREPEAT == MOD_NOREPEAT
    );
};

#[cfg(test)]
mod tests {
    use super::*;
    use furler_core::keys::chord::parse_chord;

    fn c(s: &str) -> KeyChord {
        parse_chord(s).unwrap()
    }

    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        busy: Vec<KeyChord>,
        chords_by_call: Vec<(u32, u32)>,
    }

    impl HotkeyApi for &mut Fake {
        fn register(&mut self, id: i32, modifiers: u32, vk: u32) -> Result<(), u32> {
            self.chords_by_call.push((modifiers, vk));
            let busy = self
                .busy
                .iter()
                .any(|b| hotkey_modifiers(b) == modifiers && vk_of(b.key) == vk);
            self.log
                .push(format!("reg {id}{}", if busy { " fail" } else { "" }));
            if busy { Err(1409) } else { Ok(()) }
        }

        fn unregister(&mut self, id: i32) {
            self.log.push(format!("unreg {id}"));
        }
    }

    #[test]
    fn keybindings_modes_1_2_the_default_hotkey_registers_with_norepeat() {
        let mut f = Fake::default();
        let mut s = HotkeyService::new(&mut f);
        let r = s.apply(&[c("W-C-i")]);
        assert_eq!(
            r,
            vec![HotkeyResult {
                chord: c("W-C-i"),
                status: HotkeyStatus::Registered
            }]
        );
        drop(s);
        assert_eq!(
            f.chords_by_call,
            vec![(MOD_NOREPEAT | MOD_WIN | MOD_CONTROL, u32::from(b'I'))]
        );
    }

    #[test]
    fn keybindings_modes_4_4_apply_unregisters_removed_registers_added_and_leaves_common_ones() {
        let mut f = Fake::default();
        let mut s = HotkeyService::new(&mut f);
        s.apply(&[c("W-C-i"), c("C-A-k")]);
        let r = s.apply(&[c("C-A-k"), c("C-A-j")]);
        assert!(r.iter().all(|x| x.status == HotkeyStatus::Registered));
        assert_eq!(s.registered(), vec![c("C-A-k"), c("C-A-j")]);
        drop(s);
        assert_eq!(
            f.log,
            ["reg 1", "reg 2", "unreg 1", "reg 3", "unreg 2", "unreg 3"],
            "共通のキー（id 2）は、再登録しない。 破棄で、残りを解除する"
        );
    }

    #[test]
    fn keybindings_modes_1_5_failures_are_reported_per_key_and_only_total_failure_is_all_failed() {
        let mut f = Fake {
            busy: vec![c("W-C-i")],
            ..Fake::default()
        };
        let mut s = HotkeyService::new(&mut f);
        let r = s.apply(&[c("W-C-i")]);
        assert_eq!(r[0].status, HotkeyStatus::Failed(1409));
        assert!(all_failed(&r));
        assert!(s.registered().is_empty());
        let r = s.apply(&[c("W-C-i"), c("C-A-k")]);
        assert_eq!(
            (r[0].status, r[1].status),
            (HotkeyStatus::Failed(1409), HotkeyStatus::Registered)
        );
        assert!(
            !all_failed(&r),
            "一部だけの失敗では、ウィンドウを表示しない"
        );
        assert!(!all_failed(&[]));
    }

    #[test]
    fn keybindings_modes_1_3_wm_hotkey_ids_are_recognized_only_while_registered() {
        let mut f = Fake::default();
        let mut s = HotkeyService::new(&mut f);
        s.apply(&[c("C-A-k")]);
        assert!(s.owns(1) && !s.owns(2));
        s.apply(&[]);
        assert!(!s.owns(1));
    }

    #[test]
    fn keybindings_modes_4_4_modifier_flags_match_the_win32_definition() {
        assert_eq!(hotkey_modifiers(&c("C-A-S-W-k")), 0x4000 | 2 | 1 | 4 | 8);
        assert_eq!(hotkey_modifiers(&c("C-k")), 0x4000 | 2);
    }
}
