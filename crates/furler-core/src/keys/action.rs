//! 機能の一覧と設定の機能名（`keybindings-modes/2.2`）。

/// キーに割り当てる機能。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// 実行。
    Execute,
    /// 選択の切り替え。
    ToggleSelect,
    /// 選択の解除。
    ClearSelection,
    /// 候補を上へ。
    MoveUp,
    /// 候補を下へ。
    MoveDown,
    /// 候補の先頭へ。
    MoveFirst,
    /// 候補の末尾へ。
    MoveLast,
    /// 候補を 1 ページ上へ。
    PageUp,
    /// 候補を 1 ページ下へ。
    PageDown,
    /// 入力欄のカーソルを 1 文字左へ。
    CaretLeft,
    /// 入力欄のカーソルを 1 文字右へ。
    CaretRight,
    /// 入力欄のカーソルを先頭へ。
    CaretHome,
    /// 入力欄のカーソルを末尾へ。
    CaretEnd,
    /// ウィンドウを閉じる。
    CloseWindow,
    /// 次のインデックス。
    NextIndex,
    /// 前のインデックス。
    PrevIndex,
    /// 番号を指定したインデックス（1〜9）。
    Index(u8),
    /// 次の検索モード。
    NextSearchMode,
    /// 種類の絞り込みの切り替え（`keybindings-modes/3.9`）。
    CycleKindFilter,
    /// 実行モードの切り替え。
    ToggleRunMode,
    /// 引数入力モードの開始。
    StartArgsInput,
    /// External Launcher モードの開始（`keybindings-modes/3.10`）。
    StartExternalLauncher,
    /// 対象のフルパスの取得。
    CopyPath,
    /// インデックスの再構築。
    RebuildIndex,
    /// スナップショットの保存。
    SaveSnapshot,
    /// 履歴の消去。
    ClearHistory,
    /// 設定の再読み込み。
    ReloadConfig,
    /// Furler の終了。
    Quit,
    /// 外部アプリケーションの呼び出し（外部アプリケーションの名前）。
    External(String),
    /// 設定の `block`。 何も実行せず、キーを入力欄に渡さない（`keybindings-modes/2.4`、`config-redesign/6.5`）。
    /// 機能の一覧（`builtin_actions`）には含めない。
    Block,
    /// 設定の `passthrough`。 キーの既定の割り当てを解除し、キーを入力欄の通常の処理に渡す（`config-redesign/6.6`）。
    /// 設定の読み取りの途中だけで使い、キーマップ（`KeyMap`）には残らない。 機能の一覧には含めない。
    Passthrough,
}

/// 外部アプリケーションを除く機能の、設定の名前と値。 一覧の順が、診断と試験の順になる。
#[must_use]
pub fn builtin_actions() -> Vec<(&'static str, Action)> {
    use Action::StartExternalLauncher;
    use Action::{
        CaretEnd, CaretHome, CaretLeft, CaretRight, ClearHistory, ClearSelection, CloseWindow,
        CopyPath, CycleKindFilter, Execute, MoveDown, MoveFirst, MoveLast, MoveUp, NextIndex,
        NextSearchMode, PageDown, PageUp, PrevIndex, Quit, RebuildIndex, ReloadConfig,
        SaveSnapshot, StartArgsInput, ToggleRunMode, ToggleSelect,
    };
    let mut v: Vec<(&'static str, Action)> = vec![
        ("execute", Execute),
        ("toggle_select", ToggleSelect),
        ("clear_selection", ClearSelection),
        ("move_up", MoveUp),
        ("move_down", MoveDown),
        ("move_first", MoveFirst),
        ("move_last", MoveLast),
        ("page_up", PageUp),
        ("page_down", PageDown),
        ("caret_left", CaretLeft),
        ("caret_right", CaretRight),
        ("caret_home", CaretHome),
        ("caret_end", CaretEnd),
        ("close_window", CloseWindow),
        ("next_index", NextIndex),
        ("prev_index", PrevIndex),
    ];
    for (n, name) in [
        "index_1", "index_2", "index_3", "index_4", "index_5", "index_6", "index_7", "index_8",
        "index_9",
    ]
    .into_iter()
    .enumerate()
    {
        v.push((name, Action::Index(u8::try_from(n + 1).unwrap_or(1))));
    }
    v.extend([
        ("next_search_mode", NextSearchMode),
        ("cycle_kind_filter", CycleKindFilter),
        ("toggle_run_mode", ToggleRunMode),
        ("start_args_input", StartArgsInput),
        ("start_external_launcher", StartExternalLauncher),
        ("copy_path", CopyPath),
        ("rebuild_index", RebuildIndex),
        ("save_snapshot", SaveSnapshot),
        ("clear_history", ClearHistory),
        ("reload_config", ReloadConfig),
        ("quit", Quit),
    ]);
    v
}

impl Action {
    /// キーを押し続けたときの自動の繰り返し（オートリピート）で、続けて実行してよい機能か。
    /// 移動とカーソルの操作だけ真。 実行、再読み込み、再構築、保存、終了など、1 回ごとに費用や副作用がある機能は、偽（最初の 1 回だけ実行する）。
    #[must_use]
    pub fn repeats_while_held(&self) -> bool {
        matches!(
            self,
            Self::MoveUp
                | Self::MoveDown
                | Self::MoveFirst
                | Self::MoveLast
                | Self::PageUp
                | Self::PageDown
                | Self::CaretLeft
                | Self::CaretRight
                | Self::CaretHome
                | Self::CaretEnd
                | Self::NextIndex
                | Self::PrevIndex
        )
    }

    /// 設定の機能名から。 大文字小文字を区別する（設定のキーと同じ）。 外部アプリケーションは `[keys.apps]` で指定するため、ここでは返さない。
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        builtin_actions()
            .into_iter()
            .find(|(n, _)| *n == name)
            .map(|(_, a)| a)
    }

    /// 設定の機能名。 外部アプリケーションは、その名前。
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::External(n) => n.clone(),
            Self::Block => "block".to_string(),
            Self::Passthrough => "passthrough".to_string(),
            other => builtin_actions()
                .into_iter()
                .find(|(_, a)| a == other)
                .map_or_else(String::new, |(n, _)| n.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keybindings_modes_2_2_names_round_trip_and_cover_the_list() {
        let all = builtin_actions();
        assert_eq!(
            all.len(),
            36,
            "要件 2.2 の機能（外部アプリケーションを除く）"
        );
        let mut seen = std::collections::HashSet::new();
        for (name, a) in &all {
            assert!(seen.insert(*name), "duplicate {name}");
            assert_eq!(Action::from_name(name).as_ref(), Some(a));
            assert_eq!(a.name(), *name);
        }
        for n in [
            "execute",
            "toggle_select",
            "clear_selection",
            "move_up",
            "move_down",
            "move_first",
            "move_last",
            "page_up",
            "page_down",
            "caret_left",
            "caret_right",
            "caret_home",
            "caret_end",
            "close_window",
            "next_index",
            "prev_index",
            "next_search_mode",
            "cycle_kind_filter",
            "toggle_run_mode",
            "start_args_input",
            "start_external_launcher",
            "copy_path",
            "rebuild_index",
            "save_snapshot",
            "clear_history",
            "reload_config",
            "quit",
        ] {
            assert!(Action::from_name(n).is_some(), "{n}");
        }
        for i in 1..=9u8 {
            assert_eq!(
                Action::from_name(&format!("index_{i}")),
                Some(Action::Index(i))
            );
        }
    }

    #[test]
    fn keybindings_modes_2_2_unknown_names_are_rejected() {
        for n in [
            "index_0", "index_10", "index_", "Execute", "", "exec", "external", " execute",
        ] {
            assert_eq!(Action::from_name(n), None, "{n:?}");
        }
        assert_eq!(Action::External("Editor".into()).name(), "Editor");
    }

    /// 押し続けで繰り返すのは、移動とカーソルの操作だけ。 実行や再読み込みは繰り返さない。
    #[test]
    fn keybindings_modes_2_15_only_movement_actions_repeat_while_held() {
        let repeating: Vec<_> = builtin_actions()
            .into_iter()
            .filter(|(_, a)| a.repeats_while_held())
            .map(|(n, _)| n)
            .collect();
        assert_eq!(
            repeating,
            [
                "move_up",
                "move_down",
                "move_first",
                "move_last",
                "page_up",
                "page_down",
                "caret_left",
                "caret_right",
                "caret_home",
                "caret_end",
                "next_index",
                "prev_index"
            ]
        );
        assert!(!Action::External("x".into()).repeats_while_held());
    }
}
