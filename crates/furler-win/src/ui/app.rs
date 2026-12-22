//! 画面の状態と、描画の資源（`ui` の設計）。 状態は、UI スレッドの `thread_local` に 1 つだけ持つ。
//!
//! 借用の規則: 状態を借りている間は、ウィンドウに影響する API（`SetWindowPos`、`SetWindowTextW`、`SendMessageW` など）を呼ばない
//! （同期して、このスレッドのウィンドウ プロシージャに戻り、二重の借用になるため）。 `with_app` は、借用できないとき `None`。

use super::gdi::{Fonts, WinFontProbe, high_contrast, make_fonts, os_apps_use_dark, sys_colors};
use super::icons::Icons;
use super::services::Services;
use super::tray::Tray;
use crate::actions::WinFs;
use crate::hook::{HookService, WinHookApi};
use crate::hotkey::{HotkeyService, WinHotkeyApi};
use furler_core::actions::report::LaunchReport;
use furler_core::actions::target::{AbsPath, Selection, Target};
use furler_core::appconfig::AppSettings;
use furler_core::common::diag::{Detail, Diag, DiagBag, SafeText};
use furler_core::keys::controller::{Controller, Ctx, UiMode};
use furler_core::keys::reload::AppliedState;
use furler_core::search::engine::{ItemInfo, ResultSet, describe};
use furler_core::search::mode::ModeState;
use furler_core::ui::decor::HitSource;
use furler_core::ui::ime::ImeState;
use furler_core::ui::layout::{Layout, Metrics, TextHeights, compute_layout, icon_px, metrics};
use furler_core::ui::listmodel::ListModel;
use furler_core::ui::notice::NoticeCenter;
use furler_core::ui::settings::{LabelKind, UiDiag};
use furler_core::ui::status::{Activity, StatusInfo, StatusMessage, select_message};
use furler_core::ui::textstyle::Decor;
use furler_core::ui::theme::{Palette, Style, resolve_style_full};
use furler_core::ui::winpos::PositionTable;
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, HBRUSH, HGDIOBJ};

/// メイン ウィンドウのクラス名（単一インスタンスの確認でも使う）。
pub const CLASS_NAME: &str = "FurlerMainWindow";
/// 入力欄の識別子。
pub const ID_EDIT: isize = 101;
/// 入力欄の文字数の上限。
pub const EDIT_LIMIT: usize = 4_096;

/// External Launcher モードの、方法の一覧（`actions/6.17`）。 検索結果の一覧（`App::list`）とは別に持つ。
#[derive(Debug)]
pub struct MethodChoice {
    /// 一覧の行（名前と実行ファイルのパス）。
    pub rows: Vec<ItemInfo>,
    /// 一覧の位置とスクロール。
    pub list: ListModel,
    /// 方法を選ぶ対象。 引数入力モードから入ったときは `args_target`、通常のモードから入ったときは、選択している 1 件。
    pub target: Target,
    /// 通常のモードから入ったときの、入力欄の文字列（検索語）。 取り消したとき、入力欄が変わっていれば、検索し直す。
    /// 引数入力モードから入ったときは `None`（入力欄は、引数）。
    pub query_at_start: Option<String>,
}

impl MethodChoice {
    /// 現在の行の方法の名前。
    #[must_use]
    pub fn current_name(&self) -> Option<&str> {
        self.list
            .current_index()
            .and_then(|i| self.rows.get(i))
            .map(|row| row.name.as_str())
    }
}

/// 画面の状態。
pub struct App {
    /// メイン ウィンドウ。
    pub hwnd: HWND,
    /// 入力欄。
    pub edit: HWND,
    /// 設定。
    pub settings: AppSettings,
    /// 現在反映している設定の要約（再読み込みの計画用）。
    pub applied: AppliedState,
    /// 候補の一覧の配色（一覧の描画が使う）。 状態は、描くときだけ `style.status` に替える。
    pub palette: Palette,
    /// 領域ごとの配色。
    pub style: Style,
    /// Windows に指定した外観（角、背景の素材）と、描画が使う背景の素材（`ui/13`）。
    pub look: super::look::LookState,
    /// 入力ボックスの背景のブラシ（`WM_CTLCOLOREDIT` が返す）。
    pub input_brush: HBRUSH,
    /// 1 つ前の入力ボックスのブラシ。 `edit_paint` が持つ描画の写しが、作り直しの直後も、古いブラシを指し得るため、
    /// 次の作り直しまで削除しない（全体レビュー WIN-08）。
    pub retired_brush: HBRUSH,
    /// フォント。
    pub fonts: Option<Fonts>,
    /// 表示しているモニターの DPI。
    pub dpi: u32,
    /// 寸法。
    pub metrics: Metrics,
    /// モードの状態。
    pub controller: Controller,
    /// 候補の一覧の状態。
    pub list: ListModel,
    /// IME の状態。
    pub ime: ImeState,
    /// キー入力の状態。
    pub key_input: furler_win_key_input::KeyInput,
    /// 警告の保持。
    pub notice: NoticeCenter,
    /// 選択。
    pub selection: Selection,
    /// 表示中の行の情報。
    pub rows: Vec<Option<ItemInfo>>,
    /// `rows` の先頭の、結果の添字。
    pub rows_start: usize,
    /// 採用した結果。
    pub current_rs: Option<ResultSet>,
    /// 検索の要求の番号。
    pub seq: u64,
    /// 検索語に一致した部分の取り出し（要件 14.6。 要求と結果の番号で、検索語を対応づける）。
    pub hits: HitSource,
    /// 状態の行に示す、検索語のエラー。 検索の結果の採用で消える。
    pub error: Option<String>,
    /// 状態の行に示す、実行の失敗の文。 背景の検索の更新では消えない。
    /// 利用者が入力を変えたとき、次の実行、ウィンドウの表示のときに消える。
    pub launch_msg: Option<String>,
    /// 完了を待っている実行がある。 `TIMER_STARTING` の発火が、完了の後になった場合を区別する。
    pub launch_pending: bool,
    /// 実行の開始から 500 ミリ秒たっても完了していない（`Starting...` を示す。 `ui/5.11`）。
    pub starting: bool,
    /// 呼び出せるキーが 1 つもない（`keybindings-modes/1.5`）。 真の間、他に表示がなければ、案内を状態の行に示す。
    /// 表示のたびには消さない。 起動と、設定の再読み込みの結果で決まる。
    pub call_key_hint: bool,
    /// 利用者が入力を変えたため、この表示の間は、呼び出しキーの案内を示さない（`ui/5.13`）。
    pub hint_dismissed: bool,
    /// ウィンドウを表示した回の番号。 表示のたびに増やす。 実行の完了の報告が、どの表示の回のものかを判定する。
    pub show_gen: u64,
    /// 設定の再読み込みの要求が、すでに投稿済みで、未処理か。 真の間の要求は、まとめて 1 回にする。
    pub reload_pending: bool,
    /// 引数入力モードに入る前の検索語。 モードを出るときに、入力欄に戻す。
    pub query_before_args: Option<String>,
    /// 完了した実行の報告の置き場（表示の回の番号つき）。 設定の再読み込みで作り直さない（実行中の報告を失わないため）。
    pub launches: Arc<Mutex<Vec<(u64, LaunchReport)>>>,
    /// ウィンドウを表示している。
    pub visible: bool,
    /// ポインタの位置（クライアント座標）。 ポインタがウィンドウの外、または非表示の間は `None`（`ui/16.4`）。
    pub pointer: Option<(i32, i32)>,
    /// ポインタがウィンドウから出る通知（`WM_MOUSELEAVE`）を、Windows に求めているか。
    pub pointer_tracked: bool,
    /// 引数入力モードの対象。 モードに入った時点の対象を保持する。
    /// 入力欄の文字列は引数であり、検索を更新しないため、候補の一覧から引き直さない。
    pub args_target: Option<Target>,
    /// 引数入力モードで選んだ方法の名前（`None` は先頭の方法）。 対象を替えても保つ。 引数入力モードを出るとき、ウィンドウの表示、
    /// 設定の再読み込みで捨てる（`actions/6.20`）。
    pub args_method: Option<String>,
    /// External Launcher モードの、方法の一覧（`actions/6.17`）。 通常は `None`。
    pub method_choice: Option<MethodChoice>,
    /// アイコン。
    pub icons: Option<Icons>,
    /// 関連付けとイメージ リストの変更の通知の登録（`ui/3.15`）。 アイコンを表示しない設定、または登録の失敗で `None`。
    pub shell_notify: Option<super::shell_notify::ShellNotify>,
    /// 通知領域のアイコン。
    pub tray: Tray,
    /// 呼び出しキー。
    pub hotkeys: HotkeyService<WinHotkeyApi>,
    /// フックで受け取る呼び出しキー（`hook_keys`）。
    pub hook: HookService<WinHookApi>,
    /// モニターごとに保存した、ウィンドウの位置（`remember_position` が有効なとき）。
    pub positions: PositionTable,
    /// 保存した位置を読み込んだか（無効の間は読まない）。
    pub positions_loaded: bool,
    /// 実際に表示する候補の行数。 `height` が自動のときは `[ui.list] rows`、画素と割合のときは、その高さから換算した値
    /// （`plan_placement` が更新する。 設定の再読み込みで、設定の行数に戻す。 `window-placement/4.3`）。
    pub rows_shown: u8,
    /// 番号に該当するモニターがない警告を、表示したか（設定の再読み込みまで、繰り返さない。 `window-placement/3.4`）。
    pub monitor_warned: bool,
    /// `classic` のスクロールバー（OS の標準の部品）の子ウィンドウ（`list-scrollbar`）。 作っていないとき `None`。
    pub scroll_bar: Option<HWND>,
    /// 子ウィンドウに反映済みの内容（同じ内容を、`SetScrollInfo` で繰り返し送らないため）。
    pub scroll_synced: Option<super::scrollbar::Synced>,
    /// つまみをドラッグしている間（`SB_THUMBTRACK` から `SB_ENDSCROLL` まで）。 ドラッグの途中で位置を送り直さない。
    pub scroll_tracking: bool,
    /// 子ウィンドウを作れなかった（設定の再読み込みまで、作り直さない）。
    pub scroll_failed: bool,
    /// `modern` のバーのつまみをドラッグしている間の、つまみの上端からの押した位置（画素）。
    pub scroll_drag: Option<i32>,
    /// ポインタが `modern` のバーの上にある、またはドラッグしている（つまみを濃く、広く描く）。
    pub scroll_hot: bool,
    /// 点滅の残り回数。
    pub flash_left: u32,
    /// 確認のダイアログなどを表示している間は、`close_on_blur` を無視する。
    pub modal: bool,
    /// 最後に描いた配置。
    pub layout: Layout,
    /// 組み立てたサービス（再読み込みの間は `None`）。
    pub services: Option<Services>,
    /// `TaskbarCreated` の登録メッセージ。
    pub msg_taskbar: u32,
    /// 単一インスタンスの「表示」の登録メッセージ。
    pub msg_show: u32,
    /// `--quit` の「終了」の登録メッセージ。
    pub msg_quit: u32,
    /// 設定ファイルより優先する、起動のオプションの指定。 再読み込みでも適用する。
    pub overrides: furler_core::common::cli::Overrides,
    /// 作業の状態。
    /// 最後に描いた作業の状態（変わったかを、1 秒ごとの処理で調べるための記録）。
    pub activity: Activity,
}

use crate::key_input as furler_win_key_input;

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("visible", &self.visible)
            .field("dpi", &self.dpi)
            .finish_non_exhaustive()
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static SUPPRESS_CHANGE: Cell<bool> = const { Cell::new(false) };
}

/// 状態を借りて処理する。 未初期化、または借用中（再入）のとき `None`。
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// 状態を設定する。
pub fn install(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}

/// 状態を取り出す（終了時）。
pub fn take() -> Option<App> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.take()))
}

/// 入力欄の変更の通知を、一時的に無視するか（プログラムによる文字列の設定のとき）。
pub fn suppress_change(on: bool) {
    SUPPRESS_CHANGE.with(|c| c.set(on));
}

/// 入力欄の変更の通知を無視している最中か。
#[must_use]
pub fn change_suppressed() -> bool {
    SUPPRESS_CHANGE.with(Cell::get)
}

fn scale(px: i32, dpi: u32) -> i32 {
    i32::try_from(i64::from(px) * i64::from(dpi.max(1)) / 96).unwrap_or(px)
}

impl App {
    /// ポインタの下にある行の、結果の添字（`ui/16.4`）。 ポインタがない、一覧の外、行がない、「No matches」の表示中は `None`。
    /// 選択した行と同じ行も返す（呼び出し側が、選択を優先する）。
    #[must_use]
    pub fn hovered_row(&self) -> Option<usize> {
        let (x, y) = self.pointer?;
        if self.list.shows_no_matches() || self.method_choice.is_some() {
            return None;
        }
        let rel = furler_core::ui::layout::row_at(
            super::scrollbar::list_areas(self).rows,
            self.metrics.row_h,
            x,
            y,
        )?;
        let abs = self.list.visible().start.checked_add(rel)?;
        (abs < self.list.visible().end).then_some(abs)
    }

    /// 配色、ブラシ、フォント、寸法を作り直す。 失敗した資源は、以前のものを使い続け、警告を返す。
    pub fn rebuild_resources(&mut self) -> Vec<Diag> {
        let mut diags = Vec::new();
        let ui = &self.settings.ui;
        let (os_dark, hc, sys) = (os_apps_use_dark(), high_contrast(), sys_colors());
        let resolution = resolve_style_full(
            ui.style,
            ui.theme,
            os_dark,
            hc,
            &sys,
            &ui.user_style(),
            ui.list.selected_background_strength,
        );
        // `modern` のダークの背景と文字の取得元を、ログにだけ残す（`ui/16.12`。 OS の値か、固定値か）。
        if ui.style == furler_core::ui::style::UiStyle::Modern && ui.theme.is_dark(os_dark) && !hc {
            let source = if sys.dark_base.is_some() {
                "os"
            } else {
                "fixed"
            };
            diags.push(Diag::new(
                UiDiag::DarkColorsSource,
                furler_core::common::diag::Detail::Name(
                    furler_core::common::diag::SafeText::from_config(source),
                ),
            ));
        }
        self.style = resolution.style;
        // Windows の色を取得できなかった項目は、既定の色を使い、警告する（`ui/15.9`）。
        for key in &resolution.unavailable {
            diags.push(Diag::new(
                UiDiag::WindowsColorUnavailable,
                furler_core::common::diag::key_detail(key),
            ));
        }
        self.palette = self.style.list;
        // SAFETY: 色は値。 返されたブラシは、作り直すときに、以前のものを削除する（このスレッドだけが使う）。
        let brush = unsafe { CreateSolidBrush(self.style.input.bg.colorref()) };
        if brush.is_null() {
            diags.push(Diag::new(
                UiDiag::ResourceFailed,
                furler_core::common::diag::Detail::None,
            ));
        } else {
            let old = std::mem::replace(&mut self.input_brush, brush);
            let older = std::mem::replace(&mut self.retired_brush, old);
            delete_brush(older);
        }
        let mut bag = DiagBag::new();
        let set = self.settings.ui.area_fonts(&WinFontProbe, &mut bag);
        diags.extend(bag.take());
        let with_italic = self
            .settings
            .ui
            .uses_italic(&self.settings.row_format, &self.settings.status_format);
        match make_fonts(self.dpi, &set, with_italic) {
            Some(f) => self.fonts = Some(f),
            None if self.fonts.is_none() => diags.push(Diag::new(
                UiDiag::ResourceFailed,
                furler_core::common::diag::Detail::None,
            )),
            None => diags.push(Diag::new(
                UiDiag::ResourceFailed,
                furler_core::common::diag::Detail::None,
            )),
        }
        // 再読み込みで `icons` が変わったとき、アイコンの取得を、始める、または止める（止めるときは、取得のスレッドが、送信口の
        // 破棄で終わる）。 起動時の設定だけで決めると、`false` で始めた後に `true` へ変えても、アイコンが出ない。
        match (self.settings.ui.icons, self.icons.is_some()) {
            (true, false) => {
                self.icons = Icons::start(self.hwnd);
                self.shell_notify = super::shell_notify::ShellNotify::register(self.hwnd);
            }
            (false, true) => {
                if let Some(icons) = &mut self.icons {
                    icons.save_now();
                    // 破棄の前に、書き込みの失敗と読み込みの結果を取り出す（取り出さないと、通知もログも残らない）。
                    let (shown, logged) = icons.poll();
                    diags.extend(shown);
                    diags.extend(logged);
                }
                self.icons = None;
                self.shell_notify = None;
            }
            _ => {}
        }
        self.metrics = self.compute_metrics();
        let cache_dir = self.icon_cache_dir();
        if let Some(icons) = &mut self.icons {
            let ui = &self.settings.ui;
            icons.configure(
                ui.icon_scaling,
                ui.icon_cache_entries,
                self.metrics.icon_px,
                cache_dir,
            );
        }
        diags
    }

    /// 寸法を、コアの `metrics` で求める（`ui/9.7`）。 文字の高さは、領域ごとの書体の組から求める（`ui/9.13`）。
    /// 縮小した画像の保存先（`ui/12.8`）。 指定がなければ、ローカル用の保存先の下の `icon_cache`。 保存先が決まらなければ `None`。
    fn icon_cache_dir(&self) -> Option<std::path::PathBuf> {
        if let Some(dir) = &self.settings.ui.icon_cache_dir {
            return Some(std::path::PathBuf::from(dir));
        }
        let services = self.services.as_ref()?;
        let local = super::services::lock_storage(&services.storage)
            .dir_path(furler_core::common::store::Dir::Local)
            .to_path_buf();
        (!local.as_os_str().is_empty()).then(|| local.join("icon_cache"))
    }

    fn compute_metrics(&self) -> Metrics {
        let dpi = self.dpi;
        let fallback = scale(16, dpi);
        let heights = self.fonts.as_ref().map_or(
            TextHeights {
                input: fallback,
                list: fallback,
                status: fallback,
            },
            |f| TextHeights {
                input: f.input.height(),
                list: f.list.height(),
                status: f.status.height(),
            },
        );
        // アイコンの大きさは、一覧の文字の高さと DPI から求める（`ui/11.2`、`11.3`）。
        let ui = &self.settings.ui;
        let icon_px = icon_px(
            ui.icons && self.icons.is_some(),
            ui.icon_size,
            i32::from(ui.icon_min_size),
            heights.list,
            dpi,
        );
        let lines = |n: usize| u32::try_from(n.max(1)).unwrap_or(1);
        // 配置は、背景の素材と不透明度によらない（`ui/13.16`）。
        let spacing = ui.spacing();
        metrics(
            &spacing,
            &heights,
            dpi,
            lines(self.settings.row_format.lines.len()),
            lines(self.settings.status_format.lines.len()),
            icon_px,
        )
    }

    /// 行と入力欄の高さの指定を、切り上げたことの警告（`ui/11.8`）。 設定の読み込み（起動、再読み込み）のときだけ呼ぶ
    /// （DPI の変更のたびには出さない）。
    #[must_use]
    pub fn height_diags(&self) -> Vec<Diag> {
        [
            (self.metrics.row_height_raised, "ui.list.row_height"),
            (self.metrics.input_height_raised, "ui.input.height"),
        ]
        .into_iter()
        .filter(|(raised, _)| *raised)
        .map(|(_, key)| {
            Diag::new(
                UiDiag::HeightRaised,
                Detail::Key {
                    key: SafeText::from_config(key),
                    line: None,
                },
            )
        })
        .collect()
    }

    /// ウィンドウの幅（画素）から、配置を求める。 `label_w` は、ラベルの幅（ないときは 0）。
    #[must_use]
    pub fn compute_layout(&self, width: i32, label_w: i32) -> Layout {
        compute_layout(
            &self.metrics,
            width,
            label_w,
            u32::from(self.rows_shown),
            self.status_message().is_some(),
        )
    }

    /// 状態の行の 1 行目に、書式の代わりに示す文（`ui/5.10`）。
    #[must_use]
    pub fn status_message(&self) -> Option<StatusMessage<'_>> {
        select_message(
            self.launch_msg.as_deref(),
            self.starting,
            self.error.as_deref(),
            self.call_key_hint && !self.hint_dismissed,
            self.settings.ui.status.visible,
        )
    }

    /// 現在の候補の対象。
    #[must_use]
    pub fn current_target(&self) -> Option<Target> {
        let idx = self.list.current_index()?;
        // ホイールで表示の範囲の外へ出た現在の候補は、その 1 件だけを結果から引く（全体レビュー U1）。
        let fetched;
        let info = match idx
            .checked_sub(self.rows_start)
            .and_then(|i| self.rows.get(i))
        {
            Some(row) => row.as_ref()?,
            None => {
                let (rs, svc) = (self.current_rs.as_ref()?, self.services.as_ref()?);
                fetched = describe(&svc.set, rs, idx..idx + 1).into_iter().next()??;
                &fetched
            }
        };
        Some(Target {
            path: AbsPath::new(&info.path).ok()?,
            exact: info.exact.as_ref().map(|v| v.clone().into_boxed_slice()),
            // 候補の種類は、インデックスの印から決める（`actions/3.12`）。
            kind: if info.flags.is_dir() {
                furler_core::actions::target::TargetKind::Folder
            } else {
                furler_core::actions::target::TargetKind::File
            },
        })
    }

    /// 実行の対象。 選択があれば選択、なければ現在の候補。
    #[must_use]
    pub fn targets(&self) -> Vec<Target> {
        if self.selection.is_empty() {
            self.current_target().into_iter().collect()
        } else {
            self.selection.targets().to_vec()
        }
    }

    /// 引数を渡せる実行対象が、ちょうど 1 つ選択されているか（拡張子に、引数つきの起動の方法がある。 `actions/6.1`、`6.4`）。
    #[must_use]
    pub fn single_runnable(&self) -> bool {
        let t = self.targets();
        matches!(t.as_slice(), [one] if !self.settings.args_policy.methods_of(one).is_empty())
    }

    /// 現在の画面の状況（モードの判断用）。
    #[must_use]
    pub fn ctx(&self) -> Ctx {
        Ctx {
            single_runnable_selected: self.single_runnable(),
            args_method_count: self
                .launcher_target()
                .map_or(0, |t| self.settings.args_policy.methods_of(&t).len()),
        }
    }

    /// 表示中の行の情報を、結果から作り直す。 版の不一致で取れない行があれば、検索のやり直しを求める。
    pub fn refresh_rows(&mut self) {
        // 方法の一覧の間は、検索結果の行を引き直さない（行は、方法の一覧が持つ）。
        if self.method_choice.is_some() {
            return;
        }
        let range = self.list.visible();
        self.rows_start = range.start;
        let (Some(rs), Some(svc)) = (self.current_rs.as_ref(), self.services.as_ref()) else {
            self.rows.clear();
            return;
        };
        self.rows = describe(&svc.set, rs, range);
        if self.rows.iter().any(Option::is_none)
            && let Some(e) = &svc.engine
        {
            e.refresh();
        }
    }

    /// 走査の作業の状態。 正本は、走査スレッドが更新する `WatchRuntime::activity`（原子的に読める）。 複製を持たず、
    /// そのつど読む（全体レビュー WIN-03）。
    #[must_use]
    pub fn live_activity(&self) -> Activity {
        use crate::watch::runtime::ScanActivity;
        match self
            .services
            .as_ref()
            .and_then(|s| s.watch.as_ref())
            .map(crate::watch::runtime::WatchRuntime::activity)
        {
            Some(ScanActivity::Indexing) => Activity::Indexing,
            Some(ScanActivity::Scanning) => Activity::Scanning,
            Some(ScanActivity::Rebuilding) => Activity::Rebuilding,
            _ => Activity::Idle,
        }
    }

    /// 状態の行の元になる情報。
    #[must_use]
    pub fn status_info(&self) -> StatusInfo {
        let index_name = self
            .services
            .as_ref()
            .and_then(|s| s.set.name(self.controller.index()))
            .unwrap_or("")
            .to_string();
        StatusInfo {
            ui_mode: self.controller.mode(),
            search_mode: self.controller.search_mode(),
            index_name,
            count: self.list.summary(),
            activity: self.live_activity(),
            selected: self.selection.len(),
            notice: self.notice.summary_text(),
            kind_filter: self.controller.kind_filter(),
        }
    }

    /// ラベル（`Run:`、`Args: <名前>`、`External Launcher: <名前>`）。 通常のモードでは `None`。
    #[must_use]
    pub fn label_text(&self) -> Option<String> {
        let name = self
            .args_target
            .as_ref()
            .or(self.method_choice.as_ref().map(|c| &c.target))
            .and_then(|t| t.path.as_str().rsplit('\\').next())
            .unwrap_or_default();
        furler_core::ui::label::mode_label(
            self.controller.mode(),
            name,
            self.current_method_name().as_deref(),
        )
    }

    /// 引数入力の対象の方法が 2 つ以上あるとき、現在の方法の名前（`safe_text` を通したもの）。
    #[must_use]
    pub fn current_method_name(&self) -> Option<String> {
        let target = self.args_target.as_ref()?;
        let policy = &self.settings.args_policy;
        (policy.methods_of(target).len() >= 2)
            .then(|| policy.pick(target, self.chosen_method_name()))
            .flatten()
            .map(|m| SafeText::from_config(m.name()).as_str().to_string())
    }

    /// 引数入力モードで使う方法の名前（`None` は先頭）。 方法の一覧を表示したまま引数を入力している間は、強調中の行。 それ以外は、選んだ方法。
    #[must_use]
    pub fn chosen_method_name(&self) -> Option<&str> {
        match &self.method_choice {
            Some(choice) => choice.current_name(),
            None => self.args_method.as_deref(),
        }
    }

    /// External Launcher モードが方法を選ぶ対象。 引数入力モードでは `args_target`。 それ以外では、引数を渡せる 1 件が選択されているときの、その対象。
    #[must_use]
    pub fn launcher_target(&self) -> Option<Target> {
        if let Some(target) = &self.args_target {
            return Some(target.clone());
        }
        match self.targets().as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        }
    }

    /// External Launcher モードに入る。 対象の方法を一覧にし、現在の方法の行を現在の行にする。 対象に方法がなければ、何もしない。
    /// `from_args` は、引数入力モードから入ったか（偽は、通常のモード。 そのときの検索語を保つ）。
    pub fn open_method_choice(&mut self, from_args: bool, query: String) {
        let Some(target) = self.launcher_target() else {
            return;
        };
        let methods = self.settings.args_policy.methods_of(&target);
        if methods.is_empty() {
            return;
        }
        let current = self
            .settings
            .args_policy
            .pick(&target, self.args_method.as_deref())
            .and_then(|m| methods.iter().position(|x| x.name() == m.name()))
            .unwrap_or(0);
        let rows: Vec<ItemInfo> = methods
            .iter()
            .zip(0u32..)
            .map(|(m, id)| {
                let (name, path) = m.list_row();
                ItemInfo {
                    id,
                    name,
                    path,
                    flags: Default::default(),
                    exact: None,
                }
            })
            .collect();
        let list = ListModel::with_count(usize::from(self.rows_shown), rows.len(), current);
        self.method_choice = Some(MethodChoice {
            rows,
            list,
            target,
            query_at_start: (!from_args).then_some(query),
        });
    }

    /// 方法の選択を確定する。 現在の行の方法を、選んだ方法にして、一覧を捨てる。
    pub fn confirm_method_choice(&mut self) {
        if let Some(choice) = self.method_choice.take()
            && let Some(row) = choice.list.current_index().and_then(|i| choice.rows.get(i))
        {
            self.args_method = Some(row.name.clone());
        }
    }

    /// 引数入力に関する、方法の状態を捨てる（モードを出るとき、表示のとき、再読み込みのとき）。
    pub fn clear_args_method(&mut self) {
        self.args_method = None;
        self.method_choice = None;
        // 方法の一覧の間に、検索結果が替わっていたときのため、行を引き直す（全体レビュー ACT-06）。
        self.refresh_rows();
    }

    /// ラベルの装飾（`Args:` と `Run:` で別。 通常のモードでは `None`。 要件 14.12）。
    #[must_use]
    pub fn label_decor(&self) -> Option<Decor> {
        let kind = match self.controller.mode() {
            UiMode::Normal => return None,
            UiMode::Run => LabelKind::Run,
            UiMode::Args | UiMode::ExternalLauncher => LabelKind::Args,
        };
        Some(self.settings.ui.input.label.resolve(kind))
    }

    /// 検索のモードを変えるときの、新しいモード配列の状態。
    #[must_use]
    pub fn mode_state(&self) -> ModeState {
        ModeState::new(&self.settings.search.modes)
    }

    /// 使っているファイル システムの確認。
    #[must_use]
    pub fn fs() -> WinFs {
        WinFs
    }
}

/// ブラシを削除する（なければ、何もしない）。
fn delete_brush(brush: HBRUSH) {
    if !brush.is_null() {
        // SAFETY: このスレッドで作ったブラシ。 呼び出し側が、削除の後に使わず、1 回だけ削除する。
        unsafe { DeleteObject(brush as HGDIOBJ) };
    }
}

impl Drop for App {
    fn drop(&mut self) {
        delete_brush(self.input_brush);
        delete_brush(self.retired_brush);
    }
}
