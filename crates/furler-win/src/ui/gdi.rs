//! GDI の資源と測定（`ui/7.1`〜`7.4`、`7.6`〜`7.8`）。 システムの色、ハイ コントラスト、OS のテーマ、フォント、文字列の測定。

use crate::fs_path::wide;
use crate::sysdll::{
    CloseThemeData, DrawThemeTextEx, GetBufferedPaintBits, GetThemeColor, OpenThemeData,
};
use furler_core::ui::fontcfg::{AreaFontSet, FontChoice, FontProbe, Script, split_runs};
use furler_core::ui::layout::face_cell_extent;
use furler_core::ui::rowfmt::Measure;
use furler_core::ui::textstyle::Attrs;
use furler_core::ui::theme::{DarkBase, Rgb, SysColors};
use furler_core::ui::wincolor::{AccentShades, parse_accent_palette};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::Foundation::{LPARAM, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
    CreateFontIndirectW, DEFAULT_CHARSET, DT_LEFT, DT_NOCLIP, DT_NOPREFIX, DT_SINGLELINE,
    DeleteObject, EnumFontFamiliesExW, GetDC, GetSysColor, GetTextExtentPoint32W, GetTextMetricsW,
    HDC, HFONT, HGDIOBJ, LOGFONTW, ReleaseDC, SelectObject, SetBkMode, SetTextAlign, SetTextColor,
    TA_BASELINE, TA_LEFT, TA_NOUPDATECP, TA_TOP, TEXTMETRICW, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::{
    DTT_COMPOSITED, DTT_TEXTCOLOR, DTTOPTS, TDLG_PRIMARYPANEL, TDLG_SECONDARYPANEL, TMT_FILLCOLOR,
    TMT_TEXTCOLOR,
};
use windows_sys::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    NONCLIENTMETRICSW, SPI_GETHIGHCONTRAST, SPI_GETNONCLIENTMETRICS, SystemParametersInfoW,
};

fn from_colorref(c: u32) -> Rgb {
    Rgb(
        (c & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        ((c >> 16) & 0xFF) as u8,
    )
}

/// システムの色（`GetSysColor`）。
#[must_use]
pub fn sys_colors() -> SysColors {
    // SAFETY: 引数は定義済みの色の番号。 副作用のない読み取り。
    let get = |i| from_colorref(unsafe { GetSysColor(i) });
    SysColors {
        window: get(COLOR_WINDOW),
        window_text: get(COLOR_WINDOWTEXT),
        highlight: get(COLOR_HIGHLIGHT),
        highlight_text: get(COLOR_HIGHLIGHTTEXT),
        gray_text: get(COLOR_GRAYTEXT),
        accent: accent_shades(),
        dark_base: dark_base(),
    }
}

/// ダーク用のテーマのクラス（非公式。 実機の記録で、背景が `#202020`、文字が `#FFFFFF` を返すことを確かめた）。
const DARK_BASE_CLASS: &str = "DarkMode_Explorer::TaskDialog";

/// ダークの背景と文字を、ダーク用のテーマのクラスから読む（`ui/16.12`）。 背景は `TDLG_SECONDARYPANEL` の塗り、文字は
/// `TDLG_PRIMARYPANEL` の文字の色である。 クラスを開けない、色を読めない、値がダークとして妥当でないときは `None`
/// （呼び出し側は、固定値を使う）。 公式の文書がなく、Windows の更新で値が変わり得るため、妥当かを検査する。
#[must_use]
pub fn dark_base() -> Option<DarkBase> {
    let class = wide(DARK_BASE_CLASS);
    // SAFETY: NUL で終わるクラス名。 ウィンドウなし（`NULL`）で開ける。 開けたら、必ず閉じる。
    let theme = unsafe { OpenThemeData(std::ptr::null_mut(), class.as_ptr()) };
    if theme == 0 {
        return None;
    }
    let read = |part: i32, property: u32| -> Option<Rgb> {
        let mut color: u32 = 0;
        // SAFETY: `theme` は、上で開いた有効なハンドル。 色の出力は、ローカル変数。
        let hr = unsafe { GetThemeColor(theme, part, 0, property as i32, &raw mut color) };
        (hr >= 0).then(|| from_colorref(color))
    };
    let bg = read(TDLG_SECONDARYPANEL, TMT_FILLCOLOR);
    let fg = read(TDLG_PRIMARYPANEL, TMT_TEXTCOLOR);
    // SAFETY: 上で開いたハンドル。
    unsafe { CloseThemeData(theme) };
    DarkBase::plausible(bg?, fg?)
}

/// `AccentPalette` の最大の大きさ（バイト）。 実際は 32 バイト。 余裕を持たせる。
const ACCENT_PALETTE_BUF: usize = 64;

/// アクセント カラーを読む（レジストリ `Explorer\Accent\AccentPalette` の読み取り。 書き込まない）。
/// 値は、公式文書に記述がない。 `UISettings` と一致することを、実機の記録で確かめた（`ui/design.md` の要件 15）。
/// 読めない、長さが足りないときは `None`。
#[must_use]
pub fn accent_shades() -> Option<AccentShades> {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
    let name = wide("AccentPalette");
    let mut buf = [0u8; ACCENT_PALETTE_BUF];
    let mut size = ACCENT_PALETTE_BUF as u32;
    // SAFETY: キーと値の名前は NUL で終わる UTF-16。 出力先は `size` バイトの配列。 足りなければ、失敗が返る。
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_BINARY,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    if rc != 0 {
        return None;
    }
    let len = usize::try_from(size).ok()?.min(ACCENT_PALETTE_BUF);
    parse_accent_palette(buf.get(..len)?)
}

/// ハイ コントラストが有効か（`SPI_GETHIGHCONTRAST`）。
#[must_use]
pub fn high_contrast() -> bool {
    // SAFETY: 構造体は 0 で初期化し、サイズを設定して渡す。 OS が埋める。
    unsafe {
        let mut hc: HIGHCONTRASTW = std::mem::zeroed();
        hc.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0) != 0
            && hc.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

/// アプリのテーマがダークか（レジストリの `AppsUseLightTheme` の読み取り。 書き込まない）。
/// 値の扱いは、公式文書に記述がない。 読めないときは、ライトとして扱う。
#[must_use]
pub fn os_apps_use_dark() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: キーと値の名前は NUL で終わる UTF-16。 出力先は 4 バイトの `u32`。
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &raw mut size,
        )
    };
    rc == 0 && value == 0
}

/// 字形（太字、斜体）を決める飾り。 下線と取り消し線は、字の幅と高さを変えないため、測定と高さには使わない。
#[must_use]
pub fn shape_of(attrs: Attrs) -> Attrs {
    Attrs::from_bits(attrs.bits() & (Attrs::BOLD | Attrs::ITALIC))
}

/// 1 つの書体の、飾りの組（太字、斜体、下線、取り消し線の 16 通り）ごとのフォント。 破棄時に削除する。
///
/// 通常のフォントと、太字のフォント（斜体を使うときは、斜体と太字の斜体も）は、作成時に作る。 そのほかの組は、使うときに作る。
/// 作れない組は、通常のフォントで描き、`take_failed` で知らせる（`ui.resource_failed`。 要件 14.13）。
pub struct FaceSet {
    /// 書体と大きさを決めた `LOGFONTW`（太さ、斜体、下線、取り消し線は、組ごとに設定する）。
    logfont: LOGFONTW,
    /// 組ごとのフォント。 作っていない組は NULL。
    fonts: RefCell<[HFONT; Attrs::COMBINATIONS]>,
    /// 作ろうとした組（ビット）。 作れなかった組を、描画のたびに作り直さない。
    tried: Cell<u16>,
    /// 作れなかった組があった（`take_failed` で戻す）。
    failed: Cell<bool>,
    /// 上端から基線まで（作成時のフォントの最大）。
    ascent: i32,
    /// 基線から下端まで（作成時のフォントの最大）。
    descent: i32,
}

impl std::fmt::Debug for FaceSet {
    // `LOGFONTW` は `Debug` を持たないため、書体の寸法だけを出す。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FaceSet")
            .field("ascent", &self.ascent)
            .field("descent", &self.descent)
            .finish_non_exhaustive()
    }
}

/// 飾りの組のフォントを作る。 作れなければ NULL。
fn create_font(base: &LOGFONTW, attrs: Attrs) -> HFONT {
    let mut lf = *base;
    lf.lfWeight = if attrs.has(Attrs::BOLD) { 700 } else { 400 };
    lf.lfItalic = u8::from(attrs.has(Attrs::ITALIC));
    lf.lfUnderline = u8::from(attrs.has(Attrs::UNDERLINE));
    lf.lfStrikeOut = u8::from(attrs.has(Attrs::STRIKE));
    // SAFETY: `CreateFontIndirectW` は、構造体の値を読むだけ。 返したフォントは、`FaceSet` が削除する。
    unsafe { CreateFontIndirectW(&lf) }
}

impl FaceSet {
    /// 飾りの組に対応するフォント。 作っていなければ、ここで作る。 作れなければ、通常のフォント。
    #[must_use]
    pub fn get(&self, attrs: Attrs) -> HFONT {
        let index = usize::from(attrs.bits());
        let mut fonts = self.fonts.borrow_mut();
        let existing = fonts.get(index).copied().filter(|f| !f.is_null());
        if let Some(font) = existing {
            return font;
        }
        let bit = 1u16 << attrs.bits();
        if self.tried.get() & bit == 0 {
            self.tried.set(self.tried.get() | bit);
            let created = create_font(&self.logfont, attrs);
            if let (Some(slot), false) = (fonts.get_mut(index), created.is_null()) {
                *slot = created;
                return created;
            }
            self.failed.set(true);
        }
        fonts.first().copied().unwrap_or(std::ptr::null_mut())
    }

    /// フォントを作れなかった組があったか。 呼ぶと戻す。
    pub fn take_failed(&self) -> bool {
        self.failed.replace(false)
    }

    /// 通常と太字（`with_italic` なら、斜体と太字の斜体も）を作り、行の高さのもとになる寸法を求める。 作れなければ `None`。
    fn new(logfont: LOGFONTW, with_italic: bool) -> Option<Self> {
        let mut set = Self {
            logfont,
            fonts: RefCell::new([std::ptr::null_mut(); Attrs::COMBINATIONS]),
            tried: Cell::new(0),
            failed: Cell::new(false),
            ascent: 0,
            descent: 0,
        };
        let mut shapes = vec![Attrs::default(), Attrs::default().with(Attrs::BOLD, true)];
        if with_italic {
            shapes.push(Attrs::default().with(Attrs::ITALIC, true));
            shapes.push(
                Attrs::default()
                    .with(Attrs::ITALIC, true)
                    .with(Attrs::BOLD, true),
            );
        }
        // 作れない字形があれば、この書体の組全体を失敗にする（`Drop` が、作れた分を削除する）。
        let fonts: Vec<HFONT> = shapes.iter().map(|s| set.get(*s)).collect();
        if set.take_failed() || fonts.iter().any(|f| f.is_null()) {
            return None;
        }
        // 行の高さは、指定した文字の高さ（`lfHeight`）でなく、フォントの実際の高さ（上端から下端まで）にする。
        // 前者は、フォントの上下の余白を含まず、大きなフォントで、`g`、`y` の下端が行から出て切れる。
        let cells: Vec<(i32, i32)> = fonts.into_iter().map(cell_metrics).collect();
        let (ascent, descent) = face_cell_extent(&cells, logfont.lfHeight);
        set.ascent = ascent;
        set.descent = descent;
        Some(set)
    }
}

impl Drop for FaceSet {
    fn drop(&mut self) {
        for font in self.fonts.get_mut().iter().filter(|f| !f.is_null()) {
            // SAFETY: `CreateFontIndirectW` が返したハンドルを、ここで 1 回だけ削除する。 選択中の DC はない（描画の後で戻している）。
            unsafe {
                DeleteObject(*font as HGDIOBJ);
            }
        }
    }
}

/// 領域の書体の組。 英数字などの書体と、CJK の書体（英数字などと同じなら `None`）（`ui/9.2`）。
#[derive(Debug)]
pub struct Typeface {
    latin: FaceSet,
    cjk: Option<FaceSet>,
}

impl Typeface {
    /// 文字の分類に対応する書体。
    #[must_use]
    pub fn face_for(&self, script: Script) -> &FaceSet {
        match (script, &self.cjk) {
            (Script::Cjk, Some(cjk)) => cjk,
            _ => &self.latin,
        }
    }

    fn faces(&self) -> impl Iterator<Item = &FaceSet> {
        std::iter::once(&self.latin).chain(self.cjk.as_ref())
    }

    /// フォントを作れなかった組があったか。 呼ぶと戻す。
    pub fn take_failed(&self) -> bool {
        // すべての書体の印を戻すため、短絡しない `collect` を挟む。
        let flags: Vec<bool> = self.faces().map(FaceSet::take_failed).collect();
        flags.contains(&true)
    }

    /// 上端から基線まで。 2 つの書体の最大。 基線を揃えて描いても、字が切れない高さのもとになる（`ui/9.13`）。
    #[must_use]
    pub fn ascent(&self) -> i32 {
        self.faces().map(|f| f.ascent).max().unwrap_or(0)
    }

    /// 文字の高さ（画素）。 上端から基線までの最大と、基線から下端までの最大の和。
    #[must_use]
    pub fn height(&self) -> i32 {
        let descent = self.faces().map(|f| f.descent).max().unwrap_or(0);
        self.ascent() + descent
    }
}

/// 領域ごとのフォント。
#[derive(Debug)]
pub struct Fonts {
    /// 入力欄と、そのラベル。 1 書体だけを使う（`cjk` は `None`。 `ui/9.4`）。
    pub input: Typeface,
    /// 候補の一覧。
    pub list: Typeface,
    /// 状態。
    pub status: Typeface,
}

impl Fonts {
    /// 領域のどれかで、フォントを作れなかった組があったか。 呼ぶと戻す。
    pub fn take_failed(&self) -> bool {
        let flags: Vec<bool> = [&self.input, &self.list, &self.status]
            .into_iter()
            .map(Typeface::take_failed)
            .collect();
        flags.contains(&true)
    }
}

/// OS のメッセージ フォントを土台に、領域ごとの書体と大きさで、フォントを作る。 作れなければ `None`。
/// `with_italic` が真なら、斜体のフォントも作り、行の高さに含める（要件 14.13）。
#[must_use]
pub fn make_fonts(dpi: u32, set: &AreaFontSet, with_italic: bool) -> Option<Fonts> {
    // SAFETY: 構造体は 0 で初期化し、サイズを設定して渡す。
    let base: LOGFONTW = unsafe {
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        if SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            ncm.cbSize,
            (&raw mut ncm).cast(),
            0,
            dpi,
        ) == 0
        {
            return None;
        }
        ncm.lfMessageFont
    };
    let typeface = |a: &furler_core::ui::fontcfg::AreaFonts| {
        Some(Typeface {
            latin: make_face(base, dpi, &a.latin, with_italic)?,
            cjk: if a.cjk == a.latin {
                None
            } else {
                Some(make_face(base, dpi, &a.cjk, with_italic)?)
            },
        })
    };
    let mut input = typeface(&set.input)?;
    input.cjk = None;
    Some(Fonts {
        input,
        list: typeface(&set.list)?,
        status: typeface(&set.status)?,
    })
}

/// 1 つの書体のフォント（飾りの組ごと。 `FaceSet`）を作る。 作れなければ `None`。
fn make_face(base: LOGFONTW, dpi: u32, choice: &FontChoice, with_italic: bool) -> Option<FaceSet> {
    let mut lf = base;
    if let Some(face) = &choice.face {
        lf.lfFaceName = [0; 32];
        for (slot, unit) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
            *slot = unit;
        }
    }
    if let Some(tenths) = choice.size_tenths {
        // 0.1 ポイントから論理単位（負の値は文字の高さ）へ。 72 ポイント = 1 インチ（`ui/13.4`）。
        lf.lfHeight = -furler_core::ui::style::font_pixel_height(tenths, dpi);
    }
    FaceSet::new(lf, with_italic)
}

/// フォントの上端から基線までと、基線から下端まで（画素。`tmAscent`、`tmDescent`）。 測れなければ `(0, 0)`。
fn cell_metrics(font: HFONT) -> (i32, i32) {
    // SAFETY: 画面の DC を取得して解放する。 フォントを選択し、元のオブジェクトを戻す。 `TEXTMETRICW` は 0 で初期化し、書き込み用に渡す。
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return (0, 0);
        }
        let old = SelectObject(hdc, font as HGDIOBJ);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        let ok = GetTextMetricsW(hdc, &raw mut tm);
        SelectObject(hdc, old);
        ReleaseDC(std::ptr::null_mut(), hdc);
        if ok == 0 {
            (0, 0)
        } else {
            (tm.tmAscent, tm.tmDescent)
        }
    }
}

/// 書体がインストールされているかの確認（`EnumFontFamiliesExW`）。
#[derive(Clone, Copy, Debug, Default)]
pub struct WinFontProbe;

unsafe extern "system" fn found_font(
    _: *const LOGFONTW,
    _: *const windows_sys::Win32::Graphics::Gdi::TEXTMETRICW,
    _: u32,
    lparam: LPARAM,
) -> i32 {
    // SAFETY: `lparam` は、呼び出し側が渡した `bool` への書き込み可能なポインタ（列挙の間だけ有効）。
    unsafe { *(lparam as *mut bool) = true };
    // 1 件見つかれば十分（0 で列挙を止める）。
    0
}

impl FontProbe for WinFontProbe {
    fn is_installed(&self, face: &str) -> bool {
        if face.is_empty() || face.encode_utf16().count() > 31 {
            return false;
        }
        let mut found = false;
        // SAFETY: スクリーンの DC を取得して解放する。 `LOGFONTW` は 0 で初期化し、書体名は 31 要素以内を NUL 終端で入れる。
        // コールバックは `found` だけを書き、列挙は、この呼び出しの中で終わる。
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            if hdc.is_null() {
                return false;
            }
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfCharSet = DEFAULT_CHARSET;
            for (slot, unit) in lf.lfFaceName.iter_mut().zip(face.encode_utf16()) {
                *slot = unit;
            }
            EnumFontFamiliesExW(
                hdc,
                &raw const lf,
                Some(found_font),
                (&raw mut found) as LPARAM,
                0,
            );
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
        found
    }
}

/// 選択中のフォントで、文字列の幅を測る（`GetTextExtentPoint32W`）。
fn extent(hdc: HDC, s: &str) -> i32 {
    if s.is_empty() {
        return 0;
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut size = SIZE { cx: 0, cy: 0 };
    // SAFETY: `w` の長さを渡している。 `size` は書き込み可能。
    unsafe { GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &raw mut size) };
    size.cx
}

/// 文字列の幅の測定。 文字を CJK とそれ以外に分け、連なりごとに、領域の書体の通常のフォントで測った幅の和（`ui/9.2`）。
#[derive(Clone, Copy, Debug)]
pub struct RunMeasure<'a> {
    /// 測る DC。 測っている間だけ、フォントを選択し、元に戻す。
    pub hdc: HDC,
    /// 領域の書体。
    pub typeface: &'a Typeface,
}

impl Measure for RunMeasure<'_> {
    /// 字形（太字、斜体）のフォントで測る。 下線と取り消し線は、幅を変えない。
    fn width(&self, s: &str, attrs: Attrs) -> i32 {
        let mut total = 0i32;
        let mut previous = None;
        for (script, range) in split_runs(s) {
            let font = self.typeface.face_for(script).get(shape_of(attrs));
            let old = select_font(self.hdc, font);
            previous.get_or_insert(old);
            total = total.saturating_add(extent(self.hdc, s.get(range).unwrap_or_default()));
        }
        if let Some(old) = previous {
            select_font(self.hdc, old as HFONT);
        }
        total
    }
}

thread_local! {
    /// 背景の素材を透かす領域に描く間の、テーマのハンドル（`OpenThemeData`）。 0 の間は、GDI で描く（`ui/13.8`）。
    static COMPOSITED_THEME: Cell<isize> = const { Cell::new(0) };
    /// テーマの文字の描画の、最初の失敗の HRESULT。 描画の後に、ログへ 1 回だけ残す（設計の異常系 L1）。
    static COMPOSITED_FAILURE: Cell<Option<i32>> = const { Cell::new(None) };
}

/// `theme` が 0 でなければ、`f` の間の文字を、テーマの描画（`DrawThemeTextEx` の `DTT_COMPOSITED`）で描く。 背景の
/// 素材を透かす領域では、GDI の文字のアルファが 0 のまま残り、文字が透けるため（PoC-16）。
pub fn with_composited_text<R>(theme: isize, f: impl FnOnce() -> R) -> R {
    let previous = COMPOSITED_THEME.with(|c| c.replace(theme));
    let r = f();
    COMPOSITED_THEME.with(|c| c.set(previous));
    r
}

/// テーマの文字の描画の失敗を取り出す（描画の後に呼ぶ）。
#[must_use]
pub fn take_composited_failure() -> Option<i32> {
    COMPOSITED_FAILURE.with(Cell::take)
}

/// 1 つの連なりを、テーマの描画で描く。 失敗したら偽を返す（呼び出し側が GDI で描き直す）。
///
/// # Safety
/// `hdc` は、`font` を選択済みの DC。 `theme` は、開いているテーマのハンドル。
unsafe fn draw_composited(
    hdc: HDC,
    theme: isize,
    x: i32,
    baseline: i32,
    face: &FaceSet,
    text: &[u16],
    color: Rgb,
) -> bool {
    // 基線を揃えるため、矩形の上端を、基線からこの書体の上の高さだけ上にする（`TA_BASELINE` の代わり）。
    let mut rect = windows_sys::Win32::Foundation::RECT {
        left: x,
        top: baseline - face.ascent,
        right: x.saturating_add(i32::from(i16::MAX)),
        bottom: baseline + face.descent,
    };
    // SAFETY: 構造体は 0 で初期化し、大きさを設定する。 文字列はその長さを渡す。
    let hr = unsafe {
        let mut opts: DTTOPTS = std::mem::zeroed();
        opts.dwSize = std::mem::size_of::<DTTOPTS>() as u32;
        opts.dwFlags = DTT_COMPOSITED | DTT_TEXTCOLOR;
        opts.crText = color.colorref();
        let old_align = SetTextAlign(hdc, TA_TOP | TA_LEFT | TA_NOUPDATECP);
        let hr = DrawThemeTextEx(
            theme,
            hdc,
            0,
            0,
            text.as_ptr(),
            text.len() as i32,
            DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP,
            &raw mut rect,
            &raw const opts,
        );
        SetTextAlign(hdc, old_align);
        hr
    };
    if hr < 0 {
        COMPOSITED_FAILURE.with(|c| {
            if c.get().is_none() {
                c.set(Some(hr));
            }
        });
    }
    hr >= 0
}

/// 文字列を、基線の位置に描き、幅を返す。 文字を CJK とそれ以外に分け、連なりごとの書体で描く。
/// 基線は共通で、描画の方向は、左から右に固定する（`ui/9.2`、`9.13`）。 描いた後、フォントと配置を戻す。
/// [`with_composited_text`] の間は、テーマの描画で描く（失敗した連なりは GDI）。
pub fn draw_runs(
    hdc: HDC,
    x: i32,
    baseline: i32,
    s: &str,
    typeface: &Typeface,
    attrs: Attrs,
    color: Rgb,
) -> i32 {
    if s.is_empty() {
        return 0;
    }
    let mut cursor = x;
    let theme = COMPOSITED_THEME.with(Cell::get);
    // SAFETY: 配置を設定して、最後に戻す。 `TextOutW` には、UTF-16 の列とその長さを渡す。
    unsafe {
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color.colorref());
        let old_align = SetTextAlign(hdc, TA_BASELINE | TA_LEFT | TA_NOUPDATECP);
        let mut old_font = None;
        for (script, range) in split_runs(s) {
            let run = s.get(range).unwrap_or_default();
            let face = typeface.face_for(script);
            let previous = select_font(hdc, face.get(attrs));
            old_font.get_or_insert(previous);
            let w: Vec<u16> = run.encode_utf16().collect();
            if theme == 0 || !draw_composited(hdc, theme, cursor, baseline, face, &w, color) {
                TextOutW(hdc, cursor, baseline, w.as_ptr(), w.len() as i32);
            }
            cursor = cursor.saturating_add(extent(hdc, run));
        }
        if let Some(old) = old_font {
            SelectObject(hdc, old);
        }
        SetTextAlign(hdc, old_align);
    }
    cursor - x
}

/// フォントを選択し、元のフォントを返す。
pub fn select_font(hdc: HDC, font: HFONT) -> HGDIOBJ {
    // SAFETY: `font` は有効なフォント。 戻り値は、呼び出し側が元に戻す。
    unsafe { SelectObject(hdc, font as HGDIOBJ) }
}

/// バッファ描画（`BeginBufferedPaint`）のバッファの画素を得る（`ui/13.15`、`13.17`）。 画素は `u32` の `0xAARRGGBB`
/// （`furler_core::ui::compose` の形式）で、上の行から順に並び、1 行は 2 つ目の値の数だけある（矩形の幅以上）。 得られない
/// ときは `None`（呼び出し側が、不透明に描く）。
///
/// # Safety
/// `buffer` は、`BeginBufferedPaint`（`BPBF_TOPDOWNDIB`）が返し、まだ `EndBufferedPaint` していないハンドルで、
/// `height` は、そのバッファの矩形の高さ。 返す配列は、`EndBufferedPaint` の前までだけ使う。
pub unsafe fn buffer_pixels<'a>(buffer: isize, height: i32) -> Option<(&'a mut [u32], usize)> {
    let mut bits: *mut windows_sys::Win32::Graphics::Gdi::RGBQUAD = std::ptr::null_mut();
    let mut row: i32 = 0;
    // SAFETY: 出力の引数は、ローカル変数への参照。
    let hr = unsafe { GetBufferedPaintBits(buffer, &raw mut bits, &raw mut row) };
    let (Ok(row), Ok(rows)) = (usize::try_from(row), usize::try_from(height)) else {
        return None;
    };
    if hr < 0 || bits.is_null() || row == 0 || rows == 0 {
        return None;
    }
    // SAFETY: 上から下の DIB のバッファは、1 行 `row` 画素で `rows` 行が続く（呼び出し側の前提）。 DIB の画素は 4 バイト
    // 境界に置かれ、`RGBQUAD`（青、緑、赤、予約の 4 バイト）を、リトル エンディアンの `u32` として読むと `0xAARRGGBB` になる。
    Some((
        unsafe { std::slice::from_raw_parts_mut(bits.cast(), row * rows) },
        row,
    ))
}
