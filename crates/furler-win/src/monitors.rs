//! モニターの列挙、マウス カーソルのあるモニター、DPI 対応の指定（`window-placement`）。
//!
//! 作業領域と DPI は、`ui::placement` の `query_monitor_info`、`effective_dpi`（`monitor_data` と同じ関数）で得る。
//! 画面のスレッド以外からも呼べる（`furler-inspect --monitors`）。

use crate::ui::placement::{effective_dpi, query_monitor_info, text_of};
use furler_core::ui::layout::Rect;
use furler_core::ui::monitors::{MonitorInfo, display_number};
use windows_sys::Win32::Foundation::{LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, HDC, HMONITOR, MONITOR_DEFAULTTONULL, MonitorFromPoint,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, MONITORINFOF_PRIMARY};

/// 列挙した 1 台のモニター。
#[derive(Clone, Debug)]
pub struct MonitorEntry {
    /// モニターのハンドル（同じ構成の間だけ有効）。
    pub handle: HMONITOR,
    /// 表示する情報。
    pub info: MonitorInfo,
}

fn rect_of(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// `EnumDisplayMonitors` の呼び出し先。 `data` は、`Vec<HMONITOR>` へのポインタ。
unsafe extern "system" fn collect_handle(
    monitor: HMONITOR,
    _dc: HDC,
    _clip: *mut RECT,
    data: LPARAM,
) -> i32 {
    // SAFETY: `data` は、`enumerate` が渡した `Vec<HMONITOR>` の可変参照で、列挙の間だけ有効。 呼び出しは同じスレッド。
    let handles = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
    handles.push(monitor);
    1
}

/// 接続しているモニターを、列挙の順に返す。 `GetMonitorInfoW` が失敗したモニターは含めない。
/// 列挙に失敗した、または 0 件のとき `None`。
#[must_use]
pub fn enumerate() -> Option<Vec<MonitorEntry>> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: 呼び出し先は、`collect_handle`。 `handles` は、この呼び出しの間だけ、LPARAM 経由で渡す。
    let ok = unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect_handle),
            (&raw mut handles) as LPARAM,
        )
    };
    if ok == 0 {
        return None;
    }
    let entries: Vec<MonitorEntry> = handles
        .into_iter()
        .filter_map(|handle| {
            let mi = query_monitor_info(handle)?;
            let device = text_of(&mi.szDevice);
            Some(MonitorEntry {
                handle,
                info: MonitorInfo {
                    number: display_number(&device),
                    device,
                    primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                    bounds: rect_of(mi.monitorInfo.rcMonitor),
                    work: rect_of(mi.monitorInfo.rcWork),
                    dpi: effective_dpi(handle),
                },
            })
        })
        .collect();
    (!entries.is_empty()).then_some(entries)
}

/// マウス カーソルのあるモニター。 カーソルの位置を得られないとき、またはどのモニターにもないとき `None`。
#[must_use]
pub fn monitor_at_cursor() -> Option<HMONITOR> {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `pt` は、この関数のローカル。 失敗したときは 0 を返し、`pt` は使わない。
    let monitor = unsafe {
        if GetCursorPos(&raw mut pt) == 0 {
            return None;
        }
        MonitorFromPoint(pt, MONITOR_DEFAULTTONULL)
    };
    (!monitor.is_null()).then_some(monitor)
}

/// プロセスを、モニターごとの DPI に対応させる。 `furler-inspect --monitors` が、画素の値と DPI を、
/// 仮想化されずに得るために、起動の直後に呼ぶ。 すでに指定されている（マニフェストなど）ときは、何も変えない。
pub fn enable_per_monitor_dpi_awareness() {
    // SAFETY: 引数は、定数の指定。 失敗（すでに指定済み）は、戻り値を見ずに、そのまま続ける。
    let _already_set =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}
