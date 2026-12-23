//! 候補の一覧のスクロールバー（`list-scrollbar`）。 `classic` は OS の標準のバー、`modern` は自前の描画。
//! 計算は `furler_core::ui::scrollbar`。 画面のスレッドだけが使う。

use super::app::{App, with_app};
use super::effects;
use furler_core::common::diag::{Detail, Diag};
use furler_core::ui::layout::Rect;
use furler_core::ui::listmodel::ListModel;
use furler_core::ui::scrollbar::{
    BarPart, MODERN_THUMB_WIDTH, MODERN_THUMB_WIDTH_ACTIVE, Scroll, hit, min_thumb_len, page_top,
    thumb, top_from_thumb_offset,
};
use furler_core::ui::scrollbar::{bar_needed, bar_width, split_list};
use furler_core::ui::settings::UiDiag;
use furler_core::ui::style::UiStyle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_3DFACE, FillRect, GetDC, GetSysColorBrush, InvalidateRect, ReleaseDC,
};
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::SM_CXVSCROLL;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DestroyWindow, GWLP_WNDPROC, GetClientRect, GetScrollInfo,
    LWA_ALPHA, MoveWindow, SB_BOTTOM, SB_CTL, SB_ENDSCROLL, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN,
    SB_PAGEUP, SB_THUMBPOSITION, SB_THUMBTRACK, SB_TOP, SBS_VERT, SCROLLINFO, SIF_PAGE, SIF_POS,
    SIF_RANGE, SIF_TRACKPOS, SW_HIDE, SW_SHOWNA, SetLayeredWindowAttributes, SetWindowLongPtrW,
    ShowWindow, WM_PAINT, WNDPROC, WS_CHILD, WS_EX_LAYERED,
};

thread_local! {
    /// `classic` のバーの、元のウィンドウ プロシージャ。 クラスが同じため、作り直しても同じ値である。
    static BAR_PREV: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// 一覧の矩形を、行の領域とバーの矩形に分けた結果。 バーを出さない間は、`rows` が一覧の矩形と同じで、`bar` の幅が 0。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListAreas {
    pub rows: Rect,
    pub bar: Rect,
}

impl ListAreas {
    /// バーを出しているか。
    #[must_use]
    pub fn bar_shown(&self) -> bool {
        self.bar.width() > 0
    }
}

/// 表示中の一覧のモデル。 External Launcher の間は、方法の一覧（`ui/3.16`）。
#[must_use]
pub fn active_list(app: &App) -> &ListModel {
    app.method_choice
        .as_ref()
        .map_or(&app.list, |choice| &choice.list)
}

/// バーの幅（画素）。 `modern` は 96 DPI で 8 画素の DPI 倍。 `classic` は、OS の標準の幅（DPI に合わせた値）。
#[must_use]
pub fn width_px(app: &App) -> i32 {
    let modern = app.settings.ui.style == UiStyle::Modern;
    let system = if modern {
        0
    } else {
        // SAFETY: 引数は、定数の指標と、このウィンドウの DPI。 失敗したときは 0 を返し、バーを出さない。
        unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, app.dpi) }
    };
    bar_width(modern, system, app.dpi)
}

/// 一覧の行の領域とバーの矩形。 設定が偽、または件数が表示の行数以下の間は、バーを出さない（`list-scrollbar/1.2`、`2.2`）。
#[must_use]
pub fn list_areas(app: &App) -> ListAreas {
    let needed =
        app.settings.ui.scrollbar && bar_needed(active_list(app).len(), active_list(app).rows());
    let (rows, bar) = split_list(app.layout.list, width_px(app), needed);
    ListAreas { rows, bar }
}

/// `classic` の子ウィンドウの識別子（入力欄は `ID_EDIT` = 101）。
const ID_SCROLL: isize = 102;

/// 子ウィンドウに反映済みの内容。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Synced {
    rect: (i32, i32, i32, i32),
    count: usize,
    rows: usize,
    top: usize,
}

/// 表示中の一覧のモデル（変更用）。
fn active_list_mut(app: &mut App) -> &mut ListModel {
    match app.method_choice.as_mut() {
        Some(choice) => &mut choice.list,
        None => &mut app.list,
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `classic` の子ウィンドウを、表示中の一覧のモデルと、バーの矩形に合わせる（作成、移動、範囲と位置、表示と非表示、破棄）。
/// `modern` のとき、設定が偽のとき、スタイルが替わったときは、子ウィンドウを破棄する（`list-scrollbar/1.4`、`4.8`）。
/// ウィンドウの API は、`App` を借りた外で呼ぶ（メッセージの処理が、`App` を借りるため）。
pub fn sync() {
    let plan = with_app(|a| {
        let classic = a.settings.ui.scrollbar && a.settings.ui.style != UiStyle::Modern;
        let areas = list_areas(a);
        let list = active_list(a);
        let want = (classic && areas.bar_shown()).then(|| Synced {
            rect: (
                areas.bar.left,
                areas.bar.top,
                areas.bar.width(),
                areas.bar.height(),
            ),
            count: list.len(),
            rows: list.rows(),
            top: list.top(),
        });
        (
            a.hwnd,
            a.scroll_bar,
            classic,
            want,
            a.scroll_synced,
            a.scroll_tracking,
            a.scroll_failed,
        )
    });
    let Some((parent, bar, classic, want, synced, tracking, failed)) = plan else {
        return;
    };
    if !classic {
        if let Some(bar) = bar {
            // SAFETY: このスレッドが作った子ウィンドウ。
            unsafe { DestroyWindow(bar) };
            with_app(|a| {
                a.scroll_bar = None;
                a.scroll_synced = None;
                a.scroll_tracking = false;
            });
        }
        return;
    }
    let Some(want) = want else {
        // 件数が表示の行数以下の間は隠す（`list-scrollbar/2.2`）。
        if let (Some(bar), Some(_)) = (bar, synced) {
            // SAFETY: このスレッドが作った子ウィンドウ。
            unsafe { ShowWindow(bar, SW_HIDE) };
            with_app(|a| a.scroll_synced = None);
        }
        return;
    };
    let bar = match bar {
        Some(bar) => bar,
        None if failed => return,
        None => match create_bar(parent) {
            Some(bar) => {
                with_app(|a| a.scroll_bar = Some(bar));
                bar
            }
            None => {
                // 作れなかったときは、バーを出さずに続ける。 診断が再描画を求めても、作り直さない。
                with_app(|a| a.scroll_failed = true);
                effects::report_diags(vec![Diag::new(UiDiag::ResourceFailed, Detail::None)]);
                return;
            }
        },
    };
    if synced == Some(want) {
        return;
    }
    let (x, y, w, h) = want.rect;
    let info = SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
        nMin: 0,
        nMax: i32::try_from(want.count.saturating_sub(1)).unwrap_or(i32::MAX),
        nPage: u32::try_from(want.rows).unwrap_or(u32::MAX),
        nPos: i32::try_from(want.top).unwrap_or(i32::MAX),
        nTrackPos: 0,
    };
    // SAFETY: このスレッドが作った子ウィンドウと、この関数のローカルの構造体。 つまみのドラッグの間は、位置を送り直さない。
    unsafe {
        MoveWindow(bar, x, y, w, h, 1);
        if !tracking {
            SetScrollInfo(bar, SB_CTL, &raw const info, 1);
        }
        ShowWindow(bar, SW_SHOWNA);
    }
    with_app(|a| a.scroll_synced = Some(want));
}

/// 縦の標準のスクロールバーを、子ウィンドウとして作る。 失敗したとき `None`。
/// レイヤードの子ウィンドウにして、アルファ 255 で合成させる。 OS の部品が描く画素にはアルファがなく、背景の素材の上で
/// 透けるためである。 子ウィンドウのレイヤードは、Windows 8 以降で、マニフェストの対応 OS の宣言が要る。
fn create_bar(parent: HWND) -> Option<HWND> {
    let class = wide("SCROLLBAR");
    // SAFETY: 親は、このスレッドのウィンドウ。 クラス名は、NUL で終わる UTF-16（OS が登録した標準のクラス）。
    let bar = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | SBS_VERT as u32,
            0,
            0,
            1,
            1,
            parent,
            ID_SCROLL as _,
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if bar.is_null() {
        return None;
    }
    // SAFETY: 上で作った子ウィンドウ。 属性を指定できないレイヤード ウィンドウは表示されないため、破棄する。
    // `bar_proc` は、置き換えの前の値を `BAR_PREV` に入れてから、呼ばれる（同じスレッドで、間にメッセージを処理しない）。
    unsafe {
        if SetLayeredWindowAttributes(bar, 0, u8::MAX, LWA_ALPHA) == 0 {
            DestroyWindow(bar);
            return None;
        }
        let prev = SetWindowLongPtrW(bar, GWLP_WNDPROC, bar_proc as *const () as usize as isize);
        BAR_PREV.with(|p| p.set(prev));
    }
    Some(bar)
}

/// `classic` のバーの描画の前に、全体を背景の色で塗る。 OS のバーは、矢印ボタンをバーの幅より狭く描くことがあり、描かれない
/// 画素に、背後の画面が写るためである（144 DPI の実機で確認。 狭く描く原因は未確認）。
unsafe extern "system" fn bar_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_PAINT {
        // SAFETY: このスレッドのウィンドウと、ローカルの矩形。 DC は、使ったら解放する。 ブラシは、OS が持つ。
        unsafe {
            // 塗った後に、元の描画が全体を描き直すように、全体を無効にする。
            InvalidateRect(hwnd, std::ptr::null(), 0);
            let dc = GetDC(hwnd);
            if !dc.is_null() {
                let mut client = RECT::default();
                GetClientRect(hwnd, &raw mut client);
                FillRect(dc, &raw const client, GetSysColorBrush(COLOR_3DFACE));
                ReleaseDC(hwnd, dc);
            }
        }
    }
    let prev = BAR_PREV.with(std::cell::Cell::get);
    // SAFETY: `prev` は、`SetWindowLongPtrW` が返した、元のウィンドウ プロシージャ。
    unsafe {
        CallWindowProcW(
            std::mem::transmute::<isize, WNDPROC>(prev),
            hwnd,
            msg,
            wparam,
            lparam,
        )
    }
}

/// つまみのドラッグの追跡位置（32 ビット。 `WM_VSCROLL` の `wParam` の上位 16 ビットは、32,767 を超えると切れる）。
fn tracked_position(bar: HWND) -> Option<usize> {
    let mut info = SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        fMask: SIF_TRACKPOS,
        nMin: 0,
        nMax: 0,
        nPage: 0,
        nPos: 0,
        nTrackPos: 0,
    };
    // SAFETY: このスレッドが作った子ウィンドウと、この関数のローカルの構造体。
    let ok = unsafe { GetScrollInfo(bar, SB_CTL, &raw mut info) };
    (ok != 0).then(|| usize::try_from(info.nTrackPos).unwrap_or(0))
}

/// `WM_VSCROLL`（`classic` のバーの操作）。 矢印は 1 行、空き部分は表示の行数ぶん、つまみは追跡位置へ、
/// 一覧のモデルの直接指定で動かす（現在の候補は変えない。 `list-scrollbar/3.1`、`3.2`、`3.4`、`4.2`）。
/// 操作の終わりで、フォーカスを入力欄へ戻す（`3.5`）。
pub fn on_vscroll(wparam: WPARAM, lparam: LPARAM) {
    let bar = lparam as HWND;
    let code = (wparam & 0xFFFF) as i32;
    let Some((ours, edit)) = with_app(|a| (a.scroll_bar == Some(bar), a.edit)) else {
        return;
    };
    if !ours {
        return;
    }
    if code == SB_ENDSCROLL {
        with_app(|a| {
            a.scroll_tracking = false;
            // 追跡の間は、位置を送らなかった。 終わりに、一覧の位置へ合わせ直す。
            a.scroll_synced = None;
        });
        // SAFETY: このスレッドの入力欄。
        unsafe { SetFocus(edit) };
        effects::redraw();
        return;
    }
    let tracked = (code == SB_THUMBTRACK || code == SB_THUMBPOSITION)
        .then(|| tracked_position(bar))
        .flatten();
    let moved = with_app(|a| {
        let list = active_list_mut(a);
        let s = Scroll {
            count: list.len(),
            rows: list.rows(),
            top: list.top(),
        };
        let target = match code {
            SB_LINEUP => s.top.saturating_sub(1),
            SB_LINEDOWN => s.top.saturating_add(1),
            SB_PAGEUP => page_top(s, false),
            SB_PAGEDOWN => page_top(s, true),
            SB_THUMBTRACK | SB_THUMBPOSITION => tracked.unwrap_or(s.top),
            SB_TOP => 0,
            SB_BOTTOM => usize::MAX,
            _ => return false,
        };
        list.scroll_to(target);
        a.scroll_tracking = code == SB_THUMBTRACK;
        a.refresh_rows();
        true
    })
    .unwrap_or(false);
    if moved {
        effects::redraw();
    }
}

/// `modern`（自前の描画）のバーを出しているか。
#[must_use]
pub fn modern_active(app: &App) -> bool {
    app.settings.ui.scrollbar
        && app.settings.ui.style == UiStyle::Modern
        && list_areas(app).bar_shown()
}

fn scroll_of(list: &ListModel) -> Scroll {
    Scroll {
        count: list.len(),
        rows: list.rows(),
        top: list.top(),
    }
}

/// `modern` のつまみの矩形（画面に描く位置）。 バーを出していないとき `None`。
/// 幅は、静止時 4 画素、ホバーとドラッグの間は 6 画素（96 DPI。 バーの幅の中央）。
#[must_use]
pub fn thumb_rect(app: &App) -> Option<Rect> {
    if !modern_active(app) {
        return None;
    }
    let bar = list_areas(app).bar;
    let t = thumb(
        bar.height(),
        scroll_of(active_list(app)),
        min_thumb_len(app.dpi),
    );
    let design = if app.scroll_hot {
        MODERN_THUMB_WIDTH_ACTIVE
    } else {
        MODERN_THUMB_WIDTH
    };
    let width = furler_core::ui::layout::scale(design, app.dpi).clamp(1, bar.width());
    let left = bar.left + (bar.width() - width) / 2;
    Some(Rect {
        left,
        top: bar.top + t.offset,
        right: left + width,
        bottom: bar.top + t.offset + t.len,
    })
}

/// `WM_LBUTTONDOWN` のとき、`modern` のバーの上なら処理する。 つまみの上は、ドラッグを始める（呼び出し側が、マウスを捕捉する）。
/// つまみの上下の空き部分は、表示の行数ぶん動かす（1 回だけ）。 現在の候補は変えない。
/// 戻り値は、バーの上のクリックだったか（行のクリックにしない。 `list-scrollbar/3.6`）と、ドラッグを始めたか。
pub fn on_button_down(app: &mut App, x: i32, y: i32) -> (bool, bool) {
    if !modern_active(app) {
        return (false, false);
    }
    let bar = list_areas(app).bar;
    if x < bar.left || x >= bar.right || y < bar.top || y >= bar.bottom {
        return (false, false);
    }
    let (dpi, track) = (app.dpi, bar.height());
    let s = scroll_of(active_list(app));
    match hit(track, s, min_thumb_len(dpi), y - bar.top) {
        Some(BarPart::Thumb) => {
            let t = thumb(track, s, min_thumb_len(dpi));
            app.scroll_drag = Some(y - bar.top - t.offset);
            app.scroll_hot = true;
            (true, true)
        }
        Some(part) => {
            let target = page_top(s, part == BarPart::After);
            active_list_mut(app).scroll_to(target);
            app.refresh_rows();
            (true, false)
        }
        None => (true, false),
    }
}

/// ドラッグの間の `WM_MOUSEMOVE`。 つまみの位置から先頭の行を求めて動かす。 ポインタがバーの外へ出ても、追従する。
/// バーを出さなくなったとき（結果が替わって、件数が行数以下になった）は、ドラッグをやめる。 動かしたとき真。
pub fn drag_to(app: &mut App, y: i32) -> bool {
    let Some(grab) = app.scroll_drag else {
        return false;
    };
    if !modern_active(app) {
        app.scroll_drag = None;
        app.scroll_hot = false;
        return true;
    }
    let bar = list_areas(app).bar;
    let (dpi, track) = (app.dpi, bar.height());
    let s = scroll_of(active_list(app));
    let target = top_from_thumb_offset(track, s, min_thumb_len(dpi), y - bar.top - grab);
    if target == s.top {
        return false;
    }
    active_list_mut(app).scroll_to(target);
    app.refresh_rows();
    true
}

/// ドラッグを終える（ボタンを離した、捕捉を失った、ウィンドウを隠した）。 ドラッグ中だったとき真。
/// 一覧の位置は、そのまま保つ。
pub fn end_drag(app: &mut App) -> bool {
    let was = app.scroll_drag.take().is_some();
    if was {
        app.scroll_hot = false;
    }
    was
}
