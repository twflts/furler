//! PoC-20: ウィンドウの透過（デスクトップが透けて見える表示）の 2 つの方式。
//! 計画は docs/poc/poc20_window_transparency.md。
//!
//! - 方式 A（`glass`）: `DwmExtendFrameIntoClientArea`（すべての辺を -1）で、フレームをクライアント領域の全体に広げ、
//!   素材なし（`DWMSBT_NONE`）のまま、32bpp の画素（アルファを掛けた値）の不透明度で、背景だけを透かす。 文字は不透明。
//! - 方式 B（`layered`）: `WS_EX_LAYERED` と `SetLayeredWindowAttributes`（`LWA_ALPHA`）で、ウィンドウの全体を一様に透かす。
//!   文字も、子ウィンドウ（`EDIT`）も、同じ割合で透ける。
//! - `opaque`: 比べるための、従来どおりの不透明なウィンドウ。
//!
//! ウィンドウの後ろに、縞模様の補助のウィンドウ（`behind`）を置き、壁紙だけでなく、ほかのウィンドウが透けるかも撮る。
//! `--auto` は、組み合わせを順に切り替えて撮り、クリックが、どのウィンドウへ届くかも調べる。 引数なしは、F1〜F5 で切り替える。

use crate::win11look::{capture, environment, median, pump_for, reg_dword, scale, shot_rect, wide};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FW_BOLD,
    FW_NORMAL, FillRect, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, RGBQUAD,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::UI::Controls::{
    BP_PAINTPARAMS, BPBF_TOPDOWNDIB, BPPF_ERASE, BeginBufferedPaint, BufferedPaintInit,
    CloseThemeData, DTT_COMPOSITED, DTT_TEXTCOLOR, DTTOPTS, DrawThemeTextEx, EndBufferedPaint,
    GetBufferedPaintBits, MARGINS, OpenThemeData,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, SetFocus, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4,
    VK_F5, mouse_event,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE, GetClientRect,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, HWND_TOPMOST, IDC_ARROW,
    LWA_ALPHA, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
    SW_HIDE, SW_SHOW, SWP_NOZORDER, SendMessageW, SetCursorPos, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_PAINT, WM_RBUTTONDOWN, WM_SETFONT, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

/// 透過の方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    /// 従来どおりの不透明なウィンドウ。
    Opaque,
    /// 方式 A: フレームの拡張と、画素ごとのアルファ。
    Glass,
    /// 方式 B: レイヤード ウィンドウの一様なアルファ。
    Layered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Theme {
    Light,
    Dark,
}

/// 組み合わせ 1 件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    method: Method,
    /// 不透明度（%）。 A は背景の面、B はウィンドウの全体。
    opacity: u8,
    round: bool,
    mica: bool,
    theme: Theme,
}

impl State {
    fn name(&self) -> String {
        format!(
            "{}_{}_{}_{}_{}",
            match self.method {
                Method::Opaque => "opaque",
                Method::Glass => "a_glass",
                Method::Layered => "b_layered",
            },
            self.opacity,
            if self.round { "round" } else { "default" },
            if self.mica { "mica" } else { "none" },
            if self.theme == Theme::Light {
                "light"
            } else {
                "dark"
            },
        )
    }
}

struct Palette {
    bg: COLORREF,
    input: COLORREF,
    fg: COLORREF,
    dim: COLORREF,
    selected: COLORREF,
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Light => Palette {
            bg: rgb(243, 243, 243),
            input: rgb(255, 255, 255),
            fg: rgb(26, 26, 26),
            dim: rgb(96, 96, 96),
            selected: rgb(204, 228, 247),
        },
        Theme::Dark => Palette {
            bg: rgb(32, 32, 32),
            input: rgb(45, 45, 45),
            fg: rgb(238, 238, 238),
            dim: rgb(170, 170, 170),
            selected: rgb(70, 70, 70),
        },
    }
}

const ROWS: [(&str, &str); 6] = [
    ("notepad.exe", r"C:\Windows\System32"),
    ("calc.exe", r"C:\Windows\System32"),
    ("mspaint.exe", r"C:\Windows\System32"),
    (
        "Note Taking.lnk",
        r"C:\ProgramData\Microsoft\Windows\Start Menu",
    ),
    ("notes.txt", r"C:\Users\Public\Documents"),
    ("readme.md", r"C:\Users\Public\Documents"),
];
const SELECTED_ROW: usize = 1;

/// 寸法（96 DPI の画素）。
const PAD: i32 = 8;
const INPUT_H: i32 = 30;
const ROW_H: i32 = 26;
const STATUS_H: i32 = 24;
const WIDTH: i32 = 560;
/// 後ろの補助のウィンドウが、本体の外へはみ出す幅（96 DPI の画素）。
const BEHIND_EXTRA: i32 = 60;

fn window_size(dpi: u32) -> (i32, i32) {
    let h = PAD + INPUT_H + PAD + ROW_H * ROWS.len() as i32 + PAD + STATUS_H + PAD;
    (scale(WIDTH, dpi), scale(h, dpi))
}

/// クライアント領域の中の配置（画素）。
struct Geometry {
    input: RECT,
    list_top: i32,
    row_h: i32,
    selected_row: RECT,
    status: RECT,
}

fn geometry(rc: &RECT, dpi: u32) -> Geometry {
    let pad = scale(PAD, dpi);
    let input = RECT {
        left: rc.left + pad,
        top: rc.top + pad,
        right: rc.right - pad,
        bottom: rc.top + pad + scale(INPUT_H, dpi),
    };
    let list_top = input.bottom + pad;
    let row_h = scale(ROW_H, dpi);
    let selected_row = RECT {
        left: rc.left + pad,
        top: list_top + row_h * SELECTED_ROW as i32,
        right: rc.right - pad,
        bottom: list_top + row_h * (SELECTED_ROW as i32 + 1),
    };
    let status_top = list_top + row_h * ROWS.len() as i32 + pad;
    let status = RECT {
        left: rc.left + pad,
        top: status_top,
        right: rc.right - pad,
        bottom: status_top + scale(STATUS_H, dpi),
    };
    Geometry {
        input,
        list_top,
        row_h,
        selected_row,
        status,
    }
}

struct App {
    hwnd: HWND,
    edit: HWND,
    behind: HWND,
    state: State,
    dpi: u32,
    font: HFONT,
    edit_brush: HBRUSH,
    /// 方式 A は `EDIT` を使わず（透かした領域の `EDIT` は PoC-16 と PoC-17 で調べた）、入力した文字を自分で描く。
    typed: String,
    /// `DwmSetWindowAttribute` と `DwmExtendFrameIntoClientArea` と `SetLayeredWindowAttributes` の結果。
    hr_dark: i32,
    hr_corner: i32,
    hr_backdrop: i32,
    hr_extend: i32,
    layered_ok: i32,
    paint_us: Vec<u64>,
    /// 本体と後ろの補助のウィンドウが受けた、左ボタンの押下の数。
    clicks_main: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// 手動の確認か（右クリックと中クリックの切り替えを有効にする）。
    static MANUAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BEHIND_CLICKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn pct_alpha(pct: u8) -> u8 {
    (u32::from(pct) * 255 / 100) as u8
}

unsafe fn make_font(dpi: u32, bold: bool) -> HFONT {
    let face = wide("Yu Gothic UI");
    CreateFontW(
        -scale(15, dpi),
        0,
        0,
        0,
        if bold { FW_BOLD } else { FW_NORMAL } as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        face.as_ptr(),
    )
}

/// アルファを掛けた値（premultiplied）で、バッファーの矩形を塗る。
unsafe fn fill_premult(buffer: isize, rc: &RECT, area: &RECT, color: COLORREF, alpha: u8) {
    let mut bits: *mut RGBQUAD = std::ptr::null_mut();
    let mut row: i32 = 0;
    if GetBufferedPaintBits(buffer, &mut bits, &mut row) < 0 || bits.is_null() || row <= 0 {
        return;
    }
    let (w, h) = ((rc.right - rc.left), (rc.bottom - rc.top));
    // SAFETY: `GetBufferedPaintBits` が返した、`row` × 高さの画素の配列。 `EndBufferedPaint` まで有効。
    let px = std::slice::from_raw_parts_mut(bits, row as usize * h as usize);
    let a = u32::from(alpha);
    let (r, g, b) = (
        ((color & 0xFF) * a / 255) as u8,
        (((color >> 8) & 0xFF) * a / 255) as u8,
        (((color >> 16) & 0xFF) * a / 255) as u8,
    );
    for y in area.top.max(0)..area.bottom.min(h) {
        for x in area.left.max(0)..area.right.min(w) {
            let p = &mut px[y as usize * row as usize + x as usize];
            p.rgbRed = r;
            p.rgbGreen = g;
            p.rgbBlue = b;
            p.rgbReserved = alpha;
        }
    }
}

/// 1 行の文字を描く。 `theme` が 0 でなければ、テーマの描画（`DTT_COMPOSITED`。 文字が不透明になる）、0 なら GDI。
unsafe fn draw_text(hdc: HDC, theme: isize, text: &str, rc: RECT, color: COLORREF) {
    let mut r = rc;
    let w: Vec<u16> = text.encode_utf16().collect();
    let flags = DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
    if theme != 0 {
        let mut opts: DTTOPTS = std::mem::zeroed();
        opts.dwSize = std::mem::size_of::<DTTOPTS>() as u32;
        opts.dwFlags = DTT_COMPOSITED | DTT_TEXTCOLOR;
        opts.crText = color;
        DrawThemeTextEx(
            theme,
            hdc,
            0,
            0,
            w.as_ptr(),
            w.len() as i32,
            flags,
            &mut r,
            &opts,
        );
    } else {
        SetTextColor(hdc, color);
        DrawTextW(hdc, w.as_ptr(), w.len() as i32, &mut r, flags);
    }
}

fn status_text(app: &App) -> String {
    format!(
        "{} クリック: 本体 {} / 後ろ {}  [F1 方式 F2 不透明度 F3 角 F4 Mica F5 テーマ Esc 終了。 右クリック: 不透明度、中クリック: 方式]",
        app.state.name(),
        app.clicks_main,
        BEHIND_CLICKS.with(std::cell::Cell::get)
    )
}

/// 一覧の行と状態の行の文字。 入力した文字は、方式 A だけ、自分で描く。
unsafe fn draw_contents(app: &App, hdc: HDC, rc: &RECT, theme: isize) {
    let p = palette(app.state.theme);
    let g = geometry(rc, app.dpi);
    let pad = scale(PAD, app.dpi);
    SetBkMode(hdc, TRANSPARENT as i32);
    let old = SelectObject(hdc, app.font as HGDIOBJ);
    if app.state.method == Method::Glass {
        let mut r = g.input;
        r.left += pad;
        draw_text(hdc, theme, &app.typed, r, p.fg);
    }
    let name_w = (rc.right - rc.left) * 2 / 5;
    for (i, (name, path)) in ROWS.iter().enumerate() {
        let top = g.list_top + g.row_h * i as i32;
        let row = RECT {
            left: g.selected_row.left + pad,
            top,
            right: g.selected_row.left + name_w,
            bottom: top + g.row_h,
        };
        draw_text(hdc, theme, name, row, p.fg);
        let path_rc = RECT {
            left: g.selected_row.left + name_w,
            right: g.selected_row.right - pad,
            ..row
        };
        draw_text(hdc, theme, path, path_rc, p.dim);
    }
    let mut st = g.status;
    st.left += pad;
    draw_text(hdc, theme, &status_text(app), st, p.dim);
    SelectObject(hdc, old);
}

unsafe fn on_paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let started = Instant::now();
    with_app(|app| {
        let p = palette(app.state.theme);
        let g = geometry(&rc, app.dpi);
        if app.state.method == Method::Glass {
            let params = BP_PAINTPARAMS {
                cbSize: std::mem::size_of::<BP_PAINTPARAMS>() as u32,
                dwFlags: BPPF_ERASE,
                ..Default::default()
            };
            let mut mem: HDC = std::ptr::null_mut();
            let buffer = BeginBufferedPaint(hdc, &rc, BPBF_TOPDOWNDIB, &params, &mut mem);
            if buffer == 0 {
                return;
            }
            // 背景の面（余白、一覧、状態）だけを、不透明度で塗る。 入力ボックスと選択した行は不透明。
            fill_premult(buffer, &rc, &rc, p.bg, pct_alpha(app.state.opacity));
            fill_premult(buffer, &rc, &g.input, p.input, 255);
            fill_premult(buffer, &rc, &g.selected_row, p.selected, 255);
            let theme = OpenThemeData(app.hwnd, wide("WINDOW").as_ptr());
            draw_contents(app, mem, &rc, theme);
            if theme != 0 {
                CloseThemeData(theme);
            }
            EndBufferedPaint(buffer, 1);
        } else {
            // 不透明と方式 B: 従来どおりの GDI の描画。 B の透過は、ウィンドウの全体に OS が掛ける。
            for (area, color) in [(rc, p.bg), (g.input, p.input), (g.selected_row, p.selected)] {
                let brush = CreateSolidBrush(color);
                FillRect(hdc, &area, brush);
                DeleteObject(brush as HGDIOBJ);
            }
            draw_contents(app, hdc, &rc, 0);
        }
    });
    let us = started.elapsed().as_micros() as u64;
    with_app(|app| app.paint_us.push(us));
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            on_paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            with_app(|app| {
                let p = palette(app.state.theme);
                SetTextColor(hdc, p.fg);
                SetBkColor(hdc, p.input);
                app.edit_brush as LRESULT
            })
            .unwrap_or(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|app| app.clicks_main += 1);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        // 手動の確認の補助: 右クリックで不透明度、中クリックで方式を切り替える（キーボードが効かない場合の代わり）。
        WM_RBUTTONDOWN if MANUAL.with(std::cell::Cell::get) => {
            cycle_state(VK_F2);
            0
        }
        WM_MBUTTONDOWN if MANUAL.with(std::cell::Cell::get) => {
            cycle_state(VK_F1);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 後ろの補助のウィンドウ: 縞模様と大きい文字。 クリックを数える。
unsafe extern "system" fn behind_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let colors = [
                rgb(220, 40, 40),
                rgb(40, 180, 60),
                rgb(40, 80, 220),
                rgb(240, 220, 40),
                rgb(255, 255, 255),
                rgb(0, 0, 0),
            ];
            let stripe = (rc.right - rc.left) / colors.len() as i32 + 1;
            for (i, c) in colors.iter().enumerate() {
                let brush = CreateSolidBrush(*c);
                let r = RECT {
                    left: i as i32 * stripe,
                    right: (i as i32 + 1) * stripe,
                    ..rc
                };
                FillRect(hdc, &r, brush);
                DeleteObject(brush as HGDIOBJ);
            }
            let dpi = GetDpiForWindow(hwnd).max(96);
            let font = make_font(dpi, true);
            let old = SelectObject(hdc, font as HGDIOBJ);
            SetBkMode(hdc, TRANSPARENT as i32);
            for (i, line) in ["BEHIND WINDOW", "BEHIND WINDOW", "BEHIND WINDOW"]
                .iter()
                .enumerate()
            {
                let r = RECT {
                    top: (i as i32) * (rc.bottom / 3),
                    bottom: (i as i32 + 1) * (rc.bottom / 3),
                    ..rc
                };
                draw_text(hdc, 0, line, r, rgb(128, 128, 128));
            }
            SelectObject(hdc, old);
            DeleteObject(font as HGDIOBJ);
            EndPaint(hwnd, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            BEHIND_CLICKS.with(|c| c.set(c.get() + 1));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 状態を、ウィンドウに適用する（HRESULT などは `App` に残す）。
unsafe fn apply(app: &mut App) {
    let (hwnd, s) = (app.hwnd, app.state);
    let set = |attr: i32, value: i32| -> i32 {
        DwmSetWindowAttribute(
            hwnd,
            attr as u32,
            (&raw const value).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };
    app.hr_dark = set(
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        i32::from(s.theme == Theme::Dark),
    );
    app.hr_corner = set(
        DWMWA_WINDOW_CORNER_PREFERENCE,
        if s.round {
            DWMWCP_ROUND
        } else {
            DWMWCP_DEFAULT
        },
    );
    app.hr_backdrop = set(
        DWMWA_SYSTEMBACKDROP_TYPE,
        if s.mica {
            DWMSBT_MAINWINDOW
        } else {
            DWMSBT_NONE
        },
    );
    // 方式 B: レイヤード ウィンドウにして、全体のアルファを指定する。 それ以外は、レイヤードを外す。
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if s.method == Method::Layered {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        app.layered_ok = SetLayeredWindowAttributes(hwnd, 0, pct_alpha(s.opacity), LWA_ALPHA);
    } else {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        app.layered_ok = -1;
    }
    // 方式 A: フレームをクライアント領域の全体に広げる。 それ以外は、広げない。
    let edge = if s.method == Method::Glass { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: edge,
        cxRightWidth: edge,
        cyTopHeight: edge,
        cyBottomHeight: edge,
    };
    app.hr_extend = DwmExtendFrameIntoClientArea(hwnd, &margins);
    // 方式 A は、`EDIT` を使わない。
    ShowWindow(
        app.edit,
        if s.method == Method::Glass {
            SW_HIDE
        } else {
            SW_SHOW
        },
    );
    InvalidateRect(hwnd, std::ptr::null(), 1);
}

unsafe fn layout(app: &App) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(app.hwnd, &mut rc);
    let g = geometry(&rc, app.dpi);
    let (dx, dy) = (scale(6, app.dpi), scale(4, app.dpi));
    SetWindowPos(
        app.edit,
        std::ptr::null_mut(),
        g.input.left + dx,
        g.input.top + dy,
        g.input.right - g.input.left - 2 * dx,
        g.input.bottom - g.input.top - 2 * dy,
        SWP_NOZORDER,
    );
}

unsafe fn set_state(s: State) {
    with_app(|app| {
        app.state = s;
        if let Some(brush) = Some(CreateSolidBrush(palette(s.theme).input)) {
            DeleteObject(app.edit_brush as HGDIOBJ);
            app.edit_brush = brush;
        }
        apply(app);
    });
}

unsafe fn create_windows(initial: State) -> Option<HWND> {
    let class = wide("PocTransparent");
    // クラスのカーソルを指定しない（NULL）と、カーソルが変わらず、起動中の待ちのカーソルのままになる（手動の確認で、操作できない
    // ように見えた）。 どちらのクラスも、矢印を指定する。
    let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        lpszClassName: class.as_ptr(),
        hCursor: arrow,
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);
    let behind_class = wide("PocTransparentBehind");
    let bwc = WNDCLASSW {
        lpfnWndProc: Some(behind_proc),
        lpszClassName: behind_class.as_ptr(),
        hCursor: arrow,
        ..std::mem::zeroed()
    };
    RegisterClassW(&bwc);
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide("poc-transparent").as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        100,
        100,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    if hwnd.is_null() {
        return None;
    }
    let dpi = GetDpiForWindow(hwnd).max(96);
    let edit = CreateWindowExW(
        0,
        wide("EDIT").as_ptr(),
        wide("").as_ptr(),
        WS_CHILD | WS_VISIBLE,
        0,
        0,
        10,
        10,
        hwnd,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    let font = make_font(dpi, false);
    SendMessageW(edit, WM_SETFONT, font as usize, 1);
    let (w, h) = window_size(dpi);
    let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let (x, y) = ((sw - w) / 2, (sh - h) / 3);
    // 後ろの補助のウィンドウ: 本体より一回り大きく、本体の後ろに置く。 本体は最前面にする（クリックで、順序が変わらないため）。
    let extra = scale(BEHIND_EXTRA, dpi);
    let behind = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        behind_class.as_ptr(),
        wide("poc-transparent-behind").as_ptr(),
        WS_POPUP | WS_VISIBLE,
        x - extra,
        y - extra,
        w + 2 * extra,
        h + 2 * extra,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, 0);
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            hwnd,
            edit,
            behind,
            state: initial,
            dpi,
            font,
            edit_brush: CreateSolidBrush(palette(initial.theme).input),
            typed: String::new(),
            hr_dark: 0,
            hr_corner: 0,
            hr_backdrop: 0,
            hr_extend: 0,
            layered_ok: -1,
            paint_us: Vec::new(),
            clicks_main: 0,
        })
    });
    with_app(|app| layout(app));
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetFocus(edit);
    set_state(initial);
    Some(hwnd)
}

/// 自動の撮影で使う組み合わせ（20 件）。
fn auto_states() -> Vec<State> {
    let mut v = Vec::new();
    for theme in [Theme::Light, Theme::Dark] {
        let base = State {
            method: Method::Opaque,
            opacity: 100,
            round: false,
            mica: false,
            theme,
        };
        v.push(base);
        for op in [0, 25, 50, 100] {
            v.push(State {
                method: Method::Glass,
                opacity: op,
                ..base
            });
        }
        for op in [25, 50, 75] {
            v.push(State {
                method: Method::Layered,
                opacity: op,
                ..base
            });
        }
    }
    // 角丸と、Mica との組み合わせ（ライトだけ）。
    let base = State {
        method: Method::Glass,
        opacity: 50,
        round: false,
        mica: false,
        theme: Theme::Light,
    };
    for method in [Method::Glass, Method::Layered] {
        v.push(State {
            method,
            round: true,
            ..base
        });
        v.push(State {
            method,
            mica: true,
            ..base
        });
    }
    v
}

/// 入力した文字を、方式に合わせて入れる。 A は自分で描く文字、ほかは `EDIT` に `WM_CHAR` で送る。
unsafe fn type_text(text: &str) {
    let Some((edit, glass)) = with_app(|app| (app.edit, app.state.method == Method::Glass)) else {
        return;
    };
    if glass {
        with_app(|app| app.typed = format!("note{text}"));
        return;
    }
    SetWindowTextW(edit, wide("note").as_ptr());
    let end = SendMessageW(edit, 0x000E /* WM_GETTEXTLENGTH */, 0, 0) as usize;
    SendMessageW(edit, 0x00B1 /* EM_SETSEL */, end, end as isize);
    for u in text.encode_utf16() {
        SendMessageW(edit, 0x0102 /* WM_CHAR */, u as usize, 0);
    }
}

/// 画面の座標で、左ボタンを押して離す。
unsafe fn click(x: i32, y: i32) {
    SetCursorPos(x, y);
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
}

fn default_out_dir(dpi: u32) -> PathBuf {
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let theme = match reg_dword(
        windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
        personalize,
        "AppsUseLightTheme",
    ) {
        Some(0) => "dark",
        _ => "light",
    };
    // 透明効果が無効の環境は、別の出力先にする（同じ場所に重ねないため）。
    let transparency = reg_dword(
        windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
        personalize,
        "EnableTransparency",
    );
    let suffix = if transparency == Some(0) {
        "_notransp"
    } else {
        ""
    };
    PathBuf::from(format!(
        r"dist\verify\poc\poc20_{}_{theme}{suffix}",
        dpi * 100 / 96
    ))
}

unsafe fn run_auto(out: Option<PathBuf>) -> Result<(), String> {
    let states = auto_states();
    let hwnd = create_windows(states[0]).ok_or("ウィンドウを作れない")?;
    let (dpi, behind) = with_app(|a| (a.dpi, a.behind)).ok_or("状態がない")?;
    let out = out.unwrap_or_else(|| default_out_dir(dpi));
    std::fs::create_dir_all(&out).map_err(|e| format!("出力先を作れない: {e}"))?;
    let mut foreground_mismatch = 0usize;
    if !pump_for(Duration::from_millis(800)) {
        return Err("中断された".into());
    }
    let mut csv = String::from(
        "file,method,opacity,round,mica,theme,foreground,hr_dark,hr_corner,hr_backdrop,hr_extend,layered_ok,paint_us_median\n",
    );
    for s in &states {
        with_app(|app| app.paint_us.clear());
        set_state(*s);
        SetForegroundWindow(hwnd);
        if let Some(edit) = with_app(|app| app.edit) {
            SetFocus(edit);
        }
        type_text("pad");
        for _ in 0..5 {
            InvalidateRect(hwnd, std::ptr::null(), 1);
            UpdateWindow(hwnd);
        }
        if !pump_for(Duration::from_millis(900)) {
            return Err("中断された".into());
        }
        let r = shot_rect(behind, scale(16, dpi));
        let name = s.name();
        capture(r, &out.join(format!("{name}.bmp"))).map_err(|e| format!("保存できない: {e}"))?;
        let fg = if GetForegroundWindow() == hwnd {
            "self"
        } else {
            foreground_mismatch += 1;
            "other"
        };
        let (hr, us) = with_app(|app| {
            (
                (
                    app.hr_dark,
                    app.hr_corner,
                    app.hr_backdrop,
                    app.hr_extend,
                    app.layered_ok,
                ),
                median(app.paint_us.clone()),
            )
        })
        .ok_or("状態がない")?;
        let _ = writeln!(
            csv,
            "{name}.bmp,{:?},{},{},{},{:?},{fg},{},{},{},{},{},{us}",
            s.method, s.opacity, s.round, s.mica, s.theme, hr.0, hr.1, hr.2, hr.3, hr.4
        );
    }
    // クリックの届き先: 本体の透かした部分、本体の外（後ろの補助のウィンドウだけ）。 本体は最前面のため、順序は変わらない。
    let mut click_lines = String::new();
    let probes = [
        State {
            method: Method::Opaque,
            opacity: 100,
            round: false,
            mica: false,
            theme: Theme::Light,
        },
        State {
            method: Method::Glass,
            opacity: 0,
            round: false,
            mica: false,
            theme: Theme::Light,
        },
        State {
            method: Method::Layered,
            opacity: 25,
            round: false,
            mica: false,
            theme: Theme::Light,
        },
    ];
    for s in probes {
        set_state(s);
        with_app(|app| app.clicks_main = 0);
        BEHIND_CLICKS.with(|c| c.set(0));
        pump_for(Duration::from_millis(400));
        let mut wr: RECT = std::mem::zeroed();
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut wr);
        let mut br: RECT = std::mem::zeroed();
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(behind, &mut br);
        // 本体の右下の余白（A の不透明度 0 では、アルファ 0 の画素）と、本体の外（後ろの補助のウィンドウの左端の近く）。
        let inside = (wr.right - scale(4, dpi), wr.bottom - scale(4, dpi));
        let outside = (br.left + scale(8, dpi), br.top + scale(8, dpi));
        click(inside.0, inside.1);
        pump_for(Duration::from_millis(300));
        let (m1, b1) = (
            with_app(|a| a.clicks_main).unwrap_or(0),
            BEHIND_CLICKS.with(std::cell::Cell::get),
        );
        click(outside.0, outside.1);
        pump_for(Duration::from_millis(300));
        let (m2, b2) = (
            with_app(|a| a.clicks_main).unwrap_or(0),
            BEHIND_CLICKS.with(std::cell::Cell::get),
        );
        let _ = writeln!(
            click_lines,
            "click {}: 本体の中 → 本体 {m1} / 後ろ {b1}。 本体の外 → 本体 {} / 後ろ {}",
            s.name(),
            m2 - m1,
            b2 - b1
        );
    }
    DestroyWindow(hwnd);
    DestroyWindow(behind);
    let mut summary = environment(dpi);
    let _ = writeln!(summary, "shots: {}", states.len());
    let _ = writeln!(summary, "foreground_mismatch: {foreground_mismatch}");
    summary.push_str(&click_lines);
    std::fs::write(out.join("shots.csv"), csv).map_err(|e| e.to_string())?;
    std::fs::write(out.join("summary.txt"), summary).map_err(|e| e.to_string())?;
    println!("出力先: {}", out.display());
    Ok(())
}

/// 切り替えのキー（F1〜F5）に応じて、状態を 1 つ進める。 キーボードでもマウスでも使う。
unsafe fn cycle_state(key: u16) {
    let Some(mut s) = with_app(|app| app.state) else {
        return;
    };
    match key {
        VK_F1 => {
            s.method = match s.method {
                Method::Opaque => Method::Glass,
                Method::Glass => Method::Layered,
                Method::Layered => Method::Opaque,
            };
        }
        VK_F2 => {
            s.opacity = match s.opacity {
                100 => 75,
                75 => 50,
                50 => 25,
                25 => 0,
                _ => 100,
            };
        }
        VK_F3 => s.round = !s.round,
        VK_F4 => s.mica = !s.mica,
        _ => {
            s.theme = if s.theme == Theme::Light {
                Theme::Dark
            } else {
                Theme::Light
            };
        }
    }
    set_state(s);
    type_text("pad");
}

/// 手動: F1 方式、F2 不透明度、F3 角、F4 Mica、F5 テーマ、Esc 終了。 状態の行に、クリックの数が出る。
unsafe fn run_manual() {
    let initial = State {
        method: Method::Glass,
        opacity: 50,
        round: true,
        mica: false,
        theme: Theme::Light,
    };
    MANUAL.with(|m| m.set(true));
    let Some(hwnd) = create_windows(initial) else {
        eprintln!("poc-transparent: ウィンドウを作れない");
        return;
    };
    type_text("pad");
    // 方式 A は `EDIT` を隠すため、キーボードの入力先を、本体のウィンドウにする。
    SetFocus(hwnd);
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        if msg.message == WM_KEYDOWN {
            let key = msg.wParam as u16;
            if key == VK_ESCAPE {
                DestroyWindow(hwnd);
                continue;
            }
            if matches!(key, VK_F1 | VK_F2 | VK_F3 | VK_F4 | VK_F5) {
                cycle_state(key);
                continue;
            }
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

pub fn main_entry() -> i32 {
    let mut auto = false;
    let mut out = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--auto" => auto = true,
            "--out" => out = args.next().map(PathBuf::from),
            other => {
                eprintln!("poc-transparent: 未知の引数: {other}");
                return 2;
            }
        }
    }
    // SAFETY: 起動の直後に 1 回だけ呼ぶ。 バッファ描画は、使う前に初期化する。
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        BufferedPaintInit();
    }
    if auto {
        // SAFETY: このスレッドでウィンドウを作り、メッセージを処理する。
        if let Err(e) = unsafe { run_auto(out) } {
            eprintln!("poc-transparent: {e}");
            return 1;
        }
    } else {
        // SAFETY: 同上。
        unsafe { run_manual() };
    }
    0
}
