//! キー割り当て（`keybindings-modes/2.1`、`2.4`〜`2.6`、`2.12`）。 既定の割り当ての集合と、利用者の指定を重ねた割り当て。

use super::action::Action;
use super::chord::{KeyChord, parse_chord};
use std::collections::HashMap;

/// 既定の割り当ての範囲（`[keys] defaults`。 `keybindings-modes/2.5`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DefaultSet {
    /// すべての既定の割り当て。
    #[default]
    All,
    /// Enter、Esc、上下左右、PageUp、PageDown だけ。
    Basic,
    /// なし。
    None,
}

impl DefaultSet {
    /// 設定の語彙（`Section::get_enum` に渡す。 `config-redesign/11.1`）。
    pub const NAMES: &'static [(&'static str, Self)] = &[
        ("all", Self::All),
        ("basic", Self::Basic),
        ("none", Self::None),
    ];
}

/// キーから機能への割り当て。 `Action::Block` は、キーを入力欄に渡さない割り当て。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyMap {
    reverse: HashMap<KeyChord, Action>,
}

impl KeyMap {
    /// 割り当ての列から作る。 同じキーが複数あれば、後のものが、前のものを上書きする。
    /// `Action::Passthrough` は、そのキーの、それまでの割り当てを外し、自身は残さない（`config-redesign/6.6`）。
    #[must_use]
    pub fn from_bindings(bindings: impl IntoIterator<Item = (KeyChord, Action)>) -> Self {
        let mut reverse = HashMap::new();
        for (chord, action) in bindings {
            if action == Action::Passthrough {
                reverse.remove(&chord);
            } else {
                reverse.insert(chord, action);
            }
        }
        Self { reverse }
    }

    /// キーに割り当てた機能。
    #[must_use]
    pub fn lookup(&self, c: &KeyChord) -> Option<&Action> {
        self.reverse.get(c)
    }

    /// 機能に割り当てたキー（キーの順）。 なければ空。
    #[must_use]
    pub fn chords_of(&self, a: &Action) -> Vec<KeyChord> {
        let mut v: Vec<KeyChord> = self
            .reverse
            .iter()
            .filter(|(_, x)| *x == a)
            .map(|(c, _)| *c)
            .collect();
        v.sort_unstable();
        v
    }
}

/// 既定の割り当て（設定の機能名、キーの表記）。
const DEFAULTS: &[(&str, &[&str])] = &[
    ("execute", &["Enter"]),
    ("close_window", &["Esc"]),
    ("start_args_input", &["Tab"]),
    ("move_up", &["Up", "C-p"]),
    ("move_down", &["Down", "C-n"]),
    ("page_up", &["PageUp"]),
    ("page_down", &["PageDown"]),
    ("move_first", &["C-Home"]),
    ("move_last", &["C-End"]),
    ("caret_left", &["Left", "C-b"]),
    ("caret_right", &["Right", "C-f"]),
    ("caret_home", &["C-a"]),
    ("caret_end", &["C-e"]),
    ("index_1", &["A-1"]),
    ("index_2", &["A-2"]),
    ("index_3", &["A-3"]),
    ("index_4", &["A-4"]),
    ("index_5", &["A-5"]),
    ("index_6", &["A-6"]),
    ("index_7", &["A-7"]),
    ("index_8", &["A-8"]),
    ("index_9", &["A-9"]),
    ("next_index", &["F3"]),
    ("prev_index", &["S-F3"]),
    ("next_search_mode", &["F2"]),
    ("cycle_kind_filter", &["F6"]),
    ("toggle_run_mode", &["F4"]),
    ("reload_config", &["F5"]),
    ("toggle_select", &["Insert"]),
    ("clear_selection", &["C-d"]),
    ("start_external_launcher", &["C-Tab"]),
    ("copy_path", &["C-S-c"]),
    ("rebuild_index", &["C-F5"]),
    ("save_snapshot", &["C-s"]),
    ("clear_history", &["C-S-Delete"]),
    ("quit", &["C-q"]),
];

/// `defaults = "basic"` のキー（`keybindings-modes/2.5`）。 すべて、`DEFAULTS` にある。
const BASIC_KEYS: &[&str] = &[
    "Enter", "Esc", "Up", "Down", "PageUp", "PageDown", "Left", "Right",
];

/// 既定の割り当て（キーと機能）。 外部アプリケーションは、既定を持たない。
#[must_use]
pub fn default_chords(set: DefaultSet) -> Vec<(KeyChord, Action)> {
    let basic: Vec<KeyChord> = BASIC_KEYS
        .iter()
        .filter_map(|k| parse_chord(k).ok())
        .collect();
    let mut out = Vec::new();
    for (name, keys) in DEFAULTS {
        let Some(action) = Action::from_name(name) else {
            continue;
        };
        for chord in keys.iter().filter_map(|k| parse_chord(k).ok()) {
            let wanted = match set {
                DefaultSet::All => true,
                DefaultSet::Basic => basic.contains(&chord),
                DefaultSet::None => false,
            };
            if wanted {
                out.push((chord, action.clone()));
            }
        }
    }
    out
}

/// 既定の割り当てに、利用者の指定を、キー単位で重ねる。 同じキーは、利用者の指定が上書きする。
#[must_use]
pub fn build_keymap(set: DefaultSet, user: Vec<(KeyChord, Action)>) -> KeyMap {
    KeyMap::from_bindings(default_chords(set).into_iter().chain(user))
}

/// `defaults = "all"` の割り当て。 すべての機能（外部アプリケーションを除く）が、1 つ以上のキーを持ち、互いに衝突しない。
#[must_use]
pub fn default_keymap() -> KeyMap {
    build_keymap(DefaultSet::All, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::action::builtin_actions;

    fn c(s: &str) -> KeyChord {
        parse_chord(s).unwrap()
    }

    #[test]
    fn keybindings_modes_2_6_defaults_cover_every_action_and_do_not_conflict() {
        let all = default_chords(DefaultSet::All);
        let map = default_keymap();
        // 同じキーが 2 つの機能にない（逆引きの件数が、割り当ての件数と同じ）。
        assert_eq!(map.reverse.len(), all.len());
        for (name, action) in builtin_actions() {
            assert!(!map.chords_of(&action).is_empty(), "{name}");
        }
        // DEFAULTS の表記がすべて解析でき、機能名がすべて一覧にある。
        for (name, keys) in DEFAULTS {
            assert!(Action::from_name(name).is_some(), "{name}");
            for k in *keys {
                assert!(parse_chord(k).is_ok(), "{k}");
            }
        }
        assert_eq!(DEFAULTS.len(), builtin_actions().len());
    }

    #[test]
    fn keybindings_modes_2_7_default_assignments_match_the_requirement() {
        let m = default_keymap();
        let at = |s: &str| m.lookup(&c(s)).cloned();
        assert_eq!(at("Enter"), Some(Action::Execute));
        assert_eq!(at("Esc"), Some(Action::CloseWindow));
        assert_eq!(at("Up"), Some(Action::MoveUp));
        assert_eq!(at("Down"), Some(Action::MoveDown));
        assert_eq!(at("PageUp"), Some(Action::PageUp));
        assert_eq!(at("PageDown"), Some(Action::PageDown));
        assert_eq!(at("C-n"), Some(Action::MoveDown));
        assert_eq!(at("C-p"), Some(Action::MoveUp));
        assert_eq!(at("Left"), Some(Action::CaretLeft));
        assert_eq!(at("Right"), Some(Action::CaretRight));
        assert_eq!(at("C-b"), Some(Action::CaretLeft));
        assert_eq!(at("C-f"), Some(Action::CaretRight));
        assert_eq!(at("C-a"), Some(Action::CaretHome));
        assert_eq!(at("C-e"), Some(Action::CaretEnd));
        assert_eq!(at("Tab"), Some(Action::StartArgsInput));
        assert_eq!(at("F6"), Some(Action::CycleKindFilter));
        for i in 1..=9u8 {
            assert_eq!(at(&format!("A-{i}")), Some(Action::Index(i)));
        }
    }

    #[test]
    fn keybindings_modes_2_7_text_editing_keys_stay_unassigned() {
        let m = default_keymap();
        for s in [
            "Space",
            "Home",
            "End",
            "Backspace",
            "Delete",
            "C-Left",
            "C-Right",
            "C-c",
            "C-v",
            "C-x",
            "C-z",
            "A",
            "S-a",
            "1",
        ] {
            assert!(m.lookup(&c(s)).is_none(), "{s}");
        }
        // 既定のキーに、文字だけのキーがない。
        for (ch, _) in default_chords(DefaultSet::All) {
            assert!(
                !ch.is_printable_only() && !ch.mods.contains(super::super::chord::Mods::WIN),
                "{ch}"
            );
        }
    }

    #[test]
    fn keybindings_modes_2_5_default_sets_are_all_basic_and_none() {
        assert_eq!(DefaultSet::default(), DefaultSet::All);
        let names: Vec<&str> = DefaultSet::NAMES.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["all", "basic", "none"]);
        assert!(default_chords(DefaultSet::None).is_empty());
        let basic = default_chords(DefaultSet::Basic);
        let expect = [
            ("Enter", Action::Execute),
            ("Esc", Action::CloseWindow),
            ("Up", Action::MoveUp),
            ("Down", Action::MoveDown),
            ("PageUp", Action::PageUp),
            ("PageDown", Action::PageDown),
            ("Left", Action::CaretLeft),
            ("Right", Action::CaretRight),
        ];
        assert_eq!(basic.len(), expect.len());
        for (key, action) in expect {
            assert!(basic.contains(&(c(key), action.clone())), "{key}");
        }
        // `basic` は、`all` の部分集合。
        let all = default_chords(DefaultSet::All);
        assert!(basic.iter().all(|b| all.contains(b)));
        assert!(all.len() > basic.len());
        for key in BASIC_KEYS {
            assert!(all.iter().any(|(ch, _)| *ch == c(key)), "{key}");
        }
    }

    #[test]
    fn keybindings_modes_2_1_one_action_can_have_several_chords_and_lookup_is_the_inverse() {
        let m = KeyMap::from_bindings([
            (c("Enter"), Action::Execute),
            (c("C-m"), Action::Execute),
            (c("C-q"), Action::Quit),
        ]);
        assert_eq!(m.chords_of(&Action::Execute), vec![c("Enter"), c("C-m")]);
        assert_eq!(m.lookup(&c("C-m")), Some(&Action::Execute));
        assert!(m.chords_of(&Action::CopyPath).is_empty());
        // 同じキーは、後の割り当てが上書きする。
        let m = KeyMap::from_bindings([(c("C-k"), Action::Execute), (c("C-k"), Action::Quit)]);
        assert_eq!(m.lookup(&c("C-k")), Some(&Action::Quit));
        assert!(m.chords_of(&Action::Execute).is_empty());
    }

    #[test]
    fn keybindings_modes_2_5_a_user_chord_overrides_the_default_of_the_same_chord() {
        let m = build_keymap(DefaultSet::All, vec![(c("C-n"), Action::Quit)]);
        assert_eq!(m.lookup(&c("C-n")), Some(&Action::Quit));
        assert_eq!(m.chords_of(&Action::MoveDown), vec![c("Down")]);
        // 上書きされなかった既定は、そのまま。
        assert_eq!(m.lookup(&c("C-p")), Some(&Action::MoveUp));
        // 既定のキーを残したまま、別のキーを足せる。
        let m = build_keymap(DefaultSet::All, vec![(c("C-j"), Action::MoveDown)]);
        let mut expect = vec![c("Down"), c("C-n"), c("C-j")];
        expect.sort_unstable();
        assert_eq!(m.chords_of(&Action::MoveDown), expect);
    }

    #[test]
    fn keybindings_modes_2_4_none_removes_the_chord_and_blocks_it() {
        let m = build_keymap(DefaultSet::All, vec![(c("C-a"), Action::Block)]);
        assert_eq!(m.lookup(&c("C-a")), Some(&Action::Block));
        assert!(m.chords_of(&Action::CaretHome).is_empty());
        // 既定にないキー（入力欄の標準の編集のキー）も、遮断できる。
        let m = build_keymap(DefaultSet::All, vec![(c("C-z"), Action::Block)]);
        assert_eq!(m.lookup(&c("C-z")), Some(&Action::Block));
        assert_eq!(m.chords_of(&Action::Block), vec![c("C-z")]);
    }

    #[test]
    fn keybindings_modes_2_5_basic_and_none_sets_keep_only_their_chords_plus_the_user_chords() {
        let m = build_keymap(DefaultSet::Basic, vec![(c("C-q"), Action::Quit)]);
        assert_eq!(m.lookup(&c("Enter")), Some(&Action::Execute));
        assert_eq!(m.lookup(&c("C-q")), Some(&Action::Quit));
        assert!(m.lookup(&c("C-n")).is_none());
        assert!(m.lookup(&c("F5")).is_none());
        let m = build_keymap(DefaultSet::None, Vec::new());
        assert!(m.chords_of(&Action::Execute).is_empty());
        assert_eq!(m, KeyMap::from_bindings([]));
    }
}
