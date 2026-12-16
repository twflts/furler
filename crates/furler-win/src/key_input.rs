//! キー入力の取り込み（`keybindings-modes/2.10`、`2.11`、`2.13`、`2.14`）。
//!
//! 入力欄のサブクラスの `WM_KEYDOWN`、`WM_SYSKEYDOWN` の仮想キーコードと、修飾キーの状態から、`KeyChord` を作り、
//! `KeyMap` を引く。 当たらなかったキーは、入力欄の標準の処理に渡す（要件 2.11）。 IME の処理中（`VK_PROCESSKEY`、または
//! `ui` が示す変換中）のキーは、変換せずに、IME に任せる（要件 2.14）。
//! 本ファイルの表と状態機械は OS に依存しない（Linux で試験する）。 `GetKeyState` の呼び出しだけが Windows 専用である。

use furler_core::keys::action::Action;
use furler_core::keys::chord::{Key, KeyChord, Mods};
use furler_core::keys::keymap::KeyMap;

/// IME が処理中のキーの仮想キーコード（`VK_PROCESSKEY`）。
pub const VK_PROCESSKEY: u32 = 0xE5;

/// 修飾キーの押下の状態。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModState {
    /// Ctrl。
    pub ctrl: bool,
    /// Alt。
    pub alt: bool,
    /// Shift。
    pub shift: bool,
    /// Windows キー。
    pub win: bool,
}

impl ModState {
    /// `KeyChord` の修飾キーにする。
    #[must_use]
    pub fn mods(self) -> Mods {
        let mut m = Mods::NONE;
        for (on, bit) in [
            (self.ctrl, Mods::CTRL),
            (self.alt, Mods::ALT),
            (self.shift, Mods::SHIFT),
            (self.win, Mods::WIN),
        ] {
            if on {
                m = m.with(bit);
            }
        }
        m
    }
}

/// キーの仮想キーコード。 表は `furler-core`（`Key::vk_code`）にある（`parse_chord` が `vk:` の正規化に使うため）。
#[must_use]
pub fn vk_of(key: Key) -> u32 {
    key.vk_code()
}

/// 仮想キーコードに対応するキー（0 または 1 つ）。 名前のないコードは `Key::Vk`。 修飾キー、マウスのボタン、`VK_PROCESSKEY`、
/// 範囲外は空。
#[must_use]
pub fn keys_of_vk(vk: u32) -> Vec<Key> {
    Key::from_vk(vk).into_iter().collect()
}

/// 仮想キーコードと修飾キーから、引く対象の `KeyChord`（1 つまたは 2 つ）を作る。
#[must_use]
pub fn chords_for(vk: u32, state: ModState) -> Vec<KeyChord> {
    let mods = state.mods();
    keys_of_vk(vk)
        .into_iter()
        .map(|key| KeyChord { mods, key })
        .collect()
}

/// `WM_KEYDOWN` の処理の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// 割り当てられた機能を実行する。 キーは処理済み（入力欄に渡さない）。
    Run(Action),
    /// 入力欄の標準の処理に渡す。
    PassThrough,
    /// IME が処理中のため、何もしない（IME に任せる）。
    LeaveToIme,
    /// 何も実行せず、入力欄にも渡さない。 押し続けによる自動の繰り返しで、繰り返さない機能のキーと、`block` のキー。
    Ignored,
}

/// `Space` の仮想キー コード。
const VK_SPACE: u32 = 0x20;

/// キー入力の状態。 割り当てたキーを処理した後に続く `WM_CHAR` を、1 回だけ捨てるための印を持つ。
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyInput {
    swallow_next_char: bool,
    /// 直前に処理した、割り当てのあるキーの仮想キー コード（後に続く `WM_CHAR` が、`Space` のものか判定する）。
    last_vk: u32,
}

impl KeyInput {
    /// 最初の押下の `WM_KEYDOWN`、`WM_SYSKEYDOWN` を処理する。 `composing` は、`ui` が示す IME の変換中の印。
    pub fn on_keydown(
        &mut self,
        vk: u32,
        state: ModState,
        composing: bool,
        map: &KeyMap,
    ) -> KeyOutcome {
        self.on_key_event(vk, state, composing, false, map)
    }

    /// `repeat` は、押し続けによる自動の繰り返しの印（`lParam` のビット 30）。 繰り返さない機能（`Action::repeats_while_held` が偽）は、
    /// 繰り返しのときに実行しない。 押しっぱなしで、再読み込みなどが何十回も続くことを防ぐ。
    pub fn on_key_event(
        &mut self,
        vk: u32,
        state: ModState,
        composing: bool,
        repeat: bool,
        map: &KeyMap,
    ) -> KeyOutcome {
        self.swallow_next_char = false;
        if vk == VK_PROCESSKEY || composing {
            return KeyOutcome::LeaveToIme;
        }
        for chord in chords_for(vk, state) {
            if let Some(action) = map.lookup(&chord) {
                self.swallow_next_char = true;
                self.last_vk = vk;
                // `block`（`Action::Block`）は、何も実行せず、キーを入力欄に渡さない（要件 2.4）。
                if *action == Action::Block || (repeat && !action.repeats_while_held()) {
                    return KeyOutcome::Ignored;
                }
                return KeyOutcome::Run(action.clone());
            }
        }
        KeyOutcome::PassThrough
    }

    /// `WM_CHAR`（`sys` が偽）と `WM_SYSCHAR`（`sys` が真）を処理する。 捨てるとき真。
    /// 捨てるのは、割り当てたキーの直後の 1 回で、制御文字（Ctrl との組み合わせ、Enter、Esc、Tab）、DEL（`Ctrl+Backspace`）、
    /// `Space` のキーの文字（`Ctrl+Space`）、または `WM_SYSCHAR` である（全体レビュー KEY-06）。
    pub fn on_char(&mut self, code: u32, sys: bool) -> bool {
        let pending = std::mem::take(&mut self.swallow_next_char);
        pending
            && (sys || code < 0x20 || code == 0x7F || (code == 0x20 && self.last_vk == VK_SPACE))
    }
}

#[cfg(windows)]
mod native {
    use super::ModState;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };

    fn down(vk: u16) -> bool {
        // SAFETY: 引数は仮想キーコードの値。 副作用のない読み取りで、呼び出したスレッドのメッセージ キューの状態を返す。
        unsafe { GetKeyState(i32::from(vk)) < 0 }
    }

    /// 現在のメッセージの処理時点の、修飾キーの状態（`GetKeyState`）。
    #[must_use]
    pub fn current_mods() -> ModState {
        ModState {
            ctrl: down(VK_CONTROL),
            alt: down(VK_MENU),
            shift: down(VK_SHIFT),
            win: down(VK_LWIN) || down(VK_RWIN),
        }
    }
}

#[cfg(windows)]
pub use native::current_mods;

/// 表の値が、`windows-sys` の定義と一致することを、コンパイル時に確認する。
#[cfg(windows)]
const _: () = {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse as k;
    assert!(k::VK_PROCESSKEY as u32 == VK_PROCESSKEY);
    assert!(
        k::VK_OEM_PLUS as u32 == 0xBB
            && k::VK_OEM_COMMA as u32 == 0xBC
            && k::VK_OEM_MINUS as u32 == 0xBD
            && k::VK_OEM_PERIOD as u32 == 0xBE
    );
    assert!(k::VK_OEM_1 as u32 == 0xBA && k::VK_OEM_2 as u32 == 0xBF && k::VK_OEM_3 as u32 == 0xC0);
    assert!(
        k::VK_OEM_4 as u32 == 0xDB
            && k::VK_OEM_5 as u32 == 0xDC
            && k::VK_OEM_6 as u32 == 0xDD
            && k::VK_OEM_7 as u32 == 0xDE
    );
    assert!(
        k::VK_RETURN as u32 == 0x0D
            && k::VK_ESCAPE as u32 == 0x1B
            && k::VK_SPACE as u32 == 0x20
            && k::VK_TAB as u32 == 0x09
            && k::VK_BACK as u32 == 0x08
    );
    assert!(
        k::VK_DELETE as u32 == 0x2E
            && k::VK_INSERT as u32 == 0x2D
            && k::VK_HOME as u32 == 0x24
            && k::VK_END as u32 == 0x23
    );
    assert!(k::VK_PRIOR as u32 == 0x21 && k::VK_NEXT as u32 == 0x22);
    assert!(
        k::VK_LEFT as u32 == 0x25
            && k::VK_UP as u32 == 0x26
            && k::VK_RIGHT as u32 == 0x27
            && k::VK_DOWN as u32 == 0x28
    );
    assert!(k::VK_F1 as u32 == 0x70 && k::VK_F24 as u32 == 0x87);
};

#[cfg(test)]
mod tests {
    use super::*;
    use furler_core::keys::chord::parse_chord;
    use furler_core::keys::keymap::{DefaultSet, build_keymap, default_keymap};

    fn c(s: &str) -> KeyChord {
        parse_chord(s).unwrap()
    }

    fn st(ctrl: bool, alt: bool, shift: bool) -> ModState {
        ModState {
            ctrl,
            alt,
            shift,
            win: false,
        }
    }

    /// 割り当てた `Ctrl+Space`、`Ctrl+Backspace` の後の `WM_CHAR`（0x20、0x7F）も、捨てる（全体レビュー KEY-06）。
    /// 割り当てのない `Space` の文字は、捨てない。
    #[test]
    fn keybindings_modes_2_4_chars_of_assigned_ctrl_space_and_ctrl_backspace_are_swallowed() {
        let map = build_keymap(
            DefaultSet::All,
            vec![
                (c("C-Space"), Action::MoveDown),
                (c("C-Backspace"), Action::MoveUp),
            ],
        );
        let mut k = KeyInput::default();
        let ctrl = st(true, false, false);
        assert!(matches!(
            k.on_key_event(0x20, ctrl, false, false, &map),
            KeyOutcome::Run(_)
        ));
        assert!(k.on_char(0x20, false));
        assert!(matches!(
            k.on_key_event(0x08, ctrl, false, false, &map),
            KeyOutcome::Run(_)
        ));
        assert!(k.on_char(0x7F, false));
        // 割り当てのない Space は、入力欄へ渡し、文字も捨てない。
        assert_eq!(
            k.on_key_event(0x20, ModState::default(), false, false, &map),
            KeyOutcome::PassThrough
        );
        assert!(!k.on_char(0x20, false));
        // 割り当てた別のキー（Enter）の直後の 0x20 は、Space のキーの文字でない。
        k.on_key_event(0x0D, ModState::default(), false, false, &map);
        assert!(!k.on_char(0x20, false));
    }

    /// 押し続けの繰り返しは、移動だけ続き、再読み込みなどは最初の 1 回だけ実行する。
    #[test]
    fn keybindings_modes_2_15_held_keys_repeat_only_movement() {
        let map = default_keymap();
        let mut k = KeyInput::default();
        let first = k.on_key_event(0x74, ModState::default(), false, false, &map);
        let held = k.on_key_event(0x74, ModState::default(), false, true, &map);
        assert!(
            matches!(first, KeyOutcome::Run(_)),
            "F5 の最初の押下: {first:?}"
        );
        assert_eq!(held, KeyOutcome::Ignored);
        // 繰り返しで無視したキーの直後の WM_CHAR も、1 回だけ捨てる（入力欄に出さない）。
        assert!(k.on_char(0x0D, false));
        assert_eq!(
            k.on_key_event(0x0D, ModState::default(), false, true, &map),
            KeyOutcome::Ignored,
            "Enter の押し続けでは、実行を繰り返さない"
        );
        assert_eq!(
            k.on_key_event(0x28, ModState::default(), false, true, &map),
            KeyOutcome::Run(Action::MoveDown),
            "↓ の押し続けは、移動を繰り返す"
        );
        assert_eq!(
            k.on_key_event(u32::from(b'A'), ModState::default(), false, true, &map),
            KeyOutcome::PassThrough,
            "割り当てのない文字キーの繰り返しは、入力欄へ渡す"
        );
    }

    #[test]
    fn keybindings_modes_2_10_every_key_has_a_virtual_key_and_maps_back() {
        for k in Key::all() {
            let vk = vk_of(k);
            assert!(keys_of_vk(vk).contains(&k), "{k:?} vk {vk:#x}");
        }
        // 英数字と F キーの値（Microsoft の表）。
        assert_eq!(
            (
                vk_of(Key::Letter(b'A')),
                vk_of(Key::Letter(b'Z')),
                vk_of(Key::Digit(b'0')),
                vk_of(Key::Digit(b'9'))
            ),
            (0x41, 0x5A, 0x30, 0x39)
        );
        assert_eq!(
            (vk_of(Key::F(1)), vk_of(Key::F(12)), vk_of(Key::F(24))),
            (0x70, 0x7B, 0x87)
        );
    }

    #[test]
    fn keybindings_modes_2_10_modifier_keys_and_the_process_key_map_to_no_key() {
        for vk in [0x10, 0x11, 0x12, VK_PROCESSKEY] {
            assert!(keys_of_vk(vk).is_empty(), "{vk:#x}");
        }
        // 名前のないコードは `Key::Vk`（`vk:` の指定と同じ値になる）。
        assert_eq!(keys_of_vk(0xE2), vec![Key::Vk(0xE2)]);
    }

    #[test]
    fn keybindings_modes_2_10_assigned_keys_run_their_action_and_the_char_is_swallowed_once() {
        let map = default_keymap();
        let mut k = KeyInput::default();
        assert_eq!(
            k.on_keydown(0x0D, ModState::default(), false, &map),
            KeyOutcome::Run(Action::Execute)
        );
        assert!(k.on_char(0x0D, false), "Enter の WM_CHAR");
        assert!(!k.on_char(0x0D, false), "2 回目は捨てない");
        assert_eq!(
            k.on_keydown(u32::from(b'N'), st(true, false, false), false, &map),
            KeyOutcome::Run(Action::MoveDown)
        );
        assert!(k.on_char(0x0E, false), "Ctrl+N の制御文字");
        assert_eq!(
            k.on_keydown(u32::from(b'1'), st(false, true, false), false, &map),
            KeyOutcome::Run(Action::Index(1))
        );
        assert!(k.on_char(u32::from(b'1'), true), "Alt+1 の WM_SYSCHAR");
        assert_eq!(
            k.on_keydown(0x1B, ModState::default(), false, &map),
            KeyOutcome::Run(Action::CloseWindow)
        );
        assert!(k.on_char(0x1B, false));
        assert_eq!(
            k.on_keydown(0x71, ModState::default(), false, &map),
            KeyOutcome::Run(Action::NextSearchMode),
            "F2"
        );
    }

    #[test]
    fn keybindings_modes_2_11_unassigned_keys_pass_through_and_their_chars_are_kept() {
        let map = default_keymap();
        let mut k = KeyInput::default();
        for (vk, state) in [
            (u32::from(b'A'), ModState::default()),
            (0x20, ModState::default()),
            (0x08, ModState::default()),
            (0x24, ModState::default()),
            (u32::from(b'C'), st(true, false, false)),
            (u32::from(b'A'), st(false, false, true)),
        ] {
            assert_eq!(
                k.on_keydown(vk, state, false, &map),
                KeyOutcome::PassThrough,
                "{vk:#x}"
            );
            assert!(!k.on_char(u32::from(b'a'), false));
        }
        // 修飾キー自体の押下は、渡す。
        for vk in [0x10, 0x11, 0x12, 0x5B] {
            assert_eq!(
                k.on_keydown(vk, ModState::default(), false, &map),
                KeyOutcome::PassThrough
            );
        }
    }

    #[test]
    fn keybindings_modes_2_11_a_typed_character_after_a_handled_key_is_not_swallowed() {
        let map = default_keymap();
        let mut k = KeyInput::default();
        // F2 は、WM_CHAR を生まない。 次の文字入力（キーダウンを経る）は、捨てない。
        assert_eq!(
            k.on_keydown(0x71, ModState::default(), false, &map),
            KeyOutcome::Run(Action::NextSearchMode)
        );
        assert_eq!(
            k.on_keydown(u32::from(b'X'), ModState::default(), false, &map),
            KeyOutcome::PassThrough
        );
        assert!(!k.on_char(u32::from(b'x'), false));
        // 割り当てたキーの直後でも、表示できる文字は、捨てない（制御文字と WM_SYSCHAR だけを捨てる）。
        k.on_keydown(0x71, ModState::default(), false, &map);
        assert!(!k.on_char(u32::from(b'x'), false));
    }

    #[test]
    fn keybindings_modes_2_14_ime_processing_leaves_the_key_to_the_ime() {
        let map = default_keymap();
        let mut k = KeyInput::default();
        assert_eq!(
            k.on_keydown(VK_PROCESSKEY, ModState::default(), false, &map),
            KeyOutcome::LeaveToIme
        );
        assert_eq!(
            k.on_keydown(0x0D, ModState::default(), true, &map),
            KeyOutcome::LeaveToIme,
            "変換中の Enter は実行しない"
        );
        assert!(!k.on_char(0x0D, false));
        assert_eq!(
            k.on_keydown(u32::from(b'N'), st(true, false, false), true, &map),
            KeyOutcome::LeaveToIme
        );
    }

    #[test]
    fn keybindings_modes_2_4_a_block_key_is_ignored_and_its_char_is_swallowed() {
        let map = KeyMap::from_bindings([
            (c("C-z"), Action::Block),
            (c("Delete"), Action::Block),
            (c("vk:0xE2"), Action::Block),
            (c("C-q"), Action::Quit),
        ]);
        let mut k = KeyInput::default();
        // Ctrl+Z は、制御文字 0x1A を続けて出す。 それも捨てる。
        assert_eq!(
            k.on_keydown(u32::from(b'Z'), st(true, false, false), false, &map),
            KeyOutcome::Ignored
        );
        assert!(k.on_char(0x1A, false));
        // 文字を出さないキー（Delete）の次の入力文字を、捨てない。
        assert_eq!(
            k.on_keydown(0x2E, ModState::default(), false, &map),
            KeyOutcome::Ignored
        );
        assert!(!k.on_char(u32::from(b'a'), false));
        // 名前のない仮想キーコード（`vk:`）の指定も、キーとして引ける。
        assert_eq!(
            k.on_keydown(0xE2, ModState::default(), false, &map),
            KeyOutcome::Ignored
        );
        // 割り当てのないキーは、入力欄へ渡す。
        assert_eq!(
            k.on_keydown(u32::from(b'X'), st(true, false, false), false, &map),
            KeyOutcome::PassThrough
        );
    }

    #[test]
    fn keybindings_modes_2_14_a_block_key_is_left_to_the_ime_while_composing() {
        let map = KeyMap::from_bindings([(c("C-z"), Action::Block)]);
        let mut k = KeyInput::default();
        assert_eq!(
            k.on_keydown(u32::from(b'Z'), st(true, false, false), true, &map),
            KeyOutcome::LeaveToIme
        );
        assert_eq!(
            k.on_keydown(VK_PROCESSKEY, st(true, false, false), false, &map),
            KeyOutcome::LeaveToIme
        );
    }

    #[test]
    fn keybindings_modes_2_4_a_held_none_key_stays_ignored() {
        let map = KeyMap::from_bindings([(c("Left"), Action::Block)]);
        let mut k = KeyInput::default();
        for repeat in [false, true] {
            assert_eq!(
                k.on_key_event(0x25, ModState::default(), false, repeat, &map),
                KeyOutcome::Ignored,
                "repeat {repeat}"
            );
        }
    }

    #[test]
    fn keybindings_modes_2_10_plus_and_equal_chords_resolve_for_the_same_virtual_key() {
        // `Plus` と `Equal` は、同じキー（`VK_OEM_PLUS`）。 どちらの表記の割り当ても、1 つの仮想キーで引ける。
        let map = KeyMap::from_bindings([
            (c("C-Equal"), Action::CopyPath),
            (c("C-A-Plus"), Action::SaveSnapshot),
        ]);
        let mut k = KeyInput::default();
        assert_eq!(
            k.on_keydown(0xBB, st(true, false, false), false, &map),
            KeyOutcome::Run(Action::CopyPath)
        );
        assert_eq!(
            k.on_keydown(0xBB, st(true, true, false), false, &map),
            KeyOutcome::Run(Action::SaveSnapshot)
        );
    }
}
