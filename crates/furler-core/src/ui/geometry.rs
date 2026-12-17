//! ウィンドウの表示するモニター、大きさ、位置の設定（`window-placement`）。
//!
//! OS に依存しない。 設定の型と読み込み（`read_placement`）、画素と割合の換算、モニターの選択を持つ。
//! 値の範囲の定数が、読み込みと README の検査の正本である。

use super::layout::{Placement, Rect, window_width};
use super::settings::{ROWS_MAX, ROWS_MIN};
use super::winpos::clamp_to_work;
use crate::common::config_read::{RawValue, Section};
use crate::common::diag::DiagBag;
use std::fmt;
use std::ops::RangeInclusive;

/// `width`（画素。 96 DPI）の範囲。
pub const WIDTH_PX_RANGE: RangeInclusive<i64> = 320..=7_680;
/// `width`（割合）の範囲。
pub const WIDTH_PERCENT_RANGE: RangeInclusive<i64> = 20..=100;
/// `height`（画素。 96 DPI）の範囲。
pub const HEIGHT_PX_RANGE: RangeInclusive<i64> = 1..=16_384;
/// `height`（割合）の範囲。
pub const HEIGHT_PERCENT_RANGE: RangeInclusive<i64> = 1..=100;
/// `left`、`top`（画素。 96 DPI）の範囲。
pub const OFFSET_PX_RANGE: RangeInclusive<i64> = 0..=16_384;
/// `left`、`top`（割合）の範囲。
pub const OFFSET_PERCENT_RANGE: RangeInclusive<i64> = 0..=100;
/// `monitor`（番号）の範囲。
pub const MONITOR_NUMBER_RANGE: RangeInclusive<i64> = 1..=(u32::MAX as i64);
/// 割合の数字の桁数の上限（`"1000%"` を不正にする）。
const PERCENT_MAX_DIGITS: usize = 3;

/// 幅と高さの指定（96 DPI の画素、または作業領域に対する割合）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    /// 既定の規則（幅は現在の式、高さは `[ui.list] rows`）。
    Auto,
    /// 96 DPI の画素。
    Px(i32),
    /// 作業領域に対する割合（%）。
    Percent(u8),
}

/// 左端と上端の指定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offset {
    /// 作業領域の中央（`left` は水平、`top` は垂直）。
    Center,
    /// 作業領域の左端（上端）からの距離（96 DPI の画素）。
    Px(i32),
    /// 作業領域の幅（高さ）に対する割合（%）。
    Percent(u8),
}

/// 表示するモニターの指定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorChoice {
    /// 前面のウィンドウがあるモニター（現在の動作）。
    Active,
    /// マウス カーソルがあるモニター。
    Cursor,
    /// 表示デバイスの名前の番号（`\\.\DISPLAYn` の `n`）。
    Number(u32),
}

/// `[ui.window.placement]`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementSettings {
    pub monitor: MonitorChoice,
    pub width: Extent,
    pub height: Extent,
    pub left: Offset,
    pub top: Offset,
}

impl Default for PlacementSettings {
    /// 現在の動作: 前面のウィンドウのモニター、自動の幅と高さ、水平の中央、作業領域の高さの 20 % の上端。
    fn default() -> Self {
        Self {
            monitor: MonitorChoice::Active,
            width: Extent::Auto,
            height: Extent::Auto,
            left: Offset::Center,
            top: Offset::Percent(20),
        }
    }
}

/// 設定ファイルと同じ書き方（`"auto"`、`800`、`"60%"`）。 `furler-report` の報告が使う。
impl fmt::Display for Extent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => f.write_str("\"auto\""),
            Self::Px(px) => write!(f, "{px}"),
            Self::Percent(p) => write!(f, "\"{p}%\""),
        }
    }
}

/// 設定ファイルと同じ書き方（`"center"`、`40`、`"20%"`）。
impl fmt::Display for Offset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Center => f.write_str("\"center\""),
            Self::Px(px) => write!(f, "{px}"),
            Self::Percent(p) => write!(f, "\"{p}%\""),
        }
    }
}

/// 設定ファイルと同じ書き方（`"active"`、`"cursor"`、`3`）。
impl fmt::Display for MonitorChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Active => f.write_str("\"active\""),
            Self::Cursor => f.write_str("\"cursor\""),
            Self::Number(n) => write!(f, "{n}"),
        }
    }
}

/// 割合の文字列（`"60%"`）を数にする。 数字 1〜3 桁と末尾の `%` だけを受け付ける
/// （小数、符号、数字と `%` の間の空白、前後の空白は不正）。
fn parse_percent(text: &str) -> Option<i64> {
    let digits = text.strip_suffix('%')?;
    // 数字がないとき（`"%"`）は、`parse` が失敗する。 `parse` は符号（`+`）も受け付けるため、数字だけかを先に確かめる。
    let ok = digits.len() <= PERCENT_MAX_DIGITS && digits.bytes().all(|b| b.is_ascii_digit());
    if !ok {
        return None;
    }
    digits.parse().ok()
}

/// 語は、前後の空白を除き、ASCII の大文字小文字を区別しない。
fn is_word(text: &str, word: &str) -> bool {
    text.trim().eq_ignore_ascii_case(word)
}

fn parse_extent(
    raw: RawValue<'_>,
    px: &RangeInclusive<i64>,
    percent: &RangeInclusive<i64>,
) -> Option<Extent> {
    match raw {
        RawValue::Int(n) if px.contains(&n) => Some(Extent::Px(i32::try_from(n).ok()?)),
        RawValue::Str(t) if is_word(t, "auto") => Some(Extent::Auto),
        RawValue::Str(t) => {
            let p = parse_percent(t).filter(|p| percent.contains(p))?;
            Some(Extent::Percent(u8::try_from(p).ok()?))
        }
        _ => None,
    }
}

fn parse_offset(raw: RawValue<'_>) -> Option<Offset> {
    match raw {
        RawValue::Int(n) if OFFSET_PX_RANGE.contains(&n) => {
            Some(Offset::Px(i32::try_from(n).ok()?))
        }
        RawValue::Str(t) if is_word(t, "center") => Some(Offset::Center),
        RawValue::Str(t) => {
            let p = parse_percent(t).filter(|p| OFFSET_PERCENT_RANGE.contains(p))?;
            Some(Offset::Percent(u8::try_from(p).ok()?))
        }
        _ => None,
    }
}

fn parse_monitor(raw: RawValue<'_>) -> Option<MonitorChoice> {
    match raw {
        RawValue::Int(n) if MONITOR_NUMBER_RANGE.contains(&n) => {
            Some(MonitorChoice::Number(u32::try_from(n).ok()?))
        }
        RawValue::Str(t) if is_word(t, "active") => Some(MonitorChoice::Active),
        RawValue::Str(t) if is_word(t, "cursor") => Some(MonitorChoice::Cursor),
        _ => None,
    }
}

/// `parent`（`[ui.window]`）の `placement` 表を読む。 不正な値は、その項目だけを既定にして
/// `config.invalid_value` を警告する。 `placement` が表でないときは、全項目が既定になる。
pub fn read_placement(parent: &Section<'_>, bag: &mut DiagBag) -> PlacementSettings {
    let sec = parent.subsection_or_empty("placement", bag);
    let d = PlacementSettings::default();
    PlacementSettings {
        monitor: sec
            .get_parsed("monitor", parse_monitor, bag)
            .unwrap_or(d.monitor),
        width: sec
            .get_parsed(
                "width",
                |r| parse_extent(r, &WIDTH_PX_RANGE, &WIDTH_PERCENT_RANGE),
                bag,
            )
            .unwrap_or(d.width),
        height: sec
            .get_parsed(
                "height",
                |r| parse_extent(r, &HEIGHT_PX_RANGE, &HEIGHT_PERCENT_RANGE),
                bag,
            )
            .unwrap_or(d.height),
        left: sec.get_parsed("left", parse_offset, bag).unwrap_or(d.left),
        top: sec.get_parsed("top", parse_offset, bag).unwrap_or(d.top),
    }
}

/// 画素（96 DPI）を、モニターの DPI に拡大する。 DPI が 0 のときは 96 として扱う（0 での乗算を避ける）。
fn scale_px(px: i32, dpi: u32) -> i64 {
    let dpi = if dpi == 0 { 96 } else { i64::from(dpi) };
    i64::from(px) * dpi / 96
}

/// 作業領域の長さに対する割合（%）。 画素の計算は `i64` で行う。
fn percent_of(length: i32, percent: u8) -> i64 {
    i64::from(length.max(0)) * i64::from(percent) / 100
}

/// 画素の計算結果を `i32` にする。 負の値は、`i32` の値の和と、非負の値の積だけから作るため、下にあふれない。
fn to_i32(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// ウィンドウの幅（画素）。 自動は現在の式（作業領域の幅の 50 %。 640〜1,100 画素を DPI 倍した範囲）、
/// 画素は DPI 倍、割合は作業領域の幅に対する割合。 結果は、1 以上、作業領域の幅以下（作業領域の幅が 0 以下のときは 1）。
#[must_use]
pub fn resolve_width(spec: Extent, work_width: i32, dpi: u32) -> i32 {
    let wanted = match spec {
        Extent::Auto => return window_width(work_width, dpi),
        Extent::Px(px) => scale_px(px, dpi),
        Extent::Percent(p) => percent_of(work_width, p),
    };
    to_i32(wanted).clamp(1, work_width.max(1))
}

/// 左端と上端を求める。 `size` は、タイトルバーを含むウィンドウ全体の大きさ。 結果は、作業領域に収まる
/// （下と右にはみ出すときは、収まる位置へ。 作業領域より大きいときは、作業領域に縮める）。
/// 中央は、作業領域とウィンドウの大きさの差の半分、割合は作業領域の幅（高さ）に対する割合である。
#[must_use]
pub fn resolve_position(
    left: Offset,
    top: Offset,
    work: Rect,
    size: (i32, i32),
    dpi: u32,
) -> Placement {
    let width = size.0.clamp(1, work.width().max(1));
    let height = size.1.clamp(1, work.height().max(1));
    let x = match left {
        Offset::Center => i64::from(work.width() - width) / 2,
        Offset::Px(px) => scale_px(px, dpi),
        Offset::Percent(p) => percent_of(work.width(), p),
    };
    let y = match top {
        Offset::Center => i64::from(work.height() - height) / 2,
        Offset::Px(px) => scale_px(px, dpi),
        Offset::Percent(p) => percent_of(work.height(), p),
    };
    clamp_to_work(
        to_i32(i64::from(work.left) + x),
        to_i32(i64::from(work.top) + y),
        work,
        size,
    )
}

/// 高さの指定から、一覧の行数を求める。 自動は、設定の行数（`configured_rows`）。
/// 画素（DPI 倍）と割合（作業領域の高さに対する割合）は、目標の高さから、一覧以外の高さ（`fixed_height`。
/// 一覧の行数が 0 のときのウィンドウの高さ）を引き、1 行の高さ（`row_height`）で割った商（切り捨て）を、
/// 1〜30 に収める。 商が負のときは 1 行にする。 `row_height` が 0 以下のときは、0 での除算を避けて、設定の行数を返す。
#[must_use]
pub fn rows_for_height(
    spec: Extent,
    work_height: i32,
    dpi: u32,
    fixed_height: i32,
    row_height: i32,
    configured_rows: u8,
) -> u8 {
    let target = match spec {
        Extent::Auto => return configured_rows,
        Extent::Px(px) => scale_px(px, dpi),
        Extent::Percent(p) => percent_of(work_height, p),
    };
    if row_height <= 0 {
        return configured_rows;
    }
    let rows = (target - i64::from(fixed_height)) / i64::from(row_height);
    // 範囲の定数は 1〜30 なので、`u8` に収まる。
    u8::try_from(rows.clamp(ROWS_MIN, ROWS_MAX)).unwrap_or(configured_rows)
}

/// `choose_monitor` の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorPick {
    /// 表示するモニターの添え字（`numbers` の添え字）。
    pub index: usize,
    /// 番号の指定に該当するモニターがなく、前面のウィンドウのモニターにした。
    pub number_missing: bool,
}

/// 表示するモニターを選ぶ。 `active` と `cursor` は、モニターの添え字（`cursor` は、位置を得られないとき `None`）。
/// `numbers` は、各モニターの番号（表示デバイスの名前から求められないときは `None`）。
/// カーソルの指定で位置を得られないときと、番号に該当するモニターがないときは、前面のウィンドウのモニターにする。
#[must_use]
pub fn choose_monitor(
    choice: MonitorChoice,
    active: usize,
    cursor: Option<usize>,
    numbers: &[Option<u32>],
) -> MonitorPick {
    let keep = |index| MonitorPick {
        index,
        number_missing: false,
    };
    match choice {
        MonitorChoice::Active => keep(active),
        MonitorChoice::Cursor => keep(cursor.unwrap_or(active)),
        MonitorChoice::Number(n) => numbers.iter().position(|&number| number == Some(n)).map_or(
            MonitorPick {
                index: active,
                number_missing: true,
            },
            keep,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigDoc, ConfigLoad, parse};

    fn read(toml: &str) -> (PlacementSettings, DiagBag) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(toml.as_bytes(), &mut bag) else {
            panic!("config did not load");
        };
        let ui = doc.root().subsection_or_empty("ui", &mut bag);
        let window = ui.subsection_or_empty("window", &mut bag);
        let p = read_placement(&window, &mut bag);
        report(&doc, &mut bag);
        (p, bag)
    }

    fn report(doc: &ConfigDoc, bag: &mut DiagBag) {
        doc.report_unknown(bag);
    }

    fn one(key: &str, value: &str) -> (PlacementSettings, usize) {
        let (p, bag) = read(&format!("[ui.window.placement]\n{key} = {value}\n"));
        (p, bag.all().len())
    }

    /// window-placement/1.5、1.7: 省略は、現在の動作と同じ既定値になる。
    #[test]
    fn window_placement_1_5_defaults_when_omitted() {
        for toml in ["", "[ui.window]\n", "[ui.window.placement]\n"] {
            let (p, bag) = read(toml);
            assert_eq!(p, PlacementSettings::default(), "{toml:?}");
            assert!(bag.all().is_empty(), "{toml:?}");
        }
        let d = PlacementSettings::default();
        assert_eq!(d.monitor, MonitorChoice::Active);
        assert_eq!((d.width, d.height), (Extent::Auto, Extent::Auto));
        assert_eq!((d.left, d.top), (Offset::Center, Offset::Percent(20)));
    }

    /// window-placement/1.1、1.2: 各項目の正常な値。
    #[test]
    fn window_placement_1_2_reads_each_value_form() {
        let (p, bag) = read(
            "[ui.window.placement]\nmonitor = 3\nwidth = 900\nheight = \"60%\"\nleft = 40\ntop = \"center\"\n",
        );
        assert!(bag.all().is_empty());
        assert_eq!(p.monitor, MonitorChoice::Number(3));
        assert_eq!(p.width, Extent::Px(900));
        assert_eq!(p.height, Extent::Percent(60));
        assert_eq!(p.left, Offset::Px(40));
        assert_eq!(p.top, Offset::Center);
        assert_eq!(
            one("monitor", "\"cursor\"").0.monitor,
            MonitorChoice::Cursor
        );
        assert_eq!(
            one("monitor", "\"active\"").0.monitor,
            MonitorChoice::Active
        );
        assert_eq!(one("width", "\"80%\"").0.width, Extent::Percent(80));
        assert_eq!(one("height", "\"auto\"").0.height, Extent::Auto);
        assert_eq!(one("left", "\"25%\"").0.left, Offset::Percent(25));
        assert_eq!(one("top", "0").0.top, Offset::Px(0));
    }

    /// window-placement/1.4: 語は、前後の空白と ASCII の大文字小文字を区別しない。
    #[test]
    fn window_placement_1_4_words_ignore_case_and_surrounding_spaces() {
        for (key, value) in [
            ("monitor", "\" Cursor \""),
            ("monitor", "\"ACTIVE\""),
            ("width", "\" Auto\""),
            ("height", "\"AUTO \""),
            ("left", "\"CENTER\""),
            ("top", "\"\\tCenter\\n\""),
        ] {
            assert_eq!(one(key, value).1, 0, "{key} = {value}");
        }
        assert_eq!(one("top", "\" Center \"").0.top, Offset::Center);
        assert_eq!(
            one("monitor", "\" Cursor \"").0.monitor,
            MonitorChoice::Cursor
        );
    }

    /// window-placement/1.3: 不正な割合は、その項目だけ既定にして警告する。
    #[test]
    fn window_placement_1_3_rejects_malformed_percentages() {
        for text in [
            "60 %", "12.5%", "+5%", "+50%", "-5%", "-50%", "%", "1000%", "0050%", "0x10%", " 60%",
            "60% ", "６０%", "60", "%60", "",
        ] {
            let (p, warned) = one("width", &format!("\"{text}\""));
            assert_eq!(p.width, Extent::Auto, "{text:?}");
            assert_eq!(warned, 1, "{text:?}");
        }
        assert_eq!(one("height", "\"007%\"").0.height, Extent::Percent(7));
    }

    /// window-placement/2.2: 範囲の端。 画素と割合のそれぞれの下限と上限。
    #[test]
    fn window_placement_2_2_range_edges() {
        let cases: [(&str, &str, Option<&str>); 22] = [
            ("width", "319", None),
            ("width", "320", Some("px")),
            ("width", "7680", Some("px")),
            ("width", "7681", None),
            ("width", "\"19%\"", None),
            ("width", "\"20%\"", Some("pct")),
            ("width", "\"100%\"", Some("pct")),
            ("width", "\"101%\"", None),
            ("height", "0", None),
            ("height", "1", Some("px")),
            ("height", "16384", Some("px")),
            ("height", "16385", None),
            ("height", "\"0%\"", None),
            ("height", "\"1%\"", Some("pct")),
            ("height", "\"101%\"", None),
            ("left", "-1", None),
            ("left", "16384", Some("px")),
            ("left", "16385", None),
            ("top", "\"0%\"", Some("pct")),
            ("top", "\"101%\"", None),
            ("monitor", "0", None),
            ("monitor", "4294967296", None),
        ];
        for (key, value, ok) in cases {
            let (_, warned) = one(key, value);
            assert_eq!(warned, usize::from(ok.is_none()), "{key} = {value}");
        }
        assert_eq!(one("monitor", "1").0.monitor, MonitorChoice::Number(1));
        assert_eq!(
            one("monitor", "4294967295").0.monitor,
            MonitorChoice::Number(u32::MAX)
        );
    }

    /// window-placement/2.1: 型の誤りと未知の語は、その項目だけ既定にし、ほかの項目に影響しない。
    #[test]
    fn window_placement_2_1_bad_item_does_not_affect_others() {
        let (p, bag) = read(
            "[ui.window.placement]\nmonitor = true\nwidth = 1.5\nheight = [1]\nleft = \"middle\"\ntop = \"30%\"\n",
        );
        // 未知の語は、`cursor` にも `active` にもならず、警告して既定にする。
        for word in ["primary", "", "curs", "cursors"] {
            let (m, warned) = one("monitor", &format!("\"{word}\""));
            assert_eq!((m.monitor, warned), (MonitorChoice::Active, 1), "{word:?}");
        }
        assert_eq!(p.monitor, MonitorChoice::Active);
        assert_eq!(p.width, Extent::Auto);
        assert_eq!(p.height, Extent::Auto);
        assert_eq!(p.left, Offset::Center);
        assert_eq!(p.top, Offset::Percent(30));
        assert_eq!(bag.all().len(), 4);
        assert!(bag.all().iter().all(|d| d.id == "config.invalid_value"));
    }

    /// window-placement/2.3: 未知のキーと、表でない `placement` を警告する。
    #[test]
    fn window_placement_2_3_unknown_key_and_non_table() {
        let (p, bag) = read("[ui.window.placement]\nxxx = 1\nwidth = 900\n");
        assert_eq!(p.width, Extent::Px(900));
        assert_eq!(bag.all().len(), 1);
        assert!(format!("{:?}", bag.all()[0]).contains("ui.window.placement.xxx"));
        let (p, bag) = read("[ui.window]\nplacement = 5\n");
        assert_eq!(p, PlacementSettings::default());
        assert_eq!(bag.all().len(), 1);
    }
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn at(x: i32, y: i32, width: i32, height: i32) -> Placement {
        Placement {
            x,
            y,
            width,
            height,
        }
    }

    /// window-placement/1.7: 既定の設定の幅は、従来の式（50 %、640〜1,100 画素の DPI 倍）の値と同じ。
    /// 期待値は、旧い実装を呼ばずに、表の値を直接書く。
    #[test]
    fn window_placement_1_7_default_width_table_matches_the_previous_rule() {
        // (作業領域の幅, DPI, 幅)
        let table = [
            (1_920, 96, 960),
            (1_920, 144, 960),
            (1_920, 192, 1_280),
            (2_560, 96, 1_100),
            (2_560, 144, 1_280),
            (2_560, 192, 1_280),
            (3_840, 96, 1_100),
            (3_840, 144, 1_650),
            (3_840, 192, 1_920),
            (500, 96, 500),
            (0, 96, 1),
        ];
        for (work_width, dpi, expected) in table {
            assert_eq!(
                resolve_width(Extent::Auto, work_width, dpi),
                expected,
                "{work_width} @ {dpi}"
            );
        }
    }

    /// window-placement/1.7: 既定の位置（水平は中央、上端は作業領域の高さの 20 %）は、従来の規則と同じ。
    /// 左上が原点でない作業領域を含む。
    #[test]
    fn window_placement_1_7_default_position_table_matches_the_previous_rule() {
        let d = PlacementSettings::default();
        let place = |work: Rect, size: (i32, i32)| resolve_position(d.left, d.top, work, size, 96);
        assert_eq!(
            place(r(0, 0, 1_920, 1_040), (960, 400)),
            at(480, 208, 960, 400)
        );
        assert_eq!(
            place(r(-2_560, 247, 0, 1_647), (1_100, 500)),
            at(-1_830, 527, 1_100, 500)
        );
        assert_eq!(
            place(r(0, 0, 3_840, 2_120), (1_100, 600)),
            at(1_370, 424, 1_100, 600)
        );
        assert_eq!(place(r(-1_920, 0, 0, 1_080), (960, 400)).x, -1_440);
        assert_eq!(place(r(-1_920, 0, 0, 1_080), (960, 400)).y, 216);
        assert_eq!(place(r(1_920, 100, 3_840, 1_180), (960, 400)).x, 2_400);
        assert_eq!(place(r(1_920, 100, 3_840, 1_180), (960, 400)).y, 316);
    }

    /// window-placement/5.4: 下にはみ出すときは、収まる位置へ上げる。 それでも収まらないときは、上端に揃える。
    #[test]
    fn window_placement_5_4_overflow_is_pulled_back_into_the_work_area() {
        let d = PlacementSettings::default();
        let work = r(0, 0, 1_920, 600);
        assert_eq!(resolve_position(d.left, d.top, work, (960, 450), 96).y, 120);
        assert_eq!(resolve_position(d.left, d.top, work, (960, 550), 96).y, 50);
        let work = r(0, 0, 1_920, 400);
        assert_eq!(resolve_position(d.left, d.top, work, (960, 400), 96).y, 0);
        // 右へはみ出す画素の左端と、左へ出す割合。
        let work = r(0, 0, 1_000, 800);
        let p = resolve_position(Offset::Px(900), Offset::Px(0), work, (400, 100), 96);
        assert_eq!((p.x, p.y), (600, 0));
        let p = resolve_position(
            Offset::Percent(100),
            Offset::Percent(100),
            work,
            (400, 100),
            96,
        );
        assert_eq!((p.x, p.y), (600, 700));
    }

    /// window-placement/5.3、4.6: 作業領域より大きいウィンドウは、作業領域に縮める。 空の作業領域でも異常終了しない。
    #[test]
    fn window_placement_4_6_a_window_larger_than_the_work_area_is_shrunk() {
        let d = PlacementSettings::default();
        let p = resolve_position(d.left, d.top, r(0, 0, 800, 500), (1_000, 700), 96);
        assert_eq!(p, at(0, 0, 800, 500));
        let p = resolve_position(d.left, d.top, r(10, 20, 10, 20), (100, 100), 96);
        assert_eq!((p.width, p.height), (1, 1));
    }

    /// window-placement/4.1、4.2、1.6: 画素は DPI 倍、割合は作業領域の幅。 作業領域の内に収める。
    #[test]
    fn window_placement_4_1_width_px_percent_and_clamp() {
        assert_eq!(resolve_width(Extent::Px(800), 1_920, 96), 800);
        assert_eq!(resolve_width(Extent::Px(800), 3_840, 144), 1_200);
        assert_eq!(resolve_width(Extent::Px(800), 3_840, 192), 1_600);
        assert_eq!(
            resolve_width(Extent::Px(800), 3_840, 0),
            800,
            "DPI 0 は 96 として扱う"
        );
        assert_eq!(resolve_width(Extent::Percent(60), 1_920, 96), 1_152);
        assert_eq!(resolve_width(Extent::Percent(100), 1_920, 96), 1_920);
        assert_eq!(resolve_width(Extent::Percent(20), 1_001, 96), 200);
        assert_eq!(
            resolve_width(Extent::Px(7_680), 1_920, 96),
            1_920,
            "作業領域より広くしない"
        );
        assert_eq!(resolve_width(Extent::Px(400), 300, 96), 300);
        assert_eq!(resolve_width(Extent::Percent(50), 0, 96), 1);
        assert_eq!(resolve_width(Extent::Percent(50), -5, 96), 1);
        assert_eq!(resolve_width(Extent::Px(7_680), i32::MAX, 192), 15_360);
    }

    /// window-placement/5.1、5.2、5.3: 画素と割合の位置。 画素は DPI 倍、割合は作業領域の幅と高さに対する割合。
    #[test]
    fn window_placement_5_1_px_percent_and_center_positions() {
        let work = r(100, 50, 2_100, 1_050);
        let size = (800, 400);
        let p = resolve_position(Offset::Px(40), Offset::Px(30), work, size, 96);
        assert_eq!((p.x, p.y), (140, 80));
        let p = resolve_position(Offset::Px(40), Offset::Px(30), work, size, 192);
        assert_eq!((p.x, p.y), (180, 110));
        let p = resolve_position(Offset::Percent(10), Offset::Percent(50), work, size, 96);
        assert_eq!((p.x, p.y), (300, 550));
        let p = resolve_position(Offset::Center, Offset::Center, work, size, 96);
        assert_eq!((p.x, p.y), (700, 350));
        assert_eq!((p.width, p.height), size);
    }

    /// window-placement/4.3: 自動は設定の行数。 画素と割合は、目標の高さから一覧以外の高さを引き、行の高さで割る。
    #[test]
    fn window_placement_4_3_rows_for_height_auto_px_and_percent() {
        // 一覧以外の高さ 100、1 行の高さ 40、作業領域の高さ 1,000。
        assert_eq!(rows_for_height(Extent::Auto, 1_000, 96, 100, 40, 10), 10);
        assert_eq!(rows_for_height(Extent::Auto, 1_000, 96, 100, 40, 7), 7);
        // (500 - 100) / 40 = 10
        assert_eq!(rows_for_height(Extent::Px(500), 1_000, 96, 100, 40, 3), 10);
        // 端数は切り捨て: (539 - 100) / 40 = 10.97
        assert_eq!(rows_for_height(Extent::Px(539), 1_000, 96, 100, 40, 3), 10);
        assert_eq!(rows_for_height(Extent::Px(540), 1_000, 96, 100, 40, 3), 11);
        // DPI 倍: 250 @ 192 = 500 → 10 行。 144 DPI: 334 → 501。
        assert_eq!(rows_for_height(Extent::Px(250), 1_000, 192, 100, 40, 3), 10);
        assert_eq!(rows_for_height(Extent::Px(334), 1_000, 144, 100, 40, 3), 10);
        // 割合: 50 % of 1,000 = 500 → 10 行。 60 % = 600 → 12 行。
        assert_eq!(
            rows_for_height(Extent::Percent(50), 1_000, 96, 100, 40, 3),
            10
        );
        assert_eq!(
            rows_for_height(Extent::Percent(60), 1_000, 96, 100, 40, 3),
            12
        );
    }

    /// window-placement/4.4、4.5: 行数は 1〜30 に収める。 一覧以外の高さ以下、行の高さ 0 も異常終了しない。
    #[test]
    fn window_placement_4_4_rows_for_height_edges() {
        // 1 行ちょうど: (140 - 100) / 40 = 1。 1 行に満たない: (139 - 100) / 40 = 0 → 1。
        assert_eq!(rows_for_height(Extent::Px(140), 1_000, 96, 100, 40, 3), 1);
        assert_eq!(rows_for_height(Extent::Px(139), 1_000, 96, 100, 40, 3), 1);
        // 一覧以外の高さ以下（負の商）は 1 行。
        assert_eq!(rows_for_height(Extent::Px(50), 1_000, 96, 100, 40, 3), 1);
        assert_eq!(rows_for_height(Extent::Px(1), 1_000, 96, 5_000, 40, 3), 1);
        // 30 行ちょうど: 100 + 30 * 40 = 1,300。 31 行は 30 に収める。
        assert_eq!(
            rows_for_height(Extent::Px(1_300), 2_000, 96, 100, 40, 3),
            30
        );
        assert_eq!(
            rows_for_height(Extent::Px(1_340), 2_000, 96, 100, 40, 3),
            30
        );
        assert_eq!(
            rows_for_height(Extent::Px(16_384), 2_000, 96, 100, 40, 3),
            30
        );
        // 行の高さが 0 以下は、設定の行数。
        assert_eq!(rows_for_height(Extent::Px(500), 1_000, 96, 100, 0, 9), 9);
        assert_eq!(
            rows_for_height(Extent::Percent(50), 1_000, 96, 100, -3, 9),
            9
        );
        // 作業領域の高さ 0 の割合は、1 行。
        assert_eq!(rows_for_height(Extent::Percent(100), 0, 96, 100, 40, 9), 1);
    }

    /// window-placement/3.2: カーソルの指定。 位置を得られないときは、前面のウィンドウのモニター。
    #[test]
    fn window_placement_3_2_cursor_monitor_or_the_active_one() {
        let numbers = [Some(1), Some(2), Some(3)];
        let pick = |cursor| choose_monitor(MonitorChoice::Cursor, 0, cursor, &numbers);
        assert_eq!(
            pick(Some(2)),
            MonitorPick {
                index: 2,
                number_missing: false
            }
        );
        assert_eq!(
            pick(None),
            MonitorPick {
                index: 0,
                number_missing: false
            }
        );
        let active = choose_monitor(MonitorChoice::Active, 1, Some(2), &numbers);
        assert_eq!(
            active,
            MonitorPick {
                index: 1,
                number_missing: false
            }
        );
    }

    /// window-placement/3.3、3.4: 番号の指定。 一致、不一致、番号を持たないモニターだけ、一覧が 1 件。
    #[test]
    fn window_placement_3_3_number_matches_or_falls_back_with_a_flag() {
        let numbers = [Some(2), None, Some(1)];
        let pick = |n| choose_monitor(MonitorChoice::Number(n), 1, Some(0), &numbers);
        assert_eq!(
            pick(1),
            MonitorPick {
                index: 2,
                number_missing: false
            }
        );
        assert_eq!(
            pick(2),
            MonitorPick {
                index: 0,
                number_missing: false
            }
        );
        assert_eq!(
            pick(3),
            MonitorPick {
                index: 1,
                number_missing: true
            }
        );
        let none_numbered = choose_monitor(MonitorChoice::Number(1), 0, None, &[None, None]);
        assert_eq!(
            none_numbered,
            MonitorPick {
                index: 0,
                number_missing: true
            }
        );
        let single = choose_monitor(MonitorChoice::Number(1), 0, None, &[Some(1)]);
        assert_eq!(
            single,
            MonitorPick {
                index: 0,
                number_missing: false
            }
        );
        let single_missing = choose_monitor(MonitorChoice::Number(2), 0, None, &[Some(1)]);
        assert_eq!(
            single_missing,
            MonitorPick {
                index: 0,
                number_missing: true
            }
        );
    }

    /// window-placement/7.3: 表示は、設定ファイルと同じ書き方になり、読み直すと同じ値になる。
    #[test]
    fn window_placement_7_3_display_round_trips_through_the_reader() {
        let d = PlacementSettings::default();
        assert_eq!(
            (
                d.monitor.to_string(),
                d.width.to_string(),
                d.height.to_string()
            ),
            (
                "\"active\"".to_string(),
                "\"auto\"".to_string(),
                "\"auto\"".to_string()
            )
        );
        assert_eq!(
            (d.left.to_string(), d.top.to_string()),
            ("\"center\"".to_string(), "\"20%\"".to_string())
        );
        let set = PlacementSettings {
            monitor: MonitorChoice::Number(3),
            width: Extent::Px(900),
            height: Extent::Percent(60),
            left: Offset::Px(40),
            top: Offset::Center,
        };
        assert_eq!(
            [
                set.monitor.to_string(),
                set.width.to_string(),
                set.height.to_string(),
                set.left.to_string(),
                set.top.to_string()
            ],
            ["3", "900", "\"60%\"", "40", "\"center\""]
        );
        assert_eq!(MonitorChoice::Cursor.to_string(), "\"cursor\"");
        let toml = format!(
            "[ui.window.placement]\nmonitor = {}\nwidth = {}\nheight = {}\nleft = {}\ntop = {}\n",
            set.monitor, set.width, set.height, set.left, set.top
        );
        let (read_back, bag) = read(&toml);
        assert!(bag.all().is_empty());
        assert_eq!(read_back, set);
    }
}
