//! `[hotkey]` と `[keys]` の読み取り（`keybindings-modes/1.1`、`1.4`、`2.4`、`2.5`、`2.8`、`2.9`、`2.12`、`2.16`〜`2.18`）。

use super::action::Action;
use super::chord::{KeyChord, Mods, parse_chord};
use super::keymap::{DefaultSet, KeyMap, build_keymap};
use super::wintap::{WIN_TAP_WINDOW_MS, WIN_TAP_WINDOW_RANGE_MS, WinTapMode};
use crate::common::config_read::{ConfigDoc, Section};
use crate::common::diag::{Diag, DiagBag, DiagKind, Severity, key_detail};
use std::collections::HashMap;

/// キー割り当ての診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysDiag {
    /// キーの表記が不正（`Win` を含む場合を含む）。
    ChordInvalid,
    /// 未知の機能名。
    ActionUnknown,
    /// 同じキーが、異なる値（機能、`block`、`passthrough`）で重複している。
    Duplicate,
    /// `[keys.bindings]` の値に、`none` を書いた（`block` か `passthrough` を使う）。
    NoneRemoved,
    /// 実行（`execute`）に割り当てるキーがない。
    NoExecute,
    /// 文字だけのキー。
    PrintableOnly,
    /// 呼び出しキーの書式が不正。
    HotkeyInvalid,
    /// 呼び出しキーの登録に失敗。
    HotkeyRegisterFailed,
    /// フックで受け取る呼び出しキー（`hook_keys`）の書式が不正。
    HotkeyHookInvalid,
    /// 同じキーが `keys` と `hook_keys` の両方にある。
    HotkeyHookDuplicate,
    /// キーボード フックの設置に失敗。
    HotkeyHookFailed,
    /// 再読み込みで、現在の設定を維持した。
    ReloadKept,
}

impl DiagKind for KeysDiag {
    fn id(self) -> &'static str {
        match self {
            Self::ChordInvalid => "keys.chord_invalid",
            Self::ActionUnknown => "keys.action_unknown",
            Self::Duplicate => "keys.duplicate",
            Self::NoneRemoved => "keys.none_removed",
            Self::NoExecute => "keys.no_execute",
            Self::PrintableOnly => "keys.printable_only",
            Self::HotkeyInvalid => "hotkey.invalid",
            Self::HotkeyRegisterFailed => "hotkey.register_failed",
            Self::HotkeyHookInvalid => "hotkey.hook_invalid",
            Self::HotkeyHookDuplicate => "hotkey.hook_duplicate",
            Self::HotkeyHookFailed => "hotkey.hook_failed",
            Self::ReloadKept => "reload.kept",
        }
    }

    fn severity(self) -> Severity {
        Severity::Warn
    }

    fn message(self) -> &'static str {
        match self {
            Self::ChordInvalid => "Invalid key. This key setting is ignored.",
            Self::ActionUnknown => "Unknown action name in the key settings. It is ignored.",
            Self::Duplicate => {
                "The same key is set to different actions. The setting is ignored and the default is kept."
            }
            Self::NoneRemoved => {
                "\"none\" is not a key binding value. Use \"block\" (do nothing and keep the key from the input box) or \"passthrough\" (remove the default binding). This key setting is ignored."
            }
            Self::NoExecute => "No key is assigned to the execute action.",
            Self::PrintableOnly => {
                "A key that only types a character cannot be assigned. This key setting is ignored."
            }
            Self::HotkeyInvalid => "Invalid hotkey. The default hotkey is used.",
            Self::HotkeyRegisterFailed => {
                "The hotkey could not be registered. Another application may be using it."
            }
            Self::HotkeyHookInvalid => "Invalid key in hook_keys. No key is received by the hook.",
            Self::HotkeyHookDuplicate => {
                "The same key is set in keys and hook_keys. The hook receives it."
            }
            Self::HotkeyHookFailed => {
                "The keyboard hook could not be installed. The keys in hook_keys do not work."
            }
            Self::ReloadKept => {
                "The settings could not be reloaded. The current settings are kept."
            }
        }
    }
}

/// 呼び出せるキーが 1 つもないときに、入力欄の近くの 1 行に示す案内（`keybindings-modes/1.5`）。
/// 状態の行の警告は、1 文目だけを示すため、設定の変更の案内は、別の行に出す。
pub const NO_CALL_KEY_HINT: &str =
    "No call key is available. Change [hotkey] keys in the settings file.";

/// 呼び出しキーの登録の失敗の警告。 キーの表記と OS のエラー番号を示す。
#[must_use]
pub fn hotkey_register_failed(chord: &KeyChord, os_error: u32) -> Diag {
    Diag::new(
        KeysDiag::HotkeyRegisterFailed,
        key_detail(&format!("{chord} (error {os_error})")),
    )
}

/// キーボード フックの設置の失敗の警告。 OS のエラー番号を示す。
#[must_use]
pub fn hotkey_hook_failed(os_error: u32) -> Diag {
    Diag::new(
        KeysDiag::HotkeyHookFailed,
        key_detail(&format!("hook_keys (error {os_error})")),
    )
}

/// 既定の呼び出しキー。
#[must_use]
pub fn default_hotkeys() -> Vec<KeyChord> {
    parse_chord("W-C-i").map_or_else(|_| Vec::new(), |c| vec![c])
}

/// 呼び出しキーとして有効か。 `Ctrl`、`Alt`、`Win` のいずれかが要る（文字だけのキーを、全体の登録にしない）。
fn valid_hotkey(c: &KeyChord) -> bool {
    c.mods.contains(Mods::CTRL) || c.mods.contains(Mods::ALT) || c.mods.contains(Mods::WIN)
}

/// `[hotkey]` の設定の全体。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeySettings {
    /// `keys`（`RegisterHotKey` で登録するキー）。
    pub hotkeys: Vec<KeyChord>,
    /// `hook_keys`（フックで受け取るキー）。
    pub hook_hotkeys: Vec<KeyChord>,
    /// `win_tap_guard`。
    pub win_tap_mode: WinTapMode,
    /// `win_tap_window_ms`。
    pub win_tap_window_ms: u32,
}

/// `[hotkey]` の設定を、1 回の表の取得で読む（表でない型の誤りの警告が、関数ごとに重複しない。 全体レビュー CFG-06）。
/// 有効な `hook_keys` が 1 件以上あるときは、`keys = []` を、警告なしで受け付ける（既定の `W-C-i` を使わず、フックだけで
/// 呼び出す設定にできる。 全体レビュー KEY-09）。
pub fn read_hotkey_settings(doc: &ConfigDoc, bag: &mut DiagBag) -> HotkeySettings {
    let sec = doc.section("hotkey", bag);
    let hook_hotkeys = parse_hook_keys(&sec, bag);
    let mut hotkeys = read_hotkeys_in(&sec, !hook_hotkeys.is_empty(), bag);
    remove_hook_duplicates(&mut hotkeys, &hook_hotkeys, bag);
    HotkeySettings {
        hotkeys,
        hook_hotkeys,
        win_tap_mode: read_win_tap_mode_in(&sec, bag),
        win_tap_window_ms: read_win_tap_window_ms_in(&sec, bag),
    }
}

/// `[hotkey] keys` を読む。 書式が不正、修飾キーなし、空の配列のときは、全体を既定にして警告する。
pub fn read_hotkeys(doc: &ConfigDoc, bag: &mut DiagBag) -> Vec<KeyChord> {
    let sec = doc.section("hotkey", bag);
    read_hotkeys_in(&sec, false, bag)
}

/// `allow_empty` が真のとき、空の配列を、警告せずに受け付ける（`hook_keys` がある。 `keys` は、空になる）。
fn read_hotkeys_in(sec: &Section<'_>, allow_empty: bool, bag: &mut DiagBag) -> Vec<KeyChord> {
    let Some(list) = sec.get_str_array("keys", bag) else {
        return default_hotkeys();
    };
    let mut out: Vec<KeyChord> = Vec::new();
    for s in &list {
        match parse_chord(s) {
            Ok(c) if valid_hotkey(&c) => {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
            _ => {
                bag.push(Diag::new(
                    KeysDiag::HotkeyInvalid,
                    key_detail(&format!("hotkey.keys = {s}")),
                ));
                return default_hotkeys();
            }
        }
    }
    if out.is_empty() {
        if allow_empty {
            return out;
        }
        bag.push(Diag::new(
            KeysDiag::HotkeyInvalid,
            key_detail("hotkey.keys"),
        ));
        return default_hotkeys();
    }
    out
}

/// `[hotkey] hook_keys`（フックで受け取る呼び出しキー）を読む（`keybindings-modes/6.1`〜`6.3`）。
/// 既定は空。 書式が不正、または修飾キーなしのキーがあるときは、全体を空にして警告する。
/// `keys`（`RegisterHotKey` で登録するキー）と同じキーは、`keys` から除き、警告する（フックが受け取る）。
pub fn read_hook_hotkeys(
    doc: &ConfigDoc,
    keys: &mut Vec<KeyChord>,
    bag: &mut DiagBag,
) -> Vec<KeyChord> {
    let sec = doc.section("hotkey", bag);
    let out = parse_hook_keys(&sec, bag);
    remove_hook_duplicates(keys, &out, bag);
    out
}

fn parse_hook_keys(sec: &Section<'_>, bag: &mut DiagBag) -> Vec<KeyChord> {
    let Some(list) = sec.get_str_array("hook_keys", bag) else {
        return Vec::new();
    };
    let mut out: Vec<KeyChord> = Vec::new();
    for s in &list {
        match parse_chord(s) {
            Ok(c) if valid_hotkey(&c) => {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
            _ => {
                bag.push(Diag::new(
                    KeysDiag::HotkeyHookInvalid,
                    key_detail(&format!("hotkey.hook_keys = {s}")),
                ));
                return Vec::new();
            }
        }
    }
    out
}

fn remove_hook_duplicates(keys: &mut Vec<KeyChord>, hook: &[KeyChord], bag: &mut DiagBag) {
    for c in hook {
        if keys.contains(c) {
            keys.retain(|k| k != c);
            bag.push(Diag::new(
                KeysDiag::HotkeyHookDuplicate,
                key_detail(&format!("{c}")),
            ));
        }
    }
}

/// `[hotkey] win_tap_guard`（Win の単独押しの再送への対処）を読む（`keybindings-modes/6.13`）。
/// 既定は `off`。 未知の値は、`off` にして警告する。
pub fn read_win_tap_mode(doc: &ConfigDoc, bag: &mut DiagBag) -> WinTapMode {
    let sec = doc.section("hotkey", bag);
    read_win_tap_mode_in(&sec, bag)
}

fn read_win_tap_mode_in(sec: &Section<'_>, bag: &mut DiagBag) -> WinTapMode {
    sec.get_enum("win_tap_guard", WinTapMode::NAMES, bag)
        .unwrap_or(WinTapMode::Off)
}

/// `[hotkey] win_tap_window_ms`（再送とみなす時間。 ミリ秒）を読む（`keybindings-modes/6.13`）。 既定は 200。
/// 範囲外、小数、型の誤りは、既定にして警告する（共通の警告）。
pub fn read_win_tap_window_ms(doc: &ConfigDoc, bag: &mut DiagBag) -> u32 {
    let sec = doc.section("hotkey", bag);
    read_win_tap_window_ms_in(&sec, bag)
}

fn read_win_tap_window_ms_in(sec: &Section<'_>, bag: &mut DiagBag) -> u32 {
    let value = sec.get_int(
        "win_tap_window_ms",
        WIN_TAP_WINDOW_RANGE_MS,
        i64::from(WIN_TAP_WINDOW_MS),
        bag,
    );
    u32::try_from(value).unwrap_or(WIN_TAP_WINDOW_MS)
}

/// `[keys] defaults` を読む。 不正な値は、`all` にして警告する。
fn read_defaults(sec: &Section<'_>, bag: &mut DiagBag) -> DefaultSet {
    sec.get_enum("defaults", DefaultSet::NAMES, bag)
        .unwrap_or(DefaultSet::All)
}

/// 表（`[keys.bindings]` か `[keys.apps]`）の、キーの表記と値の組 1 つを読む。 不正なら、警告して `None`（その組だけを捨てる）。
/// `resolve` は、値（機能名、外部アプリケーションの名前）から機能を求める。
fn read_binding(
    sec: &Section<'_>,
    table: &str,
    chord_text: &str,
    resolve: &dyn Fn(&str) -> Option<Action>,
    none_is_removed: bool,
    bag: &mut DiagBag,
) -> Option<(KeyChord, Action)> {
    let value = sec.get_opt_str(chord_text, bag)?;
    let detail = format!("{table}.\"{chord_text}\" = {value}");
    let chord = match parse_chord(chord_text) {
        Ok(c) if !c.mods.contains(Mods::WIN) => c,
        _ => {
            bag.push(Diag::new(KeysDiag::ChordInvalid, key_detail(&detail)));
            return None;
        }
    };
    if chord.is_printable_only() {
        bag.push(Diag::new(KeysDiag::PrintableOnly, key_detail(&detail)));
        return None;
    }
    // 旧い版の `none`。 `block` と `passthrough` のどちらの意味か決められないため、指定を無効にする（`config-redesign/6.7`）。
    // `[keys.apps]` では、アプリケーションの名前として読む（`6.10`）。
    if none_is_removed && value == "none" {
        bag.push(Diag::new(KeysDiag::NoneRemoved, key_detail(&detail)));
        return None;
    }
    let Some(action) = resolve(&value) else {
        bag.push(Diag::new(KeysDiag::ActionUnknown, key_detail(&detail)));
        return None;
    };
    Some((chord, action))
}

/// 同じキーの組の重複を整理する。 値が同じなら 1 つにまとめ、異なれば、そのキーの組をすべて捨てて警告する
/// （`keybindings-modes/2.9`）。 順序は、最初に現れた順。
fn resolve_duplicates(raw: Vec<(KeyChord, Action)>, bag: &mut DiagBag) -> Vec<(KeyChord, Action)> {
    // `None` は、値が異なる重複で、捨てたキー。
    let mut seen: HashMap<KeyChord, Option<Action>> = HashMap::new();
    let mut order: Vec<KeyChord> = Vec::new();
    for (chord, action) in raw {
        match seen.get(&chord) {
            None => {
                seen.insert(chord, Some(action));
                order.push(chord);
            }
            Some(Some(first)) if *first == action => {}
            Some(Some(first)) => {
                bag.push(Diag::new(
                    KeysDiag::Duplicate,
                    key_detail(&format!("{chord} ({}, {})", first.name(), action.name())),
                ));
                seen.insert(chord, None);
            }
            Some(None) => {}
        }
    }
    order
        .into_iter()
        .filter_map(|c| seen.remove(&c).flatten().map(|a| (c, a)))
        .collect()
}

/// `[keys]`（`defaults`）、`[keys.bindings]`、`[keys.apps]` を読み、既定の割り当てに重ねた割り当てを返す（`keybindings-modes/2.4`、`2.5`、
/// `2.8`、`2.9`、`2.16`〜`2.18`）。 不正な組は、その組だけを捨てる。 `externals` は、定義済みの外部アプリケーションの名前。
pub fn read_keys(doc: &ConfigDoc, externals: &[String], bag: &mut DiagBag) -> KeyMap {
    let sec = doc.section("keys", bag);
    let set = read_defaults(&sec, bag);
    let mut raw: Vec<(KeyChord, Action)> = Vec::new();
    let by_name = |name: &str| match name {
        "block" => Some(Action::Block),
        "passthrough" => Some(Action::Passthrough),
        _ => Action::from_name(name),
    };
    // `[keys]` 直下の `defaults` 以外のキーは、割り当てとして読まない。 読まれないキーは、未知のキーとして警告される
    // （旧い版の割り当ては、`config_legacy` が、移行の案内にする）。
    if let Some(bindings) = sec.subsection("bindings", bag) {
        for chord_text in bindings.key_names() {
            raw.extend(read_binding(
                &bindings,
                "keys.bindings",
                &chord_text,
                &by_name,
                true,
                bag,
            ));
        }
    }
    if let Some(apps) = sec.subsection("apps", bag) {
        // 外部アプリケーションの名前は、定義の重複の判定（`actions/2.9`）と同じく、大文字小文字を区別せずに対応させる。
        // 完全一致を優先する。
        let by_app = |name: &str| {
            externals
                .iter()
                .find(|n| *n == name)
                .or_else(|| externals.iter().find(|n| n.eq_ignore_ascii_case(name)))
                .map(|n| Action::External(n.clone()))
        };
        for chord_text in apps.key_names() {
            raw.extend(read_binding(
                &apps,
                "keys.apps",
                &chord_text,
                &by_app,
                false,
                bag,
            ));
        }
    }
    let map = build_keymap(set, resolve_duplicates(raw, bag));
    if map.chords_of(&Action::Execute).is_empty() {
        bag.push(Diag::new(KeysDiag::NoExecute, key_detail("execute")));
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};
    use crate::keys::action::builtin_actions;
    use crate::keys::keymap::default_keymap;

    fn load(text: &str) -> (ConfigDoc, DiagBag) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse")
        };
        (doc, bag)
    }

    fn c(s: &str) -> KeyChord {
        parse_chord(s).unwrap()
    }

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    fn keys_of(text: &str, ext: &[&str]) -> (KeyMap, DiagBag) {
        let (doc, mut bag) = load(text);
        let ext: Vec<String> = ext.iter().map(|s| (*s).to_string()).collect();
        let m = read_keys(&doc, &ext, &mut bag);
        doc.report_unknown(&mut bag);
        (m, bag)
    }

    #[test]
    fn keybindings_modes_6_1_hook_keys_default_to_empty_and_accept_several_keys() {
        let (doc, mut bag) = load("");
        let mut keys = vec![c("W-C-i")];
        assert!(read_hook_hotkeys(&doc, &mut keys, &mut bag).is_empty());
        assert_eq!(keys, vec![c("W-C-i")]);
        assert!(bag.all().is_empty());
        let (doc, mut bag) = load("[hotkey]\nhook_keys = [\"W-a\", \"C-A-space\", \"W-a\"]\n");
        let mut keys = vec![c("W-C-i")];
        assert_eq!(
            read_hook_hotkeys(&doc, &mut keys, &mut bag),
            vec![c("W-a"), c("C-A-Space")]
        );
        doc.report_unknown(&mut bag);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
    }

    #[test]
    fn keybindings_modes_6_2_an_invalid_hook_key_empties_the_whole_setting_with_a_warning() {
        for text in [
            "[hotkey]\nhook_keys = [\"W-a\", \"Foo+Bar+\"]\n",
            "[hotkey]\nhook_keys = [\"W-a\", \"A\"]\n",
            "[hotkey]\nhook_keys = [\"W-a\", \"S-a\"]\n",
        ] {
            let (doc, mut bag) = load(text);
            let mut keys = vec![c("W-C-i")];
            assert!(
                read_hook_hotkeys(&doc, &mut keys, &mut bag).is_empty(),
                "{text}"
            );
            assert_eq!(ids(&bag), vec!["hotkey.hook_invalid"], "{text}");
            assert_eq!(keys, vec![c("W-C-i")]);
        }
    }

    #[test]
    fn keybindings_modes_6_3_a_key_in_both_lists_moves_to_hook_keys_with_a_warning() {
        let (doc, mut bag) = load("[hotkey]\nkeys = [\"W-a\", \"W-C-i\"]\nhook_keys = [\"W-a\"]\n");
        let mut keys = read_hotkeys(&doc, &mut bag);
        let hook = read_hook_hotkeys(&doc, &mut keys, &mut bag);
        assert_eq!(hook, vec![c("W-a")]);
        assert_eq!(keys, vec![c("W-C-i")]);
        assert_eq!(ids(&bag), vec!["hotkey.hook_duplicate"]);
        // `keys` が空になっても、既定に戻さない（フックが受け取る）
        let (doc, mut bag) = load("[hotkey]\nkeys = [\"W-a\"]\nhook_keys = [\"W-a\"]\n");
        let mut keys = read_hotkeys(&doc, &mut bag);
        let hook = read_hook_hotkeys(&doc, &mut keys, &mut bag);
        assert_eq!((keys, hook), (Vec::new(), vec![c("W-a")]));
    }

    #[test]
    fn keybindings_modes_1_1_several_hotkeys_are_accepted_and_the_default_is_win_ctrl_i() {
        let (doc, mut bag) = load("");
        assert_eq!(read_hotkeys(&doc, &mut bag), vec![c("W-C-i")]);
        assert!(bag.all().is_empty());
        let (doc, mut bag) = load("[hotkey]\nkeys = [\"W-C-i\", \"C-A-space\", \"C-A-Space\"]\n");
        assert_eq!(
            read_hotkeys(&doc, &mut bag),
            vec![c("W-C-i"), c("C-A-Space")]
        );
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_1_4_invalid_hotkeys_fall_back_to_the_default_with_one_warning() {
        for text in [
            "[hotkey]\nkeys = [\"C-Foo\"]\n",
            "[hotkey]\nkeys = [\"W-C-i\", \"bogus\"]\n",
            "[hotkey]\nkeys = [\"S-a\"]\n",
            "[hotkey]\nkeys = [\"A\"]\n",
            "[hotkey]\nkeys = [\"S-F3\"]\n",
            "[hotkey]\nkeys = []\n",
        ] {
            let (doc, mut bag) = load(text);
            assert_eq!(read_hotkeys(&doc, &mut bag), default_hotkeys(), "{text}");
            assert_eq!(ids(&bag), vec!["hotkey.invalid"], "{text}");
        }
        let (doc, mut bag) = load("[hotkey]\nkeys = \"W-k\"\n");
        assert_eq!(read_hotkeys(&doc, &mut bag), default_hotkeys());
        assert_eq!(bag.all().len(), 1);
    }

    #[test]
    fn keybindings_modes_2_5_no_settings_use_all_the_defaults() {
        let (m, bag) = keys_of("", &[]);
        assert_eq!(m, default_keymap());
        assert!(bag.all().is_empty());
        let (m, bag) = keys_of("[keys.bindings]\n\"C-m\" = \"execute\"\n", &[]);
        // 既定を残したまま、別のキーが足される。
        assert_eq!(m.chords_of(&Action::Execute), vec![c("Enter"), c("C-m")]);
        assert_eq!(m.lookup(&c("C-q")), Some(&Action::Quit));
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_2_5_defaults_selects_the_range_of_the_default_keys() {
        let (m, bag) = keys_of("[keys]\ndefaults = \"all\"\n", &[]);
        assert_eq!(m, default_keymap());
        assert!(bag.all().is_empty());
        let (m, bag) = keys_of("[keys]\ndefaults = \"basic\"\n", &[]);
        assert_eq!(m, build_keymap(DefaultSet::Basic, Vec::new()));
        assert_eq!(m.lookup(&c("Enter")), Some(&Action::Execute));
        assert!(m.lookup(&c("C-n")).is_none() && m.lookup(&c("F5")).is_none());
        assert!(bag.all().is_empty());
        // `none` は、Enter も外す。 実行にキーがないため、警告する（要件 2.18）。
        let (m, bag) = keys_of("[keys]\ndefaults = \"none\"\n", &[]);
        assert_eq!(m, build_keymap(DefaultSet::None, Vec::new()));
        assert_eq!(ids(&bag), vec!["keys.no_execute"]);
        // 利用者の指定は、`defaults` が何でも、有効。
        let (m, bag) = keys_of(
            "[keys]\ndefaults = \"none\"\n[keys.bindings]\n\"Enter\" = \"execute\"\n\"C-q\" = \"quit\"\n",
            &[],
        );
        assert_eq!(m.lookup(&c("Enter")), Some(&Action::Execute));
        assert_eq!(m.lookup(&c("C-q")), Some(&Action::Quit));
        assert_eq!(m.lookup(&c("Esc")), None);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_2_5_an_invalid_defaults_value_uses_all_with_a_warning() {
        for body in ["defaults = \"minimal\"", "defaults = \"\"", "defaults = 1"] {
            let (m, bag) = keys_of(&format!("[keys]\n{body}\n"), &[]);
            assert_eq!(m, default_keymap(), "{body}");
            assert_eq!(ids(&bag), vec!["config.invalid_value"], "{body}");
        }
        // 前後の空白と大文字小文字は、区別しない（`config-redesign/11.1`）。
        let (m, bag) = keys_of("[keys]\ndefaults = \" None \"\n", &[]);
        assert_eq!(m, build_keymap(DefaultSet::None, Vec::new()));
        assert_eq!(ids(&bag), vec!["keys.no_execute"]);
        let (m, bag) = keys_of("[keys]\ndefaults = \"ALL\"\n", &[]);
        assert_eq!(m, default_keymap());
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_2_4_block_removes_the_default_and_blocks_the_chord() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-a\" = \"block\"\n\"C-z\" = \"block\"\n",
            &[],
        );
        assert_eq!(m.lookup(&c("C-a")), Some(&Action::Block));
        assert!(m.chords_of(&Action::CaretHome).is_empty());
        assert_eq!(m.lookup(&c("C-z")), Some(&Action::Block));
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_2_5_a_user_chord_overrides_the_default_of_that_chord_without_a_warning() {
        let (m, bag) = keys_of("[keys.bindings]\n\"C-n\" = \"quit\"\n", &[]);
        assert_eq!(m.lookup(&c("C-n")), Some(&Action::Quit));
        assert_eq!(m.chords_of(&Action::MoveDown), vec![c("Down")]);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_2_8_an_invalid_chord_ignores_only_that_setting() {
        for chord in [
            "C-Foo", "c-a", "Ctrl+A", "C-S-A-", "C-C-a", "vk:0", "", "C-aa", "M-x",
        ] {
            let (m, bag) = keys_of(
                &format!("[keys.bindings]\n\"{chord}\" = \"execute\"\n\"C-w\" = \"quit\"\n"),
                &[],
            );
            assert_eq!(ids(&bag), vec!["keys.chord_invalid"], "{chord:?}");
            assert_eq!(m.lookup(&c("C-w")), Some(&Action::Quit), "{chord:?}");
            assert_eq!(m.chords_of(&Action::Execute), vec![c("Enter")], "{chord:?}");
        }
    }

    #[test]
    fn keybindings_modes_2_8_the_old_array_format_is_an_unknown_key() {
        // 機能名をキーにした旧書式。 `[keys]` 直下は、`defaults`、`bindings`、`apps` 以外を読まない。
        let (m, bag) = keys_of("[keys]\nexecute = [\"Enter\"]\nquit = \"C-w\"\n", &[]);
        assert_eq!(m, default_keymap());
        assert_eq!(ids(&bag), vec!["config.unknown_key", "config.unknown_key"]);
    }

    #[test]
    fn keybindings_modes_2_8_win_and_printable_only_chords_are_ignored() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"W-q\" = \"quit\"\n\"a\" = \"copy_path\"\n\"S-Space\" = \"block\"\n\"C-m\" = \"execute\"\n",
            &[],
        );
        assert_eq!(
            ids(&bag),
            // 表の中のキーは、文字コード順（`S-Space`、`W-q`、`a`）に読む。
            vec![
                "keys.printable_only",
                "keys.chord_invalid",
                "keys.printable_only"
            ]
        );
        assert_eq!(m.lookup(&c("C-m")), Some(&Action::Execute));
        assert_eq!(m.chords_of(&Action::Quit), vec![c("C-q")]);
        assert!(m.lookup(&c("S-Space")).is_none());
    }

    #[test]
    fn keybindings_modes_2_8_unknown_action_names_and_wrong_value_types_are_ignored() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-m\" = \"executee\"\n\"C-k\" = \"index_10\"\n\"C-j\" = 1\n\"C-l\" = [\"quit\"]\n",
            &[],
        );
        assert_eq!(m, default_keymap());
        assert_eq!(
            ids(&bag),
            // 表の中のキーは、文字コード順（`C-j`、`C-k`、`C-l`、`C-m`）に読む。
            vec![
                "config.invalid_value",
                "keys.action_unknown",
                "config.invalid_value",
                "keys.action_unknown",
            ]
        );
        // `block` と `passthrough` は、機能名と同じく、大文字小文字を区別する。
        let (_, bag) = keys_of("[keys.bindings]\n\"C-z\" = \"Block\"\n", &[]);
        assert_eq!(ids(&bag), vec!["keys.action_unknown"]);
    }

    #[test]
    fn keybindings_modes_2_9_duplicates_with_the_same_value_become_one_without_a_warning() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-z\" = \"block\"\n\"C-Z\" = \"block\"\n",
            &[],
        );
        assert_eq!(m.lookup(&c("C-z")), Some(&Action::Block));
        assert!(bag.all().is_empty());
    }

    #[test]
    fn keybindings_modes_2_9_duplicates_with_different_values_are_dropped_and_the_default_stays() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-n\" = \"quit\"\n\"C-N\" = \"execute\"\n\"C-k\" = \"quit\"\n\"C-K\" = \"block\"\n\"C-m\" = \"execute\"\n",
            &[],
        );
        assert_eq!(ids(&bag), vec!["keys.duplicate", "keys.duplicate"]);
        // 既定のあるキーは、既定が残る。 既定のないキーは、割り当てなし。 重複のないキーは、有効のまま。
        assert_eq!(m.lookup(&c("C-n")), Some(&Action::MoveDown));
        assert!(m.lookup(&c("C-k")).is_none());
        assert_eq!(m.lookup(&c("C-m")), Some(&Action::Execute));
        let texts: Vec<String> = bag.all().iter().map(|d| d.render()).collect();
        assert!(
            texts
                .iter()
                .any(|t| t.contains("C-n") && t.contains("quit") && t.contains("execute")),
            "{texts:?}"
        );
        // 3 つ目が、最初と同じ値でも、捨てたキーは戻らない。
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-k\" = \"quit\"\n\"C-K\" = \"execute\"\n\"C-A-k\" = \"quit\"\n",
            &[],
        );
        assert!(m.lookup(&c("C-k")).is_none());
        assert_eq!(m.lookup(&c("C-A-k")), Some(&Action::Quit));
        assert_eq!(ids(&bag), vec!["keys.duplicate"]);
    }

    #[test]
    fn keybindings_modes_2_12_every_action_can_be_assigned_a_key() {
        let mut text = String::from("[keys]\ndefaults = \"none\"\n[keys.bindings]\n");
        let mut expect = Vec::new();
        for (i, (name, action)) in builtin_actions().into_iter().enumerate() {
            let chord = if i >= 24 {
                format!("C-S-A-F{}", i % 24 + 1)
            } else {
                format!("C-A-F{}", i % 24 + 1)
            };
            text.push_str(&format!("\"{chord}\" = \"{name}\"\n"));
            expect.push((action, c(&chord)));
        }
        let (m, bag) = keys_of(&text, &[]);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        for (a, ch) in expect {
            assert_eq!(m.chords_of(&a), vec![ch], "{}", a.name());
            assert_eq!(m.lookup(&ch), Some(&a));
        }
    }

    /// 外部アプリケーションの名前は、大文字小文字を区別せずに対応する。 完全一致を優先する。
    #[test]
    fn keybindings_modes_2_16_external_application_names_match_ignoring_case() {
        let (m, bag) = keys_of(
            "[keys.apps]\n\"C-A-e\" = \"editor\"\n\"C-A-t\" = \"tool\"\n\"C-A-y\" = \"TOOL\"\n",
            &["Editor", "tool"],
        );
        assert_eq!(
            m.lookup(&c("C-A-e")),
            Some(&Action::External("Editor".into()))
        );
        assert_eq!(
            m.chords_of(&Action::External("tool".into())),
            vec![c("C-A-t"), c("C-A-y")]
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
    }

    #[test]
    fn keybindings_modes_2_16_unknown_external_names_and_non_strings_are_ignored() {
        let (m, bag) = keys_of(
            "[keys.apps]\n\"C-A-e\" = \"Editor\"\n\"C-A-g\" = \"Ghost\"\n\"C-A-t\" = 5\n",
            &["Editor", "Other"],
        );
        assert_eq!(
            m.lookup(&c("C-A-e")),
            Some(&Action::External("Editor".into()))
        );
        assert!(m.lookup(&c("C-A-g")).is_none());
        assert!(m.chords_of(&Action::External("Other".into())).is_empty());
        assert_eq!(
            ids(&bag),
            vec!["keys.action_unknown", "config.invalid_value"]
        );
        // `[keys.apps]` では、`none` は、機能でなく、外部アプリケーションの名前として読む。
        let (m, bag) = keys_of("[keys.apps]\n\"C-A-z\" = \"none\"\n", &["Editor"]);
        assert!(m.lookup(&c("C-A-z")).is_none());
        assert_eq!(ids(&bag), vec!["keys.action_unknown"]);
    }

    #[test]
    fn keybindings_modes_2_9_an_external_application_overrides_a_default_and_duplicates_are_checked_across_both_tables()
     {
        let (m, bag) = keys_of("[keys.apps]\n\"C-n\" = \"Editor\"\n", &["Editor"]);
        assert_eq!(
            m.lookup(&c("C-n")),
            Some(&Action::External("Editor".into()))
        );
        assert_eq!(m.chords_of(&Action::MoveDown), vec![c("Down")]);
        assert!(bag.all().is_empty());
        // `[keys]` と `[keys.apps]` の同じキーで、値が異なる。
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-A-e\" = \"quit\"\n[keys.apps]\n\"C-A-E\" = \"Editor\"\n",
            &["Editor"],
        );
        assert!(m.lookup(&c("C-A-e")).is_none());
        assert_eq!(ids(&bag), vec!["keys.duplicate"]);
    }

    #[test]
    fn keybindings_modes_2_18_a_warning_is_given_when_execute_has_no_key() {
        let (m, bag) = keys_of("[keys.bindings]\n\"Enter\" = \"block\"\n", &[]);
        assert!(m.chords_of(&Action::Execute).is_empty());
        assert_eq!(ids(&bag), vec!["keys.no_execute"]);
        // 別のキーを足せば、警告しない。
        let (_, bag) = keys_of(
            "[keys.bindings]\n\"Enter\" = \"block\"\n\"C-m\" = \"execute\"\n",
            &[],
        );
        assert!(bag.all().is_empty());
    }

    /// `win_tap_window_ms`: 既定は 200。 範囲は 10〜2000。 範囲外、小数、型の誤りは、既定にして、1 件警告する（要件 6.13）。
    #[test]
    fn keybindings_modes_6_13_win_tap_window_ms_is_read_in_range() {
        let (doc, mut bag) = load("");
        assert_eq!(read_win_tap_window_ms(&doc, &mut bag), 200);
        assert!(bag.all().is_empty());
        for ok in [10, 200, 350, 2000] {
            let (doc, mut bag) = load(&format!("[hotkey]\nwin_tap_window_ms = {ok}\n"));
            assert_eq!(read_win_tap_window_ms(&doc, &mut bag), ok, "{ok}");
            assert!(bag.all().is_empty(), "{ok}");
        }
        for bad in ["9", "0", "-5", "2001", "100.5", "\"300\"", "true"] {
            let (doc, mut bag) = load(&format!("[hotkey]\nwin_tap_window_ms = {bad}\n"));
            assert_eq!(read_win_tap_window_ms(&doc, &mut bag), 200, "{bad}");
            assert_eq!(ids(&bag), vec!["config.invalid_value"], "{bad}");
        }
    }

    #[test]
    fn keybindings_modes_6_13_win_tap_guard_defaults_to_off_and_reads_three_values() {
        let (doc, mut bag) = load("");
        assert_eq!(read_win_tap_mode(&doc, &mut bag), WinTapMode::Off);
        assert!(bag.all().is_empty());
        for (text, expected) in [
            ("off", WinTapMode::Off),
            ("swallow", WinTapMode::Swallow),
            ("Mask", WinTapMode::Mask),
        ] {
            let (doc, mut bag) = load(&format!("[hotkey]\nwin_tap_guard = \"{text}\"\n"));
            assert_eq!(read_win_tap_mode(&doc, &mut bag), expected);
            assert!(bag.all().is_empty(), "{text}");
        }
    }

    #[test]
    fn keybindings_modes_6_13_an_unknown_win_tap_guard_falls_back_to_off_with_a_warning() {
        for body in [
            "win_tap_guard = \"on\"",
            "win_tap_guard = \"\"",
            "win_tap_guard = 1",
        ] {
            let (doc, mut bag) = load(&format!("[hotkey]\n{body}\n"));
            assert_eq!(read_win_tap_mode(&doc, &mut bag), WinTapMode::Off, "{body}");
            assert!(!bag.all().is_empty(), "{body}");
        }
    }

    #[test]
    fn keybindings_modes_1_1_ctrl_alone_or_alt_alone_is_enough_for_a_hotkey() {
        let (doc, mut bag) = load("[hotkey]\nkeys = [\"C-F12\", \"A-F11\"]\n");
        assert_eq!(read_hotkeys(&doc, &mut bag), vec![c("C-F12"), c("A-F11")]);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
    }

    #[test]
    fn keybindings_modes_1_5_hint_names_the_setting_and_is_ascii() {
        assert!(NO_CALL_KEY_HINT.is_ascii());
        assert!(NO_CALL_KEY_HINT.contains("[hotkey] keys"));
        // 状態の行に出る警告の本文とは、別の文である。
        assert_ne!(NO_CALL_KEY_HINT, KeysDiag::HotkeyRegisterFailed.message());
    }

    #[test]
    fn nfr_1_5_keys_messages_are_english_ascii_and_differ_by_kind() {
        let all = [
            KeysDiag::ChordInvalid,
            KeysDiag::ActionUnknown,
            KeysDiag::Duplicate,
            KeysDiag::NoneRemoved,
            KeysDiag::NoExecute,
            KeysDiag::PrintableOnly,
            KeysDiag::HotkeyInvalid,
            KeysDiag::HotkeyRegisterFailed,
            KeysDiag::HotkeyHookInvalid,
            KeysDiag::HotkeyHookDuplicate,
            KeysDiag::HotkeyHookFailed,
            KeysDiag::ReloadKept,
        ];
        let mut messages: Vec<&str> = all.iter().map(|k| k.message()).collect();
        assert!(messages.iter().all(|m| m.is_ascii() && !m.is_empty()));
        messages.sort_unstable();
        messages.dedup();
        assert_eq!(messages.len(), all.len());
    }

    /// `hook_keys` だけで呼び出す構成（`keys = []`）を、警告なしで受け付ける（全体レビュー KEY-09）。
    #[test]
    fn keybindings_modes_6_1_hook_keys_alone_is_accepted_with_empty_keys() {
        let (doc, mut bag) = load("[hotkey]\nkeys = []\nhook_keys = [\"W-a\"]\n");
        let h = read_hotkey_settings(&doc, &mut bag);
        assert!(h.hotkeys.is_empty());
        assert_eq!(h.hook_hotkeys, vec![c("W-a")]);
        assert!(ids(&bag).is_empty(), "{:?}", ids(&bag));
        // `hook_keys` が無効なら、`keys = []` は、これまでどおり、警告して既定にする。
        let (doc, mut bag) = load("[hotkey]\nkeys = []\nhook_keys = [\"a\"]\n");
        let h = read_hotkey_settings(&doc, &mut bag);
        assert_eq!(h.hotkeys, default_hotkeys());
        assert!(h.hook_hotkeys.is_empty());
        assert_eq!(ids(&bag).len(), 2, "{:?}", ids(&bag));
        // `hook_keys` がなければ、`keys = []` は、警告して既定。
        let (doc, mut bag) = load("[hotkey]\nkeys = []\n");
        assert_eq!(
            read_hotkey_settings(&doc, &mut bag).hotkeys,
            default_hotkeys()
        );
        assert_eq!(ids(&bag).len(), 1);
    }

    /// `[hotkey]` が表でないとき、同じ警告を 1 件だけ出す（4 つの読み取りで重複しない。 全体レビュー CFG-06）。
    #[test]
    fn keybindings_modes_6_1_a_non_table_hotkey_warns_once() {
        let (doc, mut bag) = load("hotkey = \"W-C-i\"\n");
        let h = read_hotkey_settings(&doc, &mut bag);
        assert_eq!(h.hotkeys, default_hotkeys());
        assert_eq!(h.win_tap_mode, WinTapMode::Off);
        assert_eq!(ids(&bag).len(), 1, "{:?}", ids(&bag));
    }

    /// `keys` と `hook_keys` に同じキーがあるとき、`keys` から除き、警告する（まとめて読んでも、同じ）。
    #[test]
    fn keybindings_modes_6_1_a_key_in_both_lists_moves_to_the_hook() {
        let (doc, mut bag) = load("[hotkey]\nkeys = [\"W-a\", \"C-F12\"]\nhook_keys = [\"W-a\"]\n");
        let h = read_hotkey_settings(&doc, &mut bag);
        assert_eq!(h.hotkeys, vec![c("C-F12")]);
        assert_eq!(h.hook_hotkeys, vec![c("W-a")]);
        assert_eq!(ids(&bag), vec!["hotkey.hook_duplicate"]);
    }

    /// config-redesign/6.2: キー割り当ては、`[keys.bindings]` から読む。 外部アプリケーションの割り当ては、`[keys.apps]` から読む。
    #[test]
    fn config_redesign_6_2_bindings_and_apps_are_read_from_their_own_tables() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-n\" = \"quit\"\n[keys.apps]\n\"C-A-e\" = \"Editor\"\n",
            &["Editor"],
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(m.lookup(&c("C-n")), Some(&Action::Quit));
        assert_eq!(
            m.lookup(&c("C-A-e")),
            Some(&Action::External("Editor".into()))
        );
    }

    /// config-redesign/6.4: `[keys]` 直下の、キーの表記として読めないキー（誤記を含む）は、未知のキーの警告になる。
    #[test]
    fn config_redesign_6_4_a_misspelled_key_directly_under_keys_is_unknown() {
        let (m, bag) = keys_of("[keys]\ndefalts = \"basic\"\nbinding = 1\n", &[]);
        assert_eq!(m, default_keymap());
        assert_eq!(ids(&bag), vec!["config.unknown_key", "config.unknown_key"]);
    }

    /// config-redesign/2.1: `[keys]` 直下の旧い割り当てと、`[keys.external]` は、キーごとに移行の案内になり、割り当てとして読まない。
    /// キーの表記として読めない名前は、旧キーでなく、未知のキーである。
    #[test]
    fn config_redesign_2_1_old_chord_keys_and_keys_external_are_migrated_not_read() {
        use crate::common::config_legacy::report_legacy;
        let (doc, mut bag) = load(
            "[keys]\n\"C-n\" = \"quit\"\n\"C-A-e\" = \"Editor\"\nC-xx = 1\n[keys.external]\n\"C-A-t\" = \"Tool\"\n",
        );
        report_legacy(&doc, &mut bag);
        let m = read_keys(&doc, &["Editor".to_string(), "Tool".to_string()], &mut bag);
        doc.report_unknown(&mut bag);
        assert_eq!(m, default_keymap(), "no old setting is read");
        assert_eq!(
            ids(&bag),
            vec![
                "config.migrated_key",
                "config.migrated_key",
                "config.migrated_key",
                "config.unknown_key",
            ]
        );
        let text: Vec<String> = bag.all().iter().map(|d| d.render()).collect();
        assert!(
            text.iter()
                .any(|t| t.contains("[old: keys.C-n, new: keys.bindings]")),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|t| t.contains("[old: keys.external, new: keys.apps]")),
            "{text:?}"
        );
    }

    /// config-redesign/6.6: `passthrough` は、そのキーの既定の割り当てを外し、キーマップに何も残さない。
    /// `block` は、`Block` として残す。 既定のないキーへの `passthrough` も、何も残さない。
    #[test]
    fn config_redesign_6_6_passthrough_removes_the_default_and_leaves_nothing() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-a\" = \"passthrough\"\n\"C-z\" = \"passthrough\"\n\"C-e\" = \"block\"\n",
            &[],
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert!(m.lookup(&c("C-a")).is_none(), "the default C-a is removed");
        assert!(m.chords_of(&Action::CaretHome).is_empty());
        assert!(m.lookup(&c("C-z")).is_none());
        assert_eq!(m.lookup(&c("C-e")), Some(&Action::Block));
        assert!(m.chords_of(&Action::Passthrough).is_empty());
        // 別の機能を割り当てたキーは、その機能になる。
        assert_eq!(m.lookup(&c("Enter")), Some(&Action::Execute));
    }

    /// config-redesign/6.7: `none` は、指定を無効にして、移行先（`block`、`passthrough`）を案内する。 既定の割り当ては残る。
    #[test]
    fn config_redesign_6_7_none_is_rejected_with_a_hint_and_the_default_stays() {
        let (m, bag) = keys_of("[keys.bindings]\n\"C-a\" = \"none\"\n", &[]);
        assert_eq!(m, default_keymap());
        assert_eq!(ids(&bag), vec!["keys.none_removed"]);
        let text = bag.all()[0].render();
        assert!(
            text.contains("block") && text.contains("passthrough"),
            "{text}"
        );
        assert!(text.contains("keys.bindings"), "{text}");
    }

    /// config-redesign/6.8: 同じキーに `block` と `passthrough` を書いたとき、値が異なる重複として、そのキーの指定を無効にする。
    /// 修飾キーのない文字のキーへの指定は、拒否する。
    #[test]
    fn config_redesign_6_8_block_and_passthrough_follow_the_duplicate_and_printable_rules() {
        let (m, bag) = keys_of(
            "[keys.bindings]\n\"C-a\" = \"block\"\n\"C-A\" = \"passthrough\"\n\"a\" = \"passthrough\"\n\"b\" = \"block\"\n",
            &[],
        );
        assert_eq!(
            ids(&bag),
            vec![
                "keys.printable_only",
                "keys.printable_only",
                "keys.duplicate"
            ]
        );
        assert_eq!(
            m.lookup(&c("C-a")),
            Some(&Action::CaretHome),
            "the default stays"
        );
    }

    /// config-redesign/6.10: `[keys.apps]` の値の `none` は、アプリケーションの名前である。
    #[test]
    fn config_redesign_6_10_none_in_apps_is_an_application_name() {
        let (m, bag) = keys_of("[keys.apps]\n\"C-A-z\" = \"none\"\n", &["none"]);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(
            m.lookup(&c("C-A-z")),
            Some(&Action::External("none".into()))
        );
    }
}
