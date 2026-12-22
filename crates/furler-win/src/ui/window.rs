//! メイン ウィンドウ（`ui/1.1`〜`1.9`、`2.1`〜`2.4`、`6`、`7.2`、`7.10`）。
//!
//! 枠のないポップアップ（`WS_EX_TOOLWINDOW`）。 候補の一覧と状態は、このウィンドウに描き（`paint`）、入力欄だけが子ウィンドウである。
//! 入力欄は、標準の `EDIT` を、`GWLP_WNDPROC` で置き換えて、キーと IME の通知を受ける。 フォーカスは、常に入力欄に置く。

use super::app::{
    App, CLASS_NAME, EDIT_LIMIT, ID_EDIT, change_suppressed, install, suppress_change, with_app,
};
use super::effects;
use super::gdi::RunMeasure;
use super::icons::{Icons, WM_APP_ICON};
use super::paint::{paint_window, safe_label};
use super::placement::{
    current_bounds, current_position, ensure_positions_loaded, is_moving, monitor_for_show,
    monitor_of, outer_size, remember_current_position, set_moving, sync_title_bar,
};
use super::services::{Services, WM_APP_DIAG, WM_APP_LAUNCHED, WM_APP_RELOAD, WM_APP_RESULT};
use super::shell_notify::{ShellNotify, WM_APP_SHELLNOTIFY, icons_changed};
use super::tray::{MenuCommand, Tray, WM_APP_TRAY};
use crate::fs_path::wide;
use crate::hook::{HookResult, HookService, WM_APP_HOOK_KEY, WinHookApi, no_call_key};
use crate::hotkey::{HotkeyService, HotkeyStatus, WinHotkeyApi};
use crate::key_input::{KeyOutcome, current_mods};
use furler_core::appconfig::{ReadEnv, apply_overrides, settings_from_load};
use furler_core::common::cli::{Overrides, object_name, tray_tip};
use furler_core::common::diag::{Detail, Diag, DiagBag, SafeText, first_per_id};
use furler_core::common::startup::Startup;
use furler_core::common::store::Storage;
use furler_core::common::trace::{self, Kind, Span};
use furler_core::history::store::{HistoryStore, SystemClock};
use furler_core::keys::action::Action;
use furler_core::keys::config::{hotkey_hook_failed, hotkey_register_failed};
use furler_core::keys::controller::Controller;
use furler_core::keys::reload::AppliedState;
use furler_core::search::mode::ModeState;
use furler_core::ui::decor::HitSource;
use furler_core::ui::fontcfg::Script;
use furler_core::ui::geometry::{
    PlacementSettings, resolve_position, resolve_width, rows_for_height,
};
use furler_core::ui::ime::{ImeState, UpdateDecision};
use furler_core::ui::layout::{Layout, Placement, Rect, compute_layout};
use furler_core::ui::listmodel::ListModel;
use furler_core::ui::notice::NoticeCenter;
use furler_core::ui::rowfmt::Measure;
use furler_core::ui::settings::UiDiag;
use furler_core::ui::textstyle::Attrs;
use furler_core::ui::theme::Rgb;
use furler_core::ui::winpos::{PositionTable, clamp_to_work, refit_height, to_placement};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, BeginPaint, EndPaint, GetDC, GetStockObject, HBRUSH, HDC, InvalidateRect,
    PAINTSTRUCT, ReleaseDC, ScreenToClient, SetBkColor, SetTextColor, WHITE_BRUSH,
};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CallWindowProcW, CreateWindowExW, DefWindowProcW, DispatchMessageW, ES_AUTOHSCROLL,
    GWLP_WNDPROC, GetForegroundWindow, GetMessageW, GetWindowTextLengthW, GetWindowTextW,
    HTCAPTION, HTCLIENT, HWND_TOPMOST, IDC_ARROW, KillTimer, LoadCursorW, MSG, MoveWindow,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WM_ACTIVATE, WM_CAPTURECHANGED,
    WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED,
    WM_DWMCOLORIZATIONCOLORCHANGED, WM_ENDSESSION, WM_ENTERSIZEMOVE, WM_ERASEBKGND,
    WM_EXITSIZEMOVE, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_PAINT, WM_SETFONT,
    WM_SETTINGCHANGE, WM_SYSCHAR, WM_SYSCOLORCHANGE, WM_SYSKEYDOWN, WM_TIMER, WM_VSCROLL,
    WNDCLASSW, WNDPROC, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

/// ポインタが、通知を求めたウィンドウのクライアント領域から出た（`TrackMouseEvent` の `TME_LEAVE`。 `winuser.h` の
/// `WM_MOUSELEAVE`。 `windows-sys` に定義がない）。
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
const WM_IME_ENDCOMPOSITION: u32 = 0x010E;
const EM_LIMITTEXT: u32 = 0x00C5;
const EM_SETMARGINS: u32 = 0x00D3;
const EC_LEFTMARGIN: usize = 0x0001;
const EC_RIGHTMARGIN: usize = 0x0002;
const EN_CHANGE: u32 = 0x0300;
const TIMER_FOCUS_CHECK: usize = 1;
const TIMER_FLASH: usize = 2;
const TIMER_MAINT: usize = 3;
/// 表示している間の、警告の表示時間を数えるタイマー（1 秒ごと）。
const TIMER_NOTICE: usize = 4;
/// 実行が完了しないときに、`Starting...` を示すまでの待ち（`ui/5.11`）。
const TIMER_STARTING: usize = 5;
const STARTING_DELAY_MS: u32 = 500;
const NOTICE_TICK_MS: u32 = 1_000;
const MAINT_INTERVAL_MS: u32 = 60_000;
const FLASH_INTERVAL_MS: u32 = 500;
const FLASH_COUNT: u32 = 6;
const SPI_SETHIGHCONTRAST: usize = 0x0043;
/// `SPI_SETNONCLIENTMETRICS`（WinUser.h）。 システムのイメージ リストが作り直され得る（`FileIconInit` の文書）。
const SPI_SETNONCLIENTMETRICS: usize = 0x002A;

thread_local! {
    static EDIT_PREV: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    /// 入力から候補の更新までの計測（`nfr/3.5`）。 `timing-trace` のビルドだけ記録する。
    static INPUT_SPAN: std::cell::RefCell<Option<Span>> = const { std::cell::RefCell::new(None) };
}

fn rect_of(r: Rect) -> (i32, i32, i32, i32) {
    (r.left, r.top, r.width(), r.height())
}

/// 入力欄の文字列。
#[must_use]
pub fn edit_text() -> String {
    let Some(edit) = with_app(|a| a.edit) else {
        return String::new();
    };
    // SAFETY: バッファの長さを渡している。
    unsafe {
        let n = GetWindowTextLengthW(edit).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        String::from_utf16_lossy(buf.get(..got).unwrap_or(&[]))
    }
}

/// 入力欄の文字列を設定する（変更の通知を、検索に使わない）。
pub fn set_edit_text(s: &str) {
    let Some(edit) = with_app(|a| a.edit) else {
        return;
    };
    let w = wide(s);
    suppress_change(true);
    // SAFETY: NUL で終わる UTF-16。
    unsafe { SetWindowTextW(edit, w.as_ptr()) };
    suppress_change(false);
}

fn label_width(app: &App) -> i32 {
    let (Some(label), Some(decor)) = (app.label_text(), app.label_decor()) else {
        return 0;
    };
    let Some(fonts) = app.fonts.as_ref() else {
        return 0;
    };
    // SAFETY: スクリーンの DC を取得して、解放する。 測定は、フォントを選択して、元に戻す。
    unsafe {
        let hdc = GetDC(app.hwnd);
        if hdc.is_null() {
            return 0;
        }
        let w = RunMeasure {
            hdc,
            typeface: &fonts.input,
        }
        .width(&safe_label(&label), decor.attrs);
        ReleaseDC(app.hwnd, hdc);
        // ラベルと入力欄の間隔は、`label_gap`（`compute_layout`）が足す。 ウィンドウの余白（`pad`）は足さない（`ui/9.16`）。
        w
    }
}

/// 配置を計算し直して、子ウィンドウとウィンドウの大きさに反映する。 位置は変えない。
/// ウィンドウ全体の大きさは、クライアント領域の大きさに、タイトルバーと枠を足して求める（`ui/10.11`）。
pub fn relayout() {
    let plan = with_app(|a| {
        let width = if a.layout.width > 0 {
            a.layout.width
        } else {
            640
        };
        let lw = label_width(a);
        a.layout = a.compute_layout(width, lw);
        (a.hwnd, a.edit, a.layout, a.dpi)
    });
    let Some((hwnd, edit, l, dpi)) = plan else {
        return;
    };
    // 入力欄の描き方の写し（DPI）を合わせる（`ui/13.15`）。
    super::look::sync_backdrop(false);
    let (x, y, w, h) = rect_of(l.edit);
    let (outer_w, outer_h) = outer_size(hwnd, (l.width, l.height), dpi);
    // 行が増えて下端が作業領域を超えるときは、上へ動かす。 高さは、作業領域を超えない（`ui/10.7`）。
    // ドラッグで移動している間は、位置と大きさの補正をしない（移動の操作と競合するため）。
    // 位置を取得できないとき（表示の構成の切り替えの直後など）は、位置を動かさず、大きさだけを替える（全体レビュー WIN-13）。
    let bounds = current_bounds(hwnd);
    let (top, outer_h) = match bounds {
        Some(b) if !is_moving() => {
            let work = monitor_of(hwnd, true, false).work;
            refit_height(work, b.top, b.bottom, outer_h)
        }
        Some(b) => (b.top, outer_h),
        None => (0, outer_h),
    };
    let keep_position = if bounds.is_none_or(|b| top == b.top) {
        SWP_NOMOVE
    } else {
        0
    };
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.map_or(0, |b| b.left),
            top,
            outer_w,
            outer_h,
            keep_position | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        MoveWindow(edit, x, y, w, h, 1);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
    // バーの矩形が変わるため、`classic` の子ウィンドウを合わせる（`list-scrollbar/2.6`）。
    super::scrollbar::sync();
}

/// 設定の再読み込みの後に、見た目を画面へ反映する。 ウィンドウを表示している場合は、大きさと位置も求め直す
/// （要件 `ui/9.11`。 余白、書体、行数、タイトルバーで、大きさが変わるため）。 位置は、利用者が移動した位置を保ち、
/// 作業領域に収まるように補正する。 隠している場合は、次の表示が求める。
pub fn apply_reloaded_look() {
    // 1 回だけの警告と、失敗による背景の素材の無効を、再読み込みで解除する（`ui/13.9`）。
    with_app(|a| {
        a.look.reset_warnings();
        // 番号に該当するモニターがない警告を、再読み込みの後は、もう一度出せるようにする（`window-placement/3.4`）。
        a.monitor_warned = false;
        // スクロールバーの子ウィンドウを、設定に合わせて作り直せるようにする（`list-scrollbar/1.4`、`4.8`）。
        a.scroll_failed = false;
        a.scroll_synced = None;
        super::scrollbar::end_drag(a);
        a.scroll_hot = false;
        // 検索語と結果の対応は、再読み込みの後の検索で作り直す（インデックスの検索の対象が変わり得る）。
        a.hits.reset();
    });
    ensure_positions_loaded();
    let shown = with_app(|a| a.visible.then_some(a.hwnd)).flatten();
    let Some(hwnd) = shown else {
        refresh_look();
        return;
    };
    let Some((p, _, diags)) = plan_placement(hwnd, Place::KeepClamped) else {
        refresh_look();
        return;
    };
    refresh_look();
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            p.x,
            p.y,
            p.width,
            p.height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    effects::report_diags(diags);
}

/// `Starting...` のタイマーを設定する。 前の実行のタイマーがあれば、数え直す。 設定できないときは偽。
pub fn start_starting_timer() -> bool {
    let Some(hwnd) = with_app(|a| a.hwnd) else {
        return false;
    };
    // SAFETY: このスレッドのウィンドウ。
    unsafe { SetTimer(hwnd, TIMER_STARTING, STARTING_DELAY_MS, None) != 0 }
}

/// `Starting...` のタイマーを止める。
pub fn stop_starting_timer() {
    if let Some(hwnd) = with_app(|a| a.hwnd) {
        // SAFETY: このスレッドのウィンドウ。 タイマーがなければ、何も起きない。
        unsafe { KillTimer(hwnd, TIMER_STARTING) };
    }
}

/// フォント、配色、寸法の変更を、画面に反映する。
pub fn refresh_look() {
    sync_title_bar();
    let parts = with_app(|a| {
        (
            a.edit,
            a.fonts
                .as_ref()
                .map(|f| f.input.face_for(Script::Other).get(Attrs::default())),
        )
    });
    if let Some((edit, Some(font))) = parts {
        // SAFETY: フォントは、アプリが保持する（次に作り直すまで有効）。 余白は、フォントの設定の後に 0 にする
        // （入力ボックスの内側の余白は、配置が決める。 `EM_SETMARGINS` の 0 の指定は、実機で確認する）。
        unsafe {
            SendMessageW(edit, WM_SETFONT, font as usize, 1);
            SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
        }
    }
    relayout();
}

/// 配置の求め方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// アクティブなウィンドウのあるモニターに、保存した位置（有効で、あるとき）、なければ要件 1.3 の位置（表示の開始）。
    Fresh,
    /// Furler 自身のウィンドウのあるモニターで、現在の位置を保ち、作業領域に収まるよう補正する（表示中の再読み込み）。
    KeepClamped,
    /// 現在の位置を、補正せずに保つ（移動中の DPI の変更。 ドラッグを妨げない。 `ui/10.14`）。
    KeepExact,
}

/// 配置を求める。 DPI が変わったとき（または資源がないとき）だけ、フォントと寸法を作り直す。 作り直しの診断を返す。
/// 返す `Placement` の大きさは、タイトルバーを含むウィンドウ全体（`Layout` は、クライアント領域）。
fn plan_placement(hwnd: HWND, how: Place) -> Option<(Placement, Layout, Vec<Diag>)> {
    // 外側の大きさは、現在のスタイルから求めるため、タイトルバーの設定を先に反映する。
    sync_title_bar();
    let (remember, spec) = with_app(|a| {
        (
            a.settings.ui.window.remember_position,
            a.settings.ui.window.placement,
        )
    })
    .unwrap_or((false, PlacementSettings::default()));
    // 表示の開始だけ、設定のモニターを選ぶ。 再読み込みと DPI の変更は、ウィンドウ自身のモニターのまま（要件 6.1、6.3）。
    let (monitor, number_missing) = if how == Place::Fresh {
        monitor_for_show(hwnd, spec.monitor, remember)
    } else {
        (monitor_of(hwnd, true, false), false)
    };
    let (work, dpi) = (monitor.work, monitor.dpi);
    let current = (how != Place::Fresh)
        .then(|| current_position(hwnd))
        .flatten();
    let planned = with_app(|a| {
        let dpi_changed = a.dpi != dpi;
        a.dpi = dpi;
        let mut diags = if dpi_changed || a.fonts.is_none() {
            a.rebuild_resources()
        } else {
            Vec::new()
        };
        // 番号に該当するモニターがない警告は、設定の再読み込みまで、繰り返さない（要件 3.4）。
        if number_missing && !a.monitor_warned {
            a.monitor_warned = true;
            diags.push(Diag::new(UiDiag::MonitorUnavailable, Detail::None));
        }
        a.layout.width = resolve_width(spec.width, work.width(), dpi);
        let lw = label_width(a);
        // 一覧の行数は、`height` が画素か割合のとき、指定の高さから換算する。 一覧以外の高さは、行数 0 の配置の高さで、
        // 状態の領域を表示しない設定の、一時の表示の行を含めない（要件 4.4、4.8）。
        let fixed_height = compute_layout(&a.metrics, a.layout.width, lw, 0, false).height;
        a.rows_shown = rows_for_height(
            spec.height,
            work.height(),
            dpi,
            fixed_height,
            a.metrics.row_h,
            a.settings.ui.rows,
        );
        a.list.set_rows(usize::from(a.rows_shown));
        a.layout = a.compute_layout(a.layout.width, lw);
        let size = outer_size(hwnd, (a.layout.width, a.layout.height), dpi);
        let placement = match (how, current) {
            // 同じモニターで位置を保つ（96 DPI への往復の丸めで、1 画素ずれない。 全体レビュー UIC-09）。
            (Place::KeepClamped, Some((x, y))) => clamp_to_work(x, y, work, size),
            (Place::KeepExact, Some((x, y))) => Placement {
                x,
                y,
                width: size.0,
                height: size.1,
            },
            _ => monitor
                .id
                .as_ref()
                .and_then(|id| a.positions.get(id))
                .filter(|_| remember)
                .map_or_else(
                    || resolve_position(spec.left, spec.top, work, size, dpi),
                    |saved| to_placement(saved, work, dpi, size),
                ),
        };
        (placement, a.layout, diags)
    });
    // 配置が変わったため、入力欄の描き方の写しを合わせる（`ui/13.15`）。
    super::look::sync_backdrop(false);
    planned
}

/// ウィンドウを表示して、入力欄にフォーカスを置く（要件 1.1〜1.4）。 表示中なら、前面化と、入力欄へのフォーカスだけを行う
/// （2 つ目の起動や、通知領域のメニューの「表示」で、入力中の検索語を消さない）。
pub fn show_window() {
    if let Some((true, hwnd, edit)) = with_app(|a| (a.visible, a.hwnd, a.edit)) {
        // SAFETY: このスレッドのウィンドウ。
        unsafe {
            let _front = SetForegroundWindow(hwnd);
            #[cfg(feature = "hook-trace")]
            trace_foreground("show (already visible)", _front, hwnd);
            SetFocus(edit);
        }
        return;
    }
    let prep = with_app(|a| {
        a.pointer = None;
        a.pointer_tracked = false;
        a.controller.reset();
        a.ime = ImeState::new(a.settings.ui.ime_live);
        a.selection.clear();
        a.list.clear();
        a.rows.clear();
        a.current_rs = None;
        a.error = None;
        a.launch_msg = None;
        a.launch_pending = false;
        a.starting = false;
        a.hint_dismissed = false;
        a.args_target = None;
        a.clear_args_method();
        a.query_before_args = None;
        a.modal = false;
        a.visible = true;
        // 前の表示の回で始めた実行の報告は、この表示を閉じない（全体レビュー U27）。
        a.show_gen = a.show_gen.wrapping_add(1);
        a.notice.take_unseen();
        (a.hwnd, a.edit)
    });
    let Some((hwnd, edit)) = prep else { return };
    effects::drain_diags();
    let Some((p, l, diags)) = plan_placement(hwnd, Place::Fresh) else {
        return;
    };
    effects::report_diags(diags);
    refresh_look();
    set_edit_text("");
    let (ex, ey, ew, eh) = rect_of(l.edit);
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        MoveWindow(edit, ex, ey, ew, eh, 1);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            p.x,
            p.y,
            p.width,
            p.height,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
        let _front = SetForegroundWindow(hwnd);
        #[cfg(feature = "hook-trace")]
        trace_foreground("show (fresh)", _front, hwnd);
        SetFocus(edit);
        SetTimer(hwnd, TIMER_FOCUS_CHECK, 80, None);
        SetTimer(hwnd, TIMER_NOTICE, NOTICE_TICK_MS, None);
    }
    // 表示の前に指定した背景の素材を、表示の後に指定し直す（`look::refresh_backdrop_while_shown`）。
    super::look::refresh_backdrop_while_shown();
    effects::research();
}

/// 診断ビルド: `SetForegroundWindow` の結果と、直後の前面のウィンドウを記録する。
#[cfg(feature = "hook-trace")]
fn trace_foreground(what: &str, returned: i32, hwnd: HWND) {
    // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
    let error = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    // SAFETY: 引数なし。
    let now = unsafe { GetForegroundWindow() };
    crate::hooktrace::trace(format_args!(
        "{what}: SetForegroundWindow returned {returned} (error {error}); ours={} foreground=[{}]",
        now == hwnd,
        crate::hooktrace::describe_window(now as usize)
    ));
}

/// ウィンドウを隠す（要件 1.2、1.7）。
pub fn hide_window() {
    let Some((hwnd, was)) = with_app(|a| (a.hwnd, std::mem::replace(&mut a.visible, false))) else {
        return;
    };
    if was {
        // SAFETY: このスレッドのウィンドウ。
        unsafe {
            KillTimer(hwnd, TIMER_FOCUS_CHECK);
            KillTimer(hwnd, TIMER_FLASH);
            KillTimer(hwnd, TIMER_NOTICE);
            KillTimer(hwnd, TIMER_STARTING);
            ShowWindow(hwnd, SW_HIDE);
        }
        with_app(|a| {
            a.selection.clear();
            a.tray.set_alert(false);
            // 非表示の間の、ポインタの位置は、信用しない（次に表示したとき、別の行を塗らない。 `ui/16.4`）。 非表示で、
            // 離脱の通知の要求が消える場合に備え、次の移動で、要求し直す。
            a.pointer = None;
            a.pointer_tracked = false;
            // ドラッグの途中で隠したとき、ドラッグをやめる（一覧の位置は保つ）。
            super::scrollbar::end_drag(a);
            a.scroll_hot = false;
        });
        effects::save_history();
    }
}

fn toggle_window() {
    // 確認のダイアログ（履歴の消去）の表示中は、ウィンドウを隠さず、表示のやり直しもしない（オーナーが消えると、ダイアログと
    // 状態が食い違う。 全体レビュー KEY-08）。
    if with_app(|a| a.modal).unwrap_or(false) {
        return;
    }
    if with_app(|a| a.visible).unwrap_or(false) {
        hide_window();
    } else {
        show_window();
    }
}

fn start_flash(hwnd: HWND) {
    with_app(|a| a.flash_left = FLASH_COUNT);
    // SAFETY: このスレッドのウィンドウ。
    unsafe { SetTimer(hwnd, TIMER_FLASH, FLASH_INTERVAL_MS, None) };
}

fn on_timer(hwnd: HWND, id: usize) {
    match id {
        TIMER_FOCUS_CHECK => {
            // SAFETY: このスレッドのウィンドウ。
            unsafe { KillTimer(hwnd, TIMER_FOCUS_CHECK) };
            // SAFETY: 引数なし。
            if unsafe { GetForegroundWindow() } != hwnd {
                #[cfg(feature = "hook-trace")]
                crate::hooktrace::trace(format_args!(
                    "focus check: not foreground. foreground=[{}]",
                    // SAFETY: 引数なし。
                    crate::hooktrace::describe_window(unsafe { GetForegroundWindow() } as usize)
                ));
                start_flash(hwnd);
            }
        }
        TIMER_FLASH => {
            let left = with_app(|a| {
                a.flash_left = a.flash_left.saturating_sub(1);
                a.tray.set_alert(a.flash_left % 2 == 1);
                a.flash_left
            });
            // SAFETY: 引数なし。
            let foreground = unsafe { GetForegroundWindow() };
            if left.unwrap_or(0) == 0 || foreground == hwnd {
                // SAFETY: このスレッドのウィンドウと、自分が設定したタイマー。
                unsafe { KillTimer(hwnd, TIMER_FLASH) };
                with_app(|a| a.tray.set_alert(false));
            }
        }
        TIMER_MAINT => effects::maintenance_tick(),
        TIMER_NOTICE => effects::notice_tick(),
        TIMER_STARTING => {
            // SAFETY: このスレッドのウィンドウ。 1 回だけのタイマー。
            unsafe { KillTimer(hwnd, TIMER_STARTING) };
            effects::on_starting_delay();
        }
        _ => {}
    }
}

/// ポインタの移動。 ポインタの下の行が変わったときだけ、描き直す（`ui/16.4`）。 ウィンドウから出る通知を、最初の移動で求める。
fn on_mouse_move(hwnd: HWND, lparam: LPARAM) {
    let x = i32::from((lparam & 0xFFFF) as i16);
    let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
    let Some((changed, track)) = with_app(|a| {
        let bar_active = super::scrollbar::modern_active(a);
        if !a.settings.ui.hover_enabled() && !bar_active {
            return (false, false);
        }
        let before = a.hovered_row();
        let hot_before = a.scroll_hot;
        a.pointer = Some((x, y));
        // `modern` のバーの上にある間と、ドラッグの間は、つまみを濃く、広く描く。 ドラッグは、つまみの位置に追従する。
        let dragged = super::scrollbar::drag_to(a, y);
        let on_bar = bar_active && {
            let bar = super::scrollbar::list_areas(a).bar;
            x >= bar.left && x < bar.right && y >= bar.top && y < bar.bottom
        };
        a.scroll_hot = a.scroll_drag.is_some() || on_bar;
        let track = !std::mem::replace(&mut a.pointer_tracked, true);
        (
            a.hovered_row() != before || a.scroll_hot != hot_before || dragged,
            track,
        )
    }) else {
        return;
    };
    if track {
        let mut event = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: 構造体は、ローカル変数。 `hwnd` は、このスレッドのウィンドウ。
        if unsafe { TrackMouseEvent(&raw mut event) } == 0 {
            // 求められなかったときは、次の移動で、もう一度求める。
            with_app(|a| a.pointer_tracked = false);
        }
    }
    if changed {
        effects::redraw();
    }
}

/// ポインタがウィンドウから出た。 ポインタの下の行の塗りを消す。 通知の要求は、1 回で終わる。
fn on_mouse_leave() {
    let changed = with_app(|a| {
        a.pointer_tracked = false;
        let before = a.hovered_row();
        a.pointer = None;
        // ドラッグの間は、マウスを捕捉しているため、離脱の通知は届かない。 届いたときは、バーの上でなくなった。
        let was_hot = std::mem::replace(&mut a.scroll_hot, a.scroll_drag.is_some());
        before.is_some() || was_hot != a.scroll_hot
    })
    .unwrap_or(false);
    if changed {
        effects::redraw();
    }
}

fn on_mouse(hwnd: HWND, lparam: LPARAM, double: bool) {
    let x = i32::from((lparam & 0xFFFF) as i16);
    let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
    // `modern` のバーの上のクリック（つまみのドラッグ、空き部分）。 行のクリックにしない（`list-scrollbar/3.6`）。
    if let Some((on_bar, dragging)) = with_app(|a| super::scrollbar::on_button_down(a, x, y))
        && on_bar
    {
        if dragging {
            // SAFETY: このスレッドのウィンドウ。 ボタンを離すまで、ポインタがバーの外へ出ても、移動を受け取る（`3.1`）。
            unsafe { SetCapture(hwnd) };
        }
        if let Some(edit) = with_app(|a| a.edit) {
            // SAFETY: このスレッドのウィンドウ。 バーの操作の後も、入力欄にフォーカスを置く（`3.5`）。
            unsafe { SetFocus(edit) };
        }
        effects::redraw();
        return;
    }
    let hit = with_app(|a| {
        // 方法の一覧の間は、クリックとダブルクリックを無視する（`ui/3.16`）。
        if a.method_choice.is_some() {
            return None;
        }
        let areas = super::scrollbar::list_areas(a);
        // バーの上のクリックは、行のクリック（現在の候補の変更、実行）にしない（`list-scrollbar/3.6`）。
        let row = furler_core::ui::layout::row_at(areas.rows, a.metrics.row_h, x, y)?;
        a.list.click(row)
    })
    .flatten();
    if let Some(edit) = with_app(|a| a.edit) {
        // SAFETY: このスレッドのウィンドウ。 クリックの後も、入力欄にフォーカスを戻す（要件 3.13）。
        unsafe { SetFocus(edit) };
    }
    if hit.is_some() {
        effects::redraw();
        if double {
            effects::dispatch_action(&Action::Execute);
        }
    }
    let _ = hwnd;
}

/// 高精度のホイールとタッチパッドは、120 未満の値を細かく送る。 余りを蓄積し、120 ごとに 3 行動かす（全体レビュー U10）。
const WHEEL_DELTA_UNIT: i32 = 120;

thread_local! {
    static WHEEL_REMAINDER: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

fn on_wheel(wparam: WPARAM) {
    let delta = i32::from(((wparam >> 16) & 0xFFFF) as i16);
    let total = WHEEL_REMAINDER.with(|r| r.get()) + delta;
    WHEEL_REMAINDER.with(|r| r.set(total % WHEEL_DELTA_UNIT));
    let notches = total / WHEEL_DELTA_UNIT;
    if notches == 0 {
        return;
    }
    with_app(|a| match a.method_choice.as_mut() {
        Some(choice) => choice.list.scroll_by(-notches * 3),
        None => {
            a.list.scroll_by(-notches * 3);
            a.refresh_rows();
        }
    });
    effects::redraw();
}

/// 色の変更の通知を受けたことを、ログにだけ残す（情報。 `ui/15.8`）。 実機で、どの通知で届くかを確かめるため。
fn log_color_notification(name: &str) {
    effects::log_only(Diag::new(
        UiDiag::ColorChangeReceived,
        Detail::Name(SafeText::from_config(name)),
    ));
}

fn on_theme_change() {
    let diags = with_app(|a| a.rebuild_resources()).unwrap_or_default();
    refresh_look();
    effects::report_diags(diags);
}

unsafe fn read_wide(ptr: *const u16, max: usize) -> String {
    let mut units = Vec::new();
    for i in 0..max {
        // SAFETY: 呼び出し側が、NUL で終わる文字列を指していることを保証する。 `max` で、読む長さを制限している。
        let u = unsafe { *ptr.add(i) };
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 登録メッセージは、定数でないため、先に判定する。
    if let Some((taskbar, show, quit)) = with_app(|a| (a.msg_taskbar, a.msg_show, a.msg_quit)) {
        if msg == taskbar && taskbar != 0 {
            with_app(|a| a.tray.add());
            return 0;
        }
        if msg == show && show != 0 {
            show_window();
            return 0;
        }
        if msg == quit && quit != 0 {
            effects::dispatch_action(&Action::Quit);
            return 0;
        }
    }
    match msg {
        WM_APP_HOOK_KEY => {
            // 診断ビルド: 受け取ったときの前面のウィンドウと、表示の状態を記録する。
            #[cfg(feature = "hook-trace")]
            crate::hooktrace::trace(format_args!(
                "WM_APP_HOOK_KEY received: visible={:?} foreground=[{}]",
                with_app(|a| a.visible),
                // SAFETY: 引数なし。
                crate::hooktrace::describe_window(unsafe { GetForegroundWindow() } as usize)
            ));
            // フックで受け取った呼び出しキー。 `WM_HOTKEY` と同じに扱う（要件 6.5）。
            let span = trace::start(Kind::HotkeyToReady);
            toggle_window();
            if with_app(|a| a.visible).unwrap_or(false) {
                span.end();
            }
            0
        }
        WM_HOTKEY => {
            let ours = with_app(|a| a.hotkeys.owns(wparam as i32)).unwrap_or(false);
            if ours {
                // ホットキーの受信から、入力できる状態まで（`nfr/3.3`）。
                let span = trace::start(Kind::HotkeyToReady);
                toggle_window();
                if with_app(|a| a.visible).unwrap_or(false) {
                    span.end();
                }
            }
            0
        }
        WM_PAINT => {
            // SAFETY: `BeginPaint` と `EndPaint` を対にする。 構造体は 0 で初期化する。
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc: HDC = BeginPaint(hwnd, &raw mut ps);
                with_app(|a| paint_window(a, hdc));
                EndPaint(hwnd, &raw const ps);
            }
            super::look::report_paint_failures();
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLOREDIT => {
            let colors = with_app(|a| (a.style.input, a.input_brush));
            // 入力欄の半透明（`Matte`）の描かせ方の間は、背景を黒か白にする（文字の不透明度を、2 枚の差から求めるため）。
            let pass = super::edit_paint::matte_pass();
            match colors {
                Some((input, _)) if pass != super::edit_paint::MattePass::Normal => {
                    let (bg, stock) = if pass == super::edit_paint::MattePass::Black {
                        (Rgb(0, 0, 0), BLACK_BRUSH)
                    } else {
                        (Rgb(0xFF, 0xFF, 0xFF), WHITE_BRUSH)
                    };
                    // SAFETY: 既定のブラシは、削除しない。
                    let brush = unsafe { GetStockObject(stock) } as HBRUSH;
                    edit_colors(wparam as HDC, input.fg, bg, brush)
                }
                Some((input, brush)) => edit_colors(wparam as HDC, input.fg, input.bg, brush),
                // SAFETY: 既定の処理。
                None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
            }
        }
        WM_COMMAND => {
            let (id, notif) = ((wparam & 0xFFFF) as isize, ((wparam >> 16) & 0xFFFF) as u32);
            if id == ID_EDIT && notif == EN_CHANGE && !change_suppressed() {
                effects::on_user_edit();
                let text = edit_text();
                let decision = with_app(|a| a.ime.on_text_changed(&text));
                if decision == Some(UpdateDecision::Update) {
                    INPUT_SPAN.with(|s| *s.borrow_mut() = Some(trace::start(Kind::InputToUpdate)));
                    effects::research();
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            on_mouse_move(hwnd, lparam);
            0
        }
        WM_MOUSELEAVE => {
            on_mouse_leave();
            0
        }
        WM_LBUTTONDOWN => {
            on_mouse(hwnd, lparam, false);
            0
        }
        WM_LBUTTONDBLCLK => {
            on_mouse(hwnd, lparam, true);
            0
        }
        WM_MOUSEWHEEL => {
            on_wheel(wparam);
            0
        }
        WM_LBUTTONUP => {
            // ドラッグを終える。 捕捉の解除は、`WM_CAPTURECHANGED` でも、ドラッグをやめる。
            if with_app(super::scrollbar::end_drag).unwrap_or(false) {
                // SAFETY: このスレッドが捕捉したマウスを解放する。
                unsafe { ReleaseCapture() };
                effects::redraw();
            }
            0
        }
        WM_CAPTURECHANGED => {
            if with_app(super::scrollbar::end_drag).unwrap_or(false) {
                effects::redraw();
            }
            0
        }
        WM_VSCROLL => {
            super::scrollbar::on_vscroll(wparam, lparam);
            0
        }
        WM_ACTIVATE => {
            let inactive = (wparam & 0xFFFF) == 0;
            if inactive {
                let close = with_app(|a| a.visible && a.settings.ui.close_on_blur && !a.modal)
                    .unwrap_or(false);
                if close {
                    hide_window();
                }
            }
            0
        }
        WM_TIMER => {
            on_timer(hwnd, wparam);
            0
        }
        WM_NCHITTEST => {
            // 枠、余白、部品の間は、タイトルバーとして扱い、ドラッグで移動できるようにする（要件 10.2、10.3）。
            // SAFETY: 受け取った引数を、そのまま既定の処理へ渡す。
            let hit = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            if hit != HTCLIENT as LRESULT {
                return hit;
            }
            // `lparam` の下位と上位の 16 ビットは、符号つきのスクリーン座標（複数のモニターで、負になる）。
            let mut pt = POINT {
                x: i32::from((lparam & 0xFFFF) as u16 as i16),
                y: i32::from(((lparam >> 16) & 0xFFFF) as u16 as i16),
            };
            // SAFETY: このスレッドのウィンドウと、ローカルの点。
            unsafe { ScreenToClient(hwnd, &raw mut pt) };
            // 状態を借りられないとき（再入）は、従来の動作（移動しない）にする。
            let grab = with_app(|a| a.layout.is_drag_area(pt.x, pt.y)).unwrap_or(false);
            if grab { HTCAPTION as LRESULT } else { hit }
        }
        // 移動の領域のダブルクリックで、最大化などをしない。
        WM_NCLBUTTONDBLCLK if wparam == HTCAPTION as usize => 0,
        WM_ENTERSIZEMOVE => {
            set_moving(true);
            0
        }
        WM_EXITSIZEMOVE => {
            set_moving(false);
            remember_current_position(hwnd);
            0
        }
        WM_DPICHANGED => {
            // OS の推奨の矩形（`lparam`）は使わない。 推奨の矩形は、移動元の DPI の大きさを比率で拡大したもので、
            // `show_window` が、移動先の DPI で決めた大きさを、二重に拡大する（実機: 150% と 125% のモニターで、
            // 幅が 1650 → 1972、1280 → 1059 になった。 全体レビュー U3）。 表示と同じ計算で、配置を求め直す。
            let how = if is_moving() {
                Place::KeepExact
            } else {
                Place::Fresh
            };
            if let Some((p, _, diags)) = plan_placement(hwnd, how) {
                refresh_look();
                // SAFETY: このスレッドのウィンドウ。
                unsafe {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        p.x,
                        p.y,
                        p.width,
                        p.height,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
                // 資源の作成の診断を、捨てない（全体レビュー U21）。
                effects::report_diags(diags);
            }
            0
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            let name = if msg == WM_SETTINGCHANGE && lparam != 0 {
                // SAFETY: `WM_SETTINGCHANGE` の `lparam` は、NUL で終わる文字列、または 0（0 は除いた）。
                unsafe { read_wide(lparam as *const u16, 64) }
            } else {
                String::new()
            };
            if msg == WM_SYSCOLORCHANGE
                || name == "ImmersiveColorSet"
                || wparam == SPI_SETHIGHCONTRAST
            {
                log_color_notification(if msg == WM_SYSCOLORCHANGE {
                    "WM_SYSCOLORCHANGE"
                } else if name == "ImmersiveColorSet" {
                    "WM_SETTINGCHANGE ImmersiveColorSet"
                } else {
                    "WM_SETTINGCHANGE SPI_SETHIGHCONTRAST"
                });
                on_theme_change();
            }
            // システムのイメージ リストが作り直され得るため、アイコンを取得し直す（`ui/3.15`）。
            if msg == WM_SETTINGCHANGE && wparam == SPI_SETNONCLIENTMETRICS {
                effects::refetch_icons();
            }
            0
        }
        WM_DWMCOLORIZATIONCOLORCHANGED => {
            // アクセント カラーの変更の通知。 どの通知で届くかは、実機で未確認のため、受信を記録する（`ui/15.8`）。
            log_color_notification("WM_DWMCOLORIZATIONCOLORCHANGED");
            on_theme_change();
            0
        }
        WM_APP_RESULT => {
            effects::on_result();
            if let Some(span) = INPUT_SPAN.with(|s| s.borrow_mut().take()) {
                span.end();
            }
            0
        }
        WM_APP_LAUNCHED => {
            effects::on_launched();
            0
        }
        WM_APP_RELOAD => {
            // 先に印を下ろす。 再読み込みの間に届いた要求は、この後の 1 回にまとまる。
            with_app(|a| a.reload_pending = false);
            effects::reload();
            0
        }
        WM_APP_DIAG => {
            effects::drain_diags();
            0
        }
        WM_APP_ICON => {
            effects::icons_ready();
            0
        }
        WM_APP_SHELLNOTIFY => {
            if icons_changed(wparam, lparam) {
                effects::refetch_icons();
            }
            0
        }
        WM_APP_TRAY => {
            match (lparam & 0xFFFF) as u32 {
                0x0202 => toggle_window(),
                0x0205 => {
                    let cmd = with_app(|a| a.hwnd).and_then(|_| tray_menu());
                    if let Some(c) = cmd {
                        run_menu(c);
                    }
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            hide_window();
            0
        }
        // ログオフとシャットダウン: セッションが終わる前に、履歴とスナップショットを保存する（全体レビュー U8）。
        // `wparam` が 0 のときは、終了が取り消された。
        WM_ENDSESSION => {
            if wparam != 0 {
                effects::quit();
            }
            0
        }
        WM_DESTROY => {
            // SAFETY: メッセージ ループを終える。
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: 既定の処理。
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn edit_colors(hdc: HDC, fg: Rgb, bg: Rgb, brush: HBRUSH) -> LRESULT {
    // SAFETY: メッセージが渡した DC に、色を設定する。
    unsafe {
        SetTextColor(hdc, fg.colorref());
        SetBkColor(hdc, bg.colorref());
    }
    brush as LRESULT
}

fn tray_menu() -> Option<MenuCommand> {
    // メニューの表示は、入れ子のメッセージ処理を行う。 状態を借りている間に呼ばない。
    // 表示している間は、モーダルとして扱い、ホットキーでウィンドウを隠さない（`ui/design` のモーダルの定義。 WIN-17）。
    let (hwnd, was_modal) = with_app(|a| (a.hwnd, std::mem::replace(&mut a.modal, true)))?;
    let cmd = Tray::show_menu(hwnd);
    with_app(|a| a.modal = was_modal);
    cmd
}

fn run_menu(cmd: MenuCommand) {
    match cmd {
        MenuCommand::Show => show_window(),
        MenuCommand::Reload => effects::dispatch_action(&Action::ReloadConfig),
        MenuCommand::Quit => effects::dispatch_action(&Action::Quit),
        MenuCommand::OpenSettings => {
            let path = with_app(|a| {
                a.services
                    .as_ref()
                    .map(|s| super::services::lock_storage(&s.storage).config_path())
            })
            .flatten();
            if let Some(p) = path {
                effects::open_path(&p);
            }
        }
        MenuCommand::OpenData => {
            let path = with_app(|a| a.services.as_ref().map(|s| data_dir(&s.storage))).flatten();
            if let Some(p) = path {
                effects::open_path(&p);
            }
        }
    }
}

fn data_dir(storage: &Mutex<Storage>) -> std::path::PathBuf {
    super::services::lock_storage(storage)
        .dir_path(furler_core::common::store::Dir::Local)
        .to_path_buf()
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let call_prev = |h: HWND, m: u32, w: WPARAM, l: LPARAM| -> LRESULT {
        let prev = EDIT_PREV.with(std::cell::Cell::get);
        // SAFETY: `prev` は、`SetWindowLongPtrW` が返した、元のウィンドウ プロシージャ。
        unsafe { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(prev), h, m, w, l) }
    };
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let mods = current_mods();
            let outcome = with_app(|a| {
                let composing = a.ime.is_composing();
                // lParam のビット 30: 直前も押されていた（押し続けによる自動の繰り返し）。
                let repeat = (lparam >> 30) & 1 == 1;
                a.key_input
                    .on_key_event(wparam as u32, mods, composing, repeat, &a.settings.keys)
            });
            // 診断ビルド: Space、Backspace、IME が処理するキーだけを記録する（入力した文字は、記録しない）。
            #[cfg(feature = "hook-trace")]
            if matches!(wparam as u32, 0x20 | 0x08 | 0xE5) {
                crate::hooktrace::trace(format_args!(
                    "edit keydown vk={:#x} sys={} ctrl={} outcome={outcome:?}",
                    wparam,
                    msg == WM_SYSKEYDOWN,
                    mods.ctrl
                ));
            }
            match outcome {
                Some(KeyOutcome::Run(action)) => {
                    effects::dispatch_action(&action);
                    return 0;
                }
                Some(KeyOutcome::Ignored) => return 0,
                _ => {}
            }
        }
        WM_CHAR | WM_SYSCHAR => {
            let swallowed =
                with_app(|a| a.key_input.on_char(wparam as u32, msg == WM_SYSCHAR)) == Some(true);
            // 診断ビルド: 空白と制御文字だけを記録する（入力した文字は、記録しない）。
            #[cfg(feature = "hook-trace")]
            if wparam <= 0x20 || wparam == 0x7F {
                crate::hooktrace::trace(format_args!(
                    "edit char code={:#x} sys={} swallowed={swallowed}",
                    wparam,
                    msg == WM_SYSCHAR
                ));
            }
            if swallowed {
                return 0;
            }
        }
        WM_IME_STARTCOMPOSITION => {
            let text = edit_text();
            with_app(|a| a.ime.on_start(&text));
        }
        WM_IME_ENDCOMPOSITION => {
            let r = super::edit_paint::dispatch(hwnd, msg, wparam, lparam, &|m, w, l| {
                call_prev(hwnd, m, w, l)
            });
            let text = edit_text();
            if with_app(|a| a.ime.on_end(&text)) == Some(UpdateDecision::Update) {
                effects::research();
            }
            return r;
        }
        _ => {}
    }
    // 背景の素材を使う間の描画の横取りと、Furler が描くカーソル（`ui/13.7`、`13.15`、`13.18`）。
    super::edit_paint::dispatch(hwnd, msg, wparam, lparam, &|m, w, l| {
        call_prev(hwnd, m, w, l)
    })
}

/// 実行の本体。 メッセージ ループを回し、終了コードを返す。
/// 画面のスレッドの COM（シングル スレッド アパートメント）の初期化。 アイコンのイメージ リスト（`SHGetImageList`）、
/// 変更の通知（`SHChangeNotifyRegister`）、設定ファイルを開く（`ShellExecuteExW`）は、シェルの COM を使うため、
/// 初期化を要する（全体レビュー WIN-04）。 破棄で解放する。 `App` より後に破棄されるよう、`run` の先頭に置く。
struct ComSta(bool);

impl ComSta {
    fn init() -> Self {
        // SAFETY: このスレッドで 1 回だけ初期化し、`Drop` で、成功した場合だけ解放する。
        let ok = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        } >= 0;
        Self(ok)
    }
}

impl Drop for ComSta {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: `CoInitializeEx` に成功した、同じスレッド。
            unsafe { CoUninitialize() };
        }
    }
}

/// 起動のオプションから決まる、画面の起動の指定。
#[derive(Debug, Default)]
pub struct Launch {
    /// 設定ファイルより優先する指定。
    pub overrides: Overrides,
    /// ウィンドウのクラスの名前の接尾辞（`command-line/3.2`）。
    pub suffix: Option<String>,
    /// 通知領域で区別する名前（`command-line/3.4`）。
    pub name: Option<String>,
}

pub fn run(startup: Startup, launch: &Launch) -> i32 {
    // `drop(super::app::take())`（シェルの COM を使う部品の解放）の後に、解放されるよう、最初に置く。
    let _com = ComSta::init();
    let class = wide(&object_name(CLASS_NAME, launch.suffix.as_deref()));
    // SAFETY: ウィンドウの作成。 クラス名は、呼び出しの間、生きている。
    let (hwnd, edit, edit_subclassed) = unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("Furler").as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            640,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return 1;
        }
        let edit_class = wide("EDIT");
        let edit = CreateWindowExW(
            0,
            edit_class.as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            0,
            0,
            10,
            10,
            hwnd,
            ID_EDIT as _,
            hinstance,
            std::ptr::null(),
        );
        if edit.is_null() {
            return 1;
        }
        SendMessageW(edit, EM_LIMITTEXT, EDIT_LIMIT, 0);
        let prev = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as usize as isize);
        EDIT_PREV.with(|p| p.set(prev));
        (hwnd, edit, prev != 0)
    };
    let storage = startup
        .storage
        .clone()
        .unwrap_or_else(|| Arc::new(Mutex::new(Storage::unavailable())));
    let log = startup.log.clone().unwrap_or_else(|| {
        Arc::new(furler_core::common::log::LogWriter::new(Arc::clone(
            &storage,
        )))
    });
    let mut bag = DiagBag::new();
    let env = ReadEnv {
        lookup: &crate::env_lookup::get_env,
        fs: &crate::actions::WinFs,
        root: &crate::root_probe::WinRootProbe,
    };
    let mut settings = settings_from_load(&startup.config, &env, &mut bag);
    apply_overrides(&mut settings, launch.overrides);
    let history = Arc::new(HistoryStore::new(
        settings.history.enabled,
        Box::new(SystemClock),
    ));
    {
        let st = super::services::lock_storage(&storage);
        history::restore_if_needed(&history, &st, &mut bag);
    }
    // SAFETY: 引数は文字列と、ウィンドウ。
    let (dpi, msg_taskbar, msg_show, msg_quit) = unsafe {
        (
            GetDpiForWindow(hwnd).max(96),
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            RegisterWindowMessageW(wide(super::instance::SHOW_MESSAGE).as_ptr()),
            RegisterWindowMessageW(wide(super::instance::QUIT_MESSAGE).as_ptr()),
        )
    };
    let services = Services::start(
        &settings,
        Arc::clone(&history),
        Arc::clone(&storage),
        Arc::clone(&log),
        hwnd,
        &mut bag,
    );
    let controller = Controller::new(
        ModeState::new(&settings.search.modes),
        settings.indexes.indexes.len(),
        settings.indexes.default,
    );
    let applied = AppliedState::from_config(&settings.indexes, &settings.hotkeys);
    let mut app = App {
        hwnd,
        edit,
        list: ListModel::new(usize::from(settings.ui.rows)),
        ime: ImeState::new(settings.ui.ime_live),
        key_input: crate::key_input::KeyInput::default(),
        notice: NoticeCenter::new(),
        selection: furler_core::actions::target::Selection::new(),
        rows: Vec::new(),
        rows_start: 0,
        pointer: None,
        pointer_tracked: false,
        current_rs: None,
        seq: 0,
        hits: HitSource::new(),
        error: None,
        launch_msg: None,
        launch_pending: false,
        starting: false,
        call_key_hint: false,
        hint_dismissed: false,
        show_gen: 0,
        reload_pending: false,
        query_before_args: None,
        launches: Arc::new(Mutex::new(Vec::new())),
        visible: false,
        args_target: None,
        args_method: None,
        method_choice: None,
        icons: if settings.ui.icons {
            Icons::start(hwnd)
        } else {
            None
        },
        shell_notify: if settings.ui.icons {
            ShellNotify::register(hwnd)
        } else {
            None
        },
        tray: Tray::new(hwnd, tray_tip(launch.name.as_deref())),
        hotkeys: HotkeyService::new(WinHotkeyApi::new(hwnd)),
        hook: HookService::new(WinHookApi::new(hwnd)),
        positions: PositionTable::default(),
        positions_loaded: false,
        rows_shown: settings.ui.rows,
        monitor_warned: false,
        scroll_bar: None,
        scroll_synced: None,
        scroll_tracking: false,
        scroll_failed: false,
        scroll_drag: None,
        scroll_hot: false,
        flash_left: 0,
        modal: false,
        layout: Layout::default(),
        services: Some(services),
        msg_taskbar,
        msg_show,
        msg_quit,
        overrides: launch.overrides,
        activity: furler_core::ui::status::Activity::Idle,
        settings,
        applied,
        palette: furler_core::ui::theme::dark_palette(),
        look: super::look::LookState {
            edit_subclass_ok: edit_subclassed,
            ..super::look::LookState::default()
        },
        style: furler_core::ui::theme::resolve_style(
            furler_core::ui::style::UiStyle::Classic,
            furler_core::ui::theme::ThemeSetting::Dark,
            true,
            false,
            &super::gdi::sys_colors(),
            &furler_core::ui::theme::UserStyle::default(),
        ),
        input_brush: std::ptr::null_mut(),
        retired_brush: std::ptr::null_mut(),
        fonts: None,
        dpi,
        metrics: furler_core::ui::layout::Metrics::default(),
        controller,
    };
    if app.icons.is_some() && app.shell_notify.is_none() {
        // 通知なしで動く。 画面には出さず、ログにだけ残す（設計の「通知による取得し直し」）。
        if let Some(s) = &app.services {
            s.log.append_all(
                std::time::SystemTime::now(),
                &[Diag::new(UiDiag::ShellNotifyFailed, Detail::None)],
            );
        }
    }
    let mut diags = app.rebuild_resources();
    diags.extend(app.height_diags());
    app.tray.add();
    let results = app.hotkeys.apply(&app.settings.hotkeys.clone());
    for r in &results {
        if let HotkeyStatus::Failed(code) = r.status {
            bag.push(hotkey_register_failed(&r.chord, code));
        }
    }
    crate::hook::set_win_tap(app.settings.win_tap_mode, app.settings.win_tap_window_ms);
    let hook_result = app.hook.apply(&app.settings.hook_hotkeys.clone());
    if let HookResult::Failed(code) = hook_result {
        bag.push(hotkey_hook_failed(code));
    }
    app.call_key_hint = crate::hook::no_call_key(&results, hook_result);
    app.applied = AppliedState::from_config(&app.settings.indexes, &app.hotkeys.registered());
    if !edit_subclassed {
        // 入力欄の処理を差し替えられない（キー割り当てと、背景の素材の描画の横取りが効かない）。 背景の素材を使わずに
        // 描く（設計の異常系）。
        diags.push(Diag::new(
            UiDiag::ResourceFailed,
            Detail::Name(furler_core::common::diag::SafeText::from_config(
                "SetWindowLongPtrW",
            )),
        ));
    }
    // 画面に出す診断: 資源の診断、起動の診断（ログに記録済み）、読み取りの診断の順。 ログに追記するのは、記録済みの起動の診断を
    // 除いた、資源と読み取りの診断だけにする（添字で飛ばすと、位置がずれて、欠落と二重記録が起きる。 全体レビュー WIN-05）。
    let read_diags = bag.take();
    let mut shown = diags.clone();
    shown.extend(startup.diags.iter().cloned());
    shown.extend(read_diags.iter().cloned());
    diags.extend(read_diags);
    let log_writer = Arc::clone(&log);
    install(app);
    // 位置の保存が有効なら、保存した位置を読み込む（要件 10.6）。 無効の間は、読まない。
    ensure_positions_loaded();
    // プロセスの開始から、検索できる状態まで（`nfr/3.4`。 保存したスナップショットの復元の後）。
    trace::start_at_origin(Kind::StartToSearchable).end();
    // 画面には、識別子ごとの最初の 1 件だけを出す（ログには、全件を残す。 全体レビュー UIR-04）。
    for d in first_per_id(shown) {
        with_app(|a| a.notice.push(d));
    }
    log_writer.append_all(std::time::SystemTime::now(), &diags);
    refresh_look();
    // SAFETY: 保守のタイマー（60 秒ごと）。 スナップショットの保存期限と、背景の診断の取り込みに使う。
    unsafe { SetTimer(hwnd, TIMER_MAINT, MAINT_INTERVAL_MS, None) };
    if no_call_key(&results, hook_result) {
        show_window();
    }
    // SAFETY: メッセージ ループ。 バッファ描画（背景の素材の描画。 `ui/13.8`）は、ループの前に初期化し、後に解放する。
    // 初期化の失敗は、`BeginBufferedPaint` の失敗として、描画の側が扱う（従来の描き方で描く）。
    unsafe {
        let _ = crate::sysdll::BufferedPaintInit();
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut m, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const m);
            DispatchMessageW(&raw const m);
        }
        let _ = crate::sysdll::BufferedPaintUnInit();
    }
    // `App`（スレッドを止めて `join` する部品を持つ）は、プロセスの終了より前に破棄する。 `thread_local` に残したまま
    // `process::exit` に進むと、OS がほかのスレッドを終了させた後で破棄され、フックのスレッドの `join` が panic する。
    drop(super::app::take());
    0
}

use furler_core::history;
