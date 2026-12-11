//! モックの設定ファイルの読み取りの部品（コメントの除去、色の指定、色の混合）。
//! OS に依存しないため、Linux で単体テストする。

/// 行末のコメント（`#` から行末）を除く。引用符の中の `#`（色の `#RRGGBB` など）は除かない。
pub fn strip_comment(line: &str) -> &str {
    let mut in_quote = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quote = !in_quote,
            '#' if !in_quote => return &line[..i],
            _ => {}
        }
    }
    line
}

/// 色の指定を読む。`system` は OS の色（内側の None）、`#RRGGBB` は固定の色（COLORREF = 0x00BBGGRR）。
/// それ以外は不正（外側の None）。
pub fn parse_color(text: &str) -> Option<Option<u32>> {
    if text == "system" {
        return Some(None);
    }
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    let (r, g, b) = ((v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF);
    Some(Some(r | (g << 8) | (b << 16)))
}

/// 2 色（COLORREF）の中間。
pub fn mix_color(a: u32, b: u32) -> u32 {
    let mix = |shift: u32| ((((a >> shift) & 0xFF) + ((b >> shift) & 0xFF)) / 2) << shift;
    mix(0) | mix(8) | mix(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_after_value_is_removed() {
        assert_eq!(strip_comment(r#"rows = 10  # 行数"#).trim(), "rows = 10");
        assert_eq!(strip_comment("# 全体がコメント"), "");
    }

    #[test]
    fn hash_inside_quotes_is_kept() {
        assert_eq!(strip_comment(r##"color_bg = "#202020""##), r##"color_bg = "#202020""##);
        assert_eq!(strip_comment(r##"color_bg = "#202020"  # ダーク"##).trim(), r##"color_bg = "#202020""##);
    }

    #[test]
    fn color_parsing() {
        assert_eq!(parse_color("system"), Some(None));
        assert_eq!(parse_color("#FF0000"), Some(Some(0x0000_00FF)));
        assert_eq!(parse_color("#0A64AD"), Some(Some(0x00AD_640A)));
        assert_eq!(parse_color("#fff"), None);
        assert_eq!(parse_color("202020"), None);
        assert_eq!(parse_color("#GG0000"), None);
        assert_eq!(parse_color(""), None);
    }

    #[test]
    fn mix_is_midpoint() {
        assert_eq!(mix_color(0x00FF_FFFF, 0x0000_0000), 0x007F_7F7F);
        assert_eq!(mix_color(0x0020_2020, 0x00E8_E8E8), 0x0084_8484);
    }
}
