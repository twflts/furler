//! 配色の決定（`ui/7.1`、`7.4`、`7.5`、`7.8`、`7.9`、`9.1`、`9.5`、`9.6`、`13.2`）。
//!
//! ハイ コントラストが有効なら、システムの色だけを使う。 そうでなければ、スタイルが `modern` なら、テーマのライトと
//! ダークに応じたスタイルの配色を使う。 `classic` なら、テーマが `light` ならシステムの色、`dark` なら組み込みのダークの
//! 配色、`system` なら OS のアプリのテーマに従う。 その上に、利用者が指定した色を、項目ごとに重ねる。

use super::style::{UiStyle, style_palette};
use super::wincolor::{
    AccentShades, NAMED_STRENGTH_DEFAULT, PLAIN_STRENGTH_DEFAULT, TEXT_CONTRAST_MIN, WindowsColor,
    WindowsRefs, apply_windows_refs, contrast_ratio, mix, readable_text, windows_color_value,
};

/// 色（赤、緑、青）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Win32 の `COLORREF`（`0x00BBGGRR`）。
    #[must_use]
    pub fn colorref(self) -> u32 {
        u32::from(self.0) | (u32::from(self.1) << 8) | (u32::from(self.2) << 16)
    }
}

/// 色の解析の失敗。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorError {
    /// `#RRGGBB` の形でない。
    Format,
}

/// `#RRGGBB`（16 進数の大文字小文字を区別しない）を読む。 `#RGB` と、`#` のない形は不正。
///
/// # Errors
/// `#` で始まる 7 文字の 16 進数でない場合。
pub fn parse_color(s: &str) -> Result<Rgb, ColorError> {
    let hex = s.strip_prefix('#').ok_or(ColorError::Format)?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ColorError::Format);
    }
    let v = u32::from_str_radix(hex, 16).map_err(|_| ColorError::Format)?;
    let [_, r, g, b] = v.to_be_bytes();
    Ok(Rgb(r, g, b))
}

/// テーマの設定。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeSetting {
    /// OS のアプリのテーマに従う。
    #[default]
    System,
    /// ライト（システムの色）。
    Light,
    /// ダーク（組み込みの配色）。
    Dark,
}

impl ThemeSetting {
    /// 設定の名前から。 大文字小文字を区別しない。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    /// ダークの配色を使うか。 `System` は、OS のアプリのテーマ（`os_dark`）に従う。 ハイ コントラストは、呼び出し側が先に判定する。
    #[must_use]
    pub fn is_dark(self, os_dark: bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => os_dark,
        }
    }
}

/// 描画に使う配色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// 背景。
    pub bg: Rgb,
    /// 文字。
    pub fg: Rgb,
    /// 選択した行の背景。
    pub sel_bg: Rgb,
    /// 選択した行の文字。
    pub sel_fg: Rgb,
    /// 目立たせない文字（パスなど）。
    pub dim: Rgb,
    /// 強調（書式の `accent`）。
    pub accent: Rgb,
    /// 可視化した記号。
    pub mark: Rgb,
}

/// OS のシステムの色（`GetSysColor`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SysColors {
    /// `COLOR_WINDOW`。
    pub window: Rgb,
    /// `COLOR_WINDOWTEXT`。
    pub window_text: Rgb,
    /// `COLOR_HIGHLIGHT`。
    pub highlight: Rgb,
    /// `COLOR_HIGHLIGHTTEXT`。
    pub highlight_text: Rgb,
    /// `COLOR_GRAYTEXT`。
    pub gray_text: Rgb,
    /// アクセント カラー（`AccentPalette`。 取得できなければ `None`。 `ui/15`）。
    pub accent: Option<AccentShades>,
    /// ダークの背景と文字（OS から取れ、ダークの色として妥当なとき。 取れなければ `None`。 `ui/16.12`）。
    pub dark_base: Option<DarkBase>,
}

/// ダークの背景と文字の、OS から取った値の、背景の暗さの下限（白との対比）。 `#2C2C2C` は約 14、`#404040` は約 10。
const DARK_BG_MIN_CONTRAST_WITH_WHITE: f64 = 12.0;
/// ダークの背景と文字の対比の下限。
const DARK_TEXT_MIN_CONTRAST: f64 = 7.0;

/// ダークの背景と文字（OS から取った値）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DarkBase {
    /// 背景。
    pub bg: Rgb,
    /// 文字。
    pub fg: Rgb,
}

impl DarkBase {
    /// 取った値が、ダークの背景と文字として妥当なときだけ返す。 背景が、白との対比 12 以上（暗い）で、文字との対比が 7 以上。
    /// 非公式の取得元（ダーク用のテーマのクラス）が、Windows の更新で、別の値を返しても、明るい背景を使わないため。
    #[must_use]
    pub fn plausible(bg: Rgb, fg: Rgb) -> Option<Self> {
        let dark = contrast_ratio(bg, Rgb(0xFF, 0xFF, 0xFF)) >= DARK_BG_MIN_CONTRAST_WITH_WHITE;
        (dark && contrast_ratio(fg, bg) >= DARK_TEXT_MIN_CONTRAST).then_some(Self { bg, fg })
    }
}

/// 利用者が指定した色。 指定のない項目は `None`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UserColors {
    /// 背景。
    pub background: Option<Rgb>,
    /// 文字。
    pub foreground: Option<Rgb>,
    /// 選択した行の背景。
    pub selected_background: Option<Rgb>,
    /// 選択した行の文字。
    pub selected_foreground: Option<Rgb>,
    /// 目立たせない文字（パスなど）。
    pub dim: Option<Rgb>,
    /// 強調。
    pub accent: Option<Rgb>,
    /// 可視化した記号、エラー。
    pub mark: Option<Rgb>,
    /// ウィンドウの枠。 全体の指定だけが使う。
    pub border: Option<Rgb>,
    /// 選択した行の指標の棒（`ui/15.7`）。 候補の一覧の指定だけが使う。
    pub indicator: Option<Rgb>,
    /// ポインタの下の行（選択していない行）の背景（`ui/16.4`）。 候補の一覧の指定だけが使う。
    pub hover: Option<Rgb>,
    /// `selected_foreground = "auto"`（`ui/15.6`）。
    pub selected_foreground_auto: bool,
    /// Windows の色の名前で指定した項目（`ui/15`）。 色は、名前を解決した後に、各項目に入る。
    pub refs: WindowsRefs,
}

impl UserColors {
    /// 背景の色の指定があるか。 Windows の色の名前による指定も含む（`ui/13.14` の不透明度の既定が、背景の色の指定を見る）。
    #[must_use]
    pub fn has_background(&self) -> bool {
        self.background.is_some() || self.refs.background.is_some()
    }
}

impl InputUserColors {
    /// カーソルの色の指定があるか。 Windows の色の名前による指定も含む（`ui/13.18`）。
    #[must_use]
    pub fn has_caret(&self) -> bool {
        self.caret.is_some() || self.refs.caret.is_some()
    }

    /// 背景の色の指定があるか。 Windows の色の名前による指定も含む。
    #[must_use]
    pub fn has_background(&self) -> bool {
        self.background.is_some() || self.refs.background.is_some()
    }
}

/// 組み込みのダークの配色（案。 実機で調整する）。
#[must_use]
pub fn dark_palette() -> Palette {
    Palette {
        bg: Rgb(0x20, 0x20, 0x20),
        fg: Rgb(0xE0, 0xE0, 0xE0),
        sel_bg: Rgb(0x26, 0x4F, 0x78),
        sel_fg: Rgb(0xFF, 0xFF, 0xFF),
        dim: Rgb(0x9A, 0x9A, 0x9A),
        accent: Rgb(0x4F, 0xC1, 0xFF),
        mark: Rgb(0xFF, 0xB4, 0x54),
    }
}

fn system_palette(sys: &SysColors, high_contrast: bool) -> Palette {
    Palette {
        bg: sys.window,
        fg: sys.window_text,
        sel_bg: sys.highlight,
        sel_fg: sys.highlight_text,
        dim: sys.gray_text,
        accent: sys.highlight,
        // ハイ コントラストでは、システムの色だけを使う。 通常のライトでは、背景と区別できる濃い橙を使う。
        mark: if high_contrast {
            sys.window_text
        } else {
            Rgb(0xB4, 0x5F, 0x06)
        },
    }
}

/// 配色を決める。
#[must_use]
pub fn resolve_palette(
    theme: ThemeSetting,
    os_dark: bool,
    high_contrast: bool,
    sys: &SysColors,
    user: &UserColors,
) -> Palette {
    if high_contrast {
        return system_palette(sys, true);
    }
    let dark = theme.is_dark(os_dark);
    let mut p = if dark {
        dark_palette()
    } else {
        system_palette(sys, false)
    };
    if let Some(c) = user.background {
        p.bg = c;
    }
    if let Some(c) = user.foreground {
        p.fg = c;
    }
    if let Some(c) = user.selected_background {
        p.sel_bg = c;
    }
    if let Some(c) = user.selected_foreground {
        p.sel_fg = c;
    }
    if let Some(c) = user.dim {
        p.dim = c;
    }
    if let Some(c) = user.accent {
        p.accent = c;
    }
    if let Some(c) = user.mark {
        p.mark = c;
    }
    p
}

/// 領域の配色。 項目は、描画に使う配色と同じ。
pub type AreaColors = Palette;

/// 入力ボックスの、利用者が指定した色。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputUserColors {
    /// 入力ボックスの背景。
    pub background: Option<Rgb>,
    /// 入力欄の文字。
    pub foreground: Option<Rgb>,
    /// 入力ボックスの枠。
    pub border: Option<Rgb>,
    /// ラベル（`Run:`、`Args:`）の文字。
    pub label: Option<Rgb>,
    /// 入力欄のカーソル（`ui/13.18`）。 入力ボックスだけに置く（`label` と同じ）。
    pub caret: Option<Rgb>,
    /// 入力ボックスの下端のフォーカスの線（`ui/16.6`）。 入力ボックスだけに置く。
    pub focus: Option<Rgb>,
    /// Windows の色の名前で指定した項目。
    pub refs: WindowsRefs,
}

/// 利用者が指定した色の全体。 全体（`[ui.colors]`）と、領域ごと。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UserStyle {
    /// `[ui.colors]`。
    pub global: UserColors,
    /// `[ui.input.colors]`。
    pub input: InputUserColors,
    /// `[ui.list.colors]`。 `border` は使わない。
    pub list: UserColors,
    /// `[ui.status.colors]`。 `border` は使わない。
    pub status: UserColors,
}

impl UserStyle {
    /// 一覧の `accent` の色の指定があるか（領域の指定、全体の指定。 名前による指定も含む）。
    #[must_use]
    pub fn list_accent_set(&self) -> bool {
        self.list.accent.is_some()
            || self.list.refs.accent.is_some()
            || self.global.accent.is_some()
            || self.global.refs.accent.is_some()
    }

    /// 全体の `accent` の色の指定があるか（名前による指定も含む）。
    #[must_use]
    pub fn global_accent_set(&self) -> bool {
        self.global.accent.is_some() || self.global.refs.accent.is_some()
    }

    /// 状態の `accent` の色の指定があるか。
    #[must_use]
    pub fn status_accent_set(&self) -> bool {
        self.status.accent.is_some()
            || self.status.refs.accent.is_some()
            || self.global.accent.is_some()
            || self.global.refs.accent.is_some()
    }

    /// 入力ボックスのラベルの色の指定があるか（`label`、全体の `accent`）。
    #[must_use]
    pub fn label_set(&self) -> bool {
        self.input.label.is_some()
            || self.input.refs.label.is_some()
            || self.global.accent.is_some()
            || self.global.refs.accent.is_some()
    }
}

/// 入力ボックスの配色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputColors {
    /// 背景。
    pub bg: Rgb,
    /// 文字。
    pub fg: Rgb,
    /// 枠。
    pub border: Rgb,
    /// ラベルの文字。
    pub label: Rgb,
    /// 入力欄のカーソル（`ui/13.18`）。 Furler が自分でカーソルを描くときに使う。
    pub caret: Rgb,
    /// 入力ボックスの下端のフォーカスの線（`ui/16.6`）。
    pub focus: Rgb,
}

/// 領域ごとの配色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    /// ウィンドウの背景（余白の部分）。
    pub window_bg: Rgb,
    /// ウィンドウの枠。
    pub border: Rgb,
    /// 入力ボックス。
    pub input: InputColors,
    /// 候補の一覧。
    pub list: AreaColors,
    /// 状態。
    pub status: AreaColors,
    /// 選択した行の指標の棒の色（`ui/15.7`）。
    pub indicator: Rgb,
    /// ポインタの下の行（選択していない行）の背景（`ui/16.4`）。
    pub hover: Rgb,
}

/// 領域ごとの配色を決める（`ui/9.1`、`9.5`、`9.6`、`13.2`）。
///
/// 土台は、`modern` ならスタイルの配色に全体の指定を重ねたもの、`classic` なら `resolve_palette` が、テーマ、OS、
/// 全体の指定から決めた配色である。 その上に、領域の指定を、項目ごとに重ねる。 枠と入力ボックスの背景は、領域の指定、
/// 全体の指定、スタイルの値の順に決める。 ハイ コントラストが有効なら、利用者の色もスタイルの配色も使わず、
/// システムの色だけを使う。
#[must_use]
pub fn resolve_style(
    ui_style: UiStyle,
    theme: ThemeSetting,
    os_dark: bool,
    high_contrast: bool,
    sys: &SysColors,
    user: &UserStyle,
) -> Style {
    let preset = if high_contrast {
        None
    } else {
        style_palette(ui_style, theme.is_dark(os_dark), sys)
    };
    let base = match preset {
        Some(sp) => overlay(sp.palette, &user.global),
        None => resolve_palette(theme, os_dark, high_contrast, sys, &user.global),
    };
    if high_contrast {
        return Style {
            window_bg: base.bg,
            border: base.dim,
            input: InputColors {
                bg: base.bg,
                fg: base.fg,
                border: base.dim,
                label: base.accent,
                caret: base.fg,
                focus: base.sel_bg,
            },
            list: base,
            status: base,
            // ハイ コントラストの棒は、選択した行の文字の色（`ui/15.10`）。
            indicator: base.sel_fg,
            hover: base.sel_bg,
        };
    }
    let border = user
        .global
        .border
        .or(preset.map(|p| p.border))
        .unwrap_or(base.dim);
    let input_fg = user.input.foreground.unwrap_or(base.fg);
    let mut list = overlay(base, &user.list);
    if preset.is_some() {
        // `modern` の選択した行は、解決した一覧の背景と文字から求める（`ui/16.2`）。 土台の値は、利用者の背景と文字を
        // 重ねる前の色から求めたため、背景か文字だけを変えると、選択した行が、追従しない。 指定した項目は、そのまま。
        let selected_bg = user
            .list
            .selected_background
            .or(user.global.selected_background);
        let selected_fg = user
            .list
            .selected_foreground
            .or(user.global.selected_foreground);
        if selected_bg.is_none() {
            list.sel_bg = hover_color(list.bg, theme.is_dark(os_dark));
        }
        if selected_fg.is_none() {
            list.sel_fg = list.fg;
        }
    }
    Style {
        window_bg: base.bg,
        border,
        input: InputColors {
            bg: user
                .input
                .background
                .or(user.global.background)
                .or(preset.map(|p| p.input_bg))
                .unwrap_or(base.bg),
            fg: input_fg,
            border: user.input.border.unwrap_or(border),
            label: user.input.label.unwrap_or(base.accent),
            // 指定がなければ、入力欄の文字の色（解決後の値）。
            caret: user.input.caret.unwrap_or(input_fg),
            // 指定がなければ、強調の色。 `modern` の既定は、`resolve_style_full` が Windows のアクセントにする。
            focus: user.input.focus.unwrap_or(base.accent),
        },
        list,
        status: overlay(base, &user.status),
        indicator: user.list.indicator.unwrap_or(list.accent),
        // 指定がなければ、一覧の背景から求める（背景に黒、またはに白を薄く混ぜた色。 `ui/16.4`）。
        hover: user
            .list
            .hover
            .unwrap_or_else(|| hover_color(list.bg, theme.is_dark(os_dark))),
    }
}

/// ポインタの下の行の背景の、背景に混ぜる割合（%。 ライトは黒、ダークは白。 WinUI の `SubtleFillColorSecondary` の
/// 3.5 % と 5.9 % の整数への丸め。 `ui/16.4`）。
const HOVER_PERCENT_LIGHT: u8 = 4;
const HOVER_PERCENT_DARK: u8 = 6;

/// ポインタの下の行の背景（`ui/16.4`）。 背景に、黒（ライト）または白（ダーク）を、薄く混ぜた色。
#[must_use]
pub fn hover_color(bg: Rgb, dark: bool) -> Rgb {
    if dark {
        mix(bg, Rgb(0xFF, 0xFF, 0xFF), HOVER_PERCENT_DARK)
    } else {
        mix(bg, Rgb(0, 0, 0), HOVER_PERCENT_LIGHT)
    }
}

/// `resolve_style_full` の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleResolution {
    /// 領域ごとの配色。
    pub style: Style,
    /// 取得できなかった Windows の色の名前の項目（設定のキー。 `ui/15.9`）。
    pub unavailable: Vec<String>,
}

/// Windows の色の名前（`ui/15`）を解決し、割合（`selected_background_strength`）と、文字の色の規則を適用して、
/// 領域ごとの配色を決める。 `strength` は、設定の割合（`None` は指定なし）。
///
/// 名前の解決は、利用者の色（`user`）の `refs` を、色にして、`resolve_style` の規則に渡す。 その後、候補の一覧に、割合と文字の色の
/// 規則を適用する。 ハイ コントラストが有効なら、名前も割合も使わず、`resolve_style` の結果（システムの色だけ）にする（`ui/15.10`）。
#[must_use]
pub fn resolve_style_full(
    ui_style: UiStyle,
    theme: ThemeSetting,
    os_dark: bool,
    high_contrast: bool,
    sys: &SysColors,
    user: &UserStyle,
    strength: Option<u8>,
) -> StyleResolution {
    if high_contrast {
        return StyleResolution {
            style: resolve_style(ui_style, theme, os_dark, true, sys, user),
            unavailable: Vec::new(),
        };
    }
    let dark = theme.is_dark(os_dark);
    let (mut resolved, unavailable) = apply_windows_refs(user, sys, dark);
    if ui_style == UiStyle::Modern {
        // 指標とフォーカスの線の既定の色は、Windows のアクセント（`AccentFillColorDefault`。 `ui/16.3`）。 利用者が `accent` を
        // 指定した間は、その色（これまでどおり）。 アクセントを取得できなければ、配色の `accent` のまま（警告しない。 利用者が
        // 名前で指定した場合の警告とは別）。
        let os_accent = windows_color_value(WindowsColor::Accent, sys, dark);
        if !user.list_accent_set() {
            resolved.list.indicator = resolved.list.indicator.or(os_accent);
        }
        if !user.global_accent_set() {
            resolved.input.focus = resolved.input.focus.or(os_accent);
        }
    }
    let mut style = resolve_style(ui_style, theme, os_dark, false, sys, &resolved);
    style.list = adjust_selection(style.list, &resolved, strength);
    StyleResolution { style, unavailable }
}

/// 選択した行の背景を、割合で一覧の背景に混ぜ、文字の色の規則を適用する（`ui/15.4`、`15.6`）。
fn adjust_selection(mut list: Palette, user: &UserStyle, strength: Option<u8>) -> Palette {
    // 一覧の指定が、全体の指定より先（一覧が指定していなければ、全体）。
    let bg_name = if user.list.selected_background.is_some()
        || user.list.refs.selected_background.is_some()
    {
        user.list.refs.selected_background
    } else {
        user.global.refs.selected_background
    };
    let strength = strength.unwrap_or(if bg_name.is_some() {
        NAMED_STRENGTH_DEFAULT
    } else {
        PLAIN_STRENGTH_DEFAULT
    });
    if strength < PLAIN_STRENGTH_DEFAULT {
        list.sel_bg = mix(list.bg, list.sel_bg, strength);
    }
    // 文字の色の指定の有無。 一覧の指定が先。
    let list_fg = user.list.selected_foreground.is_some() || user.list.selected_foreground_auto;
    let fg_specified = list_fg
        || user.global.selected_foreground.is_some()
        || user.global.selected_foreground_auto;
    let auto = if list_fg {
        user.list.selected_foreground_auto
    } else {
        user.global.selected_foreground_auto
    };
    let named = matches!(
        bg_name,
        Some(WindowsColor::Accent | WindowsColor::AccentBase | WindowsColor::Highlight)
    );
    let apply_rule = auto || (!fg_specified && named);
    if apply_rule && contrast_ratio(list.sel_fg, list.sel_bg) < TEXT_CONTRAST_MIN {
        list.sel_fg = readable_text(list.sel_bg);
    }
    list
}

/// 土台の配色に、領域の指定を、項目ごとに重ねる。
fn overlay(mut p: Palette, user: &UserColors) -> Palette {
    p.bg = user.background.unwrap_or(p.bg);
    p.fg = user.foreground.unwrap_or(p.fg);
    p.sel_bg = user.selected_background.unwrap_or(p.sel_bg);
    p.sel_fg = user.selected_foreground.unwrap_or(p.sel_fg);
    p.dim = user.dim.unwrap_or(p.dim);
    p.accent = user.accent.unwrap_or(p.accent);
    p.mark = user.mark.unwrap_or(p.mark);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::wincolor::ensure_contrast;

    #[test]
    fn ui_10_15_the_theme_decides_dark_and_the_system_theme_follows_the_os() {
        for os_dark in [false, true] {
            assert!(!ThemeSetting::Light.is_dark(os_dark));
            assert!(ThemeSetting::Dark.is_dark(os_dark));
            assert_eq!(ThemeSetting::System.is_dark(os_dark), os_dark);
        }
    }

    fn sys() -> SysColors {
        SysColors {
            window: Rgb(0xFF, 0xFF, 0xFF),
            window_text: Rgb(0, 0, 0),
            highlight: Rgb(0x00, 0x78, 0xD7),
            highlight_text: Rgb(0xFF, 0xFF, 0xFF),
            gray_text: Rgb(0x6D, 0x6D, 0x6D),
            accent: None,
            dark_base: None,
        }
    }

    fn user() -> UserColors {
        UserColors {
            background: Some(Rgb(1, 2, 3)),
            foreground: Some(Rgb(4, 5, 6)),
            selected_background: Some(Rgb(7, 8, 9)),
            selected_foreground: Some(Rgb(10, 11, 12)),
            ..UserColors::default()
        }
    }

    #[test]
    fn ui_7_1_color_parsing_accepts_only_rrggbb() {
        assert_eq!(parse_color("#202020"), Ok(Rgb(0x20, 0x20, 0x20)));
        assert_eq!(parse_color("#aBcDeF"), Ok(Rgb(0xAB, 0xCD, 0xEF)));
        assert_eq!(parse_color("#0A64AD").map(Rgb::colorref), Ok(0x00AD_640A));
        for bad in [
            "",
            "#",
            "#fff",
            "#FFFFF",
            "#FFFFFFF",
            "FFFFFF",
            "#GG0000",
            "\"#202020\"",
            " #202020",
            "#202020 ",
            "#２０２０２０",
            "red",
            "#+12345",
        ] {
            assert_eq!(parse_color(bad), Err(ColorError::Format), "{bad:?}");
        }
    }

    #[test]
    fn ui_7_9_theme_names() {
        assert_eq!(
            ThemeSetting::from_name("system"),
            Some(ThemeSetting::System)
        );
        assert_eq!(ThemeSetting::from_name("Light"), Some(ThemeSetting::Light));
        assert_eq!(ThemeSetting::from_name("DARK"), Some(ThemeSetting::Dark));
        assert_eq!(ThemeSetting::from_name("auto"), None);
        assert_eq!(ThemeSetting::from_name(""), None);
    }

    #[test]
    fn ui_7_1_all_combinations_follow_the_decision_rules() {
        let sys = sys();
        let sp = system_palette(&sys, false);
        let hc = system_palette(&sys, true);
        let dk = dark_palette();
        for theme in [
            ThemeSetting::System,
            ThemeSetting::Light,
            ThemeSetting::Dark,
        ] {
            for os_dark in [false, true] {
                for high_contrast in [false, true] {
                    for with_user in [false, true] {
                        let u = if with_user {
                            user()
                        } else {
                            UserColors::default()
                        };
                        let got = resolve_palette(theme, os_dark, high_contrast, &sys, &u);
                        let label = format!(
                            "{theme:?} os_dark={os_dark} hc={high_contrast} user={with_user}"
                        );
                        if high_contrast {
                            assert_eq!(
                                got, hc,
                                "{label}: ハイ コントラストは、システムの色だけ（利用者の色も、テーマも使わない）"
                            );
                            continue;
                        }
                        let dark = match theme {
                            ThemeSetting::Light => false,
                            ThemeSetting::Dark => true,
                            ThemeSetting::System => os_dark,
                        };
                        let mut want = if dark { dk } else { sp };
                        if with_user {
                            want.bg = Rgb(1, 2, 3);
                            want.fg = Rgb(4, 5, 6);
                            want.sel_bg = Rgb(7, 8, 9);
                            want.sel_fg = Rgb(10, 11, 12);
                        }
                        assert_eq!(got, want, "{label}");
                    }
                }
            }
        }
    }

    #[test]
    fn ui_7_4_user_colors_override_item_by_item() {
        let u = UserColors {
            background: Some(Rgb(9, 9, 9)),
            ..UserColors::default()
        };
        let p = resolve_palette(ThemeSetting::Dark, false, false, &sys(), &u);
        assert_eq!(p.bg, Rgb(9, 9, 9));
        assert_eq!(p.fg, dark_palette().fg);
        assert_eq!(p.sel_bg, dark_palette().sel_bg);
    }

    #[test]
    fn ui_7_1_the_default_light_palette_is_the_system_colors() {
        let s = sys();
        let p = resolve_palette(
            ThemeSetting::System,
            false,
            false,
            &s,
            &UserColors::default(),
        );
        assert_eq!(
            (p.bg, p.fg, p.sel_bg, p.sel_fg, p.dim),
            (
                s.window,
                s.window_text,
                s.highlight,
                s.highlight_text,
                s.gray_text
            )
        );
    }

    #[test]
    fn ui_7_8_the_dark_palette_contrasts_with_its_background() {
        // 背景と文字、選択の背景と文字の輝度の差が、読める大きさである（目安: 輝度の比が 4.5 以上）。
        fn lum(c: Rgb) -> f64 {
            let f = |v: u8| {
                let s = f64::from(v) / 255.0;
                if s <= 0.03928 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
        }
        fn ratio(a: Rgb, b: Rgb) -> f64 {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        }
        let d = dark_palette();
        assert!(ratio(d.bg, d.fg) >= 4.5);
        assert!(ratio(d.sel_bg, d.sel_fg) >= 4.5);
        assert!(ratio(d.bg, d.dim) >= 4.5);
        assert!(ratio(d.bg, d.accent) >= 4.5);
        assert!(ratio(d.bg, d.mark) >= 4.5);
    }

    fn palette_with(f: impl Fn(&mut Palette)) -> Palette {
        let mut p = system_palette(&sys(), false);
        f(&mut p);
        p
    }

    #[test]
    fn ui_9_1_without_user_colors_every_area_is_the_theme_palette() {
        for (theme, os_dark) in [
            (ThemeSetting::System, false),
            (ThemeSetting::System, true),
            (ThemeSetting::Light, true),
            (ThemeSetting::Dark, false),
        ] {
            let s = resolve_style(
                UiStyle::Classic,
                theme,
                os_dark,
                false,
                &sys(),
                &UserStyle::default(),
            );
            let base = resolve_palette(theme, os_dark, false, &sys(), &UserColors::default());
            assert_eq!((s.list, s.status), (base, base), "{theme:?} {os_dark}");
            assert_eq!(
                s.input,
                InputColors {
                    bg: base.bg,
                    fg: base.fg,
                    border: base.dim,
                    label: base.accent,
                    caret: base.fg,
                    focus: base.accent,
                }
            );
            assert_eq!((s.window_bg, s.border), (base.bg, base.dim));
        }
    }

    #[test]
    fn ui_9_1_area_colors_override_global_colors_item_by_item() {
        let user = UserStyle {
            global: UserColors {
                background: Some(Rgb(1, 1, 1)),
                foreground: Some(Rgb(2, 2, 2)),
                dim: Some(Rgb(3, 3, 3)),
                border: Some(Rgb(4, 4, 4)),
                ..UserColors::default()
            },
            list: UserColors {
                background: Some(Rgb(10, 10, 10)),
                accent: Some(Rgb(11, 11, 11)),
                dim: Some(Rgb(12, 12, 12)),
                selected_foreground: Some(Rgb(13, 13, 13)),
                ..UserColors::default()
            },
            status: UserColors {
                foreground: Some(Rgb(20, 20, 20)),
                mark: Some(Rgb(21, 21, 21)),
                selected_background: Some(Rgb(22, 22, 22)),
                ..UserColors::default()
            },
            input: InputUserColors::default(),
        };
        let s = resolve_style(
            UiStyle::Classic,
            ThemeSetting::Light,
            false,
            false,
            &sys(),
            &user,
        );
        let base = palette_with(|p| {
            p.bg = Rgb(1, 1, 1);
            p.fg = Rgb(2, 2, 2);
            p.dim = Rgb(3, 3, 3);
        });
        assert_eq!(s.window_bg, Rgb(1, 1, 1));
        assert_eq!(s.border, Rgb(4, 4, 4));
        // 一覧: 背景と強調は領域の指定、他は全体の指定。
        assert_eq!(s.list.bg, Rgb(10, 10, 10));
        assert_eq!(s.list.accent, Rgb(11, 11, 11));
        assert_eq!((s.list.fg, s.list.dim), (Rgb(2, 2, 2), Rgb(12, 12, 12)));
        assert_eq!(
            (s.list.sel_bg, s.list.sel_fg),
            (base.sel_bg, Rgb(13, 13, 13))
        );
        // 状態: 文字だけ領域の指定。 背景は、一覧の指定の影響を受けない。
        assert_eq!((s.status.bg, s.status.fg), (Rgb(1, 1, 1), Rgb(20, 20, 20)));
        // 状態: 一覧に書いた `dim` の影響を受けず、全体の `dim` を使う。 記号と選択の背景は、状態の指定。
        assert_eq!(
            (s.status.dim, s.status.mark),
            (Rgb(3, 3, 3), Rgb(21, 21, 21))
        );
        assert_eq!(
            (s.status.sel_bg, s.status.accent),
            (Rgb(22, 22, 22), base.accent)
        );
        // 入力ボックス: 指定がなければ、全体の背景と文字、枠は全体の枠、ラベルは強調。
        assert_eq!(
            s.input,
            InputColors {
                bg: Rgb(1, 1, 1),
                fg: Rgb(2, 2, 2),
                border: Rgb(4, 4, 4),
                label: base.accent,
                caret: Rgb(2, 2, 2),
                focus: base.accent,
            }
        );
    }

    #[test]
    fn ui_9_5_the_input_background_can_differ_from_the_list_background() {
        let user = UserStyle {
            input: InputUserColors {
                background: Some(Rgb(0x2B, 0x2B, 0x2B)),
                foreground: Some(Rgb(0xEE, 0xEE, 0xEE)),
                border: Some(Rgb(0x55, 0x55, 0x55)),
                label: Some(Rgb(0x00, 0xFF, 0x00)),
                caret: Some(Rgb(0xFF, 0x00, 0x00)),
                ..InputUserColors::default()
            },
            ..UserStyle::default()
        };
        let s = resolve_style(
            UiStyle::Classic,
            ThemeSetting::Dark,
            false,
            false,
            &sys(),
            &user,
        );
        assert_eq!(s.input.bg, Rgb(0x2B, 0x2B, 0x2B));
        assert_eq!(s.input.fg, Rgb(0xEE, 0xEE, 0xEE));
        assert_eq!(s.input.border, Rgb(0x55, 0x55, 0x55));
        assert_eq!(s.input.label, Rgb(0x00, 0xFF, 0x00));
        assert_eq!(s.input.caret, Rgb(0xFF, 0x00, 0x00));
        assert_eq!(s.list.bg, dark_palette().bg);
        assert_eq!(s.window_bg, dark_palette().bg);
        // 入力ボックスの枠だけ指定しても、ウィンドウの枠は変わらない。
        assert_eq!(s.border, dark_palette().dim);
    }

    #[test]
    fn ui_9_6_high_contrast_ignores_every_user_color() {
        let c = Some(Rgb(9, 9, 9));
        let all = UserColors {
            background: c,
            foreground: c,
            selected_background: c,
            selected_foreground: c,
            dim: c,
            accent: c,
            mark: c,
            border: c,
            indicator: c,
            ..UserColors::default()
        };
        let user = UserStyle {
            global: all,
            input: InputUserColors {
                background: c,
                foreground: c,
                border: c,
                label: c,
                caret: c,
                ..InputUserColors::default()
            },
            list: all,
            status: all,
        };
        let s = resolve_style(
            UiStyle::Classic,
            ThemeSetting::Dark,
            true,
            true,
            &sys(),
            &user,
        );
        let hc = system_palette(&sys(), true);
        assert_eq!((s.list, s.status), (hc, hc));
        assert_eq!(
            s.input,
            InputColors {
                bg: hc.bg,
                fg: hc.fg,
                border: hc.dim,
                label: hc.accent,
                caret: hc.fg,
                focus: hc.sel_bg,
            }
        );
        assert_eq!((s.window_bg, s.border), (hc.bg, hc.dim));
    }

    #[test]
    fn ui_9_1_global_dim_accent_and_mark_reach_the_palette() {
        let u = UserColors {
            dim: Some(Rgb(1, 2, 3)),
            accent: Some(Rgb(4, 5, 6)),
            mark: Some(Rgb(7, 8, 9)),
            ..UserColors::default()
        };
        let p = resolve_palette(ThemeSetting::Light, false, false, &sys(), &u);
        assert_eq!(
            (p.dim, p.accent, p.mark),
            (Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9))
        );
    }

    #[test]
    fn ui_13_2_modern_uses_its_palette_and_user_colors_still_win_item_by_item() {
        use crate::ui::style::style_palette;
        for dark in [false, true] {
            let theme = if dark {
                ThemeSetting::Dark
            } else {
                ThemeSetting::Light
            };
            let sp = style_palette(UiStyle::Modern, dark, &sys()).unwrap();
            let s = resolve_style(
                UiStyle::Modern,
                theme,
                false,
                false,
                &sys(),
                &UserStyle::default(),
            );
            assert_eq!(s.window_bg, sp.palette.bg);
            assert_eq!(s.list, sp.palette);
            assert_eq!(s.status, sp.palette);
            assert_eq!(s.border, sp.border);
            assert_eq!(s.input.bg, sp.input_bg);
            assert_eq!(s.input.border, sp.border);
            assert_eq!(s.input.fg, sp.palette.fg);
            assert_eq!(s.input.label, sp.palette.accent);
        }
        // `system` のテーマは、OS のダークに従う。
        let s = resolve_style(
            UiStyle::Modern,
            ThemeSetting::System,
            true,
            false,
            &sys(),
            &UserStyle::default(),
        );
        assert_eq!(s.window_bg, Rgb(0x20, 0x20, 0x20));
        // 全体の背景は、スタイルの入力ボックスの背景より先。 領域の指定は、さらに先。
        let mut user = UserStyle::default();
        user.global.background = Some(Rgb(1, 1, 1));
        user.global.border = Some(Rgb(2, 2, 2));
        let s = resolve_style(
            UiStyle::Modern,
            ThemeSetting::Light,
            false,
            false,
            &sys(),
            &user,
        );
        assert_eq!(
            (s.window_bg, s.input.bg, s.list.bg),
            (Rgb(1, 1, 1), Rgb(1, 1, 1), Rgb(1, 1, 1))
        );
        assert_eq!((s.border, s.input.border), (Rgb(2, 2, 2), Rgb(2, 2, 2)));
        user.input.background = Some(Rgb(3, 3, 3));
        user.list.background = Some(Rgb(4, 4, 4));
        let s = resolve_style(
            UiStyle::Modern,
            ThemeSetting::Light,
            false,
            false,
            &sys(),
            &user,
        );
        assert_eq!(
            (s.input.bg, s.list.bg, s.status.bg),
            (Rgb(3, 3, 3), Rgb(4, 4, 4), Rgb(1, 1, 1))
        );
        // ハイ コントラストでは、スタイルの配色も使わない。
        let hc_modern = resolve_style(
            UiStyle::Modern,
            ThemeSetting::Light,
            false,
            true,
            &sys(),
            &user,
        );
        let hc_classic = resolve_style(
            UiStyle::Classic,
            ThemeSetting::Light,
            false,
            true,
            &sys(),
            &user,
        );
        assert_eq!(hc_modern, hc_classic);
        assert_eq!(hc_modern.window_bg, sys().window);
    }
    // ---- Windows の色への追従（`ui/15`） ----

    fn sys_accent() -> SysColors {
        SysColors {
            accent: Some(AccentShades {
                base: Rgb(0xE8, 0x11, 0x23),
                dark1: Rgb(0xD2, 0x0E, 0x1E),
                light2: Rgb(0xF4, 0x67, 0x62),
            }),
            ..sys()
        }
    }

    fn full(
        style: UiStyle,
        theme: ThemeSetting,
        sys: &SysColors,
        user: &UserStyle,
        strength: Option<u8>,
    ) -> StyleResolution {
        resolve_style_full(style, theme, false, false, sys, user, strength)
    }

    fn named_list(w: WindowsColor) -> UserStyle {
        let mut u = UserStyle::default();
        u.list.refs.selected_background = Some(w);
        u
    }

    /// 名前も割合もない設定の配色は、`resolve_style` と同じ（`ui/15.12`）。
    #[test]
    fn ui_15_12_no_windows_color_and_no_strength_keeps_the_current_palette() {
        for style in [UiStyle::Modern, UiStyle::Classic] {
            for theme in [ThemeSetting::Light, ThemeSetting::Dark] {
                for user in [
                    UserStyle::default(),
                    UserStyle {
                        list: user(),
                        ..UserStyle::default()
                    },
                ] {
                    let mut want = resolve_style(style, theme, false, false, &sys_accent(), &user);
                    if style == UiStyle::Modern {
                        // `modern` は、指標とフォーカスの線の既定の色が、Windows のアクセントになる（`ui/16.3`）。
                        let accent = windows_color_value(
                            WindowsColor::Accent,
                            &sys_accent(),
                            theme.is_dark(false),
                        )
                        .unwrap();
                        want.indicator = accent;
                        want.input.focus = accent;
                    }
                    let got = full(style, theme, &sys_accent(), &user, None);
                    assert_eq!(got.style, want, "{style:?} {theme:?}");
                    assert!(got.unavailable.is_empty());
                }
            }
        }
    }

    /// 名前の背景の既定の割合は 20。 変種は、ライトが Dark1、ダークが Light2（`ui/15.1`、`15.4`）。
    #[test]
    fn ui_15_4_a_named_background_is_mixed_at_twenty_percent_by_default() {
        let user = named_list(WindowsColor::Accent);
        let light = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &user,
            None,
        )
        .style;
        let dark = full(
            UiStyle::Modern,
            ThemeSetting::Dark,
            &sys_accent(),
            &user,
            None,
        )
        .style;
        let acc = sys_accent().accent.unwrap();
        assert_eq!(light.list.sel_bg, mix(light.list.bg, acc.dark1, 20));
        assert_eq!(dark.list.sel_bg, mix(dark.list.bg, acc.light2, 20));
        // 基準を取り違えない: 一覧の背景は、スタイルの背景である。
        assert_eq!(
            light.list.bg,
            sys_accent().window,
            "ライトは `COLOR_WINDOW`（`ui/16.11`）"
        );
        assert_eq!(dark.list.bg, Rgb(0x20, 0x20, 0x20));
    }

    /// 割合の指定は、既定に勝つ。 0 は一覧の背景、100 は混ぜない。 `#RRGGBB` の背景でも、指定すれば混ぜる。
    #[test]
    fn ui_15_4_an_explicit_strength_wins_and_applies_to_plain_colors_too() {
        let base = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &named_list(WindowsColor::AccentBase),
            Some(0),
        )
        .style;
        assert_eq!(base.list.sel_bg, base.list.bg, "0 は一覧の背景");
        let full100 = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &named_list(WindowsColor::AccentBase),
            Some(100),
        )
        .style;
        assert_eq!(full100.list.sel_bg, Rgb(0xE8, 0x11, 0x23), "100 は混ぜない");
        let mut plain = UserStyle::default();
        plain.list.selected_background = Some(Rgb(0, 0, 0));
        let unmixed = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &plain,
            None,
        )
        .style;
        assert_eq!(
            unmixed.list.sel_bg,
            Rgb(0, 0, 0),
            "名前でない背景の既定は 100"
        );
        let mixed = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &plain,
            Some(4),
        )
        .style;
        assert_eq!(mixed.list.sel_bg, mix(sys_accent().window, Rgb(0, 0, 0), 4));
    }

    /// 全体の指定の名前も、一覧の指定がなければ、割合の既定に効く。 一覧の指定は、全体に勝つ。
    #[test]
    fn ui_15_4_the_list_background_decides_the_default_strength_before_the_global_one() {
        let mut global_named = UserStyle::default();
        global_named.global.refs.selected_background = Some(WindowsColor::AccentBase);
        let g = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &global_named,
            None,
        )
        .style;
        assert_eq!(g.list.sel_bg, mix(g.list.bg, Rgb(0xE8, 0x11, 0x23), 20));
        let mut list_plain = global_named;
        list_plain.list.selected_background = Some(Rgb(1, 2, 3));
        let l = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &list_plain,
            None,
        )
        .style;
        assert_eq!(
            l.list.sel_bg,
            Rgb(1, 2, 3),
            "一覧の `#RRGGBB` が先。 割合は 100"
        );
    }

    /// 文字の色: 既定の色との対比が 4.5 以上なら、保つ。 未満なら、黒か白（`ui/15.6`）。
    #[test]
    fn ui_15_6_the_selected_text_keeps_its_color_unless_the_contrast_is_below_4_5() {
        let accent = named_list(WindowsColor::Accent);
        let soft = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &accent,
            None,
        )
        .style;
        assert_eq!(
            soft.list.sel_fg,
            sys_accent().window_text,
            "薄い塗りは、既定の文字（`COLOR_WINDOWTEXT`）を保つ"
        );
        let solid = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &accent,
            Some(100),
        )
        .style;
        assert!(contrast_ratio(Rgb(0, 0, 0), solid.list.sel_bg) < TEXT_CONTRAST_MIN);
        assert_eq!(
            solid.list.sel_fg,
            readable_text(solid.list.sel_bg),
            "濃い塗りは、黒か白"
        );
        assert_eq!(solid.list.sel_fg, Rgb(0xFF, 0xFF, 0xFF));
        // ダーク: 既定の文字は白。 Light2（明るい）の 100 % は、白では読めず、黒になる。
        let dark = full(
            UiStyle::Modern,
            ThemeSetting::Dark,
            &sys_accent(),
            &accent,
            Some(100),
        )
        .style;
        assert_eq!(dark.list.sel_bg, Rgb(0xF4, 0x67, 0x62));
        assert_eq!(dark.list.sel_fg, Rgb(0, 0, 0));
    }

    /// `auto` は、`#RRGGBB` の背景にも働く。 文字を指定した場合と、`#RRGGBB` だけの背景は、指定どおり（`ui/15.6`、`15.12`）。
    #[test]
    fn ui_15_6_auto_applies_to_plain_backgrounds_but_explicit_text_does_not() {
        let mut auto = UserStyle::default();
        auto.list.selected_background = Some(Rgb(0x10, 0x10, 0x10));
        auto.list.selected_foreground_auto = true;
        let a = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &auto,
            None,
        )
        .style;
        assert_eq!(
            a.list.sel_fg,
            Rgb(0xFF, 0xFF, 0xFF),
            "既定の黒は、暗い背景で読めない"
        );
        // 同じ背景で、`auto` がない: 既定の文字（濃い灰色）のまま。
        let mut plain = auto;
        plain.list.selected_foreground_auto = false;
        let p = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &plain,
            None,
        )
        .style;
        assert_eq!(p.list.sel_fg, sys_accent().window_text);
        // 名前の背景で、文字を指定: 指定どおり（読めなくても）。
        let mut named_explicit = named_list(WindowsColor::Accent);
        named_explicit.list.selected_foreground = Some(Rgb(0x40, 0x40, 0x40));
        let e = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &named_explicit,
            Some(100),
        )
        .style;
        assert_eq!(e.list.sel_fg, Rgb(0x40, 0x40, 0x40));
        // 全体の `auto`。
        let mut global_auto = UserStyle::default();
        global_auto.global.selected_background = Some(Rgb(0x10, 0x10, 0x10));
        global_auto.global.selected_foreground_auto = true;
        let g = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &global_auto,
            None,
        )
        .style;
        assert_eq!(g.list.sel_fg, Rgb(0xFF, 0xFF, 0xFF));
        // 一覧の文字の指定が、全体の `auto` に勝つ。
        let mut list_wins = global_auto;
        list_wins.list.selected_foreground = Some(Rgb(0x50, 0x50, 0x50));
        let w = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &list_wins,
            None,
        )
        .style;
        assert_eq!(w.list.sel_fg, Rgb(0x50, 0x50, 0x50));
    }

    /// 背景が `windows_highlight_text` のときは、文字の自動の規則を働かせない。 `windows_highlight` は、働かせる。
    #[test]
    fn ui_15_6_highlight_text_as_a_background_does_not_trigger_the_text_rule() {
        let ht = full(
            UiStyle::Classic,
            ThemeSetting::Light,
            &sys_accent(),
            &named_list(WindowsColor::HighlightText),
            Some(100),
        )
        .style;
        assert_eq!(ht.list.sel_bg, Rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(
            ht.list.sel_fg,
            Rgb(0xFF, 0xFF, 0xFF),
            "白の上の白でも、触れない"
        );
        let h = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &named_list(WindowsColor::Highlight),
            Some(100),
        )
        .style;
        assert_eq!(h.list.sel_bg, sys_accent().highlight);
        assert_eq!(
            h.list.sel_fg,
            Rgb(0, 0, 0),
            "既定の文字（濃い灰色）は約 3.8 で 4.5 未満のため、対比が大きい黒（約 4.67）にする"
        );
        assert!(contrast_ratio(Rgb(0, 0, 0), sys_accent().highlight) >= TEXT_CONTRAST_MIN);
    }

    /// 取得できない名前は、指定なしにして、キーを返す。 割合の既定は、名前でないときの 100（`ui/15.9`）。
    #[test]
    fn ui_15_9_an_unavailable_accent_falls_back_to_the_style_color_and_is_reported() {
        let user = named_list(WindowsColor::Accent);
        let got = full(UiStyle::Modern, ThemeSetting::Light, &sys(), &user, None);
        assert_eq!(got.unavailable, ["ui.list.colors.selected_background"]);
        assert_eq!(
            got.style.list.sel_bg,
            hover_color(sys().window, false),
            "スタイルの既定（背景に黒を 4 %）"
        );
        assert_eq!(got.style.list.sel_fg, sys().window_text);
        // 名前の `windows_highlight` は、アクセントがなくても、使える。
        let hl = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys(),
            &named_list(WindowsColor::Highlight),
            None,
        );
        assert!(hl.unavailable.is_empty());
    }

    /// ハイ コントラストは、名前も割合も無視する（`ui/15.10`）。
    #[test]
    fn ui_15_10_high_contrast_ignores_names_and_strength() {
        let mut user = named_list(WindowsColor::Accent);
        user.list.indicator = Some(Rgb(1, 2, 3));
        user.list.selected_foreground_auto = true;
        let hc = resolve_style_full(
            UiStyle::Modern,
            ThemeSetting::Dark,
            true,
            true,
            &sys_accent(),
            &user,
            Some(10),
        );
        let want = resolve_style(
            UiStyle::Modern,
            ThemeSetting::Dark,
            true,
            true,
            &sys_accent(),
            &user,
        );
        assert_eq!(hc.style, want);
        assert!(hc.unavailable.is_empty());
        assert_eq!(hc.style.list.sel_bg, sys_accent().highlight);
        assert_eq!(
            hc.style.indicator,
            sys_accent().highlight_text,
            "棒は、選択した行の文字の色"
        );
    }

    /// ポインタの下の行の背景: ライトは背景に黒を 4 %、ダークは白を 6 % 混ぜた色。 `modern` の選択した行の既定の背景と同じ
    /// （`ui/16.2`、`16.4`）。
    #[test]
    fn ui_16_4_the_hover_color_is_a_faint_black_or_white_over_the_background() {
        assert_eq!(
            hover_color(Rgb(0xF3, 0xF3, 0xF3), false),
            Rgb(0xE9, 0xE9, 0xE9)
        );
        assert_eq!(
            hover_color(Rgb(0xFF, 0xFF, 0xFF), false),
            Rgb(0xF5, 0xF5, 0xF5)
        );
        assert_eq!(
            hover_color(Rgb(0x20, 0x20, 0x20), true),
            Rgb(0x2D, 0x2D, 0x2D)
        );
        assert_eq!(hover_color(Rgb(0, 0, 0), false), Rgb(0, 0, 0));
        assert_eq!(
            hover_color(Rgb(0xFF, 0xFF, 0xFF), true),
            Rgb(0xFF, 0xFF, 0xFF)
        );
        for dark in [false, true] {
            let sp = style_palette(UiStyle::Modern, dark, &sys()).unwrap();
            assert_eq!(
                sp.palette.sel_bg,
                hover_color(sp.palette.bg, dark),
                "`modern` の選択した行の既定と同じ（dark = {dark}）"
            );
            let s = full(
                UiStyle::Modern,
                if dark {
                    ThemeSetting::Dark
                } else {
                    ThemeSetting::Light
                },
                &sys(),
                &UserStyle::default(),
                None,
            )
            .style;
            assert_eq!(s.hover, hover_color(s.list.bg, dark));
        }
        // ハイ コントラスト: 選択の色。
        let hc = resolve_style(
            UiStyle::Modern,
            ThemeSetting::System,
            false,
            true,
            &sys(),
            &UserStyle::default(),
        );
        assert_eq!(hc.hover, hc.list.sel_bg);
    }

    /// OS から取ったダークの背景と文字は、暗い背景（白との対比 12 以上）と、対比 7 以上の文字だけ、妥当とする（`ui/16.12`）。
    #[test]
    fn ui_16_12_a_dark_base_from_the_os_is_accepted_only_when_it_is_really_dark() {
        let white = Rgb(0xFF, 0xFF, 0xFF);
        let ok = |bg, fg| DarkBase::plausible(bg, fg);
        // 実機の値（ビルド 26300）: `#202020` と `#FFFFFF`。 `#2C2C2C` も暗い。
        assert_eq!(
            ok(Rgb(0x20, 0x20, 0x20), white),
            Some(DarkBase {
                bg: Rgb(0x20, 0x20, 0x20),
                fg: white
            })
        );
        assert!(ok(Rgb(0x2C, 0x2C, 0x2C), Rgb(0xEE, 0xEE, 0xEE)).is_some());
        // ライトの値（取得元が、Windows の更新で、別の値を返した場合）は、使わない。
        assert_eq!(ok(white, Rgb(0, 0, 0)), None);
        assert_eq!(ok(Rgb(0xF3, 0xF3, 0xF3), Rgb(0x1A, 0x1A, 0x1A)), None);
        // 中間の背景（白との対比が 12 未満）は、使わない。 `#404040` は約 10。
        assert!(contrast_ratio(Rgb(0x40, 0x40, 0x40), white) < 12.0);
        assert_eq!(ok(Rgb(0x40, 0x40, 0x40), white), None);
        // 暗い背景でも、文字との対比が 7 未満なら、使わない。
        assert_eq!(ok(Rgb(0x20, 0x20, 0x20), Rgb(0x50, 0x50, 0x50)), None);
        // 境界: 背景 `#363636` は、白との対比が 12 を少し超える。 文字 `#9A9A9A` は、対比 7 未満（約 5.6）。
        assert!(contrast_ratio(Rgb(0x36, 0x36, 0x36), white) >= 12.0);
        assert!(ok(Rgb(0x36, 0x36, 0x36), white).is_some());
        assert_eq!(ok(Rgb(0x20, 0x20, 0x20), Rgb(0x9A, 0x9A, 0x9A)), None);
    }

    /// ポインタの下の行の背景: `[ui.list.colors] hover` の指定が優先し、なければ、一覧の背景から求める。 選択した行の
    /// 背景（`selected_background`）とは、独立している。 ハイ コントラストでは、指定を使わない（`ui/16.4`）。
    /// 全体レビュー UIC-02: `modern` で、背景か文字の色だけを変えたとき、選択した行は、解決した一覧の背景と文字から求める
    /// （`ui/16.2`）。 選択した行の色を指定した項目は、そのまま。
    #[test]
    fn ui_16_2_a_modern_selected_row_follows_the_user_background_and_foreground() {
        let (bg, fg) = (Rgb(0x1E, 0x1E, 0x1E), Rgb(0xE0, 0xE0, 0xE0));
        let mut user = UserStyle::default();
        user.global.background = Some(bg);
        user.global.foreground = Some(fg);
        let s = full(UiStyle::Modern, ThemeSetting::Dark, &sys(), &user, None).style;
        assert_eq!(s.list.bg, bg);
        assert_eq!(s.list.sel_bg, hover_color(bg, true), "選択した行の背景");
        assert_eq!(s.list.sel_fg, fg, "選択した行の文字");
        // 領域（一覧）の指定でも、同じ。
        let mut by_list = UserStyle::default();
        by_list.list.background = Some(bg);
        by_list.list.foreground = Some(fg);
        let s = full(UiStyle::Modern, ThemeSetting::Dark, &sys(), &by_list, None).style;
        assert_eq!((s.list.sel_bg, s.list.sel_fg), (hover_color(bg, true), fg));
        // 選択した行の色を指定した項目は、そのまま。 指定していない項目だけ、求める。
        user.list.selected_foreground = Some(Rgb(1, 2, 3));
        let s = full(UiStyle::Modern, ThemeSetting::Dark, &sys(), &user, None).style;
        assert_eq!(s.list.sel_fg, Rgb(1, 2, 3));
        assert_eq!(s.list.sel_bg, hover_color(bg, true));
        user.list.selected_background = Some(Rgb(4, 5, 6));
        let s = full(UiStyle::Modern, ThemeSetting::Dark, &sys(), &user, None).style;
        assert_eq!((s.list.sel_bg, s.list.sel_fg), (Rgb(4, 5, 6), Rgb(1, 2, 3)));
        // `classic` は、従来の選択の色のまま（求め直さない）。
        let mut only_bg = UserStyle::default();
        only_bg.global.background = Some(bg);
        let classic_plain = full(
            UiStyle::Classic,
            ThemeSetting::Dark,
            &sys(),
            &UserStyle::default(),
            None,
        )
        .style;
        let classic = full(UiStyle::Classic, ThemeSetting::Dark, &sys(), &only_bg, None).style;
        assert_eq!(classic.list.sel_bg, classic_plain.list.sel_bg);
    }

    #[test]
    fn ui_16_4_a_hover_color_setting_wins_over_the_derived_color() {
        let mut user = UserStyle::default();
        user.list.hover = Some(Rgb(1, 2, 3));
        for style in [UiStyle::Modern, UiStyle::Classic] {
            let s = full(style, ThemeSetting::Light, &sys_accent(), &user, None).style;
            assert_eq!(s.hover, Rgb(1, 2, 3), "{style:?}");
            let plain = full(
                style,
                ThemeSetting::Light,
                &sys_accent(),
                &UserStyle::default(),
                None,
            )
            .style;
            assert_eq!(plain.hover, hover_color(plain.list.bg, false), "{style:?}");
        }
        // 選択した行の背景を変えても、ポインタの下の行の背景は変わらない。 逆も、同じ。
        let mut sel = UserStyle::default();
        sel.list.selected_background = Some(Rgb(9, 9, 9));
        let s = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &sel,
            None,
        )
        .style;
        assert_eq!(s.hover, hover_color(s.list.bg, false));
        let h = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &user,
            None,
        )
        .style;
        assert_eq!(
            h.list.sel_bg,
            hover_color(h.list.bg, false),
            "選択した行は、指定の影響を受けない"
        );
        // 名前の指定: アクセント カラー（ダークは明るい変種）。 取得できなければ、求めた色で、キーを返す。
        let mut named = UserStyle::default();
        named.list.refs.hover = Some(WindowsColor::Accent);
        let n = full(
            UiStyle::Modern,
            ThemeSetting::Dark,
            &sys_accent(),
            &named,
            None,
        );
        assert_eq!(n.style.hover, Rgb(0xF4, 0x67, 0x62));
        let none = full(UiStyle::Modern, ThemeSetting::Light, &sys(), &named, None);
        assert_eq!(none.unavailable, ["ui.list.colors.hover"]);
        assert_eq!(none.style.hover, hover_color(none.style.list.bg, false));
        // 領域ごとの指定は、一覧だけが使う（状態の指定は、効かない）。
        let mut status = UserStyle::default();
        status.status.hover = Some(Rgb(7, 7, 7));
        let st = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &status,
            None,
        )
        .style;
        assert_eq!(st.hover, hover_color(st.list.bg, false));
        // ハイ コントラスト: 指定を使わず、選択の色。
        let hc = resolve_style_full(
            UiStyle::Modern,
            ThemeSetting::Light,
            false,
            true,
            &sys_accent(),
            &user,
            None,
        )
        .style;
        assert_eq!(hc.hover, hc.list.sel_bg);
    }

    /// `modern` のライトは、OS の色（`COLOR_WINDOW`、`COLOR_WINDOWTEXT`）に追従し、ダークは追従しない（OS に取得元がない）。
    /// `classic` は、これまでどおり、ライトがシステムの色、ダークが組み込みの配色（`ui/16.11`）。
    #[test]
    fn ui_16_11_modern_light_follows_the_os_window_colors_and_dark_and_classic_keep_their_rules() {
        let mut os = sys_accent();
        os.window = Rgb(0xE0, 0xE8, 0xF0);
        os.window_text = Rgb(0x10, 0x20, 0x30);
        let resolve = |style, theme| full(style, theme, &os, &UserStyle::default(), None).style;
        let m = resolve(UiStyle::Modern, ThemeSetting::Light);
        assert_eq!(
            (m.window_bg, m.list.bg, m.list.fg),
            (os.window, os.window, os.window_text)
        );
        assert_eq!(m.input.bg, os.window);
        assert_eq!(m.input.fg, os.window_text);
        assert_eq!(m.border, mix(os.window, os.window_text, 18));
        assert_eq!(m.list.sel_bg, hover_color(os.window, false));
        assert_eq!(
            m.hover, m.list.sel_bg,
            "ポインタの下の行は、選択の既定と同じ色"
        );
        // ダーク: OS の色を替えても、固定の背景と文字。
        let d = resolve(UiStyle::Modern, ThemeSetting::Dark);
        assert_eq!(
            (d.list.bg, d.list.fg),
            (Rgb(0x20, 0x20, 0x20), Rgb(0xEE, 0xEE, 0xEE))
        );
        // `classic`: ライトは、システムの色。 ダークは、組み込みのダーク。
        let c = resolve(UiStyle::Classic, ThemeSetting::Light);
        assert_eq!(
            (c.list.bg, c.list.fg, c.list.sel_bg),
            (os.window, os.window_text, os.highlight)
        );
        assert_eq!(c.list.dim, os.gray_text);
        assert_eq!(c.border, os.gray_text);
        let cd = resolve(UiStyle::Classic, ThemeSetting::Dark);
        assert_eq!(cd.list, dark_palette());
    }

    /// 入力ボックスのフォーカスの線: 指定、なければ全体の `accent`、`modern` の既定は Windows のアクセント（`ui/16.6`）。
    #[test]
    fn ui_16_6_the_focus_line_color_follows_the_user_then_the_accent_then_windows() {
        let light = |user: &UserStyle, sys: &SysColors| {
            full(UiStyle::Modern, ThemeSetting::Light, sys, user, None).style
        };
        // 既定（アクセントを取得できる）: Windows のアクセント。 ダークは別の変種。
        assert_eq!(
            light(&UserStyle::default(), &sys_accent()).input.focus,
            Rgb(0xD2, 0x0E, 0x1E)
        );
        let dark = full(
            UiStyle::Modern,
            ThemeSetting::Dark,
            &sys_accent(),
            &UserStyle::default(),
            None,
        )
        .style;
        assert_eq!(dark.input.focus, Rgb(0xF4, 0x67, 0x62));
        assert_eq!(dark.indicator, Rgb(0xF4, 0x67, 0x62));
        // 全体の `accent` の指定があれば、その色（これまでの、ラベルと同じ色）。
        let mut accent = UserStyle::default();
        accent.global.accent = Some(Rgb(9, 8, 7));
        assert_eq!(light(&accent, &sys_accent()).input.focus, Rgb(9, 8, 7));
        // 取得できなければ、配色の `accent`（ライトは `COLOR_HIGHLIGHT`。 対比が 4.5 未満なら、文字へ寄せた色）。
        let none = light(&UserStyle::default(), &sys());
        assert_eq!(none.input.focus, none.list.accent);
        assert_eq!(
            none.input.focus,
            ensure_contrast(sys().highlight, sys().window, sys().window_text)
        );
        // 指定が最優先。 名前の指定も使える。
        let mut set = UserStyle::default();
        set.input.focus = Some(Rgb(1, 2, 3));
        assert_eq!(light(&set, &sys_accent()).input.focus, Rgb(1, 2, 3));
        let mut named = UserStyle::default();
        named.input.refs.focus = Some(WindowsColor::AccentBase);
        assert_eq!(
            light(&named, &sys_accent()).input.focus,
            Rgb(0xE8, 0x11, 0x23)
        );
        let unavailable = full(UiStyle::Modern, ThemeSetting::Light, &sys(), &named, None);
        assert_eq!(unavailable.unavailable, ["ui.input.colors.focus"]);
        // `classic`: 既定は強調の色（線は描かない設定が既定）。
        let classic = full(
            UiStyle::Classic,
            ThemeSetting::Light,
            &sys_accent(),
            &UserStyle::default(),
            None,
        )
        .style;
        assert_eq!(classic.input.focus, classic.list.accent);
    }

    /// `accent` の指定の判定: 領域、全体、名前による指定を数える（`ui/16.8`）。
    #[test]
    fn ui_16_8_the_accent_set_checks_count_the_area_the_global_and_names() {
        let none = UserStyle::default();
        assert!(!none.list_accent_set() && !none.status_accent_set() && !none.label_set());
        assert!(!none.global_accent_set());
        let mut list = UserStyle::default();
        list.list.accent = Some(Rgb(1, 1, 1));
        assert!(list.list_accent_set() && !list.status_accent_set() && !list.label_set());
        let mut status = UserStyle::default();
        status.status.refs.accent = Some(WindowsColor::Accent);
        assert!(status.status_accent_set() && !status.list_accent_set() && !status.label_set());
        let mut label = UserStyle::default();
        label.input.label = Some(Rgb(1, 1, 1));
        assert!(label.label_set() && !label.list_accent_set() && !label.global_accent_set());
        let mut label_name = UserStyle::default();
        label_name.input.refs.label = Some(WindowsColor::Accent);
        assert!(label_name.label_set() && !label_name.status_accent_set());
        let mut global = UserStyle::default();
        global.global.accent = Some(Rgb(1, 1, 1));
        assert!(global.global_accent_set());
        assert!(global.list_accent_set() && global.status_accent_set() && global.label_set());
        let mut global_name = UserStyle::default();
        global_name.global.refs.accent = Some(WindowsColor::AccentBase);
        assert!(global_name.global_accent_set());
        assert!(global_name.list_accent_set() && global_name.status_accent_set());
        assert!(global_name.label_set());
    }

    /// 指標の色: 指定、なければ一覧の `accent`。 名前の指定も使える（`ui/15.7`）。
    #[test]
    fn ui_15_7_the_indicator_color_is_the_list_accent_unless_set() {
        let none = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &UserStyle::default(),
            None,
        )
        .style;
        assert_eq!(
            none.indicator,
            Rgb(0xD2, 0x0E, 0x1E),
            "`modern` の既定は、Windows のアクセント（ライトは AccentDark1。 `ui/16.3`）"
        );
        // アクセントを取得できない間と、`classic` は、一覧の `accent`（警告しない）。
        let unavailable = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys(),
            &UserStyle::default(),
            None,
        );
        assert_eq!(unavailable.style.indicator, unavailable.style.list.accent);
        assert_eq!(
            unavailable.style.indicator,
            ensure_contrast(sys().highlight, sys().window, sys().window_text)
        );
        assert!(unavailable.unavailable.is_empty());
        let classic = full(
            UiStyle::Classic,
            ThemeSetting::Light,
            &sys_accent(),
            &UserStyle::default(),
            None,
        )
        .style;
        assert_eq!(classic.indicator, classic.list.accent);
        let mut accent_set = UserStyle::default();
        accent_set.list.accent = Some(Rgb(9, 8, 7));
        let a = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &accent_set,
            None,
        )
        .style;
        assert_eq!(a.indicator, Rgb(9, 8, 7), "一覧の `accent` の指定に従う");
        let mut named = UserStyle::default();
        named.list.refs.indicator = Some(WindowsColor::Accent);
        let n = full(
            UiStyle::Modern,
            ThemeSetting::Dark,
            &sys_accent(),
            &named,
            None,
        )
        .style;
        assert_eq!(n.indicator, Rgb(0xF4, 0x67, 0x62));
        named.list.indicator = Some(Rgb(1, 1, 1));
        named.list.refs.indicator = None;
        assert_eq!(
            full(
                UiStyle::Modern,
                ThemeSetting::Dark,
                &sys_accent(),
                &named,
                None
            )
            .style
            .indicator,
            Rgb(1, 1, 1)
        );
    }
    /// 全体の `selected_foreground` の指定でも、名前の背景の自動の規則は働かない（指定どおり）。
    #[test]
    fn ui_15_6_a_global_explicit_text_color_also_disables_the_named_background_rule() {
        let mut user = named_list(WindowsColor::Accent);
        user.global.selected_foreground = Some(Rgb(0x40, 0x40, 0x40));
        let s = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &user,
            Some(100),
        )
        .style;
        assert_eq!(s.list.sel_fg, Rgb(0x40, 0x40, 0x40));
        // 全体の `auto` は、全体の指定がない（名前の背景と同じ）ときと、同じ結果。
        let mut auto = named_list(WindowsColor::Accent);
        auto.global.selected_foreground_auto = true;
        let a = full(
            UiStyle::Modern,
            ThemeSetting::Light,
            &sys_accent(),
            &auto,
            Some(100),
        )
        .style;
        assert_eq!(a.list.sel_fg, Rgb(0xFF, 0xFF, 0xFF));
    }
    /// 背景とカーソルの色の指定の有無は、`#RRGGBB` と、Windows の色の名前の、どちらでも真になる。
    #[test]
    fn ui_15_has_background_and_caret_count_both_plain_and_named_colors() {
        let name = Some(WindowsColor::Accent);
        let refs = |f: fn(&mut WindowsRefs, Option<WindowsColor>)| {
            let mut r = WindowsRefs::default();
            f(&mut r, name);
            r
        };
        let none = InputUserColors::default();
        assert!(!none.has_background() && !none.has_caret());
        let plain_bg = InputUserColors {
            background: Some(Rgb(1, 2, 3)),
            ..none
        };
        assert!(plain_bg.has_background() && !plain_bg.has_caret());
        let named_bg = InputUserColors {
            refs: refs(|r, n| r.background = n),
            ..none
        };
        assert!(named_bg.has_background() && !named_bg.has_caret());
        let plain_caret = InputUserColors {
            caret: Some(Rgb(1, 2, 3)),
            ..none
        };
        assert!(plain_caret.has_caret() && !plain_caret.has_background());
        let named_caret = InputUserColors {
            refs: refs(|r, n| r.caret = n),
            ..none
        };
        assert!(named_caret.has_caret() && !named_caret.has_background());
        // 一覧と全体の表（`UserColors`）。
        let u = UserColors::default();
        assert!(!u.has_background());
        assert!(
            UserColors {
                background: Some(Rgb(1, 2, 3)),
                ..u
            }
            .has_background()
        );
        assert!(
            UserColors {
                refs: refs(|r, n| r.background = n),
                ..u
            }
            .has_background()
        );
        assert!(
            !UserColors {
                refs: refs(|r, n| r.accent = n),
                ..u
            }
            .has_background()
        );
    }
}
