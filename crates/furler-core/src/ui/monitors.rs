//! モニターの情報と、一覧の整形（`window-placement/3.3`、`8`）。 OS に依存しない。
//!
//! 番号 `n` は、表示デバイスの名前 `\\.\DISPLAYn` の `n` である（設定アプリの番号と一致する構成を、実機で確認した）。
//! 主モニターの番号は 1 とは限らない。 モニターの機器の識別子（製品の識別子、シリアル番号）は、型に持たない。

use super::layout::Rect;

/// 表示デバイスの名前の前置。
const DEVICE_PREFIX: &str = r"\\.\DISPLAY";
/// 番号の桁数の上限。
const NUMBER_MAX_DIGITS: usize = 4;

/// 接続しているモニター 1 台の情報。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    /// 表示デバイスの名前（`\\.\DISPLAYn`）。
    pub device: String,
    /// `device` から求めた番号。 求められないとき `None`。
    pub number: Option<u32>,
    /// 主モニターか。
    pub primary: bool,
    /// 画面の矩形（画素）。
    pub bounds: Rect,
    /// 作業領域の矩形（画素）。
    pub work: Rect,
    /// 実効の DPI。
    pub dpi: u32,
}

/// 表示デバイスの名前から、番号を求める。 前置 `\\.\DISPLAY`（大文字小文字を区別しない）に、1〜4 桁の
/// 10 進数だけが続き、値が 1 以上のとき `Some`。 それ以外（`\\.\DISPLAYV1`、桁なし、0、5 桁以上）は `None`。
#[must_use]
pub fn display_number(device: &str) -> Option<u32> {
    let head = device.get(..DEVICE_PREFIX.len())?;
    if !head.eq_ignore_ascii_case(DEVICE_PREFIX) {
        return None;
    }
    let digits = &device[DEVICE_PREFIX.len()..];
    let ok = !digits.is_empty()
        && digits.len() <= NUMBER_MAX_DIGITS
        && digits.bytes().all(|b| b.is_ascii_digit());
    if !ok {
        return None;
    }
    digits.parse().ok().filter(|&n| n >= 1)
}

fn rect_text(r: Rect) -> String {
    format!("{},{} {}x{}", r.left, r.top, r.width(), r.height())
}

/// モニターの一覧を、1 行 1 モニターに整形する（先頭に見出しの行）。 番号の昇順で、番号のないものは最後に置く
/// （同じ番号と、番号のないもの同士は、入力の順）。 DPI は、拡大率（`dpi × 100 ÷ 96` を四捨五入した %）を添える。
#[must_use]
pub fn format_listing(monitors: &[MonitorInfo]) -> String {
    let mut sorted: Vec<&MonitorInfo> = monitors.iter().collect();
    // 安定な整列。 `None` は、`u32::MAX` より後ろに置くため、`Option` ではなく、組で比べる。
    sorted.sort_by_key(|m| (m.number.is_none(), m.number));
    let mut out =
        String::from("Number  Device  Primary  Screen (x,y WxH)  Work area (x,y WxH)  DPI\n");
    for m in sorted {
        let number = m.number.map_or_else(|| "-".to_string(), |n| n.to_string());
        let primary = if m.primary { "primary" } else { "-" };
        let percent = (u64::from(m.dpi) * 100 + 48) / 96;
        out.push_str(&format!(
            "{number}  {}  {primary}  {}  {}  {} ({percent}%)\n",
            m.device,
            rect_text(m.bounds),
            rect_text(m.work),
            m.dpi,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn info(device: &str, primary: bool, dpi: u32) -> MonitorInfo {
        MonitorInfo {
            device: device.to_string(),
            number: display_number(device),
            primary,
            bounds: rect(0, 0, 3_840, 2_160),
            work: rect(0, 0, 3_768, 2_160),
            dpi,
        }
    }

    /// window-placement/3.3、8.1: 番号は、前置の後ろの 1〜4 桁の 10 進数だけ。
    #[test]
    fn window_placement_3_3_display_number_accepts_only_plain_digits() {
        assert_eq!(display_number(r"\\.\DISPLAY1"), Some(1));
        assert_eq!(display_number(r"\\.\DISPLAY12"), Some(12));
        assert_eq!(display_number(r"\\.\DISPLAY9999"), Some(9_999));
        assert_eq!(
            display_number(r"\\.\display2"),
            Some(2),
            "大文字小文字は区別しない"
        );
        assert_eq!(display_number(r"\\.\DISPLAYV1"), None, "仮想のデバイス");
        assert_eq!(display_number(r"\\.\DISPLAY"), None, "桁なし");
        assert_eq!(display_number(r"\\.\DISPLAY0"), None);
        assert_eq!(display_number(r"\\.\DISPLAY00"), None);
        assert_eq!(display_number(r"\\.\DISPLAY10000"), None, "5 桁");
        assert_eq!(display_number(r"\\.\DISPLAY1a"), None);
        assert_eq!(display_number(r"\\.\DISPLAY-1"), None);
        assert_eq!(display_number(r"\\.\DISPLAY 1"), None);
        assert_eq!(display_number(r"\\.\DISPLAY１"), None, "全角の数字");
        assert_eq!(display_number(r"DISPLAY1"), None);
        assert_eq!(display_number(""), None);
        assert_eq!(display_number("日本語のデバイスの名前"), None);
    }

    /// window-placement/8.1: 番号の昇順。 番号なしは最後。 同順位は入力の順。 1 行 1 モニター。
    #[test]
    fn window_placement_8_1_listing_is_sorted_by_number_with_unnumbered_last() {
        let list = [
            info(r"\\.\DISPLAYV1", false, 96),
            info(r"\\.\DISPLAY2", true, 96),
            info(r"\\.\DISPLAYV0", false, 96),
            info(r"\\.\DISPLAY1", false, 96),
        ];
        let text = format_listing(&list);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "見出しと 4 台");
        let devices: Vec<&str> = lines[1..]
            .iter()
            .map(|l| l.split("  ").nth(1).unwrap())
            .collect();
        assert_eq!(
            devices,
            [
                r"\\.\DISPLAY1",
                r"\\.\DISPLAY2",
                r"\\.\DISPLAYV1",
                r"\\.\DISPLAYV0"
            ]
        );
    }

    /// window-placement/8.1: 列の内容。 番号なしは `-`。 DPI は拡大率の %（四捨五入）を添える。
    #[test]
    fn window_placement_8_1_listing_columns() {
        let mut left = info(r"\\.\DISPLAY1", false, 96);
        left.bounds = rect(-2_560, 247, 0, 1_687);
        left.work = rect(-2_560, 247, 0, 1_647);
        let main = info(r"\\.\DISPLAY2", true, 144);
        let text = format_listing(&[main, left, info("odd", false, 120)]);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "Number  Device  Primary  Screen (x,y WxH)  Work area (x,y WxH)  DPI"
        );
        assert_eq!(
            lines[1],
            r"1  \\.\DISPLAY1  -  -2560,247 2560x1440  -2560,247 2560x1400  96 (100%)"
        );
        assert_eq!(
            lines[2],
            r"2  \\.\DISPLAY2  primary  0,0 3840x2160  0,0 3768x2160  144 (150%)"
        );
        assert_eq!(
            lines[3],
            "-  odd  -  0,0 3840x2160  0,0 3768x2160  120 (125%)"
        );
        assert!(text.ends_with('\n'));
    }

    /// window-placement/8.5: 一覧は、型に持つ項目だけを出す（機器の識別子の項目は、型にない）。 空の一覧は見出しだけ。
    #[test]
    fn window_placement_8_5_listing_has_only_the_listed_columns() {
        assert_eq!(format_listing(&[]).lines().count(), 1);
        let text = format_listing(&[info(r"\\.\DISPLAY1", true, 96)]);
        assert_eq!(text.lines().nth(1).unwrap().split("  ").count(), 6);
    }
}
