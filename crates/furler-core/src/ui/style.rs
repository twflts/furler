//! 外観のスタイル（`ui/13`）。
//!
//! スタイル（`modern`、`classic`）は、外観の各項目の既定値の組である。 各項目は、領域の指定、全体の指定、スタイルの
//! 既定値、OS の値の順に決まる（`ui/13.2`）。 既定値の正本は、このモジュールの表と、設計書の「要件 13」の節だけである。
//! 角と背景の素材は、Windows の DWM の属性で実現する。 属性の値への変換は、`furler-win` の `look` が行う。

use super::fontcfg::FontConfig;
use super::theme::{Palette, Rgb, SysColors, UserStyle, hover_color};
use super::wincolor::{WindowsColor, derive_dim, ensure_contrast, mix, windows_color_value};

/// 外観のスタイル（`[ui] style`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiStyle {
    /// Windows 11 に近い外観（既定。 `ui/13.1`）。
    #[default]
    Modern,
    /// 従来の外観（`ui/13.3`）。
    Classic,
}

/// ウィンドウの角の形（`[ui.window] corner`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Windows に求めない（OS の既定。 枠のないウィンドウは丸くならない）。
    System,
    /// 大きい丸み。
    Round,
    /// 小さい丸み。
    Small,
    /// 丸めない。
    Square,
}

/// ウィンドウの背景の素材（`[ui.window] backdrop`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// 素材を使わない。
    None,
    /// Mica。
    Mica,
    /// Acrylic。
    Acrylic,
    /// Mica Alt。
    MicaAlt,
    /// 素材を使わず、背景の面だけを透かす（方式 A。 `ui/17.1`）。
    Transparent,
    /// ウィンドウの全体を一様に透かす（方式 B。 レイヤード ウィンドウ。 `ui/17.3`）。
    Layered,
}

impl Backdrop {
    /// 画素ごとのアルファで描く方式か（素材と `Transparent`。 フレームを広げ、領域ごとの不透明度を使う）。
    #[must_use]
    pub fn alpha_buffer(self) -> bool {
        matches!(
            self,
            Self::Mica | Self::Acrylic | Self::MicaAlt | Self::Transparent
        )
    }

    /// Windows の背景の素材（`DWMWA_SYSTEMBACKDROP_TYPE`）を使う方式か。
    #[must_use]
    pub fn uses_material(self) -> bool {
        matches!(self, Self::Mica | Self::Acrylic | Self::MicaAlt)
    }
}

/// 設定の名前を、大文字小文字を区別せずに引く。
fn by_name<T: Copy>(s: &str, table: &[(&str, T)]) -> Option<T> {
    let s = s.trim();
    table
        .iter()
        .find(|(name, _)| s.eq_ignore_ascii_case(name))
        .map(|(_, v)| *v)
}

impl UiStyle {
    /// 設定の名前から。 未知の名前は `None`。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        by_name(s, &[("modern", Self::Modern), ("classic", Self::Classic)])
    }
}

impl Corner {
    /// 設定の名前から。 未知の名前は `None`。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        by_name(
            s,
            &[
                ("system", Self::System),
                ("round", Self::Round),
                ("small", Self::Small),
                ("square", Self::Square),
            ],
        )
    }
}

impl Backdrop {
    /// 設定の名前から。 未知の名前は `None`。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        by_name(
            s,
            &[
                ("none", Self::None),
                ("mica", Self::Mica),
                ("acrylic", Self::Acrylic),
                ("mica_alt", Self::MicaAlt),
                ("transparent", Self::Transparent),
                ("layered", Self::Layered),
            ],
        )
    }
}

/// 寸法の項目（96 DPI の画素）。 スタイルの既定値と、項目を決めた後の値に使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyleSpacing {
    /// `[ui.window] padding`。
    pub window_padding: u8,
    /// `[ui.window] border_width`。
    pub window_border: u8,
    /// `[ui.window] gap`。
    pub gap: u8,
    /// `[ui.input] border_width`。
    pub input_border: u8,
    /// `[ui.input] padding_x`。
    pub input_padding_x: u8,
    /// `[ui.input] padding_y`。
    pub input_padding_y: u8,
    /// `[ui.input] label_gap`。
    pub input_label_gap: u8,
    /// `[ui.list] row_padding`。
    pub list_row_padding: u8,
    /// `[ui.list] line_spacing`。
    pub list_line_spacing: u8,
    /// `[ui.status] row_padding`。
    pub status_row_padding: u8,
    /// `[ui.status] line_spacing`。
    pub status_line_spacing: u8,
}

/// 利用者が指定した寸法。 指定のない項目は `None`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UserSpacing {
    /// `[ui.window] padding`。
    pub window_padding: Option<u8>,
    /// `[ui.window] border_width`（入力ボックスの枠の引き継ぎ先でもある）。
    pub window_border: Option<u8>,
    /// `[ui.window] gap`。
    pub gap: Option<u8>,
    /// `[ui.input] border_width`。
    pub input_border: Option<u8>,
    /// `[ui.input] padding_x`。
    pub input_padding_x: Option<u8>,
    /// `[ui.input] padding_y`。
    pub input_padding_y: Option<u8>,
    /// `[ui.input] label_gap`。
    pub input_label_gap: Option<u8>,
    /// `[ui.list] row_padding`。
    pub list_row_padding: Option<u8>,
    /// `[ui.list] line_spacing`。
    pub list_line_spacing: Option<u8>,
    /// `[ui.status] row_padding`。
    pub status_row_padding: Option<u8>,
    /// `[ui.status] line_spacing`。
    pub status_line_spacing: Option<u8>,
}

/// 利用者が指定した背景の不透明度（%。 0〜100。 `ui/13.14`、`13.17`）。 指定のない項目は `None`。
/// 透けるのは背景の面だけで、文字、枠の線、アイコン、カーソルは、常に不透明に描く。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UserOpacity {
    /// `[ui.window] background_opacity`（領域の中の、全体の既定）。
    pub window: Option<u8>,
    /// `[ui.window] margin_opacity`（マージンの、全体の既定）。
    pub window_margin: Option<u8>,
    /// `[ui.input] background_opacity`。
    pub input: Option<u8>,
    /// `[ui.input] margin_opacity`。
    pub input_margin: Option<u8>,
    /// `[ui.list] background_opacity`。
    pub list: Option<u8>,
    /// `[ui.list] margin_opacity`。
    pub list_margin: Option<u8>,
    /// `[ui.list] selected_background_opacity`。 全体の既定を引き継がない。
    pub selected: Option<u8>,
    /// `[ui.status] background_opacity`。
    pub status: Option<u8>,
    /// `[ui.status] margin_opacity`。
    pub status_margin: Option<u8>,
}

/// スタイルの寸法の既定値（設計書の「要件 13」の節の表）。 `classic` は、スタイルを加える前の固定値と同じ。
#[must_use]
pub fn style_spacing(style: UiStyle) -> StyleSpacing {
    match style {
        UiStyle::Classic => StyleSpacing {
            window_padding: 8,
            window_border: 1,
            gap: 4,
            input_border: 1,
            input_padding_x: 6,
            input_padding_y: 6,
            input_label_gap: 8,
            list_row_padding: 3,
            list_line_spacing: 6,
            status_row_padding: 3,
            status_line_spacing: 6,
        },
        // 余白は 4 epx の倍数（Microsoft の配置の指針。 `ui/16.9`）。 枠の線の 1 は対象外。
        UiStyle::Modern => StyleSpacing {
            window_padding: 12,
            window_border: 0,
            gap: 8,
            input_border: 1,
            input_padding_x: 8,
            input_padding_y: 8,
            input_label_gap: 8,
            list_row_padding: 4,
            list_line_spacing: 8,
            status_row_padding: 4,
            status_line_spacing: 8,
        },
    }
}

/// 寸法を、利用者の指定、スタイルの既定の順に決める（`ui/13.2`）。 入力ボックスの枠は、`[ui.input]`、`[ui.window]`、
/// スタイルの順に引き継ぐ（領域、全体、スタイル）。
#[must_use]
pub fn resolve_spacing(style: UiStyle, user: &UserSpacing) -> StyleSpacing {
    let d = style_spacing(style);
    StyleSpacing {
        window_padding: user.window_padding.unwrap_or(d.window_padding),
        window_border: user.window_border.unwrap_or(d.window_border),
        gap: user.gap.unwrap_or(d.gap),
        input_border: user
            .input_border
            .or(user.window_border)
            .unwrap_or(d.input_border),
        input_padding_x: user.input_padding_x.unwrap_or(d.input_padding_x),
        input_padding_y: user.input_padding_y.unwrap_or(d.input_padding_y),
        input_label_gap: user.input_label_gap.unwrap_or(d.input_label_gap),
        list_row_padding: user.list_row_padding.unwrap_or(d.list_row_padding),
        list_line_spacing: user.list_line_spacing.unwrap_or(d.list_line_spacing),
        status_row_padding: user.status_row_padding.unwrap_or(d.status_row_padding),
        status_line_spacing: user.status_line_spacing.unwrap_or(d.status_line_spacing),
    }
}

/// `modern` の英数字などの書体の候補。 Segoe UI Variable が GDI で選べない場合は、Segoe UI を使う。
pub const MODERN_FACES: [&str; 2] = ["Segoe UI Variable Text", "Segoe UI"];
/// `modern` の CJK の文字の書体の候補。
pub const MODERN_CJK_FACES: [&str; 2] = ["Yu Gothic UI", "Meiryo UI"];
/// `modern` の入力ボックスと候補の一覧の大きさ（0.1 ポイント。 Fluent の Body の 14 epx）。
pub const MODERN_BODY_TENTHS: u16 = 105;
/// `modern` の状態の大きさ（0.1 ポイント。 Fluent の Caption の 12 epx）。
pub const MODERN_CAPTION_TENTHS: u16 = 90;

/// スタイルの、領域ごとの書体。 空の書体と `None` の大きさは、OS のフォント。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyleFonts {
    /// 入力ボックス。
    pub input: FontConfig,
    /// 候補の一覧。
    pub list: FontConfig,
    /// 状態。
    pub status: FontConfig,
}

/// スタイルの書体（`ui/13.3`、`13.4`）。 `classic` は、すべての領域で OS のフォント。
#[must_use]
pub fn style_fonts(style: UiStyle) -> StyleFonts {
    match style {
        UiStyle::Classic => StyleFonts::default(),
        UiStyle::Modern => {
            let font = |tenths| FontConfig {
                faces: MODERN_FACES.iter().map(|s| (*s).to_string()).collect(),
                cjk_faces: MODERN_CJK_FACES.iter().map(|s| (*s).to_string()).collect(),
                size_tenths: Some(tenths),
            };
            StyleFonts {
                input: font(MODERN_BODY_TENTHS),
                list: font(MODERN_BODY_TENTHS),
                status: font(MODERN_CAPTION_TENTHS),
            }
        }
    }
}

/// スタイルの配色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StylePalette {
    /// 背景、文字、選択、`dim`、`accent`、`mark`。
    pub palette: Palette,
    /// ウィンドウと入力ボックスの枠。
    pub border: Rgb,
    /// 入力ボックスの背景。
    pub input_bg: Rgb,
}

/// `modern` のダークの背景（OS から取れなかったときの固定値。 `ui/16.12`）。
const MODERN_DARK_BG: Rgb = Rgb(0x20, 0x20, 0x20);
/// `modern` のダークの文字（同上）。
const MODERN_DARK_FG: Rgb = Rgb(0xEE, 0xEE, 0xEE);
/// `modern` のライトの記号とエラー（OS に該当する色がなく、固定値。 WinUI の `SystemFillColorCritical`）。
const MODERN_LIGHT_MARK: Rgb = Rgb(0xC4, 0x2B, 0x1C);
/// `modern` のダークの記号とエラー（同上）。
const MODERN_DARK_MARK: Rgb = Rgb(0xFF, 0x99, 0xA4);
/// `modern` のダークで、Windows のアクセント カラーを取得できないときの強調の色。
const MODERN_DARK_ACCENT_FALLBACK: Rgb = Rgb(0x60, 0xCD, 0xFF);
/// 枠の色を、背景に文字の色を混ぜる割合（%）。
const BORDER_PERCENT: u8 = 18;
/// ダークの入力ボックスの背景を、背景に文字の色を混ぜる割合（%）。 ライトは、`COLOR_WINDOW`。
const DARK_INPUT_PERCENT: u8 = 5;

/// スタイルの配色。 `classic` は `None`（従来の配色を使う）。
///
/// `modern` は、ライトでは、背景と入力ボックスの背景を `COLOR_WINDOW`、文字を `COLOR_WINDOWTEXT`、強調を Windows の
/// アクセント カラー（なければ `COLOR_HIGHLIGHT`）にし、残りの色（薄い文字、枠、選択した行）を、これらから求める。 ダークは、
/// 背景、文字、記号に、OS の取得元がなく、固定値を使い、同じ規則で残りを求める（`ui/16.11`）。 記号は、ライトとダークとも、
/// OS に該当する色がない。 強調と記号は、背景との対比が 4.5 未満なら、文字の色へ寄せる。
#[must_use]
pub fn style_palette(style: UiStyle, dark: bool, sys: &SysColors) -> Option<StylePalette> {
    if style == UiStyle::Classic {
        return None;
    }
    let (bg, fg, input_bg, accent, mark) = if dark {
        let accent = windows_color_value(WindowsColor::Accent, sys, true)
            .unwrap_or(MODERN_DARK_ACCENT_FALLBACK);
        // 背景と文字は、OS から取れた値（`ui/16.12`）。 取れなければ、固定値。
        let (bg, fg) = sys
            .dark_base
            .map_or((MODERN_DARK_BG, MODERN_DARK_FG), |d| (d.bg, d.fg));
        (
            bg,
            fg,
            mix(bg, fg, DARK_INPUT_PERCENT),
            accent,
            MODERN_DARK_MARK,
        )
    } else {
        let accent = windows_color_value(WindowsColor::Accent, sys, false).unwrap_or(sys.highlight);
        (
            sys.window,
            sys.window_text,
            sys.window,
            accent,
            MODERN_LIGHT_MARK,
        )
    };
    let hover = hover_color(bg, dark);
    Some(StylePalette {
        palette: Palette {
            bg,
            fg,
            // 選択した行は、背景に黒（ライト）または白（ダーク）を薄く混ぜた色で塗り、文字の色は変えない（`ui/16.2`）。
            sel_bg: hover,
            sel_fg: fg,
            dim: derive_dim(bg, fg),
            accent: ensure_contrast(accent, bg, fg),
            mark: ensure_contrast(mark, bg, fg),
        },
        border: mix(bg, fg, BORDER_PERCENT),
        input_bg,
    })
}

/// 角の形を、利用者の指定、スタイルの既定の順に決める（`ui/13.2`、`13.5`）。
#[must_use]
pub fn effective_corner(user: Option<Corner>, style: UiStyle) -> Corner {
    user.unwrap_or(match style {
        UiStyle::Modern => Corner::Round,
        UiStyle::Classic => Corner::System,
    })
}

/// 内側の要素（選択した行、ポインタの下の行、入力ボックス）の角の半径（画素）。 ウィンドウの角の形に合わせる
/// （`round` は 4、`small` は 2、`square` と `system` は 0。 96 DPI の値。 `ui/16.5`）。 DPI に合わせて拡大する。
#[must_use]
pub fn item_corner_radius(corner: Corner, dpi: u32) -> i32 {
    let base: i64 = match corner {
        Corner::Round => 4,
        Corner::Small => 2,
        Corner::Square | Corner::System => 0,
    };
    // 四捨五入。 96 DPI で 0 でない半径は、拡大しても 1 を下回らない。
    let scaled = (base * i64::from(dpi.max(1)) + 48) / 96;
    i32::try_from(if base > 0 { scaled.max(1) } else { 0 }).unwrap_or(0)
}

/// 背景の素材を、利用者の指定、スタイルの既定（どちらも `None`）の順に決める。 ハイ コントラストの間は使わない
/// （`ui/13.6`、`13.10`）。
#[must_use]
pub fn effective_backdrop(user: Option<Backdrop>, high_contrast: bool) -> Backdrop {
    if high_contrast {
        return Backdrop::None;
    }
    user.unwrap_or(Backdrop::None)
}

/// 実際に背景の素材を使うか。 属性の指定か、フレームの拡張が失敗したら、使わない（`ui/13.9`。 拡張のないまま透かして
/// 描くと、背景が黒になるため）。
#[must_use]
pub fn backdrop_in_use(requested: Backdrop, attribute_ok: bool, extend_ok: bool) -> Backdrop {
    if attribute_ok && extend_ok {
        requested
    } else {
        Backdrop::None
    }
}

/// 文字の高さ（画素）。 0.1 ポイントの大きさと DPI から、`大きさ × DPI ÷ 720` を四捨五入する。 整数のポイントでは、
/// 従来の `MulDiv(pt, dpi, 72)` と同じ結果になる（`ui/13.3`）。
#[must_use]
pub fn font_pixel_height(size_tenths: u16, dpi: u32) -> i32 {
    let num = u64::from(size_tenths) * u64::from(dpi);
    i32::try_from((num * 2 + 720) / 1440).unwrap_or(i32::MAX)
}

/// 不透明度（%）の上限。 100 は不透明。
const OPAQUE: u8 = 100;
/// スタイルの既定の不透明度（%）。 どちらのスタイルも同じ（設計書の「要件 13」の節の表）。 入力ボックスの中は不透明、
/// 一覧と状態の行の中とマージンは素材だけ。 不透明度を加える前の見た目と同じにするため。
const STYLE_INPUT_OPACITY: u8 = OPAQUE;
/// 背景の素材を使う間の、一覧と状態の背景の既定の不透明度（%）。 Mica の上の内容の層は、低い不透明度の単色（WinUI の
/// `LayerFillColorDefault`。 ライトは白の 50 %、ダークは 30 %）にする（`ui/16.7`）。 配色の背景色を、この不透明度で重ねる。
const STYLE_AREA_OPACITY_LIGHT: u8 = 50;
const STYLE_AREA_OPACITY_DARK: u8 = 30;
const STYLE_MARGIN_OPACITY: u8 = 0;
/// 選択した行の既定の不透明度（%）。 全体の既定を引き継がず、どの候補を選んでいるかを示すため不透明にする。
const DEFAULT_SELECTED_OPACITY: u8 = OPAQUE;

/// 1 つの区画の背景の不透明度（%）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaOpacity {
    /// 領域の中（入力ボックス、一覧、状態の行）。
    pub inner: u8,
    /// 区画のマージン（外周の余白と、部品の間隔の半分）。
    pub margin: u8,
}

/// 実際に使う背景の不透明度（%。 `ui/13.14`、`13.17`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opacities {
    /// 入力欄の区画。
    pub input: AreaOpacity,
    /// 一覧の区画（入力欄の下の 1 行を含む）。
    pub list: AreaOpacity,
    /// 状態の行の区画。
    pub status: AreaOpacity,
    /// 選択した行。
    pub selected: u8,
}

impl Opacities {
    /// すべての部分が不透明か。 背景の素材を指定したのに素材が見えない（`ui.backdrop_hidden`。 `ui/13.6`）の判定に使う。
    /// `status_visible` が偽のとき、状態の領域は表示しないため、検査しない（全体レビュー UIC-04）。
    #[must_use]
    pub fn all_opaque(&self, status_visible: bool) -> bool {
        let status = if status_visible {
            [self.status.inner, self.status.margin]
        } else {
            [OPAQUE; 2]
        };
        [
            self.input.inner,
            self.input.margin,
            self.list.inner,
            self.list.margin,
            self.selected,
        ]
        .into_iter()
        .chain(status)
        .all(|v| v >= OPAQUE)
    }

    /// 一覧の行の背景の不透明度。 選択した行は、選択した行の不透明度、ほかは一覧の中の不透明度（`ui/13.17`）。
    #[must_use]
    pub fn row(&self, selected: bool) -> u8 {
        if selected {
            self.selected
        } else {
            self.list.inner
        }
    }
}

/// 背景の素材が見えないことを警告するか（`ui.backdrop_hidden`。 `ui/13.6`）。 素材を使っていて、すべての部分が
/// 不透明の場合に真。 表示しない状態の領域は、数えない（`status_visible`）。
#[must_use]
pub fn backdrop_hidden(in_use: Backdrop, opacities: &Opacities, status_visible: bool) -> bool {
    in_use.alpha_buffer() && opacities.all_opaque(status_visible)
}

/// 背景の不透明度を、部分ごとに決める（`ui/13.14`、`13.17`）。
///
/// `backdrop` は、実際に使う素材（`backdrop_in_use` の結果）である。 `None` なら、すべて不透明にする（素材を
/// 表示できない間に、半透明の面が黒く見えないため）。 それ以外は、部分ごとに次の順で決める。
/// - 領域の中: 領域の指定、全体の指定、背景の色の指定（その領域か全体にあれば不透明）、スタイルの既定
/// - マージン: 領域の指定、全体のマージンの指定、全体の指定、全体の背景の色の指定、スタイルの既定
/// - 選択した行: 指定、既定（不透明）。 全体の指定を引き継がない
///
/// 背景の色の指定を、不透明度の指定より後に置くのは、不透明度を書かない利用者の、背景の色の意味（その色で塗る）を
/// 変えないためである。
#[must_use]
pub fn resolve_opacity(
    backdrop: Backdrop,
    user: &UserOpacity,
    colors: &UserStyle,
    layer_dark: Option<bool>,
) -> Opacities {
    // 素材の上の層（`ui/16.7`）は、`modern` だけの既定（`Some(配色がダークか)`）。 `classic` は、従来どおり、素材だけ（0）。
    let area_default = match layer_dark {
        Some(true) => STYLE_AREA_OPACITY_DARK,
        Some(false) => STYLE_AREA_OPACITY_LIGHT,
        None => 0,
    };
    if !backdrop.alpha_buffer() {
        let opaque = AreaOpacity {
            inner: OPAQUE,
            margin: OPAQUE,
        };
        return Opacities {
            input: opaque,
            list: opaque,
            status: opaque,
            selected: OPAQUE,
        };
    }
    let global_bg = colors.global.has_background();
    let by_color = |has_color: bool| (has_color || global_bg).then_some(OPAQUE);
    let inner = |area: Option<u8>, has_color: bool, style: u8| {
        area.or(user.window)
            .or_else(|| by_color(has_color))
            .unwrap_or(style)
    };
    let margin = |area: Option<u8>| {
        area.or(user.window_margin)
            .or(user.window)
            .or_else(|| by_color(false))
            .unwrap_or(STYLE_MARGIN_OPACITY)
    };
    Opacities {
        input: AreaOpacity {
            inner: inner(
                user.input,
                colors.input.has_background(),
                STYLE_INPUT_OPACITY,
            ),
            margin: margin(user.input_margin),
        },
        list: AreaOpacity {
            inner: inner(user.list, colors.list.has_background(), area_default),
            margin: margin(user.list_margin),
        },
        status: AreaOpacity {
            inner: inner(user.status, colors.status.has_background(), area_default),
            margin: margin(user.status_margin),
        },
        // `modern` は、利用者が一覧（または全体）の不透明度を書いたとき、選択した行の既定を、それに合わせる（`ui/16.13`）。
        // 書かなければ、不透明（素材の上の層の既定には合わせない。 薄い塗りが、ほぼ見えなくなるため）。 `classic` は従来どおり。
        selected: user.selected.unwrap_or_else(|| {
            let follows = layer_dark.is_some();
            follows
                .then(|| user.list.or(user.window))
                .flatten()
                .unwrap_or(DEFAULT_SELECTED_OPACITY)
        }),
    }
}

/// アクセント色の文字の色。 Acrylic の上（背景の素材が Acrylic で、その領域の背景の不透明度が 100 未満）では、Microsoft が
/// アクセント色の文字を勧めない（対比を満たさない組み合わせになり得る）ため、通常の文字の色にする。 利用者が色を
/// 指定した（`user_set`）場合は、指定の色のままにする（`ui/16.8`）。
#[must_use]
pub fn text_accent(
    accent: Rgb,
    fg: Rgb,
    backdrop: Backdrop,
    inner_percent: u8,
    user_set: bool,
) -> Rgb {
    if backdrop == Backdrop::Acrylic && inner_percent < OPAQUE && !user_set {
        fg
    } else {
        accent
    }
}

/// 不透明度（%）を、画素のアルファ（0〜255）にする。 四捨五入する。 100 を超える値は 100 として扱う。
#[must_use]
pub fn opacity_alpha(percent: u8) -> u8 {
    let p = u32::from(percent.min(OPAQUE));
    // 0〜100 を 0〜255 に。 50 を足してから 100 で割り、四捨五入にする。
    u8::try_from((p * 255 + 50) / 100).unwrap_or(u8::MAX)
}

/// 入力欄（`EDIT`）の描き方（`ui/13.7`、`13.15`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditPaint {
    /// `EDIT` 自身の描画のまま（背景の素材を使わない間）。
    #[default]
    Native,
    /// 描画を横取りし、入力ボックスの背景で不透明に描く（入力欄の不透明度が 100）。
    Buffered,
    /// 描画を横取りし、面を指定の不透明度（%）で塗り、文字を不透明に重ねる。
    Matte(u8),
}

/// 入力欄の描き方と、カーソルを Furler が描くか（`ui/13.18`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditPlan {
    /// 描き方。
    pub paint: EditPaint,
    /// Windows のカーソルを隠し、Furler がカーソルを描くか。
    pub own_caret: bool,
}

/// 入力欄の描き方を決める（`ui/13.7`、`13.15`、`13.18`）。
///
/// 背景の素材を使う間は、入力欄の不透明度が 100 なら `Buffered`、100 未満なら `Matte`。 カーソルは、背景の素材を使う
/// 間（Windows のカーソルは、半透明の面の上で白く見え、色も指定できないため）と、カーソルの色を指定した間に、Furler が
/// 描く。 ハイ コントラストの間は、色の指定を使わない（`ui/9.6`）ため、Windows のカーソルのままにする。
#[must_use]
pub fn edit_plan(
    in_use: Backdrop,
    input_opacity: u8,
    caret_color_set: bool,
    high_contrast: bool,
) -> EditPlan {
    // 全体のアルファ（`Layered`）は、画素ごとのアルファのバッファを使わないため、入力欄を横取りして描かない（`ui/17.3`）。
    let backdrop = in_use.alpha_buffer();
    let paint = if !backdrop {
        EditPaint::Native
    } else if input_opacity >= OPAQUE {
        EditPaint::Buffered
    } else {
        EditPaint::Matte(input_opacity)
    };
    EditPlan {
        paint,
        own_caret: backdrop || (caret_color_set && !high_contrast),
    }
}

/// 不透明度の指定が使われないことを警告するか（`ui.opacity_ignored`。 `ui/13.19`）。 実際に使う素材が `None` で、
/// ハイ コントラストでなく、不透明度の項目が 1 つ以上指定されている場合に真。
#[must_use]
pub fn opacity_ignored(in_use: Backdrop, high_contrast: bool, user: &UserOpacity) -> bool {
    !in_use.alpha_buffer() && !high_contrast && *user != UserOpacity::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::UserColors;
    use crate::ui::wincolor::{AccentShades, TEXT_CONTRAST_MIN, contrast_ratio};

    fn area(inner: u8, margin: u8) -> AreaOpacity {
        AreaOpacity { inner, margin }
    }

    /// 素材を使わない間は、指定によらず、すべて不透明。
    /// `transparent`: 素材と同じく、領域ごとの不透明度で決め、既定は層（`classic` も。 `layer_dark` が `Some`）。 `layered` と
    /// `none` は、すべて不透明（全体のアルファは OS が掛ける）。 `alpha_buffer` と `uses_material` の分類（`ui/17`）。
    #[test]
    fn ui_17_the_new_backdrops_are_classified_and_resolved() {
        assert_eq!(
            Backdrop::from_name("transparent"),
            Some(Backdrop::Transparent)
        );
        assert_eq!(Backdrop::from_name("LAYERED"), Some(Backdrop::Layered));
        let table = [
            (Backdrop::None, false, false),
            (Backdrop::Mica, true, true),
            (Backdrop::Acrylic, true, true),
            (Backdrop::MicaAlt, true, true),
            (Backdrop::Transparent, true, false),
            (Backdrop::Layered, false, false),
        ];
        for (b, buffer, material) in table {
            assert_eq!(
                (b.alpha_buffer(), b.uses_material()),
                (buffer, material),
                "{b:?}"
            );
        }
        let none = UserStyle::default();
        let user = UserOpacity::default();
        // 層の既定（`classic` も、`layer_dark` が `Some` なら）。
        let light = resolve_opacity(Backdrop::Transparent, &user, &none, Some(false));
        let dark = resolve_opacity(Backdrop::Transparent, &user, &none, Some(true));
        assert_eq!((light.list.inner, light.status.inner), (50, 50));
        assert_eq!((dark.list.inner, dark.status.inner), (30, 30));
        // 設定が優先する。
        let w = UserOpacity {
            window: Some(10),
            ..user
        };
        assert_eq!(
            resolve_opacity(Backdrop::Transparent, &w, &none, Some(false))
                .list
                .inner,
            10
        );
        // 選択した行は、`classic` の `transparent` でも、書いた不透明度に合わせる（`ui/16.13`、`17.2`）。
        assert_eq!(
            resolve_opacity(Backdrop::Transparent, &w, &none, Some(true)).selected,
            10
        );
        // `none` と `layered` は、すべて不透明（`layered` の全体のアルファは OS が掛ける）。
        for b in [Backdrop::None, Backdrop::Layered] {
            assert!(
                resolve_opacity(b, &w, &none, Some(false)).all_opaque(true),
                "{b:?}"
            );
            assert!(opacity_ignored(b, false, &w), "{b:?}");
            assert!(!opacity_ignored(b, false, &user), "{b:?}");
            assert!(
                !backdrop_hidden(b, &resolve_opacity(b, &w, &none, Some(false)), true),
                "{b:?}"
            );
        }
        // 素材なしの警告の判定: `none` で、不透明度を書いたとき（`layered` も、`none` として判定する）。
        assert!(!opacity_ignored(Backdrop::Transparent, false, &w));
        assert!(!backdrop_hidden(
            Backdrop::Transparent,
            &resolve_opacity(Backdrop::Transparent, &user, &none, Some(false)),
            true,
        ));
        assert!(backdrop_hidden(
            Backdrop::Transparent,
            &resolve_opacity(
                Backdrop::Transparent,
                &UserOpacity {
                    window: Some(100),
                    ..user
                },
                &none,
                Some(false)
            ),
            true,
        ));
    }

    /// `modern` は、一覧か全体の不透明度を書いたとき、選択した行の既定を、それに合わせる。 `selected_background_opacity` が
    /// 優先する。 書かなければ不透明。 `classic` と、素材がない間は、従来どおり（`ui/16.13`）。
    #[test]
    fn ui_16_13_modern_selected_opacity_follows_the_list_opacity_only_when_written() {
        let none = UserStyle::default();
        let sel = |backdrop, user: &UserOpacity, layer| {
            resolve_opacity(backdrop, user, &none, layer).selected
        };
        let w25 = UserOpacity {
            window: Some(25),
            ..UserOpacity::default()
        };
        let l40 = UserOpacity {
            list: Some(40),
            ..w25
        };
        // 全体の指定に従う。 一覧の指定が、全体より優先する。
        assert_eq!(sel(Backdrop::Mica, &w25, Some(false)), 25);
        assert_eq!(sel(Backdrop::Mica, &l40, Some(true)), 40);
        // 状態の行の指定には従わない。
        let st = UserOpacity {
            status: Some(10),
            ..UserOpacity::default()
        };
        assert_eq!(sel(Backdrop::Mica, &st, Some(false)), OPAQUE);
        // 書かなければ、不透明（層の既定 50、30 には合わせない）。
        assert_eq!(
            sel(Backdrop::Mica, &UserOpacity::default(), Some(false)),
            OPAQUE
        );
        assert_eq!(
            sel(Backdrop::Mica, &UserOpacity::default(), Some(true)),
            OPAQUE
        );
        // `selected_background_opacity` が優先する（0 と 100 を含む）。
        for v in [0, 70, 100] {
            let u = UserOpacity {
                selected: Some(v),
                ..l40
            };
            assert_eq!(sel(Backdrop::Mica, &u, Some(false)), v);
        }
        // `classic` は、合わせない。 素材がない間は、不透明。
        assert_eq!(sel(Backdrop::Mica, &w25, None), OPAQUE);
        assert_eq!(sel(Backdrop::None, &w25, Some(false)), OPAQUE);
        // 背景の色の指定で、一覧が不透明になる場合も、不透明度を書かなければ、不透明。
        let mut colored = UserStyle::default();
        colored.list.background = Some(Rgb(1, 2, 3));
        assert_eq!(
            resolve_opacity(
                Backdrop::Mica,
                &UserOpacity::default(),
                &colored,
                Some(false)
            )
            .selected,
            OPAQUE
        );
    }

    #[test]
    fn ui_13_14_without_a_backdrop_every_part_is_opaque() {
        let user = UserOpacity {
            window: Some(10),
            input: Some(20),
            selected: Some(30),
            ..UserOpacity::default()
        };
        let o = resolve_opacity(Backdrop::None, &user, &UserStyle::default(), Some(false));
        assert_eq!(
            o,
            Opacities {
                input: area(100, 100),
                list: area(100, 100),
                status: area(100, 100),
                selected: 100,
            }
        );
        assert!(o.all_opaque(true));
    }

    /// 指定がなければ、スタイルの既定（入力 100、一覧と状態はライト 50・ダーク 30、マージン 0、選択 100。 `ui/16.7`）。
    #[test]
    fn ui_13_14_defaults_keep_the_input_opaque_and_show_the_backdrop_elsewhere() {
        let o = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &UserStyle::default(),
            Some(false),
        );
        assert_eq!(
            o,
            Opacities {
                input: area(100, 0),
                list: area(50, 0),
                status: area(50, 0),
                selected: 100,
            }
        );
        assert!(!o.all_opaque(true));
        // ダークの内容の層は、薄い（30。 `ui/16.7`）。 入力、マージン、選択は、ライトと同じ。
        let d = resolve_opacity(
            Backdrop::Acrylic,
            &UserOpacity::default(),
            &UserStyle::default(),
            Some(true),
        );
        assert_eq!(
            d,
            Opacities {
                input: area(100, 0),
                list: area(30, 0),
                status: area(30, 0),
                selected: 100,
            }
        );
        // `classic`（層の指定なし）は、従来どおり、一覧と状態を素材だけにする（`ui/16.7`）。
        let classic = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &UserStyle::default(),
            None,
        );
        assert_eq!(
            classic,
            Opacities {
                input: area(100, 0),
                list: area(0, 0),
                status: area(0, 0),
                selected: 100,
            }
        );
        // 利用者の `background_opacity = 0` は、層を使わず、素材だけにする。
        let user = UserOpacity {
            window: Some(0),
            ..UserOpacity::default()
        };
        let o = resolve_opacity(Backdrop::Mica, &user, &UserStyle::default(), Some(true));
        assert_eq!((o.list, o.status), (area(0, 0), area(0, 0)));
    }

    /// 引き継ぎの順序: 領域の指定、全体の指定。 マージンは、領域、全体のマージン、全体の順。 選択は、`classic` は全体を引き継がず、`modern` は全体の指定が既定になる。
    #[test]
    fn ui_13_14_area_then_window_and_margin_falls_back_to_the_window_opacity() {
        let window_only = UserOpacity {
            window: Some(40),
            ..UserOpacity::default()
        };
        let o = resolve_opacity(
            Backdrop::MicaAlt,
            &window_only,
            &UserStyle::default(),
            Some(false),
        );
        assert_eq!(
            o,
            Opacities {
                input: area(40, 40),
                list: area(40, 40),
                status: area(40, 40),
                // `modern` は、全体の指定を、選択した行の既定にする（`ui/16.13`）。
                selected: 40,
            }
        );
        // `classic` は、全体の指定を引き継がない。
        let classic = resolve_opacity(Backdrop::MicaAlt, &window_only, &UserStyle::default(), None);
        assert_eq!(classic.selected, 100);
        let mixed = UserOpacity {
            window: Some(40),
            window_margin: Some(15),
            input: Some(70),
            list_margin: Some(5),
            status: Some(90),
            selected: Some(60),
            ..UserOpacity::default()
        };
        let o = resolve_opacity(
            Backdrop::Acrylic,
            &mixed,
            &UserStyle::default(),
            Some(false),
        );
        assert_eq!(
            o,
            Opacities {
                input: area(70, 15),
                list: area(40, 5),
                status: area(90, 15),
                selected: 60,
            }
        );
        // 領域のマージンだけを指定すると、ほかのマージンは、スタイルの既定（0）のまま。
        let margins = UserOpacity {
            input_margin: Some(30),
            status_margin: Some(55),
            ..UserOpacity::default()
        };
        let o = resolve_opacity(Backdrop::Mica, &margins, &UserStyle::default(), Some(false));
        assert_eq!(
            (o.input, o.list, o.status),
            (area(100, 30), area(50, 0), area(50, 55))
        );
    }

    /// 背景の色の指定は、不透明度の指定がないときだけ、不透明にする。 全体の色は、マージンも不透明にする。
    /// Windows の色の名前による背景の指定も、背景の色の指定と同じに、領域を不透明にする（`ui/15`）。
    #[test]
    fn ui_15_a_named_background_color_makes_the_part_opaque_like_a_plain_one() {
        use crate::ui::theme::InputUserColors;
        use crate::ui::wincolor::WindowsColor;
        let named = Some(WindowsColor::Accent);
        let mut user = UserStyle::default();
        user.list.refs.background = named;
        user.status.refs.background = named;
        let o = resolve_opacity(Backdrop::Mica, &UserOpacity::default(), &user, Some(false));
        assert_eq!((o.list, o.status), (area(100, 0), area(100, 0)));
        let input = UserStyle {
            input: InputUserColors {
                refs: crate::ui::wincolor::WindowsRefs {
                    background: named,
                    ..Default::default()
                },
                ..InputUserColors::default()
            },
            ..UserStyle::default()
        };
        // 入力ボックスの既定は、もともと不透明（100）。 名前の指定が、他の領域を変えないことを確かめる。
        let o = resolve_opacity(Backdrop::Mica, &UserOpacity::default(), &input, Some(false));
        assert_eq!((o.list, o.status), (area(50, 0), area(50, 0)));
        let mut global = UserStyle::default();
        global.global.refs.background = named;
        let o = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &global,
            Some(false),
        );
        assert_eq!((o.list, o.status), (area(100, 100), area(100, 100)));
        // 色の指定がなければ、既定のまま。
        let o = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &UserStyle::default(),
            Some(false),
        );
        assert_eq!((o.list, o.status), (area(50, 0), area(50, 0)));
    }

    #[test]
    fn ui_13_14_a_background_color_makes_the_part_opaque_only_without_an_opacity() {
        let red = Some(Rgb(0xFF, 0, 0));
        let list_color = UserStyle {
            list: UserColors {
                background: red,
                ..UserColors::default()
            },
            ..UserStyle::default()
        };
        let o = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &list_color,
            Some(false),
        );
        assert_eq!(
            (o.input, o.list, o.status),
            (area(100, 0), area(100, 0), area(50, 0))
        );
        let status_color = UserStyle {
            status: UserColors {
                background: red,
                ..UserColors::default()
            },
            ..UserStyle::default()
        };
        let o = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &status_color,
            Some(false),
        );
        assert_eq!((o.list, o.status), (area(50, 0), area(100, 0)));
        let global = UserStyle {
            global: UserColors {
                background: red,
                ..UserColors::default()
            },
            ..UserStyle::default()
        };
        let o = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &global,
            Some(false),
        );
        assert!(o.all_opaque(true), "{o:?}");
        // 不透明度の指定があれば、色を指定しても、その不透明度で塗る。
        let user = UserOpacity {
            window: Some(50),
            ..UserOpacity::default()
        };
        let o = resolve_opacity(Backdrop::Mica, &user, &global, Some(false));
        assert_eq!((o.list, o.status), (area(50, 50), area(50, 50)));
        let o = resolve_opacity(Backdrop::Mica, &user, &list_color, Some(false));
        assert_eq!(o.list, area(50, 50));
        // 入力ボックスの色を指定し、全体の不透明度だけがあるときも、その不透明度で塗る。
        let input_color = UserStyle {
            input: crate::ui::theme::InputUserColors {
                background: red,
                ..Default::default()
            },
            ..UserStyle::default()
        };
        let o = resolve_opacity(Backdrop::Mica, &user, &input_color, Some(false));
        assert_eq!(o.input, area(50, 50));
        let o = resolve_opacity(
            Backdrop::Mica,
            &UserOpacity::default(),
            &input_color,
            Some(false),
        );
        assert_eq!(o.input, area(100, 0));
    }

    /// すべて不透明かは、7 つの部分のすべてを見る（1 つでも 100 未満なら偽）。
    #[test]
    fn ui_13_6_all_opaque_checks_every_part() {
        let full = Opacities {
            input: area(100, 100),
            list: area(100, 100),
            status: area(100, 100),
            selected: 100,
        };
        assert!(full.all_opaque(true));
        let lowered: [fn(&mut Opacities); 7] = [
            |o| o.input.inner = 99,
            |o| o.input.margin = 99,
            |o| o.list.inner = 99,
            |o| o.list.margin = 99,
            |o| o.status.inner = 99,
            |o| o.status.margin = 99,
            |o| o.selected = 99,
        ];
        for (i, lower) in lowered.iter().enumerate() {
            let mut o = full;
            lower(&mut o);
            assert!(!o.all_opaque(true), "{i}");
        }
    }

    /// 全体レビュー UIC-04: 状態の領域を表示しないとき、その不透明度（指定がなければ、既定の半透明）は、素材が見えるかの判定に使わない。
    #[test]
    fn ui_13_6_a_hidden_status_area_is_ignored_by_backdrop_hidden() {
        let opaque = area(100, 100);
        let o = Opacities {
            input: opaque,
            list: opaque,
            status: area(50, 30),
            selected: 100,
        };
        assert!(!backdrop_hidden(Backdrop::Mica, &o, true), "表示中の半透明");
        assert!(
            backdrop_hidden(Backdrop::Mica, &o, false),
            "非表示なら、素材は見えない"
        );
        // 状態以外が半透明なら、非表示でも、素材は見える。
        let some = Opacities {
            list: area(40, 100),
            ..o
        };
        assert!(!backdrop_hidden(Backdrop::Mica, &some, false));
        assert!(!backdrop_hidden(Backdrop::None, &o, false));
    }

    /// 全体レビュー UIC-03: 入力欄の横取り描画は、画素ごとのアルファの方式（素材と `Transparent`）だけ。 `Layered` と `None` は、そのまま。
    #[test]
    fn ui_17_3_a_layered_window_does_not_take_over_the_edit_painting() {
        for b in [Backdrop::None, Backdrop::Layered] {
            let plan = edit_plan(b, 100, false, false);
            assert_eq!(plan.paint, EditPaint::Native, "{b:?}");
            assert!(!plan.own_caret, "{b:?}");
        }
        let plan = edit_plan(Backdrop::Layered, 100, true, false);
        assert_eq!(plan.paint, EditPaint::Native);
        assert!(plan.own_caret, "カーソルの色の指定は、従来どおり");
        for b in [
            Backdrop::Mica,
            Backdrop::Acrylic,
            Backdrop::MicaAlt,
            Backdrop::Transparent,
        ] {
            let plan = edit_plan(b, 100, false, false);
            assert_eq!(plan.paint, EditPaint::Buffered, "{b:?}");
            assert!(plan.own_caret, "{b:?}");
            assert_eq!(
                edit_plan(b, 60, false, false).paint,
                EditPaint::Matte(60),
                "{b:?}"
            );
        }
    }

    /// 素材が見えない警告: 素材を使い、すべて不透明のときだけ。 行の不透明度: 選択した行と、ほかの行で別。
    #[test]
    fn ui_13_6_backdrop_hidden_needs_a_backdrop_and_every_part_opaque() {
        let full = Opacities {
            input: area(100, 100),
            list: area(100, 100),
            status: area(100, 100),
            selected: 100,
        };
        let partial = Opacities {
            list: area(40, 100),
            selected: 60,
            ..full
        };
        assert!(backdrop_hidden(Backdrop::Mica, &full, true));
        assert!(!backdrop_hidden(Backdrop::None, &full, true));
        assert!(!backdrop_hidden(Backdrop::Mica, &partial, true));
        assert_eq!((partial.row(true), partial.row(false)), (60, 40));
    }

    #[test]
    fn ui_13_14_opacity_alpha_rounds_percent_to_0_255() {
        for (p, a) in [
            (0, 0),
            (1, 3),
            (50, 128),
            (70, 179),
            (99, 252),
            (100, 255),
            (200, 255),
        ] {
            assert_eq!(opacity_alpha(p), a, "{p}");
        }
    }

    /// 描き方: 素材なしは `Native`、素材ありは不透明度 100 で `Buffered`、未満で `Matte`。 カーソルは、素材ありか、
    /// 色の指定あり（ハイ コントラストでない）のとき、Furler が描く。
    #[test]
    fn ui_13_18_edit_plan_follows_the_backdrop_opacity_and_caret_color() {
        let plan = |paint, own_caret| EditPlan { paint, own_caret };
        assert_eq!(
            edit_plan(Backdrop::None, 50, false, false),
            plan(EditPaint::Native, false)
        );
        assert_eq!(
            edit_plan(Backdrop::None, 100, true, false),
            plan(EditPaint::Native, true)
        );
        assert_eq!(
            edit_plan(Backdrop::None, 100, true, true),
            plan(EditPaint::Native, false)
        );
        assert_eq!(
            edit_plan(Backdrop::Mica, 100, false, false),
            plan(EditPaint::Buffered, true)
        );
        assert_eq!(
            edit_plan(Backdrop::Mica, 99, false, false),
            plan(EditPaint::Matte(99), true)
        );
        assert_eq!(
            edit_plan(Backdrop::MicaAlt, 0, false, true),
            plan(EditPaint::Matte(0), true)
        );
        assert_eq!(EditPlan::default(), plan(EditPaint::Native, false));
    }

    /// 素材がない間に不透明度を書いたときだけ警告する。 ハイ コントラストの間と、指定がないときは警告しない。
    #[test]
    fn ui_13_19_opacity_is_reported_as_ignored_only_without_a_backdrop() {
        let set = UserOpacity {
            status_margin: Some(0),
            ..UserOpacity::default()
        };
        let none = UserOpacity::default();
        assert!(opacity_ignored(Backdrop::None, false, &set));
        assert!(!opacity_ignored(Backdrop::None, true, &set));
        assert!(!opacity_ignored(Backdrop::None, false, &none));
        assert!(!opacity_ignored(Backdrop::Mica, false, &set));
    }

    #[test]
    fn ui_13_1_names_are_case_insensitive_and_unknown_names_are_none() {
        assert_eq!(UiStyle::default(), UiStyle::Modern);
        assert_eq!(UiStyle::from_name(" Classic "), Some(UiStyle::Classic));
        assert_eq!(UiStyle::from_name("MODERN"), Some(UiStyle::Modern));
        assert_eq!(UiStyle::from_name("fluent"), None);
        assert_eq!(Corner::from_name("round"), Some(Corner::Round));
        assert_eq!(Corner::from_name("small"), Some(Corner::Small));
        assert_eq!(Corner::from_name("square"), Some(Corner::Square));
        assert_eq!(Corner::from_name("system"), Some(Corner::System));
        assert_eq!(Corner::from_name("rounded"), None);
        assert_eq!(Backdrop::from_name("Mica"), Some(Backdrop::Mica));
        assert_eq!(Backdrop::from_name("acrylic"), Some(Backdrop::Acrylic));
        assert_eq!(Backdrop::from_name("mica_alt"), Some(Backdrop::MicaAlt));
        assert_eq!(Backdrop::from_name("none"), Some(Backdrop::None));
        assert_eq!(Backdrop::from_name("tabbed"), None);
    }

    #[test]
    fn ui_13_3_classic_spacing_equals_the_previous_fixed_values() {
        let c = style_spacing(UiStyle::Classic);
        assert_eq!(
            (c.window_padding, c.window_border, c.gap, c.input_border),
            (8, 1, 4, 1)
        );
        assert_eq!(
            (c.input_padding_x, c.input_padding_y, c.input_label_gap),
            (6, 6, 8)
        );
        assert_eq!(
            (
                c.list_row_padding,
                c.list_line_spacing,
                c.status_row_padding,
                c.status_line_spacing
            ),
            (3, 6, 3, 6)
        );
    }

    #[test]
    fn ui_13_2_modern_spacing_values_follow_the_design_table() {
        let m = style_spacing(UiStyle::Modern);
        assert_eq!(
            (m.window_padding, m.window_border, m.gap, m.input_border),
            (12, 0, 8, 1)
        );
        assert_eq!(
            (m.input_padding_x, m.input_padding_y, m.input_label_gap),
            (8, 8, 8)
        );
        assert_eq!(
            (
                m.list_row_padding,
                m.list_line_spacing,
                m.status_row_padding,
                m.status_line_spacing
            ),
            (4, 8, 4, 8)
        );
    }

    /// `modern` の余白は、枠の線（1）を除いて、4 の倍数（`ui/16.9`）。
    #[test]
    fn ui_16_9_modern_spacing_values_are_multiples_of_four_except_the_border_line() {
        let m = style_spacing(UiStyle::Modern);
        for (name, v) in [
            ("window_padding", m.window_padding),
            ("gap", m.gap),
            ("input_padding_x", m.input_padding_x),
            ("input_padding_y", m.input_padding_y),
            ("input_label_gap", m.input_label_gap),
            ("list_row_padding", m.list_row_padding),
            ("list_line_spacing", m.list_line_spacing),
            ("status_row_padding", m.status_row_padding),
            ("status_line_spacing", m.status_line_spacing),
        ] {
            assert_eq!(v % 4, 0, "{name} = {v}");
        }
    }

    /// 内側の要素の角の半径: `round` は 4、`small` は 2、`square` と `system` は 0。 DPI に合わせて拡大し、0 でなければ 1 以上
    /// （`ui/16.5`）。
    #[test]
    fn ui_16_5_the_item_corner_radius_follows_the_window_corner_and_the_dpi() {
        assert_eq!(item_corner_radius(Corner::Round, 96), 4);
        assert_eq!(item_corner_radius(Corner::Small, 96), 2);
        assert_eq!(item_corner_radius(Corner::Square, 96), 0);
        assert_eq!(item_corner_radius(Corner::System, 96), 0);
        assert_eq!(item_corner_radius(Corner::Round, 144), 6);
        assert_eq!(item_corner_radius(Corner::Round, 192), 8);
        assert_eq!(item_corner_radius(Corner::Small, 120), 3, "2.5 は四捨五入");
        assert_eq!(
            item_corner_radius(Corner::Small, 24),
            1,
            "縮小しても 1 以上"
        );
        assert_eq!(item_corner_radius(Corner::Square, 192), 0);
        assert_eq!(
            item_corner_radius(Corner::Round, 0),
            1,
            "DPI 0 は 1 として扱う"
        );
    }

    /// Acrylic の上の、アクセント色の文字（`ui/16.8`）。 Acrylic で、背景の不透明度が 100 未満で、利用者の指定がないときだけ、文字の色。
    #[test]
    fn ui_16_8_accent_text_is_replaced_only_on_a_see_through_acrylic_without_a_user_color() {
        let (accent, fg) = (Rgb(1, 2, 3), Rgb(4, 5, 6));
        let t = |b, p, set| text_accent(accent, fg, b, p, set);
        assert_eq!(t(Backdrop::Acrylic, 50, false), fg);
        assert_eq!(t(Backdrop::Acrylic, 0, false), fg);
        assert_eq!(t(Backdrop::Acrylic, 99, false), fg);
        assert_eq!(t(Backdrop::Acrylic, 100, false), accent, "不透明");
        assert_eq!(t(Backdrop::Acrylic, 50, true), accent, "利用者の指定");
        for b in [Backdrop::None, Backdrop::Mica, Backdrop::MicaAlt] {
            assert_eq!(t(b, 0, false), accent, "{b:?}");
        }
    }

    #[test]
    fn ui_13_2_user_spacing_wins_and_the_input_border_inherits_the_window_border() {
        let none = UserSpacing::default();
        assert_eq!(
            resolve_spacing(UiStyle::Modern, &none),
            style_spacing(UiStyle::Modern)
        );
        let user = UserSpacing {
            window_padding: Some(2),
            window_border: Some(3),
            gap: Some(5),
            input_padding_x: Some(11),
            input_padding_y: Some(12),
            input_label_gap: Some(13),
            list_row_padding: Some(14),
            list_line_spacing: Some(15),
            status_row_padding: Some(16),
            status_line_spacing: Some(17),
            input_border: None,
        };
        let r = resolve_spacing(UiStyle::Modern, &user);
        assert_eq!(
            r,
            StyleSpacing {
                window_padding: 2,
                window_border: 3,
                gap: 5,
                input_border: 3,
                input_padding_x: 11,
                input_padding_y: 12,
                input_label_gap: 13,
                list_row_padding: 14,
                list_line_spacing: 15,
                status_row_padding: 16,
                status_line_spacing: 17,
            }
        );
        let own = UserSpacing {
            input_border: Some(0),
            window_border: Some(3),
            ..UserSpacing::default()
        };
        assert_eq!(resolve_spacing(UiStyle::Classic, &own).input_border, 0);
        let only_input = UserSpacing {
            input_border: Some(4),
            ..UserSpacing::default()
        };
        let r = resolve_spacing(UiStyle::Modern, &only_input);
        assert_eq!((r.input_border, r.window_border), (4, 0));
    }

    #[test]
    fn ui_13_4_modern_fonts_and_sizes_and_classic_uses_the_os_font() {
        assert_eq!(style_fonts(UiStyle::Classic), StyleFonts::default());
        let m = style_fonts(UiStyle::Modern);
        for (f, tenths) in [(&m.input, 105), (&m.list, 105), (&m.status, 90)] {
            assert_eq!(f.faces, ["Segoe UI Variable Text", "Segoe UI"]);
            assert_eq!(f.cjk_faces, ["Yu Gothic UI", "Meiryo UI"]);
            assert_eq!(f.size_tenths, Some(tenths));
        }
    }

    fn os_colors(accent: bool) -> SysColors {
        SysColors {
            window: Rgb(0xFF, 0xFF, 0xFF),
            window_text: Rgb(0, 0, 0),
            highlight: Rgb(0x00, 0x78, 0xD4),
            highlight_text: Rgb(0xFF, 0xFF, 0xFF),
            gray_text: Rgb(0x6D, 0x6D, 0x6D),
            accent: accent.then_some(AccentShades {
                base: Rgb(0xE8, 0x11, 0x23),
                dark1: Rgb(0xD2, 0x0E, 0x1E),
                light2: Rgb(0xF4, 0x67, 0x62),
            }),
            dark_base: None,
        }
    }

    /// `modern` のライトは、OS の色（`COLOR_WINDOW`、`COLOR_WINDOWTEXT`、アクセント）から求める。 ダークは、背景、文字、記号が
    /// 固定値で、残りを同じ規則で求める。 `classic` は、配色を持たない（`ui/16.11`）。
    #[test]
    fn ui_16_11_modern_palette_is_derived_from_the_os_colors() {
        let os = os_colors(true);
        assert_eq!(style_palette(UiStyle::Classic, false, &os), None);
        assert_eq!(style_palette(UiStyle::Classic, true, &os), None);
        let l = style_palette(UiStyle::Modern, false, &os).unwrap();
        let p = l.palette;
        assert_eq!((p.bg, p.fg), (Rgb(0xFF, 0xFF, 0xFF), Rgb(0, 0, 0)));
        assert_eq!(
            l.input_bg, os.window,
            "ライトの入力ボックスは `COLOR_WINDOW`"
        );
        // 選択した行: 背景に黒を 4 %（`hover_color`）。 文字は、通常の文字と同じ。
        assert_eq!((p.sel_bg, p.sel_fg), (Rgb(0xF5, 0xF5, 0xF5), p.fg));
        assert_eq!(p.sel_bg, hover_color(p.bg, false));
        // 薄い文字は、背景に文字を 55 % 混ぜた色（対比 4.7）。 枠は 18 %。
        assert_eq!(p.dim, Rgb(0x73, 0x73, 0x73));
        assert_eq!(l.border, Rgb(0xD1, 0xD1, 0xD1));
        // 強調は、アクセント カラーの塗り用の変種（ライトは `AccentDark1`）。 対比が 4.5 以上のため、そのまま。 記号は固定値。
        assert_eq!(p.accent, Rgb(0xD2, 0x0E, 0x1E));
        assert_eq!(p.mark, Rgb(0xC4, 0x2B, 0x1C));
        let d = style_palette(UiStyle::Modern, true, &os).unwrap();
        let q = d.palette;
        assert_eq!((q.bg, q.fg), (Rgb(0x20, 0x20, 0x20), Rgb(0xEE, 0xEE, 0xEE)));
        assert_eq!(d.input_bg, Rgb(0x2A, 0x2A, 0x2A), "背景に文字を 5 %");
        assert_eq!((q.sel_bg, q.sel_fg), (Rgb(0x2D, 0x2D, 0x2D), q.fg));
        assert_eq!(q.dim, Rgb(0x91, 0x91, 0x91));
        assert_eq!(d.border, Rgb(0x45, 0x45, 0x45));
        assert_eq!(q.accent, Rgb(0xF4, 0x67, 0x62), "ダークは `AccentLight2`");
        assert_eq!(q.mark, Rgb(0xFF, 0x99, 0xA4));
    }

    /// ダークの背景と文字は、OS から取れた値（`dark_base`）を使い、取れなければ固定値。 残りの色は、同じ式で求める（`ui/16.12`）。
    #[test]
    fn ui_16_12_the_dark_palette_uses_the_os_base_when_available_and_derives_the_rest() {
        let mut os = os_colors(true);
        let fixed = style_palette(UiStyle::Modern, true, &os).unwrap();
        assert_eq!(fixed.palette.bg, Rgb(0x20, 0x20, 0x20));
        os.dark_base = Some(crate::ui::theme::DarkBase {
            bg: Rgb(0x18, 0x1C, 0x20),
            fg: Rgb(0xFF, 0xFF, 0xFF),
        });
        let d = style_palette(UiStyle::Modern, true, &os).unwrap();
        let p = d.palette;
        assert_eq!((p.bg, p.fg), (Rgb(0x18, 0x1C, 0x20), Rgb(0xFF, 0xFF, 0xFF)));
        assert_eq!(d.input_bg, mix(p.bg, p.fg, 5));
        assert_eq!(d.border, mix(p.bg, p.fg, 18));
        assert_eq!(p.sel_bg, hover_color(p.bg, true));
        assert_eq!(p.sel_fg, p.fg);
        assert!(contrast_ratio(p.dim, p.bg) >= TEXT_CONTRAST_MIN);
        // ライトは、`dark_base` を使わない。
        let l = style_palette(UiStyle::Modern, false, &os).unwrap();
        assert_eq!(l.palette.bg, os.window);
    }

    /// 配色は、OS の色に追従する: 背景と文字を替えると、薄い文字、枠、選択した行が、それに合わせて変わる。 アクセント カラーを
    /// 取得できないときは、ライトは `COLOR_HIGHLIGHT`、ダークは固定の色。 対比が 4.5 未満の強調は、文字の色へ寄せる（`ui/16.11`）。
    #[test]
    fn ui_16_11_the_derived_colors_follow_the_os_colors_and_keep_the_contrast() {
        // OS の色を替える（ライトの配色）。
        let mut os = os_colors(true);
        os.window = Rgb(0xE0, 0xE8, 0xF0);
        os.window_text = Rgb(0x10, 0x20, 0x30);
        let p = style_palette(UiStyle::Modern, false, &os).unwrap();
        assert_eq!((p.palette.bg, p.palette.fg), (os.window, os.window_text));
        assert_eq!(p.input_bg, os.window);
        assert_eq!(p.border, mix(os.window, os.window_text, 18));
        assert_eq!(p.palette.sel_bg, hover_color(os.window, false));
        assert!(contrast_ratio(p.palette.dim, os.window) >= TEXT_CONTRAST_MIN);
        // アクセント カラーを取得できない: ライトは `COLOR_HIGHLIGHT`（白との対比 4.5 未満なら文字へ寄せる）。
        let none = os_colors(false);
        let l = style_palette(UiStyle::Modern, false, &none)
            .unwrap()
            .palette;
        assert_eq!(
            l.accent,
            ensure_contrast(none.highlight, none.window, none.window_text)
        );
        assert!(contrast_ratio(l.accent, none.window) >= TEXT_CONTRAST_MIN);
        // ダーク: 固定の色。
        let d = style_palette(UiStyle::Modern, true, &none).unwrap().palette;
        assert_eq!(d.accent, Rgb(0x60, 0xCD, 0xFF));
        // 対比が 4.5 未満のアクセント（淡い黄色）は、文字の色へ寄せる。
        let mut pale = os_colors(true);
        pale.accent = Some(AccentShades {
            base: Rgb(0xFF, 0xF1, 0x00),
            dark1: Rgb(0xF0, 0xE0, 0x40),
            light2: Rgb(0xFF, 0xF1, 0x00),
        });
        let y = style_palette(UiStyle::Modern, false, &pale)
            .unwrap()
            .palette;
        assert_ne!(y.accent, Rgb(0xF0, 0xE0, 0x40));
        assert!(contrast_ratio(y.accent, pale.window) >= TEXT_CONTRAST_MIN);
    }

    #[test]
    fn ui_13_5_corner_follows_the_user_then_the_style() {
        assert_eq!(effective_corner(None, UiStyle::Modern), Corner::Round);
        assert_eq!(effective_corner(None, UiStyle::Classic), Corner::System);
        assert_eq!(
            effective_corner(Some(Corner::Square), UiStyle::Modern),
            Corner::Square
        );
        assert_eq!(
            effective_corner(Some(Corner::Small), UiStyle::Classic),
            Corner::Small
        );
    }

    #[test]
    fn ui_13_10_backdrop_defaults_to_none_and_is_off_in_high_contrast() {
        assert_eq!(effective_backdrop(None, false), Backdrop::None);
        assert_eq!(
            effective_backdrop(Some(Backdrop::Mica), false),
            Backdrop::Mica
        );
        assert_eq!(
            effective_backdrop(Some(Backdrop::Acrylic), true),
            Backdrop::None
        );
    }

    #[test]
    fn ui_13_9_backdrop_is_used_only_when_the_attribute_and_the_extension_succeed() {
        let m = Backdrop::Mica;
        assert_eq!(backdrop_in_use(m, true, true), Backdrop::Mica);
        assert_eq!(backdrop_in_use(m, false, true), Backdrop::None);
        assert_eq!(backdrop_in_use(m, true, false), Backdrop::None);
        assert_eq!(backdrop_in_use(m, false, false), Backdrop::None);
        assert_eq!(backdrop_in_use(Backdrop::None, true, true), Backdrop::None);
    }

    #[test]
    fn ui_13_3_integer_sizes_give_the_same_height_as_the_previous_formula() {
        for pt in 6u16..=72 {
            for dpi in [96u32, 120, 144, 168, 192, 240, 288] {
                // 従来の式（`furler-win` の `make_face`）: `(pt * dpi / 72.0).round()`。
                let previous = (f32::from(pt) * dpi as f32 / 72.0).round() as i32;
                assert_eq!(
                    font_pixel_height(pt * 10, dpi),
                    previous,
                    "{pt} pt at {dpi}"
                );
            }
        }
    }

    #[test]
    fn ui_13_4_fractional_sizes_round_half_up() {
        assert_eq!(font_pixel_height(105, 96), 14);
        assert_eq!(font_pixel_height(90, 96), 12);
        assert_eq!(font_pixel_height(105, 144), 21);
        // 10.5 × 120 ÷ 72 = 17.5 → 18。
        assert_eq!(font_pixel_height(105, 120), 18);
        // 6.1 × 96 ÷ 72 = 8.13 → 8。
        assert_eq!(font_pixel_height(61, 96), 8);
    }
}
