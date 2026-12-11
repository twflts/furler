//! PoC-16: Windows 11 の見た目（角丸、ダーク モード、背景の素材）と、GDI の描画の組み合わせ。
//! 計画は docs/poc/poc16_win11_look.md。
//!
//! 製品と同じ形のウィンドウ（`WS_POPUP | WS_CLIPCHILDREN`、`WS_EX_TOOLWINDOW`、入力欄の `EDIT`、自前で描く候補と状態）に、
//! DWM の属性を指定し、見え方を比べる。 `--auto --out DIR` は、組み合わせを順に切り替え、画面を撮って BMP に保存する。
//! 引数なしは、F1〜F5 で切り替える手動の確認になる。

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW,
    DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DWMWCP_ROUNDSMALL, DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLACK_BRUSH, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FillRect, GdiFlush, GetDC, GetStockObject,
    GetTextMetricsW, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, RGBQUAD, ReleaseDC,
    SRCCOPY, SelectObject, SetBkColor, SetBkMode, SetTextColor, TEXTMETRICW, TRANSPARENT,
    UpdateWindow, WHITE_BRUSH,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::UI::Controls::{
    BP_PAINTPARAMS, BPBF_TOPDOWNDIB, BPPF_ERASE, BeginBufferedPaint, BufferedPaintInit,
    BufferedPaintSetAlpha, CloseThemeData, DTT_COMPOSITED, DTT_TEXTCOLOR, DTTOPTS, DrawThemeTextEx,
    EndBufferedPaint, GetBufferedPaintBits, MARGINS, OpenThemeData,
};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, SetFocus, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9,
    VK_F11, VK_F12,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_STYLE, GetCaretBlinkTime,
    GetCaretPos, GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, HideCaret,
    KillTimer, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage, RegisterClassW, SM_CXSCREEN,
    SM_CYSCREEN, SPI_GETCARETWIDTH, SW_SHOW, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowCaret, ShowWindow, SystemParametersInfoW, TranslateMessage,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETFONT, WM_KEYDOWN,
    WM_KILLFOCUS, WM_PAINT, WM_SETFOCUS, WM_SETFONT, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU, WS_VISIBLE,
};

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Corner {
    Default,
    Round,
    RoundSmall,
    DoNotRound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Theme {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backdrop {
    None,
    Mica,
    Acrylic,
    Tabbed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Opaque,
    GlassGdi,
    GlassTheme,
}

/// 入力欄の描き方（透かす方法での対策）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditMode {
    /// 対策なし（EDIT の既定の描画）。
    Plain,
    /// EDIT の描画を横取りし、バッファーに描いてから、アルファを 255 にする。 入力のたびに描き直させる。
    Buffered,
    /// 入力欄を含む上の帯を、透かす領域から外す（下の辺からだけフレームを広げる）。
    Band,
    /// PoC-17: `Buffered` と同じく描かせた後、入力欄の全体に、同じ不透明度を付ける（文字も同じ割合で透ける）。
    Uniform,
    /// PoC-17: 黒と白の背景で 1 回ずつ描かせ、差から文字の画素ごとの不透明度を求める。 面だけを指定の不透明度で塗り、
    /// 文字は不透明で重ねる。
    Matte,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    corner: Corner,
    theme: Theme,
    backdrop: Backdrop,
    mode: Mode,
    caption: bool,
    edit: EditMode,
    /// 入力欄の面の不透明度（%。 `Uniform`、`Matte` だけで使う）。
    opacity: u8,
    /// PoC-17: 一覧と状態の行の面の不透明度（%。 0 は従来どおり素材だけ）。
    list_opacity: u8,
    /// PoC-17: マージン（一覧と状態の行と入力欄の外）の面の不透明度（%）。
    margin_opacity: u8,
    /// PoC-17: 選択した行の面の不透明度（%。 100 は従来どおり不透明）。
    sel_opacity: u8,
    /// PoC-17: 一覧と状態の行の文字の重ね方。
    list_text: ListText,
}

/// 一覧と状態の行の文字の重ね方（PoC-17）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListText {
    /// テーマの描画（`DrawThemeTextEx` の `DTT_COMPOSITED`）。 PoC-16 と同じ。
    Theme,
    /// GDI で、黒と白の背景に 1 回ずつ描き、差から文字の不透明度を求めて、面の上に重ねる（入力欄の `Matte` と同じ考え方）。
    Matte,
}

impl State {
    fn name(&self) -> String {
        format!(
            "c-{}_t-{}_b-{}_m-{}_e-{}_{}",
            corner_name(self.corner),
            if self.theme == Theme::Dark {
                "dark"
            } else {
                "light"
            },
            backdrop_name(self.backdrop),
            mode_name(self.mode),
            edit_label(self.edit, self.opacity),
            if self.caption { "caption" } else { "popup" }
        ) + &self.list_suffix()
    }

    /// PoC-17 の一覧の指定（従来の値のときは空。 PoC-16 のファイル名を変えないため）。
    fn list_suffix(&self) -> String {
        if self.list_opacity == 0
            && self.margin_opacity == 0
            && self.sel_opacity == 100
            && self.list_text == ListText::Theme
        {
            return String::new();
        }
        format!(
            "_l{}m{}s{}{}",
            self.list_opacity,
            self.margin_opacity,
            self.sel_opacity,
            if self.list_text == ListText::Matte {
                "matte"
            } else {
                "theme"
            }
        )
    }
}

fn edit_name(e: EditMode) -> &'static str {
    match e {
        EditMode::Plain => "plain",
        EditMode::Buffered => "buffered",
        EditMode::Band => "band",
        EditMode::Uniform => "uniform",
        EditMode::Matte => "matte",
    }
}

/// ファイル名の入力欄の部分。 半透明の描き方は、不透明度を付ける（例: `matte70`）。
fn edit_label(e: EditMode, opacity: u8) -> String {
    match e {
        EditMode::Uniform | EditMode::Matte => format!("{}{opacity}", edit_name(e)),
        _ => edit_name(e).to_string(),
    }
}

fn corner_name(c: Corner) -> &'static str {
    match c {
        Corner::Default => "default",
        Corner::Round => "round",
        Corner::RoundSmall => "roundsmall",
        Corner::DoNotRound => "donotround",
    }
}

fn backdrop_name(b: Backdrop) -> &'static str {
    match b {
        Backdrop::None => "none",
        Backdrop::Mica => "mica",
        Backdrop::Acrylic => "acrylic",
        Backdrop::Tabbed => "tabbed",
    }
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Opaque => "opaque",
        Mode::GlassGdi => "glass_gdi",
        Mode::GlassTheme => "glass_theme",
    }
}

/// 配色（背景、文字、目立たせない文字、選択の背景、選択の文字）。
struct Palette {
    bg: COLORREF,
    fg: COLORREF,
    dim: COLORREF,
    sel_bg: COLORREF,
    sel_fg: COLORREF,
}

fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Light => Palette {
            bg: rgb(0xF3, 0xF3, 0xF3),
            fg: rgb(0x1A, 0x1A, 0x1A),
            dim: rgb(0x70, 0x70, 0x70),
            sel_bg: rgb(0xCC, 0xE4, 0xF7),
            sel_fg: rgb(0x00, 0x00, 0x00),
        },
        Theme::Dark => Palette {
            bg: rgb(0x20, 0x20, 0x20),
            fg: rgb(0xEE, 0xEE, 0xEE),
            dim: rgb(0x9A, 0x9A, 0x9A),
            sel_bg: rgb(0x26, 0x4F, 0x78),
            sel_fg: rgb(0xFF, 0xFF, 0xFF),
        },
    }
}

/// 属性の指定の結果（HRESULT）。
#[derive(Clone, Copy, Debug, Default)]
struct Hr {
    corner: i32,
    dark: i32,
    backdrop: i32,
    extend: i32,
}

const ROWS: [(&str, &str); 8] = [
    ("notepad.exe", r"C:\Windows\System32"),
    (
        "メモ帳.lnk",
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Accessories",
    ),
    (
        "Visual Studio Code.lnk",
        r"C:\Users\user\AppData\Roaming\Microsoft\Windows\Start Menu\Programs",
    ),
    ("Documents", r"C:\Users\user"),
    ("報告書_2026年11月.docx", r"C:\Users\user\Documents\仕事"),
    ("cmd.exe", r"C:\Windows\System32"),
    (
        "Windows Terminal.lnk",
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
    ),
    ("explorer.exe", r"C:\Windows"),
];
/// 選択の行（0 から数える）。
const SELECTED_ROW: usize = 1;

struct App {
    hwnd: HWND,
    edit: HWND,
    state: State,
    hr: Hr,
    font: HFONT,
    edit_brush: HBRUSH,
    dpi: u32,
    /// 描画の方法ごとの `WM_PAINT` の時間（マイクロ秒）。
    paint_us: Vec<(Mode, u64)>,
    /// 入力欄の `WM_PAINT` の時間（マイクロ秒。 PoC-17。 `Matte` は 2 回描かせる負荷を見る）。
    edit_us: Vec<u64>,
}

/// 入力の後に、入力欄の描き直しを求めるメッセージ（EDIT は、入力のたびに、WM_PAINT を経ずに直接描くため）。
const EDIT_REDRAW_AFTER: [u32; 17] = [
    0x0100, // WM_KEYDOWN
    0x0101, // WM_KEYUP
    0x0102, // WM_CHAR
    0x0007, // WM_SETFOCUS
    0x0008, // WM_KILLFOCUS
    0x000C, // WM_SETTEXT
    0x0201, // WM_LBUTTONDOWN
    0x0202, // WM_LBUTTONUP
    0x0200, // WM_MOUSEMOVE
    0x010E, // WM_IME_ENDCOMPOSITION
    0x010F, // WM_IME_COMPOSITION
    0x0300, // WM_CUT
    0x0302, // WM_PASTE
    0x0303, // WM_CLEAR
    0x0304, // WM_UNDO
    0x00B1, // EM_SETSEL
    0x00C2, // EM_REPLACESEL
];
const WM_PRINTCLIENT: u32 = 0x0318;
const PRF_CLIENT: isize = 0x0004;

thread_local! {
    static EDIT_ORIGINAL: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };

    /// `Matte` の描かせ方（0: 通常、1: 黒の背景、2: 白の背景）。 `WM_CTLCOLOREDIT` が、背景の色を切り替える。
    static MATTE_PASS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };

    /// 自分で描くカーソル（PoC-17）: Windows のカーソルを隠しているか、点滅の表示中か。
    static OWN_CARET: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };

    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// 状態を借りて処理する。 借用中に、同じスレッドへ同期で届いたメッセージ（`WM_CTLCOLOREDIT` など）からの呼び出しは、
/// 二重の借用で止まらないよう、`None` を返す。
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// 入力欄の描画を横取りする状態なら、描き方、面の不透明度（0〜255）、面の色、文字の色を返す。
fn edit_capture() -> Option<(EditMode, u8, COLORREF, COLORREF)> {
    with_app(|app| {
        let s = app.state;
        let captured = matches!(
            s.edit,
            EditMode::Buffered | EditMode::Uniform | EditMode::Matte
        );
        (s.mode != Mode::Opaque && captured).then(|| {
            let alpha = (u32::from(s.opacity) * 255 / 100) as u8;
            let p = palette(s.theme);
            (s.edit, alpha, p.bg, p.fg)
        })
    })
    .flatten()
}

/// カーソルを自分で描く状態か（半透明の描き方）。 Windows のカーソルは、画面の色を反転して直接描くため、半透明の
/// 面の上では、白く見えて位置が分からなかった（PoC-17 の手動の確認）。
fn own_caret(s: &State) -> bool {
    s.mode != Mode::Opaque && matches!(s.edit, EditMode::Uniform | EditMode::Matte)
}

const CARET_TIMER: usize = 0x17;

/// 自分で描くカーソルを始める（Windows のカーソルを隠し、点滅のタイマーを置く）。 入力先が入力欄のときに呼ぶ。
unsafe fn own_caret_start(edit: HWND) {
    let (hidden, _) = OWN_CARET.with(std::cell::Cell::get);
    if !hidden {
        HideCaret(edit);
    }
    OWN_CARET.with(|c| c.set((true, true)));
    SetTimer(edit, CARET_TIMER, GetCaretBlinkTime(), None);
    InvalidateRect(edit, std::ptr::null(), 0);
}

/// 自分で描くカーソルをやめる。 `restore` が真なら、Windows のカーソルを表示に戻す（描き方の切り替え）。
unsafe fn own_caret_stop(edit: HWND, restore: bool) {
    let (hidden, _) = OWN_CARET.with(std::cell::Cell::get);
    KillTimer(edit, CARET_TIMER);
    if hidden && restore {
        ShowCaret(edit);
    }
    OWN_CARET.with(|c| c.set((false, false)));
    InvalidateRect(edit, std::ptr::null(), 0);
}

/// カーソルを、バッファーの画素に、不透明の色で描く。 位置は `GetCaretPos`（隠していても得られる）、高さは
/// 入力欄の書体の高さ、幅は Windows の設定（`SPI_GETCARETWIDTH`）を DPI で拡大した値。
unsafe fn draw_own_caret(hwnd: HWND, mem: HDC, buffer: isize, rc: &RECT, color: COLORREF) {
    let mut pt: POINT = std::mem::zeroed();
    if GetCaretPos(&mut pt) == 0 {
        return;
    }
    let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HGDIOBJ;
    let old = SelectObject(mem, font);
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(mem, &mut tm);
    SelectObject(mem, old);
    let mut width: u32 = 1;
    SystemParametersInfoW(SPI_GETCARETWIDTH, 0, (&raw mut width).cast(), 0);
    let dpi = with_app(|app| app.dpi).unwrap_or(96);
    let w = (width as i32 * dpi as i32 / 96).max(1);
    let Some((px, row, cw, ch)) = buffer_pixels(buffer, rc) else {
        return;
    };
    let (r, g, b) = (
        (color & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        ((color >> 16) & 0xFF) as u8,
    );
    for y in pt.y.max(0)..(pt.y + tm.tmHeight).min(ch as i32) {
        for x in pt.x.max(0)..(pt.x + w).min(cw as i32) {
            let p = &mut px[y as usize * row + x as usize];
            p.rgbRed = r;
            p.rgbGreen = g;
            p.rgbBlue = b;
            p.rgbReserved = 255;
        }
    }
}

/// バッファーの画素（上から下、BGRA）を、行ごとに処理する。 `pcxrow` は、1 行の画素の数（矩形の幅以上）。
unsafe fn buffer_pixels(
    buffer: isize,
    rc: &RECT,
) -> Option<(&'static mut [RGBQUAD], usize, usize, usize)> {
    let mut bits: *mut RGBQUAD = std::ptr::null_mut();
    let mut row: i32 = 0;
    if GetBufferedPaintBits(buffer, &mut bits, &mut row) < 0 || bits.is_null() || row <= 0 {
        return None;
    }
    let (w, h) = ((rc.right - rc.left) as usize, (rc.bottom - rc.top) as usize);
    let row = row as usize;
    // SAFETY: `GetBufferedPaintBits` が返した、`row` × 高さの画素の配列。 `EndBufferedPaint` まで有効。
    Some((std::slice::from_raw_parts_mut(bits, row * h), row, w, h))
}

/// バッファーの矩形 `area` を、色 `color` と不透明度 `alpha`（0〜255）で塗る（アルファを掛けた値）。
unsafe fn fill_premult(buffer: isize, rc: &RECT, area: &RECT, color: COLORREF, alpha: u8) {
    let Some((px, row, w, h)) = buffer_pixels(buffer, rc) else {
        return;
    };
    let a = u32::from(alpha);
    let (r, g, b) = (
        ((color & 0xFF) * a / 255) as u8,
        (((color >> 8) & 0xFF) * a / 255) as u8,
        (((color >> 16) & 0xFF) * a / 255) as u8,
    );
    for y in area.top.max(0)..area.bottom.min(h as i32) {
        for x in area.left.max(0)..area.right.min(w as i32) {
            let p = &mut px[y as usize * row + x as usize];
            p.rgbRed = r;
            p.rgbGreen = g;
            p.rgbBlue = b;
            p.rgbReserved = alpha;
        }
    }
}

fn pct_alpha(pct: u8) -> u8 {
    (u32::from(pct) * 255 / 100) as u8
}

/// 文字の行（文字列、矩形、色）を、GDI で、黒と白の背景に 1 回ずつ描き、差から文字の不透明度を求めて、バッファーの
/// 画素（面を塗った後）の上に重ねる。 文字は不透明に重なる。
unsafe fn matte_text(buffer: isize, rc: &RECT, font: HFONT, lines: &[(String, RECT, COLORREF)]) {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    let screen = GetDC(std::ptr::null_mut());
    let mut planes: Vec<Vec<RGBQUAD>> = Vec::new();
    for bg in [rgb(0, 0, 0), rgb(0xFF, 0xFF, 0xFF)] {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(
            screen,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if dib.is_null() || bits.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen);
            return;
        }
        let dc = CreateCompatibleDC(screen);
        let old_bmp = SelectObject(dc, dib as HGDIOBJ);
        let brush = CreateSolidBrush(bg);
        FillRect(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            brush,
        );
        DeleteObject(brush as HGDIOBJ);
        let old_font = SelectObject(dc, font as HGDIOBJ);
        SetBkMode(dc, TRANSPARENT as i32);
        for (text, r, color) in lines {
            let mut r = *r;
            let s: Vec<u16> = text.encode_utf16().collect();
            SetTextColor(dc, *color);
            DrawTextW(
                dc,
                s.as_ptr(),
                s.len() as i32,
                &mut r,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        }
        SelectObject(dc, old_font);
        GdiFlush();
        // SAFETY: `CreateDIBSection` が返した、幅 × 高さの 32 bpp の画素。
        planes.push(std::slice::from_raw_parts(bits as *const RGBQUAD, (w * h) as usize).to_vec());
        SelectObject(dc, old_bmp);
        DeleteDC(dc);
        DeleteObject(dib as HGDIOBJ);
    }
    ReleaseDC(std::ptr::null_mut(), screen);
    let Some((px, row, bw, bh)) = buffer_pixels(buffer, rc) else {
        return;
    };
    let (black, white) = (&planes[0], &planes[1]);
    for y in 0..bh.min(h as usize) {
        for x in 0..bw.min(w as usize) {
            let i = y * w as usize + x;
            let (b, wp) = (black[i], white[i]);
            let diff = (u32::from(wp.rgbRed) + u32::from(wp.rgbGreen) + u32::from(wp.rgbBlue))
                .saturating_sub(u32::from(b.rgbRed) + u32::from(b.rgbGreen) + u32::from(b.rgbBlue))
                / 3;
            let ta = 255u32.saturating_sub(diff.min(255));
            if ta == 0 {
                continue;
            }
            let rest = 255 - ta;
            let out = &mut px[y * row + x];
            out.rgbRed = (u32::from(b.rgbRed) + u32::from(out.rgbRed) * rest / 255).min(255) as u8;
            out.rgbGreen =
                (u32::from(b.rgbGreen) + u32::from(out.rgbGreen) * rest / 255).min(255) as u8;
            out.rgbBlue =
                (u32::from(b.rgbBlue) + u32::from(out.rgbBlue) * rest / 255).min(255) as u8;
            out.rgbReserved = (ta + u32::from(out.rgbReserved) * rest / 255).min(255) as u8;
        }
    }
}

/// `Uniform`: すべての画素に、同じ不透明度を付ける（DWM は、アルファを掛けた色を求める）。
unsafe fn apply_uniform(buffer: isize, rc: &RECT, alpha: u8) {
    let Some((px, row, w, h)) = buffer_pixels(buffer, rc) else {
        return;
    };
    let a = u32::from(alpha);
    for y in 0..h {
        for p in &mut px[y * row..y * row + w] {
            p.rgbBlue = (u32::from(p.rgbBlue) * a / 255) as u8;
            p.rgbGreen = (u32::from(p.rgbGreen) * a / 255) as u8;
            p.rgbRed = (u32::from(p.rgbRed) * a / 255) as u8;
            p.rgbReserved = alpha;
        }
    }
}

/// `Matte`: 黒の背景で描いた画素（`black`）と、白の背景で描いた画素（バッファーの中身）から、文字の不透明度を求め、
/// 面（色 `fill`、不透明度 `alpha`）の上に、文字を重ねた画素にする。 選択の反転のように、背景によらず同じ色の画素は、
/// 不透明になる。
unsafe fn apply_matte(buffer: isize, rc: &RECT, black: &[RGBQUAD], alpha: u8, fill: COLORREF) {
    let Some((px, row, w, h)) = buffer_pixels(buffer, rc) else {
        return;
    };
    let fa = u32::from(alpha);
    // 面の色（アルファを掛けた値）。 COLORREF は 0x00BBGGRR。
    let (fr, fg, fb) = (fill & 0xFF, (fill >> 8) & 0xFF, (fill >> 16) & 0xFF);
    let (fr, fg, fb) = (fr * fa / 255, fg * fa / 255, fb * fa / 255);
    for y in 0..h {
        for x in 0..w {
            let i = y * row + x;
            let (b, wpx) = (black[i], px[i]);
            // 文字の不透明度は、白と黒の差の 3 色の平均から求める（ClearType の色ごとの差を均す）。
            let diff = (u32::from(wpx.rgbRed) + u32::from(wpx.rgbGreen) + u32::from(wpx.rgbBlue))
                .saturating_sub(u32::from(b.rgbRed) + u32::from(b.rgbGreen) + u32::from(b.rgbBlue))
                / 3;
            let ta = 255u32.saturating_sub(diff.min(255));
            let rest = 255 - ta;
            // 結果 = 文字（黒の背景の画素は、文字の色 × 文字の不透明度）+ 面 × (1 - 文字の不透明度)。
            let out = &mut px[i];
            out.rgbRed = (u32::from(b.rgbRed) + fr * rest / 255).min(255) as u8;
            out.rgbGreen = (u32::from(b.rgbGreen) + fg * rest / 255).min(255) as u8;
            out.rgbBlue = (u32::from(b.rgbBlue) + fb * rest / 255).min(255) as u8;
            out.rgbReserved = (ta + fa * rest / 255).min(255) as u8;
        }
    }
}

unsafe fn call_edit_original(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let original = EDIT_ORIGINAL.with(std::cell::Cell::get);
    // SAFETY: `original` は、サブクラス化の前の EDIT のウィンドウ プロシージャ。
    let f: windows_sys::Win32::UI::WindowsAndMessaging::WNDPROC = std::mem::transmute(original);
    windows_sys::Win32::UI::WindowsAndMessaging::CallWindowProcW(f, hwnd, msg, wparam, lparam)
}

/// 入力欄のサブクラス。 対策（`Buffered`）の間だけ、描画を横取りする。
unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some((edit_mode, alpha, fill, text)) = edit_capture() else {
        return call_edit_original(hwnd, msg, wparam, lparam);
    };
    let own = matches!(edit_mode, EditMode::Uniform | EditMode::Matte);
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let params = BP_PAINTPARAMS {
                cbSize: std::mem::size_of::<BP_PAINTPARAMS>() as u32,
                dwFlags: BPPF_ERASE,
                ..Default::default()
            };
            let mut mem: HDC = std::ptr::null_mut();
            let buffer = BeginBufferedPaint(hdc, &rc, BPBF_TOPDOWNDIB, &params, &mut mem);
            let started = Instant::now();
            if buffer != 0 {
                match edit_mode {
                    EditMode::Matte => {
                        // 黒の背景で描かせて写し取り、白の背景で描かせ直してから、2 枚を合わせる。
                        MATTE_PASS.with(|p| p.set(1));
                        FillRect(mem, &rc, GetStockObject(BLACK_BRUSH) as HBRUSH);
                        call_edit_original(hwnd, WM_PRINTCLIENT, mem as usize, PRF_CLIENT);
                        let black = buffer_pixels(buffer, &rc).map(|(px, ..)| px.to_vec());
                        MATTE_PASS.with(|p| p.set(2));
                        FillRect(mem, &rc, GetStockObject(WHITE_BRUSH) as HBRUSH);
                        call_edit_original(hwnd, WM_PRINTCLIENT, mem as usize, PRF_CLIENT);
                        MATTE_PASS.with(|p| p.set(0));
                        if let Some(black) = black {
                            apply_matte(buffer, &rc, &black, alpha, fill);
                        }
                    }
                    _ => {
                        if let Some(brush) = with_app(|app| app.edit_brush) {
                            FillRect(mem, &rc, brush);
                        }
                        // EDIT に、バッファーの DC へ描かせる。 GDI はアルファを書かないため、描いた後にアルファを付ける。
                        call_edit_original(hwnd, WM_PRINTCLIENT, mem as usize, PRF_CLIENT);
                        if edit_mode == EditMode::Uniform {
                            apply_uniform(buffer, &rc, alpha);
                        } else {
                            BufferedPaintSetAlpha(buffer, std::ptr::null(), 255);
                        }
                    }
                }
                let (_, caret_on) = OWN_CARET.with(std::cell::Cell::get);
                if own && caret_on && GetFocus() == hwnd {
                    draw_own_caret(hwnd, mem, buffer, &rc, text);
                }
                EndBufferedPaint(buffer, 1);
            }
            let us = started.elapsed().as_micros() as u64;
            with_app(|app| app.edit_us.push(us));
            EndPaint(hwnd, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_TIMER if own && wparam == CARET_TIMER => {
            OWN_CARET.with(|c| {
                let (hidden, on) = c.get();
                c.set((hidden, !on));
            });
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_SETFOCUS if own => {
            // EDIT が、カーソルを作って表示した後に、隠す。
            let r = call_edit_original(hwnd, msg, wparam, lparam);
            own_caret_start(hwnd);
            r
        }
        WM_KILLFOCUS if own => {
            // EDIT がカーソルを壊すため、隠した印も消す（戻さない）。
            own_caret_stop(hwnd, false);
            call_edit_original(hwnd, msg, wparam, lparam)
        }
        _ => {
            if own && EDIT_REDRAW_AFTER.contains(&msg) && GetFocus() == hwnd {
                // 入力の直後は、カーソルを表示する（点滅の周期を、入力から数え直す）。
                OWN_CARET.with(|c| c.set((c.get().0, true)));
                SetTimer(hwnd, CARET_TIMER, GetCaretBlinkTime(), None);
            }
            let r = call_edit_original(hwnd, msg, wparam, lparam);
            if EDIT_REDRAW_AFTER.contains(&msg) {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                UpdateWindow(hwnd);
            }
            r
        }
    }
}

pub(crate) fn scale(px: i32, dpi: u32) -> i32 {
    px * dpi as i32 / 96
}

/// 寸法（96 DPI の画素）: 余白、入力欄の高さ、行の高さ、状態の行の高さ、幅。
const PAD: i32 = 8;
const INPUT_H: i32 = 30;
const ROW_H: i32 = 26;
const STATUS_H: i32 = 24;
const WIDTH: i32 = 680;

/// 入力欄を含む上の帯の高さ（候補の一覧の上端）。
fn band_height(dpi: u32) -> i32 {
    scale(PAD + INPUT_H + PAD, dpi)
}

fn window_size(dpi: u32) -> (i32, i32) {
    let h = PAD + INPUT_H + PAD + ROW_H * ROWS.len() as i32 + PAD + STATUS_H + PAD;
    (scale(WIDTH, dpi), scale(h, dpi))
}

unsafe fn make_font(dpi: u32) -> HFONT {
    let face = wide("Yu Gothic UI");
    CreateFontW(
        -scale(15, dpi),
        0,
        0,
        0,
        FW_NORMAL as i32,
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

/// 状態を、ウィンドウに適用する。 結果の HRESULT を返す。
unsafe fn apply(hwnd: HWND, s: State, dpi: u32) -> Hr {
    // タイトル バーの有無（製品の `[ui.window] title_bar` に相当）。
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let want = if s.caption {
        style | WS_CAPTION | WS_SYSMENU
    } else {
        style & !(WS_CAPTION | WS_SYSMENU)
    };
    if want != style {
        SetWindowLongPtrW(hwnd, GWL_STYLE, want as isize);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
    let set = |attr: i32, value: i32| -> i32 {
        DwmSetWindowAttribute(
            hwnd,
            attr as u32,
            (&raw const value).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };
    let corner = match s.corner {
        Corner::Default => DWMWCP_DEFAULT,
        Corner::Round => DWMWCP_ROUND,
        Corner::RoundSmall => DWMWCP_ROUNDSMALL,
        Corner::DoNotRound => DWMWCP_DONOTROUND,
    };
    let backdrop = match s.backdrop {
        Backdrop::None => DWMSBT_NONE,
        Backdrop::Mica => DWMSBT_MAINWINDOW,
        Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
        Backdrop::Tabbed => DWMSBT_TABBEDWINDOW,
    };
    Hr {
        corner: set(DWMWA_WINDOW_CORNER_PREFERENCE, corner),
        dark: set(
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            i32::from(s.theme == Theme::Dark),
        ),
        backdrop: set(DWMWA_SYSTEMBACKDROP_TYPE, backdrop),
        extend: {
            // 透かす方法は、フレームをクライアント領域の全体に広げる（すべての辺を -1）。 入力欄の帯を外す方法は、
            // 下の辺からだけ、帯の下までを広げる。
            let m = if s.mode == Mode::Opaque { 0 } else { -1 };
            let margins = if s.mode != Mode::Opaque && s.edit == EditMode::Band {
                MARGINS {
                    cxLeftWidth: 0,
                    cxRightWidth: 0,
                    cyTopHeight: 0,
                    cyBottomHeight: window_size(dpi).1 - band_height(dpi),
                }
            } else {
                MARGINS {
                    cxLeftWidth: m,
                    cxRightWidth: m,
                    cyTopHeight: m,
                    cyBottomHeight: m,
                }
            };
            DwmExtendFrameIntoClientArea(hwnd, &margins)
        },
    }
}

unsafe fn layout(app: &App) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(app.hwnd, &mut rc);
    let d = app.dpi;
    SetWindowPos(
        app.edit,
        std::ptr::null_mut(),
        scale(PAD, d),
        scale(PAD, d),
        rc.right - scale(PAD * 2, d),
        scale(INPUT_H, d),
        SWP_NOZORDER,
    );
}

fn status_text(app: &App) -> String {
    let s = app.state;
    format!(
        "{} | hr corner={:#x} dark={:#x} backdrop={:#x} extend={:#x} | F1 角 F2 テーマ F3 背景 F4 描画 F5 タイトル F6 入力欄 F7 不透明度 F8 一覧 F9 余白 F11 文字 F12 選択 Esc 終了",
        s.name(),
        app.hr.corner,
        app.hr.dark,
        app.hr.backdrop,
        app.hr.extend
    )
}

/// 1 行ぶんの文字（名前とパス）を、描画の方法で描く。
unsafe fn draw_line(
    hdc: HDC,
    theme_handle: isize,
    mode: Mode,
    text: &str,
    rc: RECT,
    color: COLORREF,
) {
    let mut r = rc;
    let w: Vec<u16> = text.encode_utf16().collect();
    let flags = DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
    if mode == Mode::GlassTheme && theme_handle != 0 {
        let mut opts: DTTOPTS = std::mem::zeroed();
        opts.dwSize = std::mem::size_of::<DTTOPTS>() as u32;
        opts.dwFlags = DTT_COMPOSITED | DTT_TEXTCOLOR;
        opts.crText = color;
        DrawThemeTextEx(
            theme_handle,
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

/// 候補と状態の行を描く（入力欄の領域を除く）。
unsafe fn paint_content(app: &App, hdc: HDC, rc: RECT, buffer: isize) {
    let p = palette(app.state.theme);
    let d = app.dpi;
    let mode = app.state.mode;
    // 背景: 透かす方法は黒（DWM のフレームの領域では、黒がアルファ 0 として扱われる想定）。
    let bg_brush = if mode == Mode::Opaque {
        CreateSolidBrush(p.bg)
    } else {
        GetStockObject(BLACK_BRUSH) as HBRUSH
    };
    FillRect(hdc, &rc, bg_brush);
    if mode == Mode::Opaque {
        DeleteObject(bg_brush as HGDIOBJ);
    } else if app.state.edit == EditMode::Band {
        // 透かさない帯は、背景の色で塗り、不透明にする。
        let band = RECT {
            bottom: band_height(d),
            ..rc
        };
        let b = CreateSolidBrush(p.bg);
        FillRect(hdc, &band, b);
        DeleteObject(b as HGDIOBJ);
        if buffer != 0 {
            BufferedPaintSetAlpha(buffer, &band, 255);
        }
    }
    let old_font = SelectObject(hdc, app.font as HGDIOBJ);
    SetBkMode(hdc, TRANSPARENT as i32);
    let theme_handle = if mode == Mode::GlassTheme {
        OpenThemeData(app.hwnd, wide("WINDOW").as_ptr())
    } else {
        0
    };
    let top = scale(PAD + INPUT_H + PAD, d);
    let row_h = scale(ROW_H, d);
    let name_w = (rc.right - rc.left) * 2 / 5;
    let s = app.state;
    // PoC-17: 面の半透明（テーマの描画で、バッファーがあるときだけ）。 マージンを先に塗り、一覧と状態の行を上に塗る。
    let layered = mode == Mode::GlassTheme && buffer != 0 && s.edit != EditMode::Band;
    let list_rc = RECT {
        left: rc.left + scale(PAD, d),
        top,
        right: rc.right - scale(PAD, d),
        bottom: top + row_h * ROWS.len() as i32,
    };
    let sy0 = top + row_h * ROWS.len() as i32 + scale(PAD, d);
    let status_area = RECT {
        left: rc.left + scale(PAD, d),
        top: sy0,
        right: rc.right - scale(PAD, d),
        bottom: sy0 + scale(STATUS_H, d),
    };
    if layered {
        if s.margin_opacity > 0 {
            fill_premult(buffer, &rc, &rc, p.bg, pct_alpha(s.margin_opacity));
        }
        if s.list_opacity > 0 {
            fill_premult(buffer, &rc, &list_rc, p.bg, pct_alpha(s.list_opacity));
            fill_premult(buffer, &rc, &status_area, p.bg, pct_alpha(s.list_opacity));
        } else if s.margin_opacity > 0 {
            fill_premult(buffer, &rc, &list_rc, rgb(0, 0, 0), 0);
            fill_premult(buffer, &rc, &status_area, rgb(0, 0, 0), 0);
        }
    }
    let matte_lines = layered && s.list_text == ListText::Matte;
    let mut lines: Vec<(String, RECT, COLORREF)> = Vec::new();
    for (i, (name, dir)) in ROWS.iter().enumerate() {
        let y = top + row_h * i as i32;
        let row = RECT {
            left: rc.left + scale(PAD, d),
            top: y,
            right: rc.right - scale(PAD, d),
            bottom: y + row_h,
        };
        let selected = i == SELECTED_ROW;
        if selected && layered && s.sel_opacity < 100 {
            fill_premult(buffer, &rc, &row, p.sel_bg, pct_alpha(s.sel_opacity));
        } else if selected {
            let b = CreateSolidBrush(p.sel_bg);
            FillRect(hdc, &row, b);
            DeleteObject(b as HGDIOBJ);
            if buffer != 0 {
                // 透かす方法では、選択の面を不透明にする（文字は、テーマの描画がアルファを付ける）。
                BufferedPaintSetAlpha(buffer, &row, 255);
            }
        }
        let fg = if selected { p.sel_fg } else { p.fg };
        let name_rc = RECT {
            left: row.left + scale(6, d),
            right: row.left + name_w,
            ..row
        };
        let dir_rc = RECT {
            left: row.left + name_w + scale(8, d),
            right: row.right - scale(6, d),
            ..row
        };
        let dir_color = if selected { fg } else { p.dim };
        if matte_lines {
            lines.push(((*name).to_string(), name_rc, fg));
            lines.push(((*dir).to_string(), dir_rc, dir_color));
        } else {
            draw_line(hdc, theme_handle, mode, name, name_rc, fg);
            draw_line(hdc, theme_handle, mode, dir, dir_rc, dir_color);
        }
    }
    let sy = top + row_h * ROWS.len() as i32 + scale(PAD, d);
    let status_rc = RECT {
        left: rc.left + scale(PAD, d),
        top: sy,
        right: rc.right - scale(PAD, d),
        bottom: sy + scale(STATUS_H, d),
    };
    if matte_lines {
        lines.push((status_text(app), status_rc, p.dim));
        matte_text(buffer, &rc, app.font, &lines);
    } else {
        draw_line(hdc, theme_handle, mode, &status_text(app), status_rc, p.dim);
    }
    if theme_handle != 0 {
        CloseThemeData(theme_handle);
    }
    SelectObject(hdc, old_font);
}

unsafe fn on_paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let start = Instant::now();
    with_app(|app| {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        if app.state.mode == Mode::GlassTheme {
            // 透明（アルファ 0）で消した、上から下の DIB に描いてから、画面に写す。
            let params = BP_PAINTPARAMS {
                cbSize: std::mem::size_of::<BP_PAINTPARAMS>() as u32,
                dwFlags: BPPF_ERASE,
                ..Default::default()
            };
            let mut mem: HDC = std::ptr::null_mut();
            let buffer = BeginBufferedPaint(hdc, &rc, BPBF_TOPDOWNDIB, &params, &mut mem);
            if buffer != 0 {
                paint_content(app, mem, rc, buffer);
                EndBufferedPaint(buffer, 1);
            } else {
                paint_content(app, hdc, rc, 0);
            }
        } else {
            paint_content(app, hdc, rc, 0);
        }
        let us = start.elapsed().as_micros() as u64;
        app.paint_us.push((app.state.mode, us));
    });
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
            // 入力欄は、どの方法でも、不透明の背景で描く（EDIT はアルファを書かない）。 `Matte` の描かせ方の間は、
            // 背景を黒か白にする（文字の不透明度を、2 枚の差から求めるため）。
            let hdc = wparam as HDC;
            let pass = MATTE_PASS.with(std::cell::Cell::get);
            with_app(|app| {
                let p = palette(app.state.theme);
                SetTextColor(hdc, p.fg);
                match pass {
                    1 => {
                        SetBkColor(hdc, rgb(0, 0, 0));
                        GetStockObject(BLACK_BRUSH) as LRESULT
                    }
                    2 => {
                        SetBkColor(hdc, rgb(0xFF, 0xFF, 0xFF));
                        GetStockObject(WHITE_BRUSH) as LRESULT
                    }
                    _ => {
                        SetBkColor(hdc, p.bg);
                        app.edit_brush as LRESULT
                    }
                }
            })
            .unwrap_or(0)
        }
        WM_DPICHANGED => {
            let dpi = (wparam & 0xFFFF) as u32;
            let suggested = &*(lparam as *const RECT);
            with_app(|app| {
                app.dpi = dpi;
                DeleteObject(app.font as HGDIOBJ);
                app.font = make_font(dpi);
                SendMessageW(app.edit, WM_SETFONT, app.font as usize, 1);
            });
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER,
            );
            with_app(|app| layout(app));
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 状態を変えて、描き直す。
unsafe fn set_state(s: State) {
    let (hwnd, dpi) = with_app(|app| (app.hwnd, app.dpi)).unwrap_or((std::ptr::null_mut(), 96));
    let hr = apply(hwnd, s, dpi);
    // タイトル バーの有無で、クライアント領域の大きさが変わらないよう、ウィンドウの大きさを求め直す。
    let (w, h) = window_size(dpi);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    AdjustWindowRectExForDpi(
        &mut r,
        GetWindowLongPtrW(hwnd, GWL_STYLE) as u32,
        0,
        WS_EX_TOOLWINDOW,
        dpi,
    );
    SetWindowPos(
        hwnd,
        std::ptr::null_mut(),
        0,
        0,
        r.right - r.left,
        r.bottom - r.top,
        SWP_NOMOVE | SWP_NOZORDER,
    );
    let transition = with_app(|app| {
        let before = own_caret(&app.state);
        app.state = s;
        app.hr = hr;
        DeleteObject(app.edit_brush as HGDIOBJ);
        app.edit_brush = CreateSolidBrush(palette(s.theme).bg);
        layout(app);
        InvalidateRect(app.edit, std::ptr::null(), 1);
        (app.edit, before, own_caret(&s))
    });
    // 描き方の切り替えで、自分で描くカーソルを始める、またはやめる（入力先が入力欄のときだけ）。
    if let Some((edit, before, after)) = transition
        && GetFocus() == edit
        && before != after
    {
        if after {
            own_caret_start(edit);
        } else {
            own_caret_stop(edit, true);
        }
    }
    InvalidateRect(hwnd, std::ptr::null(), 1);
    UpdateWindow(hwnd);
}

fn next_state(s: State, key: u16) -> State {
    let mut n = s;
    match key {
        VK_F1 => {
            n.corner = match s.corner {
                Corner::Default => Corner::Round,
                Corner::Round => Corner::RoundSmall,
                Corner::RoundSmall => Corner::DoNotRound,
                Corner::DoNotRound => Corner::Default,
            }
        }
        VK_F2 => {
            n.theme = if s.theme == Theme::Light {
                Theme::Dark
            } else {
                Theme::Light
            }
        }
        VK_F3 => {
            n.backdrop = match s.backdrop {
                Backdrop::None => Backdrop::Mica,
                Backdrop::Mica => Backdrop::Acrylic,
                Backdrop::Acrylic => Backdrop::Tabbed,
                Backdrop::Tabbed => Backdrop::None,
            }
        }
        VK_F4 => {
            n.mode = match s.mode {
                Mode::Opaque => Mode::GlassGdi,
                Mode::GlassGdi => Mode::GlassTheme,
                Mode::GlassTheme => Mode::Opaque,
            }
        }
        VK_F5 => n.caption = !s.caption,
        VK_F6 => {
            n.edit = match s.edit {
                EditMode::Plain => EditMode::Buffered,
                EditMode::Buffered => EditMode::Band,
                EditMode::Band => EditMode::Uniform,
                EditMode::Uniform => EditMode::Matte,
                EditMode::Matte => EditMode::Plain,
            }
        }
        VK_F7 => {
            n.opacity = match s.opacity {
                50 => 70,
                70 => 85,
                _ => 50,
            }
        }
        VK_F8 => {
            n.list_opacity = match s.list_opacity {
                0 => 50,
                50 => 85,
                _ => 0,
            }
        }
        VK_F9 => n.margin_opacity = if s.margin_opacity == 0 { 50 } else { 0 },
        VK_F11 => {
            n.list_text = match s.list_text {
                ListText::Theme => ListText::Matte,
                ListText::Matte => ListText::Theme,
            }
        }
        VK_F12 => n.sel_opacity = if s.sel_opacity == 100 { 60 } else { 100 },
        _ => {}
    }
    n
}

unsafe fn create_window(initial: State) -> Option<HWND> {
    let class = wide("PocWin11Look");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide("poc-win11look").as_ptr(),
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
    let edit_class = wide("EDIT");
    let edit = CreateWindowExW(
        0,
        edit_class.as_ptr(),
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
    let original = SetWindowLongPtrW(
        edit,
        windows_sys::Win32::UI::WindowsAndMessaging::GWLP_WNDPROC,
        {
            let proc_ptr: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                edit_proc;
            proc_ptr as usize as isize
        },
    );
    EDIT_ORIGINAL.with(|c| c.set(original));
    let font = make_font(dpi);
    SendMessageW(edit, WM_SETFONT, font as usize, 1);
    SetWindowTextW(edit, wide("note").as_ptr());
    let (w, h) = window_size(dpi);
    let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    SetWindowPos(
        hwnd,
        std::ptr::null_mut(),
        (sw - w) / 2,
        (sh - h) / 3,
        w,
        h,
        SWP_NOZORDER,
    );
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            hwnd,
            edit,
            state: initial,
            hr: Hr::default(),
            font,
            edit_brush: CreateSolidBrush(palette(initial.theme).bg),
            dpi,
            paint_us: Vec::new(),
            edit_us: Vec::new(),
        })
    });
    with_app(|app| layout(app));
    ShowWindow(hwnd, SW_SHOW);
    // Mica は、アクティブなウィンドウでだけ描かれるため、前面にする。
    SetForegroundWindow(hwnd);
    SetFocus(edit);
    set_state(initial);
    Some(hwnd)
}

/// 自動の撮影で使う組み合わせ（40 件）。 非アクティブの撮影（6 件）を合わせて、46 枚を撮る。
fn auto_states() -> Vec<State> {
    let base = State {
        corner: Corner::Round,
        theme: Theme::Light,
        backdrop: Backdrop::None,
        mode: Mode::Opaque,
        caption: false,
        edit: EditMode::Plain,
        opacity: 70,
        list_opacity: 0,
        margin_opacity: 0,
        sel_opacity: 100,
        list_text: ListText::Theme,
    };
    let mut v = Vec::new();
    for corner in [
        Corner::Default,
        Corner::Round,
        Corner::RoundSmall,
        Corner::DoNotRound,
    ] {
        v.push(State { corner, ..base });
    }
    for theme in [Theme::Light, Theme::Dark] {
        for backdrop in [
            Backdrop::None,
            Backdrop::Mica,
            Backdrop::Acrylic,
            Backdrop::Tabbed,
        ] {
            for mode in [Mode::Opaque, Mode::GlassGdi, Mode::GlassTheme] {
                v.push(State {
                    theme,
                    backdrop,
                    mode,
                    ..base
                });
            }
        }
    }
    for theme in [Theme::Light, Theme::Dark] {
        v.push(State {
            corner: Corner::Default,
            theme,
            backdrop: Backdrop::Mica,
            mode: Mode::GlassTheme,
            caption: true,
            edit: EditMode::Plain,
            opacity: 70,
            list_opacity: 0,
            margin_opacity: 0,
            sel_opacity: 100,
            list_text: ListText::Theme,
        });
    }
    // 入力欄の対策（透かす方法で、入力した文字が見えるか）。
    for theme in [Theme::Light, Theme::Dark] {
        for edit in [EditMode::Buffered, EditMode::Band] {
            v.push(State {
                theme,
                backdrop: Backdrop::Mica,
                mode: Mode::GlassTheme,
                edit,
                ..base
            });
        }
    }
    // タイトル バーの表示（製品と同じ `WS_CAPTION | WS_SYSMENU`）と、modern の既定の角、入力欄の帯の組み合わせ。
    // 背景の素材がない場合は、製品の従来の描画（不透明）にする。
    for theme in [Theme::Light, Theme::Dark] {
        for backdrop in [Backdrop::None, Backdrop::Mica, Backdrop::Acrylic] {
            v.push(State {
                corner: Corner::Round,
                theme,
                backdrop,
                mode: if backdrop == Backdrop::None {
                    Mode::Opaque
                } else {
                    Mode::GlassTheme
                },
                caption: true,
                edit: EditMode::Band,
                opacity: 70,
                list_opacity: 0,
                margin_opacity: 0,
                sel_opacity: 100,
                list_text: ListText::Theme,
            });
        }
    }
    v
}

/// PoC-17 の組み合わせ（42 件）: テーマ 2 × 素材 3 ×（`buffered` 1 + `uniform` 3 + `matte` 3）。
fn poc17_states() -> Vec<State> {
    let mut v = Vec::new();
    for theme in [Theme::Light, Theme::Dark] {
        for backdrop in [Backdrop::Mica, Backdrop::Acrylic, Backdrop::Tabbed] {
            let base = State {
                corner: Corner::Round,
                theme,
                backdrop,
                mode: Mode::GlassTheme,
                caption: false,
                edit: EditMode::Buffered,
                opacity: 100,
                list_opacity: 0,
                margin_opacity: 0,
                sel_opacity: 100,
                list_text: ListText::Theme,
            };
            v.push(base);
            for edit in [EditMode::Uniform, EditMode::Matte] {
                for opacity in [50, 70, 85] {
                    v.push(State {
                        edit,
                        opacity,
                        ..base
                    });
                }
            }
        }
    }
    v
}

/// PoC-17 の一覧とマージンの組み合わせ（28 件）: テーマ 2 × 素材 2（Mica、Mica Alt）× 一覧の指定 7。 入力欄は
/// `matte` の 70 %。 一覧の指定は（一覧、マージン、選択の不透明度、文字の重ね方）。
fn poc17_list_states() -> Vec<State> {
    let specs = [
        (50, 0, 100, ListText::Theme),
        (50, 0, 100, ListText::Matte),
        (85, 50, 100, ListText::Theme),
        (85, 50, 100, ListText::Matte),
        (50, 50, 60, ListText::Theme),
        (50, 50, 60, ListText::Matte),
        (0, 50, 100, ListText::Theme),
    ];
    let mut v = Vec::new();
    for theme in [Theme::Light, Theme::Dark] {
        for backdrop in [Backdrop::Mica, Backdrop::Tabbed] {
            for (list_opacity, margin_opacity, sel_opacity, list_text) in specs {
                v.push(State {
                    corner: Corner::Round,
                    theme,
                    backdrop,
                    mode: Mode::GlassTheme,
                    caption: false,
                    edit: EditMode::Matte,
                    opacity: 70,
                    list_opacity,
                    margin_opacity,
                    sel_opacity,
                    list_text,
                });
            }
        }
    }
    v
}

/// 1 つの組み合わせの中で撮る状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shot {
    /// 入力した後のまま。
    Normal,
    /// 入力欄の文字をすべて選択した状態。
    Selected,
    /// カーソルを、入力欄の末尾に置いた状態。
    CaretEnd,
    /// カーソルを、末尾から先頭へ移した状態（末尾に跡が残らないかを見る）。
    CaretStart,
    /// 別のウィンドウを前面にした状態。
    Inactive,
}

impl Shot {
    fn name(self) -> &'static str {
        match self {
            Shot::Normal => "normal",
            Shot::Selected => "selected",
            Shot::CaretEnd => "caret_end",
            Shot::CaretStart => "caret_start",
            Shot::Inactive => "inactive",
        }
    }

    /// ファイル名の末尾（`Normal` は付けない）。
    fn suffix(self) -> String {
        if self == Shot::Normal {
            String::new()
        } else {
            format!("_{}", self.name())
        }
    }
}

/// 撮影の組。 `Poc16` は PoC-16 の 46 枚、`Poc17` は入力欄の半透明の比較、`Poc17List` は一覧とマージンの半透明。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShotSet {
    Poc16,
    Poc17,
    Poc17List,
}

/// 非アクティブのときの見え方も撮る組み合わせか。 PoC-16: 背景の素材があり、テーマの描画で、対策なしの入力欄。
/// PoC-17: 半透明の描き方の 70 % と、比べる基準の `buffered`（Mica だけ）。
fn shoot_inactive(set: ShotSet, s: &State) -> bool {
    match set {
        ShotSet::Poc16 => {
            s.backdrop != Backdrop::None
                && s.mode == Mode::GlassTheme
                && s.edit == EditMode::Plain
                && !s.caption
        }
        ShotSet::Poc17 => {
            s.backdrop == Backdrop::Mica && (s.edit == EditMode::Buffered || s.opacity == 70)
        }
        ShotSet::Poc17List => false,
    }
}

/// 文字を選択した状態も撮る組み合わせか（PoC-17 の 70 % と `buffered`）。
fn shoot_selected(set: ShotSet, s: &State) -> bool {
    set == ShotSet::Poc17 && (s.edit == EditMode::Buffered || s.opacity == 70)
}

/// 指定の時間、メッセージを処理する（DWM の反映を待つ）。 終了の要求があれば偽。
pub(crate) unsafe fn pump_for(d: Duration) -> bool {
    let until = Instant::now() + d;
    let mut msg: MSG = std::mem::zeroed();
    while Instant::now() < until {
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT {
                return false;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// 画面の矩形を撮り、BMP（32 bpp、上から下）に保存する。
pub(crate) unsafe fn capture(r: RECT, path: &Path) -> std::io::Result<()> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let screen = GetDC(std::ptr::null_mut());
    let mem = CreateCompatibleDC(screen);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(
        mem,
        &bmi,
        DIB_RGB_COLORS,
        &mut bits,
        std::ptr::null_mut(),
        0,
    );
    let old = SelectObject(mem, bmp as HGDIOBJ);
    BitBlt(mem, 0, 0, w, h, screen, r.left, r.top, SRCCOPY);
    GdiFlush();
    let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
    SelectObject(mem, old);
    DeleteObject(bmp as HGDIOBJ);
    DeleteDC(mem);
    ReleaseDC(std::ptr::null_mut(), screen);
    let data_len = (w * h * 4) as u32;
    let mut buf = Vec::with_capacity(54 + data_len as usize);
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&(54 + data_len).to_le_bytes());
    buf.extend_from_slice(&[0; 4]);
    buf.extend_from_slice(&54u32.to_le_bytes());
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&w.to_le_bytes());
    buf.extend_from_slice(&(-h).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&[0; 24]);
    for p in px {
        buf.extend_from_slice(&(p | 0xFF00_0000).to_le_bytes());
    }
    std::fs::write(path, buf)
}

/// ウィンドウの見た目の範囲（DWM の枠を含む。 得られなければウィンドウの矩形）を、`margin` だけ広げる。
pub(crate) unsafe fn shot_rect(hwnd: HWND, margin: i32) -> RECT {
    let mut r: RECT = std::mem::zeroed();
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        (&raw mut r).cast(),
        std::mem::size_of::<RECT>() as u32,
    );
    if hr < 0 {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r);
    }
    RECT {
        left: r.left - margin,
        top: r.top - margin,
        right: r.right + margin,
        bottom: r.bottom + margin,
    }
}

pub(crate) fn reg_dword(
    root: windows_sys::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
) -> Option<u32> {
    let (k, v) = (wide(key), wide(value));
    let mut data: u32 = 0;
    let mut size = 4u32;
    // SAFETY: 出力先は 4 バイトの領域で、大きさを渡している。
    let rc = unsafe {
        RegGetValueW(
            root,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut data).cast(),
            &mut size,
        )
    };
    (rc == 0).then_some(data)
}

pub(crate) fn reg_string(
    root: windows_sys::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
) -> Option<String> {
    let (k, v) = (wide(key), wide(value));
    let mut buf = [0u16; 128];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: 出力先は `buf` で、バイト数を渡している。
    let rc = unsafe {
        RegGetValueW(
            root,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if rc != 0 {
        return None;
    }
    let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub(crate) fn environment(dpi: u32) -> String {
    let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let mut s = String::new();
    let _ = writeln!(
        s,
        "os_build: {}.{}",
        reg_string(HKEY_LOCAL_MACHINE, nt, "CurrentBuildNumber").unwrap_or_default(),
        reg_dword(HKEY_LOCAL_MACHINE, nt, "UBR").map_or(String::new(), |u| u.to_string())
    );
    let _ = writeln!(
        s,
        "display_version: {}",
        reg_string(HKEY_LOCAL_MACHINE, nt, "DisplayVersion").unwrap_or_default()
    );
    let _ = writeln!(s, "dpi: {dpi}");
    let _ = writeln!(
        s,
        "apps_use_light_theme: {:?}",
        reg_dword(HKEY_CURRENT_USER, personalize, "AppsUseLightTheme")
    );
    let _ = writeln!(
        s,
        "enable_transparency: {:?}",
        reg_dword(HKEY_CURRENT_USER, personalize, "EnableTransparency")
    );
    s
}

pub(crate) fn median(mut v: Vec<u64>) -> u64 {
    if v.is_empty() {
        return 0;
    }
    v.sort_unstable();
    v[v.len() / 2]
}

/// 既定の出力先。 表示倍率と Windows のテーマから名前を付ける（例: `poc16_150_light`）。
fn default_out_dir(set: ShotSet, dpi: u32) -> PathBuf {
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let theme = match reg_dword(HKEY_CURRENT_USER, personalize, "AppsUseLightTheme") {
        Some(0) => "dark",
        _ => "light",
    };
    let prefix = match set {
        ShotSet::Poc16 => "poc16",
        ShotSet::Poc17 => "poc17",
        ShotSet::Poc17List => "poc17list",
    };
    PathBuf::from(format!(
        r"dist\verify\poc\{prefix}_{}_{theme}",
        dpi * 100 / 96
    ))
}

/// 非アクティブの撮影で、前面にする小さいウィンドウを作る（撮影の範囲に重ならない、画面の右下の隅）。
unsafe fn create_decoy() -> HWND {
    let class = wide("STATIC");
    let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide("decoy").as_ptr(),
        WS_POPUP | WS_VISIBLE,
        sw - 40,
        sh - 40,
        8,
        8,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null(),
    )
}

/// 入力欄に、文字を 1 つずつ送る（キー入力と同じ `WM_CHAR` の経路で、描き直しを確かめる）。
unsafe fn type_into_edit(text: &str) {
    let Some(edit) = with_app(|app| app.edit) else {
        return;
    };
    // `SetWindowTextW` は、カーソルを先頭に置くため、末尾に移してから送る。
    let end = SendMessageW(edit, 0x000E /* WM_GETTEXTLENGTH */, 0, 0) as usize;
    SendMessageW(edit, 0x00B1 /* EM_SETSEL */, end, end as isize);
    for u in text.encode_utf16() {
        SendMessageW(edit, 0x0102 /* WM_CHAR */, u as usize, 0);
    }
}

unsafe fn run_auto(set: ShotSet, out: Option<PathBuf>) -> Result<(), String> {
    let states = match set {
        ShotSet::Poc16 => auto_states(),
        ShotSet::Poc17 => poc17_states(),
        ShotSet::Poc17List => poc17_list_states(),
    };
    let hwnd = create_window(states[0]).ok_or("ウィンドウを作れない")?;
    let dpi = with_app(|app| app.dpi).unwrap_or(96);
    let out = out.unwrap_or_else(|| default_out_dir(set, dpi));
    std::fs::create_dir_all(&out).map_err(|e| format!("出力先を作れない: {e}"))?;
    let decoy = create_decoy();
    // 撮影の時点で、前面のウィンドウが想定（アクティブは自分、非アクティブは補助のウィンドウ）と違った件数。
    // 撮影の間に、ほかのアプリが前面に来ると、見え方が変わるため、結果を読む前に確かめる。
    let mut foreground_mismatch = 0usize;
    if !pump_for(Duration::from_millis(800)) {
        return Err("中断された".into());
    }
    let mut csv = String::from(
        "file,corner,theme,backdrop,mode,edit,opacity,title,active,shot,foreground,hr_corner,hr_dark,hr_backdrop,hr_extend,paint_us_median,edit_us_median\n",
    );
    for s in &states {
        with_app(|app| {
            app.paint_us.clear();
            app.edit_us.clear();
            // PoC-17 は、日本語の文字の縁も見るため、かなと漢字を含める。
            let text = if set != ShotSet::Poc16 {
                "日本語 note"
            } else {
                "note"
            };
            SetWindowTextW(app.edit, wide(text).as_ptr());
        });
        set_state(*s);
        SetForegroundWindow(hwnd);
        // 入力先を入力欄にする。 入力先がないと、EDIT は選択を表示せず、カーソルも出ない（PoC-17 の 1 回目）。
        if let Some(edit) = with_app(|app| app.edit) {
            SetFocus(edit);
        }
        type_into_edit("pad");
        // 描画の時間を集めるため、数回描き直す。
        for _ in 0..5 {
            InvalidateRect(hwnd, std::ptr::null(), 1);
            UpdateWindow(hwnd);
        }
        if !pump_for(Duration::from_millis(700)) {
            return Err("中断された".into());
        }
        let margin = scale(16, dpi);
        // 入力欄の描画の時間を集めるため、入力欄も数回描き直す。
        if let Some(edit) = with_app(|app| app.edit) {
            for _ in 0..5 {
                InvalidateRect(edit, std::ptr::null(), 0);
                UpdateWindow(edit);
            }
        }
        let (hr, us, edit_us) = with_app(|app| {
            (
                app.hr,
                median(app.paint_us.iter().map(|(_, u)| *u).collect()),
                median(app.edit_us.clone()),
            )
        })
        .unwrap_or_default();
        // 撮る状態。 選択とカーソルは、アクティブのときだけ撮る。 カーソルは、末尾に置いて撮った後、先頭へ移して撮る
        // （末尾に、古いカーソルの跡が残らないかを見る）。
        let mut shots: Vec<Shot> = vec![Shot::Normal];
        if shoot_selected(set, s) {
            shots.push(Shot::Selected);
            // カーソルは、素材によらないため、Mica だけで撮る（撮影の枚数を抑える）。
            if s.backdrop == Backdrop::Mica {
                shots.extend([Shot::CaretEnd, Shot::CaretStart]);
            }
        }
        if shoot_inactive(set, s) && !decoy.is_null() {
            shots.push(Shot::Inactive);
        }
        for &shot in &shots {
            let active = shot != Shot::Inactive;
            if let Some(edit) = with_app(|app| app.edit) {
                // EM_SETSEL（0x00B1）は、入力の後の描き直しの対象で、自分で描くカーソルを、表示の状態から点滅し直す。
                let len = SendMessageW(edit, 0x000E /* WM_GETTEXTLENGTH */, 0, 0);
                let sel = match shot {
                    Shot::Selected => Some((0, -1)),
                    Shot::CaretEnd => Some((len as usize, len)),
                    Shot::CaretStart => Some((0, 0)),
                    _ => None,
                };
                if let Some((from, to)) = sel {
                    SendMessageW(edit, 0x00B1, from, to);
                    InvalidateRect(edit, std::ptr::null(), 0);
                    UpdateWindow(edit);
                    // カーソルの点滅（既定 530 ms）より短く待ち、表示の状態で撮る。
                    if !pump_for(Duration::from_millis(150)) {
                        return Err("中断された".into());
                    }
                }
            }
            if !active {
                // 別のウィンドウを前面にし、非アクティブの見え方（Mica は単色になる見込み）を撮る。 同じスレッドの
                // ウィンドウなので、`SetActiveWindow` でも切り替える（前面の切り替えが制限で失敗する場合に備える）。
                SetForegroundWindow(decoy);
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow(decoy);
                if !pump_for(Duration::from_millis(700)) {
                    return Err("中断された".into());
                }
            }
            let suffix = shot.suffix();
            let file = format!("{}{suffix}.bmp", s.name());
            // 撮影の時点で前面にあるウィンドウ（指定が効いたかを、結果の差と合わせて確かめるため）。
            let fg = windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
            let foreground = if fg == hwnd {
                "self"
            } else if fg == decoy {
                "decoy"
            } else if fg.is_null() {
                "none"
            } else {
                "other"
            };
            if foreground != if active { "self" } else { "decoy" } {
                foreground_mismatch += 1;
            }
            capture(shot_rect(hwnd, margin), &out.join(&file))
                .map_err(|e| format!("{file} を書けない: {e}"))?;
            let _ = writeln!(
                csv,
                "{file},{},{},{},{},{},{},{},{},{},{foreground},{:#x},{:#x},{:#x},{:#x},{us},{edit_us}",
                corner_name(s.corner),
                if s.theme == Theme::Dark {
                    "dark"
                } else {
                    "light"
                },
                backdrop_name(s.backdrop),
                mode_name(s.mode),
                edit_name(s.edit),
                s.opacity,
                if s.caption { "caption" } else { "popup" },
                if active { "active" } else { "inactive" },
                shot.name(),
                hr.corner,
                hr.dark,
                hr.backdrop,
                hr.extend
            );
        }
    }
    if !decoy.is_null() {
        DestroyWindow(decoy);
    }
    let mut summary = environment(dpi);
    let _ = writeln!(summary, "out: {}", out.display());
    let _ = writeln!(summary, "foreground_mismatch: {foreground_mismatch}");
    let _ = writeln!(summary, "states: {}", states.len());
    let _ = writeln!(
        summary,
        "note: 撮影は、画面からの BitBlt。 背景の素材が写らない場合は、手動の確認で見え方を確かめる"
    );
    std::fs::write(out.join("shots.csv"), csv).map_err(|e| format!("shots.csv を書けない: {e}"))?;
    std::fs::write(out.join("summary.txt"), &summary)
        .map_err(|e| format!("summary.txt を書けない: {e}"))?;
    print!("{summary}");
    DestroyWindow(hwnd);
    // ウィンドウの破棄（`WM_DESTROY`）が置いた終了の要求（`WM_QUIT`）を取り除く。 残すと、続けて撮る組
    // （`--set poc17all`）の待ち（`pump_for`）が、中断と判断して止まる（PoC-17 の 2 回目の実行）。
    let mut msg: MSG = std::mem::zeroed();
    let quit = windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT;
    while PeekMessageW(&mut msg, std::ptr::null_mut(), quit, quit, PM_REMOVE) != 0 {}
    Ok(())
}

unsafe fn run_manual() {
    let initial = State {
        corner: Corner::Round,
        theme: Theme::Light,
        backdrop: Backdrop::Mica,
        mode: Mode::GlassTheme,
        caption: false,
        edit: EditMode::Plain,
        opacity: 70,
        list_opacity: 0,
        margin_opacity: 0,
        sel_opacity: 100,
        list_text: ListText::Theme,
    };
    if create_window(initial).is_none() {
        eprintln!("poc-win11look: ウィンドウを作れない");
        return;
    }
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        if msg.message == WM_KEYDOWN {
            let key = msg.wParam as u16;
            if key == VK_ESCAPE {
                let hwnd = with_app(|app| app.hwnd).unwrap_or(std::ptr::null_mut());
                DestroyWindow(hwnd);
                continue;
            }
            if matches!(
                key,
                VK_F1
                    | VK_F2
                    | VK_F3
                    | VK_F4
                    | VK_F5
                    | VK_F6
                    | VK_F7
                    | VK_F8
                    | VK_F9
                    | VK_F11
                    | VK_F12
            ) {
                if let Some(s) = with_app(|app| app.state) {
                    set_state(next_state(s, key));
                }
                continue;
            }
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// PoC の入口。 引数: `--auto`（自動の撮影）、`--set poc16|poc17`（撮影の組。 既定は poc16）、`--out DIR`
/// （出力先。 既定は、表示倍率とテーマから付けた `dist\verify\poc\<組>_<倍率>_<light|dark>`）。
pub fn main_entry() -> i32 {
    let mut auto = false;
    let mut out = None;
    let mut sets = vec![ShotSet::Poc16];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--auto" => auto = true,
            "--out" => out = args.next().map(PathBuf::from),
            "--set" => match args.next().as_deref() {
                Some("poc16") => sets = vec![ShotSet::Poc16],
                Some("poc17") => sets = vec![ShotSet::Poc17],
                Some("poc17list") => sets = vec![ShotSet::Poc17List],
                // PoC-17 の 2 つの組を続けて撮る（出力先は、組ごとの既定）。
                Some("poc17all") => sets = vec![ShotSet::Poc17, ShotSet::Poc17List],
                other => {
                    eprintln!(
                        "poc-win11look: --set には poc16、poc17、poc17list、poc17all のいずれかを指定する: {other:?}"
                    );
                    return 2;
                }
            },
            other => {
                eprintln!("poc-win11look: 未知の引数: {other}");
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
        // 組が 2 つ以上のときは、出力先の指定を使わず、組ごとの既定の出力先にする（同じ場所に重ねないため）。
        let several = sets.len() > 1;
        for set in sets {
            let dir = if several { None } else { out.clone() };
            // SAFETY: 組ごとに、ウィンドウを作り直す。
            if let Err(e) = unsafe { run_auto(set, dir) } {
                eprintln!("poc-win11look: {e}");
                return 1;
            }
        }
        0
    } else {
        // SAFETY: 同上。
        unsafe { run_manual() };
        0
    }
}
