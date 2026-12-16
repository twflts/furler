//! 画面のモードと、検索モード、インデックスの状態遷移（`keybindings-modes/3.1`〜`3.7`、`5.1`）。
//!
//! `Controller::dispatch` は、状態と機能から、効果の列を返す。 効果の実行（候補の移動、実行、再構築など）は、`ui` とバイナリが行う。

use super::action::Action;
use crate::search::mode::{KindFilter, Mode, ModeState};

/// 画面のモード。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiMode {
    /// 通常。
    Normal,
    /// 実行モード（入力した文字列を、コマンドとして実行する）。
    Run,
    /// 引数入力モード。
    Args,
    /// External Launcher モード（`keybindings-modes/3.10`）。 引数入力モードで、方法の一覧から、使う方法を選ぶ。
    ExternalLauncher,
}

/// 候補の移動の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKind {
    /// 1 つ上。
    Up,
    /// 1 つ下。
    Down,
    /// 先頭。
    First,
    /// 末尾。
    Last,
    /// 1 ページ上。
    PageUp,
    /// 1 ページ下。
    PageDown,
}

/// 入力欄のカーソルの移動の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretKind {
    /// 1 文字左。
    Left,
    /// 1 文字右。
    Right,
    /// 先頭。
    Home,
    /// 末尾。
    End,
}

/// `Controller` が決める、`ui` とバイナリが行う動作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// ウィンドウを隠す。
    HideWindow,
    /// 検索のやり直し（モードまたはインデックスの変更後）。
    Research,
    /// 選択している候補を実行する。
    ExecuteSelection,
    /// 実行モードの入力を実行する。
    ExecuteRun,
    /// 引数入力モードの入力を実行する。
    ExecuteArgs,
    /// 引数入力モードに入った。
    EnterArgsMode,
    /// 引数入力モードを出た。
    LeaveArgsMode,
    /// 方法の選択に入った（方法の一覧を示す）。
    EnterMethodChoice,
    /// 方法の選択を確定した（強調した行の方法を、対象の方法にする）。
    ConfirmMethodChoice,
    /// 方法の選択を取り消した（方法を変えない）。
    CancelMethodChoice,
    /// 通常のモードから入った External Launcher モードで、現在の行の方法を、引数なしで、すぐ実行する。
    ExecuteMethodChoice,
    /// 選択の切り替え。
    ToggleSelect,
    /// 選択の解除。
    ClearSelection,
    /// 候補の移動。
    Move(MoveKind),
    /// 入力欄のカーソルの移動。
    Caret(CaretKind),
    /// 対象のフルパスの取得。
    CopyPath,
    /// 現在のインデックスの再構築。
    RebuildIndex(usize),
    /// スナップショットの保存。
    SaveSnapshot,
    /// 履歴の消去の要求（確認は `ui`）。
    RequestClearHistory,
    /// 設定の再読み込み。
    ReloadConfig,
    /// 終了。
    Quit,
    /// 外部アプリケーションの呼び出し。
    RunExternal(String),
    /// 検索モードを切り替えた（表示の更新）。
    SwitchedSearchMode(Mode),
    /// 種類の絞り込みを切り替えた（表示の更新）。
    SwitchedKindFilter(KindFilter),
    /// インデックスを切り替えた（表示の更新）。
    SwitchedIndex(usize),
    /// 実行モードに入った（表示の更新）。
    EnteredRunMode,
    /// 実行モードを出た（表示の更新）。
    LeftRunMode,
}

/// `dispatch` の判断に使う、画面の状況。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ctx {
    /// 引数を渡せる実行対象が、ちょうど 1 つ選択されている（`actions` の `ArgsPolicy::methods_of` が空でない）。
    pub single_runnable_selected: bool,
    /// External Launcher モードが対象にする 1 件で使える方法の数。 引数入力モードでは、その対象（`args_target`）。
    /// それ以外では、引数を渡せる 1 件が選択されているときの、その対象。 該当する対象がなければ 0。 候補の数ではない。
    pub args_method_count: usize,
}

/// モードの状態。
#[derive(Clone, Debug)]
pub struct Controller {
    ui_mode: UiMode,
    modes: ModeState,
    kind_filter: KindFilter,
    index: usize,
    index_count: usize,
    default_index: usize,
    /// External Launcher モードに、引数入力モードから入った（偽は、通常のモードから）。 出るときの戻り先と、確定の動作を決める。
    launcher_from_args: bool,
    /// 引数入力モードが、External Launcher の方法の一覧を表示したまま、引数を入力している（通常のモードから External Launcher に入り、
    /// 引数入力の開始で入った）。 この間、候補の移動は方法を選び、実行は強調中の方法で行う。
    args_keeps_launcher_list: bool,
}

impl Controller {
    /// 作る。 `default_index` が範囲外なら、先頭にする。
    #[must_use]
    pub fn new(modes: ModeState, index_count: usize, default_index: usize) -> Self {
        let default_index = if default_index < index_count {
            default_index
        } else {
            0
        };
        Self {
            ui_mode: UiMode::Normal,
            modes,
            kind_filter: KindFilter::All,
            index: default_index,
            index_count,
            default_index,
            launcher_from_args: false,
            args_keeps_launcher_list: false,
        }
    }

    /// 設定の再読み込みの後に、検索モードの配列とインデックスの数を差し替える。 状態は、初期に戻す。
    pub fn reconfigure(&mut self, modes: ModeState, index_count: usize, default_index: usize) {
        *self = Self::new(modes, index_count, default_index);
    }

    /// ウィンドウを表示するたびに呼ぶ。 通常のモード、検索モードの先頭、種類の絞り込みのすべて、既定のインデックスに戻す。
    pub fn reset(&mut self) {
        self.ui_mode = UiMode::Normal;
        self.modes.reset();
        self.kind_filter = KindFilter::All;
        self.index = self.default_index;
        self.launcher_from_args = false;
        self.args_keeps_launcher_list = false;
    }

    /// 画面のモード。
    #[must_use]
    pub fn mode(&self) -> UiMode {
        self.ui_mode
    }

    /// 検索するインデックスの添字。
    #[must_use]
    pub fn index(&self) -> usize {
        self.index
    }

    /// 現在の種類の絞り込み（`keybindings-modes/3.9`）。
    #[must_use]
    pub fn kind_filter(&self) -> KindFilter {
        self.kind_filter
    }

    /// 現在の検索モード。
    #[must_use]
    pub fn search_mode(&self) -> Mode {
        self.modes.current()
    }

    /// 機能を実行し、効果の列を返す。 表にない組み合わせは、空の列（無視）を返す。
    pub fn dispatch(&mut self, a: &Action, ctx: &Ctx) -> Vec<Effect> {
        // すべてのモードで、同じ効果になる機能。
        match a {
            Action::RebuildIndex => return vec![Effect::RebuildIndex(self.index)],
            Action::SaveSnapshot => return vec![Effect::SaveSnapshot],
            Action::ClearHistory => return vec![Effect::RequestClearHistory],
            Action::ReloadConfig => return vec![Effect::ReloadConfig],
            Action::Quit => return vec![Effect::Quit],
            Action::Block | Action::Passthrough => return Vec::new(),
            _ => {}
        }
        if let Some(caret) = caret_of(a) {
            return vec![Effect::Caret(caret)];
        }
        match self.ui_mode {
            UiMode::Normal => self.dispatch_normal(a, ctx),
            UiMode::Run => self.dispatch_run(a),
            UiMode::Args => self.dispatch_args(a, ctx),
            UiMode::ExternalLauncher => self.dispatch_method_choice(a),
        }
    }

    fn dispatch_normal(&mut self, a: &Action, ctx: &Ctx) -> Vec<Effect> {
        match a {
            Action::ToggleRunMode => {
                self.ui_mode = UiMode::Run;
                vec![Effect::EnteredRunMode, Effect::Research]
            }
            Action::NextSearchMode => {
                if !self.modes.can_switch() {
                    return Vec::new();
                }
                let m = self.modes.advance();
                vec![Effect::SwitchedSearchMode(m), Effect::Research]
            }
            Action::CycleKindFilter => {
                self.kind_filter = self.kind_filter.next();
                vec![
                    Effect::SwitchedKindFilter(self.kind_filter),
                    Effect::Research,
                ]
            }
            Action::NextIndex => self.switch_index(|i, n| (i + 1) % n),
            Action::PrevIndex => self.switch_index(|i, n| (i + n - 1) % n),
            Action::Index(n) => {
                let target = usize::from(*n)
                    .checked_sub(1)
                    .filter(|t| *t < self.index_count);
                match target {
                    Some(t) => self.switch_index(|_, _| t),
                    None => Vec::new(),
                }
            }
            Action::StartArgsInput => {
                if ctx.single_runnable_selected {
                    self.ui_mode = UiMode::Args;
                    vec![Effect::EnterArgsMode]
                } else {
                    Vec::new()
                }
            }
            Action::StartExternalLauncher if ctx.args_method_count >= 1 => {
                self.ui_mode = UiMode::ExternalLauncher;
                self.launcher_from_args = false;
                vec![Effect::EnterMethodChoice]
            }
            Action::CloseWindow => vec![Effect::HideWindow],
            Action::Execute => vec![Effect::ExecuteSelection],
            Action::ToggleSelect => vec![Effect::ToggleSelect],
            Action::ClearSelection => vec![Effect::ClearSelection],
            Action::CopyPath => vec![Effect::CopyPath],
            Action::External(name) => vec![Effect::RunExternal(name.clone())],
            other => move_of(other)
                .map(|m| vec![Effect::Move(m)])
                .unwrap_or_default(),
        }
    }

    fn dispatch_run(&mut self, a: &Action) -> Vec<Effect> {
        match a {
            Action::ToggleRunMode | Action::CloseWindow => {
                self.ui_mode = UiMode::Normal;
                vec![Effect::LeftRunMode, Effect::Research]
            }
            Action::Execute => vec![Effect::ExecuteRun],
            _ => Vec::new(),
        }
    }

    /// 引数入力モード。 候補の移動と、別の行での `StartArgsInput`（その行を、新しい対象にする）を受け付ける。
    /// 対象を変えられるのは、引数を受け取れる 1 件が現在の対象のときだけ（`ctx.single_runnable_selected`）。 そうでなければ、無視する。
    fn dispatch_args(&mut self, a: &Action, ctx: &Ctx) -> Vec<Effect> {
        match a {
            Action::CloseWindow => {
                self.ui_mode = UiMode::Normal;
                self.args_keeps_launcher_list = false;
                vec![Effect::LeaveArgsMode]
            }
            Action::Execute => vec![Effect::ExecuteArgs],
            // 方法の一覧を表示している間は、対象を替えられない（検索結果の候補が見えない）。
            Action::StartArgsInput if self.args_keeps_launcher_list => Vec::new(),
            // 方法の一覧を表示している間の、External Launcher を開始する機能は、一番最初の状態（通常のモード）に戻る。
            Action::StartExternalLauncher if self.args_keeps_launcher_list => {
                self.ui_mode = UiMode::Normal;
                self.args_keeps_launcher_list = false;
                vec![Effect::LeaveArgsMode]
            }
            Action::StartArgsInput if ctx.single_runnable_selected => vec![Effect::EnterArgsMode],
            Action::StartExternalLauncher if ctx.args_method_count >= 1 => {
                self.ui_mode = UiMode::ExternalLauncher;
                self.launcher_from_args = true;
                vec![Effect::EnterMethodChoice]
            }
            other => move_of(other)
                .map(|m| vec![Effect::Move(m)])
                .unwrap_or_default(),
        }
    }

    /// External Launcher モード。 候補の移動を方法の一覧に使う。
    /// - 引数入力モードから入った場合: 実行で確定し、ウィンドウを閉じる機能で取り消す。 どちらも引数入力モードに戻る。 引数入力の開始は、確定して戻る。
    /// - 通常のモードから入った場合: 実行で、選んだ方法で、引数なしで、すぐ実行する。 ウィンドウを閉じる機能で、取り消して通常のモードに戻る。
    ///   引数入力の開始は、方法の一覧を表示したまま、引数入力モードに入る（`args_keeps_launcher_list`）。
    /// - どちらも、External Launcher を開始する機能を、もう一度実行すると、入る前の状態に戻る。
    fn dispatch_method_choice(&mut self, a: &Action) -> Vec<Effect> {
        let from_args = self.launcher_from_args;
        match a {
            Action::Execute if from_args => {
                self.ui_mode = UiMode::Args;
                vec![Effect::ConfirmMethodChoice]
            }
            Action::Execute => {
                self.ui_mode = UiMode::Normal;
                vec![Effect::ExecuteMethodChoice]
            }
            Action::CloseWindow => {
                self.ui_mode = if from_args {
                    UiMode::Args
                } else {
                    UiMode::Normal
                };
                vec![Effect::CancelMethodChoice]
            }
            // 開始した機能をもう一度実行すると、入る前の状態に戻る（`Esc` と同じ）。
            Action::StartExternalLauncher => {
                self.ui_mode = if from_args {
                    UiMode::Args
                } else {
                    UiMode::Normal
                };
                vec![Effect::CancelMethodChoice]
            }
            // 引数入力モードから入った場合: 確定して、検索結果の一覧のある引数入力モードに戻る。
            Action::StartArgsInput if from_args => {
                self.ui_mode = UiMode::Args;
                vec![Effect::ConfirmMethodChoice]
            }
            // 通常のモードから入った場合: 方法の一覧を表示したまま、引数入力モードに入る。 強調中の方法が、選んだ方法になる。
            Action::StartArgsInput => {
                self.ui_mode = UiMode::Args;
                self.args_keeps_launcher_list = true;
                vec![Effect::EnterArgsMode]
            }
            other => move_of(other)
                .map(|m| vec![Effect::Move(m)])
                .unwrap_or_default(),
        }
    }

    /// 有効なインデックスが 2 つ以上で、結果が現在と異なるときだけ切り替える。
    fn switch_index(&mut self, next: impl Fn(usize, usize) -> usize) -> Vec<Effect> {
        if self.index_count < 2 {
            return Vec::new();
        }
        let to = next(self.index, self.index_count);
        if to == self.index || to >= self.index_count {
            return Vec::new();
        }
        self.index = to;
        vec![Effect::SwitchedIndex(to), Effect::Research]
    }
}

fn caret_of(a: &Action) -> Option<CaretKind> {
    match a {
        Action::CaretLeft => Some(CaretKind::Left),
        Action::CaretRight => Some(CaretKind::Right),
        Action::CaretHome => Some(CaretKind::Home),
        Action::CaretEnd => Some(CaretKind::End),
        _ => None,
    }
}

fn move_of(a: &Action) -> Option<MoveKind> {
    match a {
        Action::MoveUp => Some(MoveKind::Up),
        Action::MoveDown => Some(MoveKind::Down),
        Action::MoveFirst => Some(MoveKind::First),
        Action::MoveLast => Some(MoveKind::Last),
        Action::PageUp => Some(MoveKind::PageUp),
        Action::PageDown => Some(MoveKind::PageDown),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::action::builtin_actions;

    fn ctl(modes: &[Mode], indexes: usize, default: usize) -> Controller {
        Controller::new(ModeState::new(modes), indexes, default)
    }

    fn all_actions() -> Vec<Action> {
        let mut v: Vec<Action> = builtin_actions().into_iter().map(|(_, a)| a).collect();
        v.push(Action::External("Editor".into()));
        v
    }

    /// 引数を渡せる 1 件で、方法は 1 つ（方法の選択はできない）。
    const YES: Ctx = Ctx {
        single_runnable_selected: true,
        args_method_count: 1,
    };
    const NO: Ctx = Ctx {
        single_runnable_selected: false,
        args_method_count: 0,
    };
    /// 引数入力の対象の方法が 2 つ（方法の選択ができる）。
    const MULTI: Ctx = Ctx {
        single_runnable_selected: true,
        args_method_count: 2,
    };

    #[test]
    fn keybindings_modes_3_2_next_search_mode_cycles_in_array_order() {
        let mut c = ctl(&[Mode::Substring, Mode::Wildcard, Mode::Regex], 1, 0);
        let mut seen = vec![c.search_mode()];
        for _ in 0..3 {
            let e = c.dispatch(&Action::NextSearchMode, &NO);
            assert_eq!(
                e,
                vec![
                    Effect::SwitchedSearchMode(c.search_mode()),
                    Effect::Research
                ]
            );
            seen.push(c.search_mode());
        }
        assert_eq!(
            seen,
            [
                Mode::Substring,
                Mode::Wildcard,
                Mode::Regex,
                Mode::Substring
            ]
        );
    }

    #[test]
    fn keybindings_modes_3_3_next_and_prev_index_wrap_around_in_definition_order() {
        let mut c = ctl(&[Mode::Substring], 3, 0);
        let mut seen = vec![c.index()];
        for _ in 0..3 {
            assert_eq!(
                c.dispatch(&Action::NextIndex, &NO),
                vec![Effect::SwitchedIndex(c.index()), Effect::Research]
            );
            seen.push(c.index());
        }
        assert_eq!(seen, [0, 1, 2, 0]);
        c.dispatch(&Action::PrevIndex, &NO);
        assert_eq!(c.index(), 2);
        c.dispatch(&Action::PrevIndex, &NO);
        assert_eq!(c.index(), 1);
    }

    #[test]
    fn keybindings_modes_2_2_numbered_index_switches_and_out_of_range_is_ignored() {
        let mut c = ctl(&[Mode::Substring], 3, 0);
        assert_eq!(
            c.dispatch(&Action::Index(3), &NO),
            vec![Effect::SwitchedIndex(2), Effect::Research]
        );
        assert_eq!(c.index(), 2);
        assert!(c.dispatch(&Action::Index(4), &NO).is_empty());
        assert!(c.dispatch(&Action::Index(9), &NO).is_empty());
        assert!(c.dispatch(&Action::Index(0), &NO).is_empty());
        assert_eq!(c.index(), 2);
        assert!(
            c.dispatch(&Action::Index(3), &NO).is_empty(),
            "同じ番号は、変えない"
        );
        assert_eq!(
            c.dispatch(&Action::Index(1), &NO),
            vec![Effect::SwitchedIndex(0), Effect::Research]
        );
    }

    #[test]
    fn keybindings_modes_3_4_single_mode_or_single_index_changes_nothing() {
        let mut c = ctl(&[Mode::Regex], 1, 0);
        for a in [
            Action::NextSearchMode,
            Action::NextIndex,
            Action::PrevIndex,
            Action::Index(1),
            Action::Index(2),
        ] {
            assert!(c.dispatch(&a, &NO).is_empty(), "{a:?}");
        }
        assert_eq!(
            (c.search_mode(), c.index(), c.mode()),
            (Mode::Regex, 0, UiMode::Normal)
        );
        let mut c = ctl(&[Mode::Substring, Mode::Regex], 0, 0);
        assert!(c.dispatch(&Action::NextIndex, &NO).is_empty());
    }

    #[test]
    fn keybindings_modes_3_5_run_mode_toggles() {
        let mut c = ctl(&[Mode::Substring], 1, 0);
        assert_eq!(
            c.dispatch(&Action::ToggleRunMode, &NO),
            vec![Effect::EnteredRunMode, Effect::Research]
        );
        assert_eq!(c.mode(), UiMode::Run);
        assert_eq!(
            c.dispatch(&Action::ToggleRunMode, &NO),
            vec![Effect::LeftRunMode, Effect::Research]
        );
        assert_eq!(c.mode(), UiMode::Normal);
    }

    #[test]
    fn keybindings_modes_3_6_switching_is_ignored_in_run_mode() {
        let mut c = ctl(&[Mode::Substring, Mode::Wildcard], 3, 1);
        c.dispatch(&Action::ToggleRunMode, &YES);
        for a in [
            Action::NextSearchMode,
            Action::NextIndex,
            Action::PrevIndex,
            Action::Index(1),
            Action::Index(3),
            Action::StartArgsInput,
        ] {
            assert!(c.dispatch(&a, &YES).is_empty(), "{a:?}");
        }
        assert_eq!(
            (c.search_mode(), c.index(), c.mode()),
            (Mode::Substring, 1, UiMode::Run)
        );
    }

    #[test]
    fn keybindings_modes_3_7_close_window_depends_on_the_mode() {
        let mut c = ctl(&[Mode::Substring], 1, 0);
        assert_eq!(
            c.dispatch(&Action::CloseWindow, &NO),
            vec![Effect::HideWindow]
        );
        assert_eq!(c.mode(), UiMode::Normal);
        c.dispatch(&Action::ToggleRunMode, &NO);
        assert_eq!(
            c.dispatch(&Action::CloseWindow, &NO),
            vec![Effect::LeftRunMode, Effect::Research]
        );
        assert_eq!(c.mode(), UiMode::Normal);
        assert_eq!(
            c.dispatch(&Action::StartArgsInput, &YES),
            vec![Effect::EnterArgsMode]
        );
        assert_eq!(c.mode(), UiMode::Args);
        assert_eq!(
            c.dispatch(&Action::CloseWindow, &NO),
            vec![Effect::LeaveArgsMode]
        );
        assert_eq!(c.mode(), UiMode::Normal);
    }

    #[test]
    fn keybindings_modes_3_1_reset_returns_to_the_initial_state() {
        let mut c = ctl(&[Mode::Substring, Mode::Wildcard, Mode::Regex], 3, 1);
        c.dispatch(&Action::NextSearchMode, &NO);
        c.dispatch(&Action::NextIndex, &NO);
        c.dispatch(&Action::ToggleRunMode, &NO);
        c.reset();
        assert_eq!(
            (c.mode(), c.search_mode(), c.index()),
            (UiMode::Normal, Mode::Substring, 1)
        );
        c.dispatch(&Action::StartArgsInput, &YES);
        c.reset();
        assert_eq!(c.mode(), UiMode::Normal);
        let c = ctl(&[Mode::Substring], 2, 9);
        assert_eq!(c.index(), 0, "既定のインデックスが範囲外なら先頭");
    }

    #[test]
    fn keybindings_modes_3_5_args_mode_starts_only_for_one_runnable_target() {
        let mut c = ctl(&[Mode::Substring], 1, 0);
        assert!(c.dispatch(&Action::StartArgsInput, &NO).is_empty());
        assert_eq!(c.mode(), UiMode::Normal);
        assert_eq!(
            c.dispatch(&Action::StartArgsInput, &YES),
            vec![Effect::EnterArgsMode]
        );
        // 引数入力モードで、切り替えと、選択、パスの取得は無視する。
        for a in [
            Action::NextSearchMode,
            Action::NextIndex,
            Action::ToggleRunMode,
            Action::CopyPath,
            Action::ToggleSelect,
        ] {
            assert!(c.dispatch(&a, &YES).is_empty(), "{a:?}");
        }
        // 候補を動かせる。 別の行（引数を受け取れる 1 件）で開始の機能を実行すると、その行を、新しい対象にする。
        assert_eq!(
            c.dispatch(&Action::MoveDown, &YES),
            vec![Effect::Move(MoveKind::Down)]
        );
        assert_eq!(
            c.dispatch(&Action::StartArgsInput, &YES),
            vec![Effect::EnterArgsMode]
        );
        assert_eq!(c.mode(), UiMode::Args, "モードは、引数入力のまま");
        assert!(
            c.dispatch(&Action::StartArgsInput, &NO).is_empty(),
            "引数を受け取れない行では、無視する（前の対象のまま）"
        );
        assert_eq!(
            c.dispatch(&Action::Execute, &YES),
            vec![Effect::ExecuteArgs]
        );
    }

    /// 要件 3.10、3.11: External Launcher モードは、通常のモードと引数入力モードで、対象の方法が 1 つ以上のときに始まる。 実行モードでは始まらない。
    #[test]
    fn keybindings_modes_3_10_launcher_starts_in_normal_and_args_modes_with_one_or_more_methods() {
        let with = |count| Ctx {
            single_runnable_selected: count > 0,
            args_method_count: count,
        };
        // 実行モードでは、何も変えない（3.11）。
        let mut c = ctl(&[Mode::Substring], 1, 0);
        c.dispatch(&Action::ToggleRunMode, &MULTI);
        assert!(
            c.dispatch(&Action::StartExternalLauncher, &MULTI)
                .is_empty()
        );
        assert_eq!(c.mode(), UiMode::Run);
        // 通常のモードと引数入力モードで、方法が 0 件なら、何も変えない（3.11）。
        let mut c = ctl(&[Mode::Substring], 1, 0);
        assert!(
            c.dispatch(&Action::StartExternalLauncher, &with(0))
                .is_empty()
        );
        assert_eq!(c.mode(), UiMode::Normal);
        c.dispatch(&Action::StartArgsInput, &MULTI);
        assert!(
            c.dispatch(&Action::StartExternalLauncher, &with(0))
                .is_empty()
        );
        assert_eq!(c.mode(), UiMode::Args);
        // 方法が 1 つでも入る（引数入力モードで、現在の候補が引数を受け取れるかには、よらない）。
        assert_eq!(
            c.dispatch(&Action::StartExternalLauncher, &with(1)),
            vec![Effect::EnterMethodChoice]
        );
        assert_eq!(c.mode(), UiMode::ExternalLauncher);
        let mut c = ctl(&[Mode::Substring], 1, 0);
        assert_eq!(
            c.dispatch(&Action::StartExternalLauncher, &with(1)),
            vec![Effect::EnterMethodChoice]
        );
        assert_eq!(c.mode(), UiMode::ExternalLauncher);
    }

    /// 要件 3.10: External Launcher モードの表。 引数入力モードから入った場合。 移動、カーソル、確定、取り消し以外は、何も変えない。
    #[test]
    fn keybindings_modes_3_10_launcher_from_args_mode_follows_the_table() {
        for a in all_actions() {
            let mut c = ctl(&[Mode::Substring, Mode::Wildcard], 3, 0);
            c.dispatch(&Action::StartArgsInput, &MULTI);
            c.dispatch(&Action::StartExternalLauncher, &MULTI);
            assert_eq!(c.mode(), UiMode::ExternalLauncher);
            let got = c.dispatch(&a, &MULTI);
            let (expected, mode) = launcher_expectation(&a, true);
            assert_eq!(got, expected, "{a:?}");
            assert_eq!(c.mode(), mode, "{a:?}");
        }
    }

    /// 要件 3.10: 通常のモードから入った場合。 実行は、引数なしで、すぐ実行し、取り消しは通常のモードに戻る。 引数入力の開始は、確定して引数入力モードに入る。
    #[test]
    fn keybindings_modes_3_10_launcher_from_normal_mode_follows_the_table() {
        for a in all_actions() {
            let mut c = ctl(&[Mode::Substring, Mode::Wildcard], 3, 0);
            c.dispatch(&Action::StartExternalLauncher, &MULTI);
            assert_eq!(c.mode(), UiMode::ExternalLauncher);
            let got = c.dispatch(&a, &MULTI);
            let (expected, mode) = launcher_expectation(&a, false);
            assert_eq!(got, expected, "{a:?}");
            assert_eq!(c.mode(), mode, "{a:?}");
        }
    }

    /// 要件 3.10: 通常のモードから External Launcher に入り、引数入力を開始した状態（方法の一覧を表示したまま、引数を入力する）。
    #[test]
    fn keybindings_modes_3_10_args_input_started_from_the_launcher_keeps_the_method_list() {
        for a in all_actions() {
            let mut c = ctl(&[Mode::Substring, Mode::Wildcard], 3, 0);
            c.dispatch(&Action::StartExternalLauncher, &MULTI);
            c.dispatch(&Action::StartArgsInput, &MULTI);
            assert_eq!(c.mode(), UiMode::Args);
            let got = c.dispatch(&a, &MULTI);
            let (expected, mode): (Vec<Effect>, UiMode) = match &a {
                Action::Execute => (vec![Effect::ExecuteArgs], UiMode::Args),
                // 一番最初の状態（通常のモード）に戻る。
                Action::CloseWindow | Action::StartExternalLauncher => {
                    (vec![Effect::LeaveArgsMode], UiMode::Normal)
                }
                // 対象は替えられない（検索結果の候補が見えない）。
                Action::StartArgsInput => (Vec::new(), UiMode::Args),
                Action::MoveUp => (vec![Effect::Move(MoveKind::Up)], UiMode::Args),
                Action::MoveDown => (vec![Effect::Move(MoveKind::Down)], UiMode::Args),
                Action::MoveFirst => (vec![Effect::Move(MoveKind::First)], UiMode::Args),
                Action::MoveLast => (vec![Effect::Move(MoveKind::Last)], UiMode::Args),
                Action::PageUp => (vec![Effect::Move(MoveKind::PageUp)], UiMode::Args),
                Action::PageDown => (vec![Effect::Move(MoveKind::PageDown)], UiMode::Args),
                Action::RebuildIndex => (vec![Effect::RebuildIndex(0)], UiMode::Args),
                Action::SaveSnapshot => (vec![Effect::SaveSnapshot], UiMode::Args),
                Action::ClearHistory => (vec![Effect::RequestClearHistory], UiMode::Args),
                Action::ReloadConfig => (vec![Effect::ReloadConfig], UiMode::Args),
                Action::Quit => (vec![Effect::Quit], UiMode::Args),
                other => match caret_of(other) {
                    Some(k) => (vec![Effect::Caret(k)], UiMode::Args),
                    None => (Vec::new(), UiMode::Args),
                },
            };
            assert_eq!(got, expected, "{a:?}");
            assert_eq!(c.mode(), mode, "{a:?}");
        }
    }

    /// 方法の一覧を保つ状態は、そこを出たら、引き継がれない。 通常の引数入力モードでは、`Tab` で対象を替えられる。
    #[test]
    fn keybindings_modes_3_10_the_kept_method_list_does_not_leak_into_later_args_mode() {
        let mut c = ctl(&[Mode::Substring], 1, 0);
        c.dispatch(&Action::StartExternalLauncher, &MULTI);
        c.dispatch(&Action::StartArgsInput, &MULTI);
        c.dispatch(&Action::CloseWindow, &MULTI);
        assert_eq!(c.mode(), UiMode::Normal);
        c.dispatch(&Action::StartArgsInput, &MULTI);
        assert_eq!(
            c.dispatch(&Action::StartArgsInput, &MULTI),
            vec![Effect::EnterArgsMode],
            "普通の引数入力モードでは、Tab で対象を替えられる"
        );
        // 表示のたびの初期化でも、引き継がれない。
        let mut c = ctl(&[Mode::Substring], 1, 0);
        c.dispatch(&Action::StartExternalLauncher, &MULTI);
        c.dispatch(&Action::StartArgsInput, &MULTI);
        c.reset();
        c.dispatch(&Action::StartArgsInput, &MULTI);
        assert_eq!(
            c.dispatch(&Action::StartArgsInput, &MULTI),
            vec![Effect::EnterArgsMode]
        );
    }

    /// External Launcher モードでの、機能ごとの期待（効果と、その後のモード）。
    fn launcher_expectation(a: &Action, from_args: bool) -> (Vec<Effect>, UiMode) {
        let stay = UiMode::ExternalLauncher;
        let back = if from_args {
            UiMode::Args
        } else {
            UiMode::Normal
        };
        match a {
            Action::Execute if from_args => (vec![Effect::ConfirmMethodChoice], UiMode::Args),
            Action::Execute => (vec![Effect::ExecuteMethodChoice], UiMode::Normal),
            Action::CloseWindow => (vec![Effect::CancelMethodChoice], back),
            Action::StartExternalLauncher => (vec![Effect::CancelMethodChoice], back),
            Action::StartArgsInput if from_args => {
                (vec![Effect::ConfirmMethodChoice], UiMode::Args)
            }
            // 通常のモードから入った場合は、方法の一覧を保ったまま、引数入力モードに入る（確定しない）。
            Action::StartArgsInput => (vec![Effect::EnterArgsMode], UiMode::Args),
            Action::MoveUp => (vec![Effect::Move(MoveKind::Up)], stay),
            Action::MoveDown => (vec![Effect::Move(MoveKind::Down)], stay),
            Action::MoveFirst => (vec![Effect::Move(MoveKind::First)], stay),
            Action::MoveLast => (vec![Effect::Move(MoveKind::Last)], stay),
            Action::PageUp => (vec![Effect::Move(MoveKind::PageUp)], stay),
            Action::PageDown => (vec![Effect::Move(MoveKind::PageDown)], stay),
            Action::RebuildIndex => (vec![Effect::RebuildIndex(0)], stay),
            Action::SaveSnapshot => (vec![Effect::SaveSnapshot], stay),
            Action::ClearHistory => (vec![Effect::RequestClearHistory], stay),
            Action::ReloadConfig => (vec![Effect::ReloadConfig], stay),
            Action::Quit => (vec![Effect::Quit], stay),
            other => match caret_of(other) {
                Some(k) => (vec![Effect::Caret(k)], stay),
                None => (Vec::new(), stay),
            },
        }
    }

    /// 要件 3.10: 確定と取り消しの後は、元のモードで、続けて操作できる。 表示のたびの初期化で、通常のモードに戻る。
    #[test]
    fn keybindings_modes_3_10_launcher_returns_to_its_origin_and_resets_to_normal() {
        for close in [false, true] {
            let mut c = ctl(&[Mode::Substring], 1, 0);
            c.dispatch(&Action::StartArgsInput, &MULTI);
            c.dispatch(&Action::StartExternalLauncher, &MULTI);
            c.dispatch(
                if close {
                    &Action::CloseWindow
                } else {
                    &Action::Execute
                },
                &MULTI,
            );
            assert_eq!(c.mode(), UiMode::Args);
            assert_eq!(
                c.dispatch(&Action::Execute, &MULTI),
                vec![Effect::ExecuteArgs]
            );
            // もう一度、入れる。
            assert_eq!(
                c.dispatch(&Action::StartExternalLauncher, &MULTI),
                vec![Effect::EnterMethodChoice]
            );
        }
        // 通常のモードから入って、取り消したら、通常のモードで、続けて入れる。 出る方法は、入った方法で決まる（前の入り方を引きずらない）。
        let mut c = ctl(&[Mode::Substring], 1, 0);
        c.dispatch(&Action::StartArgsInput, &MULTI);
        c.dispatch(&Action::StartExternalLauncher, &MULTI);
        c.dispatch(&Action::CloseWindow, &MULTI);
        c.dispatch(&Action::CloseWindow, &MULTI);
        assert_eq!(c.mode(), UiMode::Normal);
        c.dispatch(&Action::StartExternalLauncher, &MULTI);
        assert_eq!(
            c.dispatch(&Action::Execute, &MULTI),
            vec![Effect::ExecuteMethodChoice],
            "通常のモードから入ったため、確定は実行"
        );
        let mut c = ctl(&[Mode::Substring], 1, 0);
        c.dispatch(&Action::StartExternalLauncher, &MULTI);
        c.reset();
        assert_eq!(c.mode(), UiMode::Normal);
    }

    #[test]
    fn keybindings_modes_5_1_global_actions_work_in_every_mode_with_the_current_index() {
        for mode_setup in 0..3 {
            let mut c = ctl(&[Mode::Substring], 3, 2);
            match mode_setup {
                1 => {
                    c.dispatch(&Action::ToggleRunMode, &YES);
                }
                2 => {
                    c.dispatch(&Action::StartArgsInput, &YES);
                }
                _ => {}
            }
            assert_eq!(c.dispatch(&Action::Quit, &NO), vec![Effect::Quit]);
            assert_eq!(
                c.dispatch(&Action::RebuildIndex, &NO),
                vec![Effect::RebuildIndex(2)]
            );
            assert_eq!(
                c.dispatch(&Action::SaveSnapshot, &NO),
                vec![Effect::SaveSnapshot]
            );
            assert_eq!(
                c.dispatch(&Action::ClearHistory, &NO),
                vec![Effect::RequestClearHistory]
            );
            assert_eq!(
                c.dispatch(&Action::ReloadConfig, &NO),
                vec![Effect::ReloadConfig]
            );
        }
    }

    /// モードと機能の全組の期待。 `Execute` と `CloseWindow` など、モードで変わるものを含む。
    #[test]
    fn keybindings_modes_3_all_mode_action_pairs_follow_the_table() {
        for a in all_actions() {
            for start in [UiMode::Normal, UiMode::Run, UiMode::Args] {
                let mut c = ctl(&[Mode::Substring, Mode::Wildcard], 3, 0);
                match start {
                    UiMode::Run => {
                        c.dispatch(&Action::ToggleRunMode, &YES);
                    }
                    UiMode::Args => {
                        c.dispatch(&Action::StartArgsInput, &YES);
                    }
                    UiMode::Normal | UiMode::ExternalLauncher => {}
                }
                assert_eq!(c.mode(), start);
                let got = c.dispatch(&a, &YES);
                let expected_caret = caret_of(&a).map(|k| vec![Effect::Caret(k)]);
                if let Some(e) = expected_caret {
                    assert_eq!(got, e, "{a:?} in {start:?}");
                    continue;
                }
                let global = matches!(
                    a,
                    Action::RebuildIndex
                        | Action::SaveSnapshot
                        | Action::ClearHistory
                        | Action::ReloadConfig
                        | Action::Quit
                );
                if global {
                    assert_eq!(got.len(), 1, "{a:?} in {start:?}");
                    continue;
                }
                match start {
                    UiMode::Normal => {
                        // 現在のインデックス（1 番目）と、範囲外の番号（4〜9）は、変えない。
                        let silent = matches!(&a, Action::Index(n) if *n == 1 || *n > 3);
                        assert_eq!(got.is_empty(), silent, "{a:?} in Normal");
                    }
                    UiMode::Run => {
                        let expect_some = matches!(
                            a,
                            Action::ToggleRunMode | Action::CloseWindow | Action::Execute
                        );
                        assert_eq!(!got.is_empty(), expect_some, "{a:?} in Run");
                    }
                    UiMode::Args => {
                        let expect_some = matches!(
                            a,
                            Action::CloseWindow
                                | Action::Execute
                                | Action::StartArgsInput
                                | Action::StartExternalLauncher
                                | Action::MoveUp
                                | Action::MoveDown
                                | Action::MoveFirst
                                | Action::MoveLast
                                | Action::PageUp
                                | Action::PageDown
                        );
                        assert_eq!(!got.is_empty(), expect_some, "{a:?} in Args");
                    }
                    // External Launcher モードは、専用の試験（3.10）で確かめる。
                    UiMode::ExternalLauncher => {}
                }
            }
        }
    }

    #[test]
    fn keybindings_modes_3_normal_mode_forwards_selection_move_copy_and_external_effects() {
        let mut c = ctl(&[Mode::Substring], 1, 0);
        assert_eq!(
            c.dispatch(&Action::ToggleSelect, &NO),
            vec![Effect::ToggleSelect]
        );
        assert_eq!(
            c.dispatch(&Action::ClearSelection, &NO),
            vec![Effect::ClearSelection]
        );
        assert_eq!(c.dispatch(&Action::CopyPath, &NO), vec![Effect::CopyPath]);
        assert_eq!(
            c.dispatch(&Action::External("Ed".into()), &NO),
            vec![Effect::RunExternal("Ed".into())]
        );
        for (a, m) in [
            (Action::MoveUp, MoveKind::Up),
            (Action::MoveDown, MoveKind::Down),
            (Action::MoveFirst, MoveKind::First),
            (Action::MoveLast, MoveKind::Last),
            (Action::PageUp, MoveKind::PageUp),
            (Action::PageDown, MoveKind::PageDown),
        ] {
            assert_eq!(c.dispatch(&a, &NO), vec![Effect::Move(m)]);
        }
        assert_eq!(
            c.dispatch(&Action::Execute, &NO),
            vec![Effect::ExecuteSelection]
        );
        c.dispatch(&Action::ToggleRunMode, &NO);
        assert_eq!(c.dispatch(&Action::Execute, &NO), vec![Effect::ExecuteRun]);
    }

    #[test]
    fn keybindings_modes_3_1_reconfigure_resets_state_to_the_new_configuration() {
        let mut c = ctl(&[Mode::Substring, Mode::Wildcard], 3, 2);
        c.dispatch(&Action::NextSearchMode, &NO);
        c.reconfigure(ModeState::new(&[Mode::Regex]), 1, 0);
        assert_eq!(
            (c.search_mode(), c.index(), c.mode()),
            (Mode::Regex, 0, UiMode::Normal)
        );
    }

    #[test]
    fn keybindings_modes_3_3_two_indexes_are_enough_to_switch() {
        let mut c = ctl(&[Mode::Substring], 2, 0);
        assert_eq!(
            c.dispatch(&Action::NextIndex, &NO),
            vec![Effect::SwitchedIndex(1), Effect::Research]
        );
        assert_eq!(
            c.dispatch(&Action::PrevIndex, &NO),
            vec![Effect::SwitchedIndex(0), Effect::Research]
        );
    }

    #[test]
    fn keybindings_modes_3_9_kind_filter_cycles_resets_on_show_and_is_ignored_in_run_and_args() {
        let mut c = ctl(&[Mode::Substring], 1, 0);
        assert_eq!(c.kind_filter(), KindFilter::All);
        for want in [
            KindFilter::Files,
            KindFilter::Folders,
            KindFilter::All,
            KindFilter::Files,
        ] {
            assert_eq!(
                c.dispatch(&Action::CycleKindFilter, &NO),
                vec![Effect::SwitchedKindFilter(want), Effect::Research]
            );
            assert_eq!(c.kind_filter(), want);
        }
        // 実行モードと引数入力モードでは、何も変えない。
        c.dispatch(&Action::ToggleRunMode, &YES);
        assert!(c.dispatch(&Action::CycleKindFilter, &YES).is_empty());
        c.dispatch(&Action::ToggleRunMode, &YES);
        c.dispatch(&Action::StartArgsInput, &YES);
        assert_eq!(c.mode(), UiMode::Args);
        assert!(c.dispatch(&Action::CycleKindFilter, &YES).is_empty());
        assert_eq!(c.kind_filter(), KindFilter::Files);
        // 表示のたびに、すべてに戻す。 再読み込みも、初期に戻す。
        c.reset();
        assert_eq!(c.kind_filter(), KindFilter::All);
        c.dispatch(&Action::CycleKindFilter, &NO);
        c.reconfigure(ModeState::new(&[Mode::Substring]), 1, 0);
        assert_eq!(c.kind_filter(), KindFilter::All);
    }
}
