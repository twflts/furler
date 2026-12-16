//! 入力欄（`EDIT`）の描画の横取りと、Furler が描くカーソル（`ui/13.7`、`13.15`、`13.18`）。
//!
//! 背景の素材を使う間、`EDIT` の `WM_PAINT` を横取りし、バッファ描画のバッファに `WM_PRINTCLIENT` で `EDIT` 自身に
//! 描かせて、アルファを付けて転送する（GDI はアルファを書かないため）。 半透明（`Matte`）では、黒と白の背景で 1 回ずつ
//! 描かせ、2 枚の差から文字の不透明度を求める（`furler_core::ui::compose`）。
//!
//! `EDIT` に描かせる間、親の `WM_CTLCOLOREDIT` が `App` を借りるため、ここでは `App` を借りない。 描き方と色は、
//! `look::sync_backdrop` が置く写し（`SNAPSHOT`）から読む。

use super::gdi::buffer_pixels;
use crate::sysdll::{BeginBufferedPaint, BufferedPaintSetAlpha, EndBufferedPaint};
use furler_core::ui::compose::{matte_rows, surface_pixel};
use furler_core::ui::layout::scale;
use furler_core::ui::style::{EditPaint, EditPlan};
use furler_core::ui::theme::Rgb;
use std::cell::Cell;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, BeginPaint, CreateBitmap, CreateSolidBrush, DeleteObject, EndPaint, FillRect,
    GetDC, GetStockObject, GetTextMetricsW, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect,
    PAINTSTRUCT, ReleaseDC, SelectObject, TEXTMETRICW, UpdateWindow, WHITE_BRUSH,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Controls::{BP_PAINTPARAMS, BPBF_TOPDOWNDIB, BPPF_ERASE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateCaret, GUITHREADINFO, GetCaretBlinkTime, GetCaretPos, GetClientRect, GetGUIThreadInfo,
    HideCaret, KillTimer, PRF_CLIENT, SPI_GETCARETWIDTH, SendMessageW, SetCaretPos, SetTimer,
    ShowCaret, SystemParametersInfoW, WM_ERASEBKGND, WM_GETFONT, WM_KILLFOCUS, WM_MOUSEMOVE,
    WM_PAINT, WM_PRINTCLIENT, WM_SETFOCUS, WM_TIMER,
};

/// `WM_MOUSEMOVE` の `wParam` の、左ボタンを押している印（`MK_LBUTTON`。 `windows-sys` の `Win32_System_SystemServices`
/// にある。 この値 1 つのために、依存の機能を増やさない）。
const MK_LBUTTON: usize = 0x0001;

/// カーソルの点滅のタイマー。 `EDIT` の内部のタイマーと重ならない値にする。
const CARET_TIMER: usize = 0x4655;

/// `EDIT` が、`WM_PAINT` を経ずに直接描くメッセージ（文字の入力、カーソルの移動、選択、IME、貼り付けなど）。 横取りの
/// 間は、これらの後に描き直させる（直接描いた部分は、アルファを持たないため）。 PoC-17 で確かめた一覧。
const REDRAW_AFTER: [u32; 17] = [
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

/// `Matte` の描かせ方。 親の `WM_CTLCOLOREDIT` が、背景の色を切り替える。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MattePass {
    /// 通常（入力ボックスの背景）。
    Normal,
    /// 黒の背景。
    Black,
    /// 白の背景。
    White,
}

/// 入力欄の描画に使う値の写し。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditLook {
    /// 描き方。
    pub plan: EditPlan,
    /// 入力ボックスの背景。
    pub fill: Rgb,
    /// カーソルの色。
    pub caret: Rgb,
    /// 入力ボックスの背景のブラシ（`App` が持つ）。
    pub brush: HBRUSH,
    /// モニターの DPI。
    pub dpi: u32,
}

thread_local! {
    static PASS: Cell<MattePass> = const { Cell::new(MattePass::Normal) };
    static SNAPSHOT: Cell<Option<EditLook>> = const { Cell::new(None) };
    /// Furler が描くカーソルの点滅の表示中か。
    static CARET_ON: Cell<bool> = const { Cell::new(false) };
    /// Windows のカーソルに使う、何も描かない画像と、その高さ。 カーソルが使う間は消さない（`CreateCaret` は画像を
    /// 写さない）。 高さが変わったときに作り直し、古い画像は、新しいカーソルに置き換えた後に消す。
    static INVISIBLE: Cell<(HBITMAP, i32)> = const { Cell::new((std::ptr::null_mut(), 0)) };
    /// `keep_system_caret_invisible` の実行中か。 書体の高さの取得（`WM_GETFONT` を、同じ入力欄へ送る）が、この
    /// サブクラスを再び通り、同じ処理を呼ぶ再帰を防ぐ（全体レビュー WIN-01）。
    static IN_KEEP_CARET: Cell<bool> = const { Cell::new(false) };
}

/// 今の `Matte` の描かせ方。 親の `WM_CTLCOLOREDIT` が読む。
pub fn matte_pass() -> MattePass {
    PASS.with(Cell::get)
}

/// 描き方と色の写しを置き換える。 変わったら、入力欄を描き直し、カーソルを描く側が変わったら、切り替える。 `App` を
/// 借りていない間に呼ぶ。
pub fn set_look(edit: HWND, look: EditLook) {
    let before = SNAPSHOT.with(|s| s.replace(Some(look)));
    if before == Some(look) {
        return;
    }
    let before_plan = before.map(|b| b.plan).unwrap_or_default();
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        if GetFocus() == edit && before_plan.own_caret != look.plan.own_caret {
            if look.plan.own_caret {
                start_caret(edit);
            } else {
                stop_caret(edit);
                restore_system_caret(edit);
            }
        }
        InvalidateRect(edit, std::ptr::null(), 1);
    }
}

/// `EDIT` のサブクラスの処理の最後に呼ぶ。 描画の横取り、カーソル、入力の後の描き直しを行い、ほかは元の処理に渡す。
/// `call_prev` は、元のウィンドウ プロシージャを呼ぶ。
pub fn dispatch(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    call_prev: &dyn Fn(u32, WPARAM, LPARAM) -> LRESULT,
) -> LRESULT {
    let Some(look) = SNAPSHOT.with(Cell::get) else {
        return call_prev(msg, wparam, lparam);
    };
    let captured = look.plan.paint != EditPaint::Native;
    // 横取りする間は、常に Furler がカーソルを描く（`edit_plan`）。 以下のカーソルの処理は、`own` が真の間だけ通る。
    let own = look.plan.own_caret;
    if !captured && !own {
        return call_prev(msg, wparam, lparam);
    }
    // SAFETY: このスレッドのウィンドウ（`EDIT`）へのメッセージの処理。
    let r = unsafe {
        match msg {
            WM_PAINT if captured => {
                paint_captured(hwnd, &look, call_prev);
                0
            }
            WM_PAINT => {
                let r = call_prev(msg, wparam, lparam);
                draw_caret_on_window(hwnd, &look);
                r
            }
            WM_ERASEBKGND if captured => 1,
            WM_TIMER if wparam == CARET_TIMER => {
                CARET_ON.with(|c| c.set(!c.get()));
                InvalidateRect(hwnd, std::ptr::null(), 0);
                0
            }
            WM_SETFOCUS => {
                let r = call_prev(msg, wparam, lparam);
                start_caret(hwnd);
                r
            }
            WM_KILLFOCUS => {
                stop_caret(hwnd);
                call_prev(msg, wparam, lparam)
            }
            _ => {
                // マウスの移動は、左ボタンを押している間（ドラッグでの選択）だけ、描き直す。 ボタンを押していない移動では、
                // `EDIT` は描かないため。
                let redraw = REDRAW_AFTER.contains(&msg)
                    && (msg != WM_MOUSEMOVE || wparam & MK_LBUTTON != 0);
                if redraw && GetFocus() == hwnd {
                    // 入力の直後は、カーソルを表示する（点滅を、入力から数え直す）。
                    CARET_ON.with(|c| c.set(true));
                    set_blink_timer(hwnd);
                }
                let r = call_prev(msg, wparam, lparam);
                if redraw {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    UpdateWindow(hwnd);
                }
                r
            }
        }
    };
    // `EDIT` は、入力先を受けたとき（`WM_SETFOCUS`）、書体を受けたとき（`WM_SETFONT`）などに、Windows のカーソルを
    // 作り直す。 作り直したカーソルは、画面の色を反転して描かれ、Furler のカーソルに重なると、色が反転して薄く見えた
    // （再読み込みの後と、非アクティブから入力欄のクリックで戻した後。 2026-12-01、12-02 の確認）。 きっかけを 1 つずつ
    // 塞がず、処理のたびに、作り直されていないかを確かめる。
    // SAFETY: このスレッドのウィンドウ。
    unsafe { keep_system_caret_invisible(hwnd) };
    r
}

/// 点滅のタイマーを置く。 点滅しない設定（`INFINITE`）と、取得の失敗（0）では、タイマーを止め、表示したままにする。
unsafe fn set_blink_timer(hwnd: HWND) {
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        let interval = GetCaretBlinkTime();
        if interval == 0 || interval == u32::MAX {
            KillTimer(hwnd, CARET_TIMER);
        } else if SetTimer(hwnd, CARET_TIMER, interval, None) == 0 {
            // タイマーを置けないときは、点滅させず、表示したままにする（設計の異常系）。
            CARET_ON.with(|c| c.set(true));
        }
    }
}

/// Furler が描くカーソルを始める（点滅のタイマーを置く）。 入力先が入力欄のときに呼ぶ。 Windows のカーソルは、
/// `dispatch` の最後の `keep_system_caret_invisible` が、何も描かない形に置き換える。
unsafe fn start_caret(edit: HWND) {
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        CARET_ON.with(|c| c.set(true));
        set_blink_timer(edit);
        InvalidateRect(edit, std::ptr::null(), 0);
    }
}

/// Furler が描くカーソルをやめる（点滅のタイマーを止める）。
unsafe fn stop_caret(edit: HWND) {
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        KillTimer(edit, CARET_TIMER);
        CARET_ON.with(|c| c.set(false));
        InvalidateRect(edit, std::ptr::null(), 0);
    }
}

/// 何も描かない Windows のカーソルの幅（画素）。 `EDIT` が作るカーソル（幅は Windows の設定。 既定 1）と見分ける印を
/// 兼ねる。 高さも、`EDIT` のカーソルより 1 画素高くし、印にする（Windows の設定の幅が 7 でも見分けられるように）。
const INVISIBLE_CARET_WIDTH: i32 = 7;

/// Windows のカーソルが、Furler が置き換えた形か（幅と高さの印で見分ける）。
fn is_invisible_caret(rc: &RECT) -> bool {
    let (_, height) = INVISIBLE.with(Cell::get);
    rc.right - rc.left == INVISIBLE_CARET_WIDTH && rc.bottom - rc.top == height
}

/// この入力欄の Windows のカーソルの矩形（クライアント座標）。 カーソルがないとき、ほかのウィンドウのときは `None`。
unsafe fn system_caret_rect(hwnd: HWND) -> Option<RECT> {
    // SAFETY: 出力の構造体は、ローカル変数。 大きさを設定してから渡す。
    unsafe {
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..std::mem::zeroed()
        };
        let ok = GetGUIThreadInfo(GetCurrentThreadId(), &raw mut info) != 0;
        (ok && info.hwndCaret == hwnd).then_some(info.rcCaret)
    }
}

/// Windows のカーソルを、何も描かない形（中身が 0 の 1 ビットの画像）に置き換える。 Windows は、カーソルの画像を画面に
/// 反転して重ねるため、中身が 0 の画像は、表示の状態や点滅によらず、画面を変えない。 置き換えた後も、`EDIT` が位置を
/// 設定するため、`GetCaretPos`（Furler のカーソルの位置）と、IME の候補の位置は変わらない。 入力先が入力欄の間だけ行う。
unsafe fn keep_system_caret_invisible(hwnd: HWND) {
    // 再入のとき（`font_height` が送る `WM_GETFONT` が、このサブクラスを通って、ここへ戻る）は、何もしない。
    if IN_KEEP_CARET.with(|c| c.replace(true)) {
        return;
    }
    // SAFETY: このスレッドのウィンドウ。
    unsafe { keep_system_caret_invisible_once(hwnd) };
    IN_KEEP_CARET.with(|c| c.set(false));
}

/// `keep_system_caret_invisible` の本体（再入しない）。
unsafe fn keep_system_caret_invisible_once(hwnd: HWND) {
    // SAFETY: このスレッドのウィンドウ。 画像は、カーソルが使う間は消さない。
    unsafe {
        let own = SNAPSHOT.with(Cell::get).is_some_and(|l| l.plan.own_caret);
        if !own || GetFocus() != hwnd {
            return;
        }
        let Some(rc) = system_caret_rect(hwnd) else {
            return;
        };
        if is_invisible_caret(&rc) {
            return;
        }
        let height = (rc.bottom - rc.top).max(font_height(hwnd)).max(1) + 1;
        let (old, old_height) = INVISIBLE.with(Cell::get);
        let bitmap = if old.is_null() || old_height != height {
            // 1 ビットの画像の行は、2 バイト境界（幅 7 画素は 1 行 2 バイト）。 中身はすべて 0。
            let bits = vec![0u8; 2 * usize::try_from(height).unwrap_or(1)];
            CreateBitmap(INVISIBLE_CARET_WIDTH, height, 1, 1, bits.as_ptr().cast())
        } else {
            old
        };
        if bitmap.is_null() {
            // 画像を作れないときは、従来どおり隠す（`EDIT` が表示し直すまで、効く）。
            HideCaret(hwnd);
            return;
        }
        let pos = POINT {
            x: rc.left,
            y: rc.top,
        };
        if CreateCaret(hwnd, bitmap, 0, 0) == 0 {
            // 置き換えられなかった。 使っている古い画像は消さず、作ったばかりの画像だけを破棄する。
            if bitmap != old {
                DeleteObject(bitmap as HGDIOBJ);
            }
            return;
        }
        SetCaretPos(pos.x, pos.y);
        ShowCaret(hwnd);
        if bitmap != old {
            INVISIBLE.with(|c| c.set((bitmap, height)));
            if !old.is_null() {
                // 古い画像を使うカーソルは、上の `CreateCaret` で置き換わった。
                DeleteObject(old as HGDIOBJ);
            }
        }
    }
}

/// Windows のカーソルを、通常の形（文字の高さ、Windows の設定の幅）に戻す（Furler が描くのをやめたとき）。
unsafe fn restore_system_caret(hwnd: HWND) {
    // SAFETY: このスレッドのウィンドウ。
    unsafe {
        let Some(rc) = system_caret_rect(hwnd) else {
            return;
        };
        if !is_invisible_caret(&rc) {
            return;
        }
        let mut width: u32 = 1;
        SystemParametersInfoW(SPI_GETCARETWIDTH, 0, (&raw mut width).cast(), 0);
        let w = i32::try_from(width).unwrap_or(1).max(1);
        if CreateCaret(hwnd, std::ptr::null_mut(), w, font_height(hwnd).max(1)) != 0 {
            SetCaretPos(rc.left, rc.top);
            ShowCaret(hwnd);
        }
    }
}

/// 入力欄の書体の高さ（`tmHeight`）。 得られないときは 0。
unsafe fn font_height(hwnd: HWND) -> i32 {
    // SAFETY: このスレッドのウィンドウの DC。 取得と解放、書体の選択と戻しを対にする。
    unsafe {
        let hdc = GetDC(hwnd);
        if hdc.is_null() {
            return 0;
        }
        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
        let old = SelectObject(hdc, font as HGDIOBJ);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        let ok = GetTextMetricsW(hdc, &raw mut tm) != 0;
        SelectObject(hdc, old);
        ReleaseDC(hwnd, hdc);
        if ok { tm.tmHeight } else { 0 }
    }
}

/// カーソルを描くか（Furler が描く設定で、点滅の表示中で、入力先が入力欄）。
unsafe fn caret_visible(hwnd: HWND, look: &EditLook) -> bool {
    // SAFETY: このスレッドのウィンドウ。
    look.plan.own_caret && CARET_ON.with(Cell::get) && unsafe { GetFocus() } == hwnd
}

/// カーソルの矩形。 位置は `GetCaretPos`（隠していても得られる）、高さは入力欄の書体の高さ、幅は Windows の設定
/// （`SPI_GETCARETWIDTH`）を DPI で拡大した値。 位置を得られないときは `None`（その回は描かない）。
unsafe fn caret_rect(hwnd: HWND, hdc: HDC, dpi: u32) -> Option<RECT> {
    // SAFETY: このスレッドのウィンドウと、描画中の DC。 書体は、選んだ後に元に戻す。
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCaretPos(&raw mut pt) == 0 {
            return None;
        }
        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
        let old = SelectObject(hdc, font as HGDIOBJ);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        let ok = GetTextMetricsW(hdc, &raw mut tm) != 0;
        SelectObject(hdc, old);
        let mut width: u32 = 1;
        SystemParametersInfoW(SPI_GETCARETWIDTH, 0, (&raw mut width).cast(), 0);
        let w = scale(i32::try_from(width).unwrap_or(1), dpi).max(1);
        let h = if ok { tm.tmHeight } else { 0 };
        (h > 0).then_some(RECT {
            left: pt.x,
            top: pt.y,
            right: pt.x + w,
            bottom: pt.y + h,
        })
    }
}

/// カーソルを、色で塗る。
unsafe fn fill_caret(hdc: HDC, r: &RECT, color: Rgb) {
    // SAFETY: ブラシは、この関数の中で作り、削除する。
    unsafe {
        let brush = CreateSolidBrush(color.colorref());
        FillRect(hdc, r, brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

/// 横取りしない描き方で、`EDIT` が描いた後に、カーソルを描く（`caret` の指定がある間）。
unsafe fn draw_caret_on_window(hwnd: HWND, look: &EditLook) {
    // SAFETY: このスレッドのウィンドウの DC。 取得と解放を対にする。
    unsafe {
        if !caret_visible(hwnd, look) {
            return;
        }
        let hdc = GetDC(hwnd);
        if hdc.is_null() {
            return;
        }
        if let Some(r) = caret_rect(hwnd, hdc, look.dpi) {
            fill_caret(hdc, &r, look.caret);
        }
        ReleaseDC(hwnd, hdc);
    }
}

/// 横取りの描画。 バッファに `EDIT` 自身に描かせ、アルファを付けて転送する。
unsafe fn paint_captured(
    hwnd: HWND,
    look: &EditLook,
    call_prev: &dyn Fn(u32, WPARAM, LPARAM) -> LRESULT,
) {
    // SAFETY: `BeginPaint` と `EndPaint`、`BeginBufferedPaint` と `EndBufferedPaint` を対にする。 構造体は 0 で初期化
    // する。 `EDIT` に渡す DC は、描画の間だけ有効。
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &raw mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &raw mut rc);
        let params = BP_PAINTPARAMS {
            cbSize: std::mem::size_of::<BP_PAINTPARAMS>() as u32,
            dwFlags: BPPF_ERASE,
            ..Default::default()
        };
        let mut mem: HDC = std::ptr::null_mut();
        let buffer = BeginBufferedPaint(
            hdc,
            &raw const rc,
            BPBF_TOPDOWNDIB,
            &raw const params,
            &raw mut mem,
        );
        if buffer == 0 || mem.is_null() {
            // バッファを作れないときは、従来どおり画面に描かせる（素材の上では、文字が見えにくくなる）。 失敗は、
            // 親の描画の後に、1 回だけ警告する。
            super::app::with_app(|a| {
                a.look.paint_failure.get_or_insert("BeginBufferedPaint");
            });
            FillRect(hdc, &raw const rc, look.brush);
            call_prev(WM_PRINTCLIENT, hdc as usize, PRF_CLIENT as isize);
            // バッファは作れたが、DC を得られなかったとき、バッファを解放する（`buffer` が 0 なら、解放するものがない）。
            if buffer != 0 {
                EndBufferedPaint(buffer, 0);
            }
            EndPaint(hwnd, &raw const ps);
            return;
        }
        let height = rc.bottom - rc.top;
        let width = usize::try_from(rc.right - rc.left).unwrap_or(0);
        let print = |dc: HDC| call_prev(WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
        let composed = match look.plan.paint {
            EditPaint::Matte(percent) => {
                PASS.with(|p| p.set(MattePass::Black));
                FillRect(mem, &raw const rc, GetStockObject(BLACK_BRUSH) as HBRUSH);
                print(mem);
                let on_black = buffer_pixels(buffer, height).map(|(px, _)| px.to_vec());
                PASS.with(|p| p.set(MattePass::White));
                FillRect(mem, &raw const rc, GetStockObject(WHITE_BRUSH) as HBRUSH);
                print(mem);
                PASS.with(|p| p.set(MattePass::Normal));
                match (on_black, buffer_pixels(buffer, height)) {
                    (Some(on_black), Some((px, row))) => {
                        matte_rows(&on_black, px, row, width, surface_pixel(look.fill, percent));
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if !composed {
            // `Buffered`、または `Matte` で画素を得られなかったとき: 入力ボックスの背景で描かせ、不透明にする。
            if look.plan.paint != EditPaint::Buffered {
                super::app::with_app(|a| a.look.bits_failed = true);
            }
            FillRect(mem, &raw const rc, look.brush);
            print(mem);
            BufferedPaintSetAlpha(buffer, std::ptr::null(), 255);
        }
        if caret_visible(hwnd, look)
            && let Some(r) = caret_rect(hwnd, mem, look.dpi)
        {
            fill_caret(mem, &r, look.caret);
            BufferedPaintSetAlpha(buffer, &raw const r, 255);
        }
        EndBufferedPaint(buffer, 1);
        EndPaint(hwnd, &raw const ps);
    }
}
