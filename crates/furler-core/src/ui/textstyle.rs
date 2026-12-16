//! 文字の装飾の型（`ui/14`）。 `safe_text`、`decor`、`rowfmt` が共有する最下層。
//!
//! 装飾は、飾り（太字、斜体、下線、取り消し線）と色の組である。 規則は、指定した属性だけを `Patch` で上書きする。

use super::theme::{Rgb, parse_color};

/// 色の指定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpec {
    /// 種類ごとの既定（文字の色、記号は記号の色）。
    Default,
    /// 目立たせない色。
    Dim,
    /// 強調の色。
    Accent,
    /// 固定の色。
    Rgb(Rgb),
}

impl ColorSpec {
    /// 設定の色の指定（`dim`、`accent`、`#RRGGBB`）を読む。 `allow_default` が真なら、`default`（先の色の指定を解除する）も受け付ける。
    #[must_use]
    pub fn parse(s: &str, allow_default: bool) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "default" if allow_default => Some(Self::Default),
            "dim" => Some(Self::Dim),
            "accent" => Some(Self::Accent),
            _ => parse_color(s.trim()).ok().map(Self::Rgb),
        }
    }
}

/// 飾り（太字、斜体、下線、取り消し線）の集合。 既定は、飾りなし。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attrs(u8);

impl Attrs {
    /// 太字。
    pub const BOLD: u8 = 1;
    /// 斜体。
    pub const ITALIC: u8 = 2;
    /// 下線。
    pub const UNDERLINE: u8 = 4;
    /// 取り消し線。
    pub const STRIKE: u8 = 8;
    /// 飾りの組の数（`FaceSet` が、フォントを引く添字の範囲）。
    pub const COMBINATIONS: usize = 16;
    /// 4 つの飾りのビットすべて（`BOLD`、`ITALIC`、`UNDERLINE`、`STRIKE` の和。 試験が、`from_bits(0xFF)` で 15 を確かめる）。
    const ALL: u8 = 0b1111;

    /// 飾りの組から作る。 4 つのビット以外は、捨てる。
    #[must_use]
    pub fn from_bits(bits: u8) -> Self {
        Self(bits & Self::ALL)
    }

    /// 飾りの組。 0〜15。
    #[must_use]
    pub fn bits(self) -> u8 {
        self.0
    }

    /// 指定した飾り（`BOLD` など 1 つ）を持つか。
    #[must_use]
    pub fn has(self, flag: u8) -> bool {
        self.0 & flag != 0
    }

    /// 指定した飾り（`BOLD` など 1 つ）を、`on` の値にした集合。
    #[must_use]
    pub fn with(self, flag: u8, on: bool) -> Self {
        if on {
            Self(self.0 | flag)
        } else {
            Self(self.0 & !flag)
        }
    }
}

/// 飾りと色。 既定は、飾りなしで、色は種類ごとの既定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decor {
    /// 飾り。
    pub attrs: Attrs,
    /// 色。
    pub color: ColorSpec,
}

impl Default for Decor {
    fn default() -> Self {
        Self {
            attrs: Attrs::default(),
            color: ColorSpec::Default,
        }
    }
}

/// 規則が指定した属性。 `None` の属性は、先の指定を残す。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Patch {
    /// 太字。
    pub bold: Option<bool>,
    /// 斜体。
    pub italic: Option<bool>,
    /// 下線。
    pub underline: Option<bool>,
    /// 取り消し線。
    pub strike: Option<bool>,
    /// 色（`Some(ColorSpec::Default)` は、先の色の指定を解除する）。
    pub color: Option<ColorSpec>,
}

impl Patch {
    /// `base` に、指定した属性だけを上書きした装飾。
    #[must_use]
    pub fn apply(&self, base: Decor) -> Decor {
        let mut attrs = base.attrs;
        for (flag, value) in [
            (Attrs::BOLD, self.bold),
            (Attrs::ITALIC, self.italic),
            (Attrs::UNDERLINE, self.underline),
            (Attrs::STRIKE, self.strike),
        ] {
            if let Some(on) = value {
                attrs = attrs.with(flag, on);
            }
        }
        Decor {
            attrs,
            color: self.color.unwrap_or(base.color),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 色の指定の書式: `dim`、`accent`、`#RRGGBB`。 `default` は、規則とラベルだけが受け付ける。
    #[test]
    fn ui_14_14_color_spec_parse_accepts_the_documented_forms_only() {
        assert_eq!(ColorSpec::parse("dim", false), Some(ColorSpec::Dim));
        assert_eq!(ColorSpec::parse("accent", false), Some(ColorSpec::Accent));
        assert_eq!(
            ColorSpec::parse("#2060C0", false),
            Some(ColorSpec::Rgb(Rgb(0x20, 0x60, 0xC0)))
        );
        assert_eq!(ColorSpec::parse("default", false), None);
        assert_eq!(ColorSpec::parse("default", true), Some(ColorSpec::Default));
        for bad in ["red", "#FFF", "", "#GGGGGG", "dim x", "defaults"] {
            assert_eq!(ColorSpec::parse(bad, true), None, "{bad}");
        }
        // 色の名前は、前後の空白を除き、大文字と小文字を区別しない（`config-redesign/11.3`）。
        assert_eq!(ColorSpec::parse(" Dim ", false), Some(ColorSpec::Dim));
        assert_eq!(ColorSpec::parse("ACCENT", false), Some(ColorSpec::Accent));
        assert_eq!(ColorSpec::parse("DEFAULT", true), Some(ColorSpec::Default));
        assert_eq!(ColorSpec::parse("DEFAULT", false), None);
        assert_eq!(
            ColorSpec::parse(" #2060c0 ", false),
            Some(ColorSpec::Rgb(Rgb(0x20, 0x60, 0xC0)))
        );
    }

    /// 各飾りを個別に付け外しでき、ほかの飾りを変えない。
    #[test]
    fn ui_14_attrs_set_and_clear_each_flag_independently() {
        let all = [Attrs::BOLD, Attrs::ITALIC, Attrs::UNDERLINE, Attrs::STRIKE];
        for flag in all {
            let on = Attrs::default().with(flag, true);
            assert!(on.has(flag));
            for other in all.into_iter().filter(|o| *o != flag) {
                assert!(!on.has(other), "flag {flag} must not set {other}");
            }
            assert_eq!(on.with(flag, false), Attrs::default());
        }
        let full = Attrs::from_bits(0xFF);
        assert_eq!(full.bits(), 15);
        assert_eq!(Attrs::COMBINATIONS, 16);
    }

    /// 指定しない属性は先の値を残し、指定した属性だけを上書きする。`false` は解除。
    #[test]
    fn ui_14_5_patch_overrides_only_specified_attributes() {
        let base = Decor {
            attrs: Attrs::default()
                .with(Attrs::BOLD, true)
                .with(Attrs::UNDERLINE, true),
            color: ColorSpec::Dim,
        };
        let out = Patch {
            italic: Some(true),
            underline: Some(false),
            ..Patch::default()
        }
        .apply(base);
        assert!(out.attrs.has(Attrs::BOLD));
        assert!(out.attrs.has(Attrs::ITALIC));
        assert!(!out.attrs.has(Attrs::UNDERLINE));
        assert!(!out.attrs.has(Attrs::STRIKE));
        assert_eq!(out.color, ColorSpec::Dim);
        assert_eq!(Patch::default().apply(base), base);
    }

    /// 色は、指定があれば替わり、`Default` の指定は先の色を解除する。
    #[test]
    fn ui_14_5_patch_color_replaces_and_default_clears() {
        let base = Decor {
            color: ColorSpec::Accent,
            ..Decor::default()
        };
        let red = ColorSpec::Rgb(Rgb(255, 0, 0));
        let set = Patch {
            color: Some(red),
            ..Patch::default()
        };
        assert_eq!(set.apply(base).color, red);
        let clear = Patch {
            color: Some(ColorSpec::Default),
            ..Patch::default()
        };
        assert_eq!(clear.apply(base).color, ColorSpec::Default);
    }
}
