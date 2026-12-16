//! Windows の色への追従（`ui/15`）。 OS に依存しない、純粋な部分。
//!
//! 色の項目に書ける名前（`windows_accent` など）、アクセント カラーのレジストリの値（`AccentPalette`）の解釈、色を混ぜる計算、
//! 文字の色の選択（対比）、名前を色にする処理を持つ。 色の取得は `furler-win` が行い、結果を `SysColors` に入れて渡す。

use super::theme::{
    ColorError, InputUserColors, Rgb, SysColors, UserColors, UserStyle, parse_color,
};

/// 色の項目に書ける、Windows の色の名前。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsColor {
    /// `windows_accent`。 塗り用のアクセント カラー（ライトは `AccentDark1`、ダークは `AccentLight2`）。
    Accent,
    /// `windows_accent_base`。 変種にしない `SystemAccentColor`。
    AccentBase,
    /// `windows_highlight`。 `COLOR_HIGHLIGHT`。
    Highlight,
    /// `windows_highlight_text`。 `COLOR_HIGHLIGHTTEXT`。
    HighlightText,
}

impl WindowsColor {
    /// 設定の名前から。 大文字小文字を区別しない。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "windows_accent" => Some(Self::Accent),
            "windows_accent_base" => Some(Self::AccentBase),
            "windows_highlight" => Some(Self::Highlight),
            "windows_highlight_text" => Some(Self::HighlightText),
            _ => None,
        }
    }
}

/// 色の項目の値。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorValue {
    /// `#RRGGBB`。
    Rgb(Rgb),
    /// Windows の色の名前。
    Windows(WindowsColor),
    /// `auto`（`selected_foreground` だけ）。
    Auto,
}

/// 色の項目の値を読む。 `allow_auto` が真のときだけ、`auto` を受け付ける。
///
/// # Errors
/// `#RRGGBB` でも、名前でも、`auto` でもない場合。
pub fn parse_color_value(s: &str, allow_auto: bool) -> Result<ColorValue, ColorError> {
    if let Some(w) = WindowsColor::from_name(s) {
        return Ok(ColorValue::Windows(w));
    }
    if allow_auto && s.trim().eq_ignore_ascii_case("auto") {
        return Ok(ColorValue::Auto);
    }
    parse_color(s.trim()).map(ColorValue::Rgb)
}

/// アクセント カラーの色（`AccentPalette` から得た 3 色）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccentShades {
    /// `SystemAccentColor`（`UISettings` の `Accent`）。
    pub base: Rgb,
    /// `AccentDark1`。 ライトの塗り。
    pub dark1: Rgb,
    /// `AccentLight2`。 ダークの塗り。
    pub light2: Rgb,
}

/// `AccentPalette` の 1 色の大きさ（R、G、B、A）。
const PALETTE_ENTRY_BYTES: usize = 4;
/// `AccentPalette` の色の数。
const PALETTE_ENTRIES: usize = 8;

/// レジストリ `Explorer\Accent\AccentPalette` の値を読む。
///
/// 8 色（各 4 バイト。 R、G、B、A）で、並びは、`[0]`〜`[2]` が `AccentLight3`〜`AccentLight1`、`[3]` が `Accent`、
/// `[4]`〜`[6]` が `AccentDark1`〜`AccentDark3` である（実機の記録で、`UISettings` と一致。 文書のない値）。
/// 長さが足りない場合は `None`。
#[must_use]
pub fn parse_accent_palette(bytes: &[u8]) -> Option<AccentShades> {
    let colors: Vec<Rgb> = bytes
        .as_chunks::<PALETTE_ENTRY_BYTES>()
        .0
        .iter()
        .take(PALETTE_ENTRIES)
        .map(|[r, g, b, _]| Rgb(*r, *g, *b))
        .collect();
    if colors.len() < PALETTE_ENTRIES {
        return None;
    }
    Some(AccentShades {
        base: *colors.get(3)?,
        dark1: *colors.get(4)?,
        light2: *colors.get(1)?,
    })
}

/// `over` を、`base` に、`percent`（%。 100 を超える値は 100）の割合で混ぜる。 成分ごとの線形補間で、四捨五入する。
#[must_use]
pub fn mix(base: Rgb, over: Rgb, percent: u8) -> Rgb {
    let p = u32::from(percent.min(100));
    let blend = |b: u8, o: u8| {
        // 100 以下の割合の加重平均は、255 を超えない。
        u8::try_from((u32::from(b) * (100 - p) + u32::from(o) * p + 50) / 100).unwrap_or(u8::MAX)
    };
    Rgb(
        blend(base.0, over.0),
        blend(base.1, over.1),
        blend(base.2, over.2),
    )
}

/// WCAG の相対輝度。
fn relative_luminance(c: Rgb) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

/// WCAG の対比（1〜21）。
#[must_use]
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// 背景の上で、対比が大きい方の、黒または白。 等しいときは白。
#[must_use]
pub fn readable_text(bg: Rgb) -> Rgb {
    const BLACK: Rgb = Rgb(0, 0, 0);
    const WHITE: Rgb = Rgb(0xFF, 0xFF, 0xFF);
    if contrast_ratio(BLACK, bg) > contrast_ratio(WHITE, bg) {
        BLACK
    } else {
        WHITE
    }
}

/// 通常の文字に求める対比（Microsoft のアクセシビリティの文書の 4.5:1）。
pub const TEXT_CONTRAST_MIN: f64 = 4.5;

/// 薄い文字（`dim`）の、背景に文字の色を混ぜる割合（%）の下限。 4.5:1 に届かなければ、届くまで増やす（`ui/16.11`）。
pub const DIM_PERCENT_MIN: u8 = 55;

/// 薄い文字の色を、背景 `bg` と文字の色 `fg` から求める（`ui/16.11`）。 背景に `fg` を `DIM_PERCENT_MIN` % から混ぜ、背景との
/// 対比が 4.5 以上になる最初の色にする。 どの割合でも届かないとき（背景と文字が近い）は、`fg`。
#[must_use]
pub fn derive_dim(bg: Rgb, fg: Rgb) -> Rgb {
    (DIM_PERCENT_MIN..=100)
        .map(|p| mix(bg, fg, p))
        .find(|c| contrast_ratio(*c, bg) >= TEXT_CONTRAST_MIN)
        .unwrap_or(fg)
}

/// 文字の色 `color` を、背景 `bg` の上で読める色にする（`ui/16.11`）。 対比が 4.5 以上なら、そのまま。 未満なら、`fg` へ、1 % ずつ
/// 寄せ、4.5 以上になる最初の色にする。 届かないときは `fg`。
#[must_use]
pub fn ensure_contrast(color: Rgb, bg: Rgb, fg: Rgb) -> Rgb {
    if contrast_ratio(color, bg) >= TEXT_CONTRAST_MIN {
        return color;
    }
    (1..=100)
        .map(|p| mix(color, fg, p))
        .find(|c| contrast_ratio(*c, bg) >= TEXT_CONTRAST_MIN)
        .unwrap_or(fg)
}

/// 設定が Windows の色の名前で指定した項目（`UserColors`、`InputUserColors` の、同じ名前の項目に対応）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowsRefs {
    /// 背景。
    pub background: Option<WindowsColor>,
    /// 文字。
    pub foreground: Option<WindowsColor>,
    /// 選択した行の背景。
    pub selected_background: Option<WindowsColor>,
    /// 選択した行の文字。
    pub selected_foreground: Option<WindowsColor>,
    /// 目立たせない文字。
    pub dim: Option<WindowsColor>,
    /// 強調。
    pub accent: Option<WindowsColor>,
    /// 可視化した記号、エラー。
    pub mark: Option<WindowsColor>,
    /// ウィンドウの枠、入力ボックスの枠。
    pub border: Option<WindowsColor>,
    /// 選択した行の指標の棒。
    pub indicator: Option<WindowsColor>,
    /// ポインタの下の行の背景。
    pub hover: Option<WindowsColor>,
    /// 入力ボックスのラベル。
    pub label: Option<WindowsColor>,
    /// 入力欄のカーソル。
    pub caret: Option<WindowsColor>,
    /// 入力ボックスの下端のフォーカスの線。
    pub focus: Option<WindowsColor>,
}

/// 名前の色を、実際の色にする。 アクセント カラーを取得できないときは `None`。
#[must_use]
pub fn windows_color_value(c: WindowsColor, sys: &SysColors, dark: bool) -> Option<Rgb> {
    match c {
        WindowsColor::Accent => sys.accent.map(|a| if dark { a.light2 } else { a.dark1 }),
        WindowsColor::AccentBase => sys.accent.map(|a| a.base),
        WindowsColor::Highlight => Some(sys.highlight),
        WindowsColor::HighlightText => Some(sys.highlight_text),
    }
}

/// 1 項目: 名前があれば、色にする。 取得できなければ、指定なしにして、設定のキーを `unavailable` に足し、名前を外す。
fn fill(
    slot: &mut Option<Rgb>,
    name: &mut Option<WindowsColor>,
    key: &str,
    sys: &SysColors,
    dark: bool,
    unavailable: &mut Vec<String>,
) {
    let Some(c) = *name else { return };
    match windows_color_value(c, sys, dark) {
        Some(rgb) => *slot = Some(rgb),
        None => {
            *slot = None;
            *name = None;
            unavailable.push(key.to_string());
        }
    }
}

fn fill_colors(u: &mut UserColors, path: &str, sys: &SysColors, dark: bool, out: &mut Vec<String>) {
    let r = &mut u.refs;
    let items = [
        (&mut u.background, &mut r.background, "background"),
        (&mut u.foreground, &mut r.foreground, "foreground"),
        (
            &mut u.selected_background,
            &mut r.selected_background,
            "selected_background",
        ),
        (
            &mut u.selected_foreground,
            &mut r.selected_foreground,
            "selected_foreground",
        ),
        (&mut u.dim, &mut r.dim, "dim"),
        (&mut u.accent, &mut r.accent, "accent"),
        (&mut u.mark, &mut r.mark, "mark"),
        (&mut u.border, &mut r.border, "border"),
        (&mut u.indicator, &mut r.indicator, "indicator"),
        (&mut u.hover, &mut r.hover, "hover"),
    ];
    for (slot, name, key) in items {
        fill(slot, name, &config_key(path, key), sys, dark, out);
    }
}

/// 色の項目の、設定のキー（警告の詳細）。 選択行の色と、ホバーの色は、新しい配置のキーにする（`config-redesign/9`）。
fn config_key(path: &str, item: &str) -> String {
    let moved = match (path, item) {
        ("ui.list.colors", "selected_background") => Some("ui.list.selection.background"),
        ("ui.list.colors", "selected_foreground") => Some("ui.list.selection.foreground"),
        ("ui.list.colors", "indicator") => Some("ui.list.selection.indicator_color"),
        ("ui.list.colors", "hover") => Some("ui.list.colors.hover_background"),
        _ => None,
    };
    moved.map_or_else(|| format!("{path}.{item}"), str::to_string)
}

fn fill_input(u: &mut InputUserColors, sys: &SysColors, dark: bool, out: &mut Vec<String>) {
    let r = &mut u.refs;
    let items = [
        (&mut u.background, &mut r.background, "background"),
        (&mut u.foreground, &mut r.foreground, "foreground"),
        (&mut u.border, &mut r.border, "border"),
        (&mut u.label, &mut r.label, "label"),
        (&mut u.caret, &mut r.caret, "caret"),
        (&mut u.focus, &mut r.focus, "focus"),
    ];
    for (slot, name, key) in items {
        fill(
            slot,
            name,
            &format!("ui.input.colors.{key}"),
            sys,
            dark,
            out,
        );
    }
}

/// 利用者の色の、名前を、色にする（`ui/15.1`〜`15.3`）。 取得できない名前の項目は、指定なしにして、設定のキーを返す。
/// `dark` は、Furler の配色がダークか（`windows_accent` の変種を決める）。
#[must_use]
pub fn apply_windows_refs(
    user: &UserStyle,
    sys: &SysColors,
    dark: bool,
) -> (UserStyle, Vec<String>) {
    let mut out = *user;
    let mut unavailable = Vec::new();
    fill_colors(&mut out.global, "ui.colors", sys, dark, &mut unavailable);
    fill_colors(&mut out.list, "ui.list.colors", sys, dark, &mut unavailable);
    fill_colors(
        &mut out.status,
        "ui.status.colors",
        sys,
        dark,
        &mut unavailable,
    );
    fill_input(&mut out.input, sys, dark, &mut unavailable);
    (out, unavailable)
}

/// 選択した行の背景の割合の既定（`ui/15.4`）。 Windows の色の名前のとき。
pub const NAMED_STRENGTH_DEFAULT: u8 = 20;
/// 選択した行の背景の割合の既定（`ui/15.4`）。 名前でないとき（混ぜない）。
pub const PLAIN_STRENGTH_DEFAULT: u8 = 100;

#[cfg(test)]
mod tests {
    use super::*;

    fn sys(accent: Option<AccentShades>) -> SysColors {
        SysColors {
            window: Rgb(0xFF, 0xFF, 0xFF),
            window_text: Rgb(0, 0, 0),
            highlight: Rgb(0x00, 0x78, 0xD4),
            highlight_text: Rgb(0xFF, 0xFF, 0xFF),
            gray_text: Rgb(0x6D, 0x6D, 0x6D),
            accent,
            dark_base: None,
        }
    }

    fn shades() -> AccentShades {
        AccentShades {
            base: Rgb(0xE8, 0x11, 0x23),
            dark1: Rgb(0xD2, 0x0E, 0x1E),
            light2: Rgb(0xF4, 0x67, 0x62),
        }
    }

    /// 実機の記録（アクセント `#E81123`。 2026-12-10）の `AccentPalette`。 R、G、B、A の 8 色。
    const REAL_PALETTE: [u8; 32] = [
        0xFB, 0x9D, 0x8B, 0, 0xF4, 0x67, 0x62, 0, 0xEF, 0x27, 0x33, 0, 0xE8, 0x11, 0x23, 0, 0xD2,
        0x0E, 0x1E, 0, 0x9E, 0x09, 0x12, 0, 0x6F, 0x03, 0x06, 0, 0x69, 0x79, 0x7E, 0,
    ];

    /// 薄い文字: 背景との対比が 4.5 以上で、割合が `DIM_PERCENT_MIN` から（`ui/16.11`）。
    #[test]
    fn ui_16_11_the_dim_color_is_the_first_mix_with_a_contrast_of_4_5() {
        let (white, black) = (Rgb(0xFF, 0xFF, 0xFF), Rgb(0, 0, 0));
        // 白と黒: 55 % で `#737373`（対比 4.7）。
        let d = derive_dim(white, black);
        assert_eq!(d, mix(white, black, 55));
        assert_eq!(d, Rgb(0x73, 0x73, 0x73));
        assert!(contrast_ratio(d, white) >= TEXT_CONTRAST_MIN);
        // 一つ手前の割合は、4.5 に届かない色（割合の下限が効く場合を、別に確かめる）。
        let dark_bg = Rgb(0x20, 0x20, 0x20);
        let dark_fg = Rgb(0xEE, 0xEE, 0xEE);
        let dd = derive_dim(dark_bg, dark_fg);
        assert!(contrast_ratio(dd, dark_bg) >= TEXT_CONTRAST_MIN);
        assert_eq!(dd, mix(dark_bg, dark_fg, 55), "ダークは、下限の割合で届く");
        // 対比が大きい色の組でも、下限より小さい割合を使わない。
        assert_ne!(dd, mix(dark_bg, dark_fg, 40));
        // 灰色の背景: 下限の割合では届かず、届く最初の割合まで増やす。
        let grey = Rgb(0x80, 0x80, 0x80);
        let g = derive_dim(grey, black);
        assert!(contrast_ratio(g, grey) >= TEXT_CONTRAST_MIN);
        let p = (55..=100).find(|p| mix(grey, black, *p) == g).unwrap();
        assert!(p > 55);
        assert!(
            contrast_ratio(mix(grey, black, p - 1), grey) < TEXT_CONTRAST_MIN,
            "最初の割合"
        );
        // 届かない組（背景と文字が同じ）は、文字の色。
        assert_eq!(derive_dim(grey, grey), grey);
    }

    /// 読める色: 対比 4.5 以上はそのまま、未満は、文字の色へ寄せた最初の色（`ui/16.11`）。
    #[test]
    fn ui_16_11_ensure_contrast_keeps_readable_colors_and_moves_others_toward_the_text_color() {
        let (white, black) = (Rgb(0xFF, 0xFF, 0xFF), Rgb(0, 0, 0));
        let readable = Rgb(0x00, 0x5F, 0xB8);
        assert_eq!(ensure_contrast(readable, white, black), readable);
        // `#3399FF` は、白との対比が 4.5 未満。 黒へ寄せ、4.5 に届く最初の色にする。
        let blue = Rgb(0x33, 0x99, 0xFF);
        assert!(contrast_ratio(blue, white) < TEXT_CONTRAST_MIN);
        let e = ensure_contrast(blue, white, black);
        assert!(contrast_ratio(e, white) >= TEXT_CONTRAST_MIN);
        let p = (1..=100).find(|p| mix(blue, black, *p) == e).unwrap();
        assert!(
            contrast_ratio(mix(blue, black, p - 1), white) < TEXT_CONTRAST_MIN,
            "最初の割合"
        );
        // ダーク: 暗い色を、明るい文字の色へ寄せる。
        let dark_bg = Rgb(0x20, 0x20, 0x20);
        let dim_blue = Rgb(0x10, 0x30, 0x90);
        let up = ensure_contrast(dim_blue, dark_bg, Rgb(0xEE, 0xEE, 0xEE));
        assert!(contrast_ratio(up, dark_bg) >= TEXT_CONTRAST_MIN);
        assert!(up.0 > dim_blue.0);
        // 届かない組は、文字の色。
        assert_eq!(ensure_contrast(blue, white, white), white);
    }

    #[test]
    fn ui_15_11_names_parse_case_insensitively_and_auto_only_where_allowed() {
        use WindowsColor::*;
        for (text, want) in [
            ("windows_accent", Accent),
            ("Windows_Accent_Base", AccentBase),
            ("WINDOWS_HIGHLIGHT", Highlight),
            ("windows_highlight_text", HighlightText),
        ] {
            assert_eq!(
                parse_color_value(text, false),
                Ok(ColorValue::Windows(want))
            );
        }
        assert_eq!(
            parse_color_value("#102030", false),
            Ok(ColorValue::Rgb(Rgb(0x10, 0x20, 0x30)))
        );
        assert_eq!(parse_color_value("AUTO", true), Ok(ColorValue::Auto));
        // 前後の空白は除く（`config-redesign/11.1`）。
        assert_eq!(
            parse_color_value(" Windows_Accent ", false),
            Ok(ColorValue::Windows(WindowsColor::Accent))
        );
        assert_eq!(parse_color_value(" auto ", true), Ok(ColorValue::Auto));
        for bad in [
            "auto",
            "#fff",
            "windows_foo",
            "windows_ accent",
            "",
            "accent",
        ] {
            assert_eq!(
                parse_color_value(bad, false),
                Err(ColorError::Format),
                "{bad:?}"
            );
        }
        assert_eq!(parse_color_value("windows_", true), Err(ColorError::Format));
    }

    #[test]
    fn ui_15_1_the_accent_palette_maps_to_base_dark1_and_light2() {
        let s = parse_accent_palette(&REAL_PALETTE).unwrap();
        assert_eq!(s, shades());
        // 末尾の余分なバイトは、無視する。
        let mut longer = REAL_PALETTE.to_vec();
        longer.extend([1, 2, 3]);
        assert_eq!(parse_accent_palette(&longer), Some(shades()));
    }

    #[test]
    fn ui_15_9_a_short_accent_palette_is_unavailable() {
        assert_eq!(parse_accent_palette(&[]), None);
        assert_eq!(parse_accent_palette(&REAL_PALETTE[..31]), None);
        assert!(parse_accent_palette(&REAL_PALETTE[..32]).is_some());
    }

    #[test]
    fn ui_15_5_mix_interpolates_each_component_and_rounds() {
        let (a, b) = (Rgb(0, 100, 255), Rgb(255, 200, 0));
        assert_eq!(mix(a, b, 0), a);
        assert_eq!(mix(a, b, 100), b);
        assert_eq!(
            mix(a, b, 50),
            Rgb(128, 150, 128),
            "127.5 と 127.5 は切り上げる"
        );
        assert_eq!(mix(Rgb(0, 0, 0), Rgb(255, 255, 255), 20), Rgb(51, 51, 51));
        // 四捨五入の境界: 1 × 0.45 + 0 → 0、1 × 0.5 → 1。
        assert_eq!(mix(Rgb(0, 0, 0), Rgb(1, 1, 1), 49), Rgb(0, 0, 0));
        assert_eq!(mix(Rgb(0, 0, 0), Rgb(1, 1, 1), 50), Rgb(1, 1, 1));
        assert_eq!(mix(a, b, 200), b, "100 を超える割合は 100 として扱う");
    }

    #[test]
    fn ui_15_6_contrast_ratio_matches_wcag_reference_values() {
        let (black, white) = (Rgb(0, 0, 0), Rgb(0xFF, 0xFF, 0xFF));
        assert!((contrast_ratio(black, white) - 21.0).abs() < 1e-9);
        assert!(
            (contrast_ratio(white, black) - 21.0).abs() < 1e-9,
            "引数の順序によらない"
        );
        assert!((contrast_ratio(white, white) - 1.0).abs() < 1e-9);
        // #767676 と白は、対比が 4.54（4.5 をちょうど超える）。 #777777 は 4.48。
        assert!(contrast_ratio(Rgb(0x76, 0x76, 0x76), white) >= TEXT_CONTRAST_MIN);
        assert!(contrast_ratio(Rgb(0x77, 0x77, 0x77), white) < TEXT_CONTRAST_MIN);
    }

    #[test]
    fn ui_15_6_readable_text_picks_the_larger_contrast_and_white_on_a_tie() {
        assert_eq!(readable_text(Rgb(0xFF, 0xFF, 0xFF)), Rgb(0, 0, 0));
        assert_eq!(readable_text(Rgb(0, 0, 0)), Rgb(0xFF, 0xFF, 0xFF));
        // 境界: 黒と白の対比が等しい輝度は、約 0.179（#757575 付近）。 #757575 は白、#767676 は黒が大きい。
        assert_eq!(readable_text(Rgb(0x75, 0x75, 0x75)), Rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(readable_text(Rgb(0x76, 0x76, 0x76)), Rgb(0, 0, 0));
        assert_eq!(readable_text(Rgb(0xE8, 0x11, 0x23)), Rgb(0xFF, 0xFF, 0xFF));
    }

    #[test]
    fn ui_15_1_windows_colors_resolve_per_name_theme_and_availability() {
        let with = sys(Some(shades()));
        let none = sys(None);
        let v = |c, s: &SysColors, dark| windows_color_value(c, s, dark);
        assert_eq!(
            v(WindowsColor::Accent, &with, false),
            Some(shades().dark1),
            "ライトは Dark1"
        );
        assert_eq!(
            v(WindowsColor::Accent, &with, true),
            Some(shades().light2),
            "ダークは Light2"
        );
        assert_eq!(
            v(WindowsColor::AccentBase, &with, false),
            Some(shades().base)
        );
        assert_eq!(
            v(WindowsColor::AccentBase, &with, true),
            Some(shades().base)
        );
        assert_eq!(
            v(WindowsColor::Highlight, &with, true),
            Some(with.highlight)
        );
        assert_eq!(
            v(WindowsColor::HighlightText, &with, false),
            Some(with.highlight_text)
        );
        assert_eq!(v(WindowsColor::Accent, &none, false), None);
        assert_eq!(v(WindowsColor::AccentBase, &none, true), None);
        assert_eq!(
            v(WindowsColor::Highlight, &none, true),
            Some(none.highlight),
            "選択色は常に取得できる"
        );
    }

    /// ポインタの下の行の背景も、Windows の色の名前を受け付け、取得できないときは、キーを返す（`ui/16.4`）。
    #[test]
    fn ui_16_4_the_hover_color_accepts_windows_color_names() {
        let mut user = UserStyle::default();
        user.list.refs.hover = Some(WindowsColor::Accent);
        let (got, missing) = apply_windows_refs(&user, &sys(Some(shades())), false);
        assert!(missing.is_empty());
        assert_eq!(got.list.hover, Some(shades().dark1));
        let (got, missing) = apply_windows_refs(&user, &sys(None), false);
        assert_eq!(missing, ["ui.list.colors.hover_background"]);
        assert_eq!((got.list.hover, got.list.refs.hover), (None, None));
    }

    #[test]
    fn ui_15_9_apply_fills_named_colors_and_reports_the_unavailable_keys() {
        let mut user = UserStyle::default();
        user.list.refs.selected_background = Some(WindowsColor::Accent);
        user.list.refs.indicator = Some(WindowsColor::AccentBase);
        user.global.refs.accent = Some(WindowsColor::Highlight);
        user.input.refs.caret = Some(WindowsColor::Accent);
        user.status.refs.mark = Some(WindowsColor::HighlightText);
        // 取得できる
        let (got, missing) = apply_windows_refs(&user, &sys(Some(shades())), true);
        assert!(missing.is_empty());
        assert_eq!(got.list.selected_background, Some(shades().light2));
        assert_eq!(got.list.indicator, Some(shades().base));
        assert_eq!(got.global.accent, Some(Rgb(0x00, 0x78, 0xD4)));
        assert_eq!(got.input.caret, Some(shades().light2));
        assert_eq!(got.status.mark, Some(Rgb(0xFF, 0xFF, 0xFF)));
        assert_eq!(
            got.list.refs.selected_background,
            Some(WindowsColor::Accent),
            "名前は残す"
        );
        // 取得できない: アクセントの名前だけが、指定なしになり、キーが返る
        let (got, missing) = apply_windows_refs(&user, &sys(None), false);
        assert_eq!(
            missing,
            [
                "ui.list.selection.background",
                "ui.list.selection.indicator_color",
                "ui.input.colors.caret",
            ]
        );
        assert_eq!(got.list.selected_background, None);
        assert_eq!(
            got.list.refs.selected_background, None,
            "取得できない名前は、名前も外す"
        );
        assert_eq!(got.global.accent, Some(Rgb(0x00, 0x78, 0xD4)));
    }
    /// 警告の詳細のキーは、設定で書く新しい名前になる。 そのほかの項目は、表と項目の名前をつなぐ。
    #[test]
    fn config_redesign_9_the_unavailable_color_keys_use_the_new_setting_names() {
        let cases = [
            (
                "ui.list.colors",
                "selected_background",
                "ui.list.selection.background",
            ),
            (
                "ui.list.colors",
                "selected_foreground",
                "ui.list.selection.foreground",
            ),
            (
                "ui.list.colors",
                "indicator",
                "ui.list.selection.indicator_color",
            ),
            ("ui.list.colors", "hover", "ui.list.colors.hover_background"),
            ("ui.list.colors", "accent", "ui.list.colors.accent"),
            ("ui.status.colors", "mark", "ui.status.colors.mark"),
            ("ui.colors", "background", "ui.colors.background"),
        ];
        for (path, item, want) in cases {
            assert_eq!(config_key(path, item), want, "{path} {item}");
        }
    }

    /// 暗い色（成分が 10 以下）の輝度は、線形の式（÷ 12.92）で求める。 対比は、白に対して約 20.4。
    #[test]
    fn ui_15_6_the_luminance_of_very_dark_colors_uses_the_linear_segment() {
        let white = Rgb(0xFF, 0xFF, 0xFF);
        let c = contrast_ratio(Rgb(5, 5, 5), white);
        assert!((c - 20.38).abs() < 0.01, "{c}");
        // 区間の境界: 成分 10 は線形、11 は指数の式。 どちらも、連続して並ぶ。
        assert!(contrast_ratio(Rgb(10, 10, 10), white) > contrast_ratio(Rgb(11, 11, 11), white));
    }
}
