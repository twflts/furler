//! ウィンドウの配置の補助（`ui/10`）。 モニターの情報、タイトルバーを含む外側の大きさ、タイトルバーの切り替え、
//! 保存した位置の読み込みと保存。 画面のスレッドだけが使う。

use super::app::with_app;
use super::effects;
use super::services::lock_storage;
use crate::monitors;
use furler_core::common::diag::{Detail, Diag, DiagBag};
use furler_core::ui::geometry::{self, MonitorChoice};
use furler_core::ui::layout::Rect;
use furler_core::ui::settings::UiDiag;
use furler_core::ui::winpos::{self, MonitorId};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
    SetWindowPos, WS_CAPTION, WS_SYSMENU,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

thread_local! {
    /// ユーザーがウィンドウを移動している間（`WM_ENTERSIZEMOVE` から `WM_EXITSIZEMOVE`）。
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 移動中か。
#[must_use]
pub fn is_moving() -> bool {
    MOVING.with(std::cell::Cell::get)
}

/// 移動中の状態を替える。
pub fn set_moving(on: bool) {
    MOVING.with(|m| m.set(on));
}

/// モニターの作業領域、DPI、識別子。
#[derive(Clone, Debug)]
pub struct MonitorData {
    /// 作業領域。
    pub work: Rect,
    /// 実効の DPI（96 以上）。
    pub dpi: u32,
    /// 表示デバイスの識別子。 求めなかったとき、または得られないときは `None`。
    pub id: Option<MonitorId>,
}

fn utf16_text(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(units.get(..end).unwrap_or(&[]))
}

/// モニターの情報（`GetMonitorInfoW`）。 取得に失敗したとき `None`。 `crate::monitors::enumerate` と共有し、
/// 作業領域の値の食い違いを避ける。
pub(crate) fn query_monitor_info(monitor: HMONITOR) -> Option<MONITORINFOEXW> {
    // SAFETY: 構造体は 0 で初期化し、大きさを設定する。 `MONITORINFOEXW` は、`MONITORINFO` で始まる。
    // `szDevice` は、NUL で終わる UTF-16。
    unsafe {
        let mut mi: MONITORINFOEXW = std::mem::zeroed();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        (GetMonitorInfoW(monitor, (&raw mut mi).cast::<MONITORINFO>()) != 0).then_some(mi)
    }
}

/// モニターの実効の DPI（96 以上）。 取得できないときは 96。
pub(crate) fn effective_dpi(monitor: HMONITOR) -> u32 {
    let (mut dx, mut dy) = (96u32, 96u32);
    // SAFETY: 出力の 2 つの変数は、この関数のローカル。 失敗したときは、初期値の 96 のまま。
    unsafe {
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dx, &raw mut dy);
    }
    dx.max(96)
}

/// UTF-16 の、NUL で終わる配列を、文字列にする。
pub(crate) fn text_of(units: &[u16]) -> String {
    utf16_text(units)
}

/// モニターの情報を得る。 識別子は、`want_id` のときだけ求める（`EnumDisplayDevicesW` を呼ぶため）。
/// 識別子は、表示デバイスの `DeviceID`（`MONITOR\製品の ID\{...}\番号`）。 空のときは、デバイス名（`\\.\DISPLAY1`）。
#[must_use]
pub fn monitor_data(monitor: HMONITOR, want_id: bool) -> MonitorData {
    let info = query_monitor_info(monitor);
    let got = info.is_some();
    // 失敗したとき（表示の構成の切り替えの直後など）は、作業領域が 0 のままになり、ウィンドウが 1 画素に縮むため、
    // 主画面の大きさにする（全体レビュー WIN-13）。
    // SAFETY: 構造体は 0 で初期化する。 `GetSystemMetrics` は、引数の定数だけを使う。
    let mi = info.unwrap_or_else(|| unsafe {
        let mut mi: MONITORINFOEXW = std::mem::zeroed();
        mi.monitorInfo.rcWork = RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN).max(1),
            bottom: GetSystemMetrics(SM_CYSCREEN).max(1),
        };
        mi
    });
    // 取得できなかったモニターの識別子は、求めない（保存した位置を、別のモニターのものとして上書きしない）。
    let id = (want_id && got)
        .then(|| {
            // SAFETY: 構造体は 0 で初期化し、大きさを設定する。 `szDevice` は、NUL で終わる UTF-16。
            let device_id = unsafe {
                let mut dd: DISPLAY_DEVICEW = std::mem::zeroed();
                dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
                let found = EnumDisplayDevicesW(mi.szDevice.as_ptr(), 0, &raw mut dd, 0) != 0;
                if found {
                    utf16_text(&dd.DeviceID)
                } else {
                    String::new()
                }
            };
            let text = if device_id.is_empty() {
                utf16_text(&mi.szDevice)
            } else {
                device_id
            };
            MonitorId::new(&text)
        })
        .flatten();
    let w = mi.monitorInfo.rcWork;
    MonitorData {
        work: Rect {
            left: w.left,
            top: w.top,
            right: w.right,
            bottom: w.bottom,
        },
        dpi: effective_dpi(monitor),
        id,
    }
}

/// 配置の対象のモニター。 `own_monitor` が偽のときは、アクティブなウィンドウのあるモニター（表示の開始）。
/// 真のときは、Furler 自身のウィンドウのあるモニター（表示中の再読み込み、移動中の DPI の変更。
/// 通知領域のメニューからの操作では、アクティブなウィンドウがタスクバーになり、別のモニターへ動かさないため）。
#[must_use]
pub fn monitor_of(hwnd: HWND, own_monitor: bool, want_id: bool) -> MonitorData {
    monitor_data(monitor_handle_of(hwnd, own_monitor), want_id)
}

/// `monitor_of` が対象にするモニターのハンドル。
fn monitor_handle_of(hwnd: HWND, own_monitor: bool) -> HMONITOR {
    // SAFETY: ウィンドウのハンドルを値で渡す。 前面のウィンドウは、なければ null。
    unsafe {
        let fg = GetForegroundWindow();
        MonitorFromWindow(
            if fg.is_null() || own_monitor {
                hwnd
            } else {
                fg
            },
            MONITOR_DEFAULTTONEAREST,
        )
    }
}

/// 表示の開始（`Place::Fresh`）で、設定の `monitor` が指すモニターを選ぶ（`window-placement/3`）。
/// 戻り値の真偽は、番号に該当するモニターがなく、前面のウィンドウのモニターにしたこと。
/// `active` のときは、モニターを列挙しない（現在の処理と同じ）。 列挙に失敗したときは、`active` として扱い、ログにだけ残す。
#[must_use]
pub fn monitor_for_show(hwnd: HWND, choice: MonitorChoice, want_id: bool) -> (MonitorData, bool) {
    if choice == MonitorChoice::Active {
        return (monitor_of(hwnd, false, want_id), false);
    }
    let Some(entries) = monitors::enumerate() else {
        effects::log_only(Diag::new(UiDiag::MonitorEnumFailed, Detail::None));
        return (monitor_of(hwnd, false, want_id), false);
    };
    let active_handle = monitor_handle_of(hwnd, false);
    // 一覧にないことは、構成の変更の直後にだけ起こる。 そのときは、先頭のモニターを使う。
    let active = entries
        .iter()
        .position(|e| e.handle == active_handle)
        .unwrap_or(0);
    let cursor =
        monitors::monitor_at_cursor().and_then(|h| entries.iter().position(|e| e.handle == h));
    let numbers: Vec<Option<u32>> = entries.iter().map(|e| e.info.number).collect();
    let pick = geometry::choose_monitor(choice, active, cursor, &numbers);
    (
        monitor_data(entries[pick.index].handle, want_id),
        pick.number_missing,
    )
}

/// ウィンドウの上端と下端、左端（スクリーン座標）。 取得に失敗したとき `None`（0 の矩形を、位置として使わない。
/// 全体レビュー WIN-13）。
#[must_use]
pub fn current_bounds(hwnd: HWND) -> Option<Rect> {
    // SAFETY: 構造体は 0 で初期化する。 失敗した場合は、0 を返す。
    let r = unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &raw mut r) == 0 {
            return None;
        }
        r
    };
    Some(Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    })
}

/// ウィンドウの左上（スクリーン座標）。 取得に失敗したとき `None`。
#[must_use]
pub fn current_position(hwnd: HWND) -> Option<(i32, i32)> {
    current_bounds(hwnd).map(|b| (b.left, b.top))
}

/// クライアント領域の大きさから、タイトルバーと枠を含む、ウィンドウ全体の大きさを求める（`ui/10.11`）。
/// タイトルバーがなければ、同じ大きさ。
#[must_use]
pub fn outer_size(hwnd: HWND, client: (i32, i32), dpi: u32) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: client.0,
        bottom: client.1,
    };
    // SAFETY: `r` は、この関数のローカル。 スタイルは、このウィンドウの現在の値。
    let ok = unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        AdjustWindowRectExForDpi(&raw mut r, style, 0, ex_style, dpi)
    };
    if ok == 0 {
        return client;
    }
    (r.right - r.left, r.bottom - r.top)
}

/// 設定に合わせて、タイトルバーの有無を設定する（`ui/10.10`）。 続けて、ダーク モード、角、背景の素材の属性と、
/// フレームの拡張を合わせる（`ui/10.15`、`13`。 タイトルバーの切り替えで拡張が外れ得るため、常に指定し直す）。
/// ウィンドウの API を呼ぶため、`App` を借りている間は呼ばない。
pub fn sync_title_bar() {
    let Some((hwnd, enabled)) = with_app(|a| (a.hwnd, a.settings.ui.window.title_bar)) else {
        return;
    };
    // SAFETY: このスレッドのウィンドウ。 スタイルを書き換えた後、枠を再計算させる。
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let caption = WS_CAPTION | WS_SYSMENU;
        let new = if enabled {
            old | caption
        } else {
            old & !caption
        };
        if new != old {
            SetWindowLongPtrW(hwnd, GWL_STYLE, new as isize);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    super::look::sync_attributes();
}

/// 位置の保存が有効で、まだ読み込んでいなければ、保存した位置を読み込む（`ui/10.6`）。 無効の間は、読まない。
pub fn ensure_positions_loaded() {
    let storage = with_app(|a| {
        if a.settings.ui.window.remember_position && !a.positions_loaded {
            a.positions_loaded = true;
            a.services.as_ref().map(|s| Arc::clone(&s.storage))
        } else {
            None
        }
    })
    .flatten();
    let Some(storage) = storage else { return };
    let mut bag = DiagBag::new();
    let table = winpos::load(&mut lock_storage(&storage), &mut bag);
    with_app(|a| a.positions = table);
    effects::report_diags(bag.take());
}

/// 移動を終えたウィンドウの位置を、そのウィンドウがあるモニターの位置として保存する（`ui/10.5`）。 保存が無効なら、何もしない。
/// 書き込みに失敗したときは、警告を示す。 次の移動の完了で、再び書く。
pub fn remember_current_position(hwnd: HWND) {
    if !with_app(|a| a.settings.ui.window.remember_position).unwrap_or(false) {
        return;
    }
    let Some((left, top)) = current_position(hwnd) else {
        return;
    };
    let monitor = monitor_of(hwnd, true, true);
    let Some(id) = monitor.id else { return };
    let saved = winpos::to_saved(left, top, monitor.work, monitor.dpi);
    let parts = with_app(|a| {
        a.positions.set(id, saved);
        (
            a.services.as_ref().map(|s| Arc::clone(&s.storage)),
            a.positions.clone(),
        )
    });
    let Some((Some(storage), table)) = parts else {
        return;
    };
    let mut bag = DiagBag::new();
    winpos::save(&mut lock_storage(&storage), &table, &mut bag);
    effects::report_diags(bag.take());
}
