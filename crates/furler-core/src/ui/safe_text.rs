//! ファイル名とパスの安全な表示（`ui/4.1`、`4.2`、`4.5`〜`4.7`）。
//!
//! 制御文字、双方向制御文字、幅のない文字を、`‹U+202E›` の形に可視化し、拡張子を強調し、列を数えて省略する。
//! 変換は、表示用の文字列だけを作る。 元の名前は変更しない（検索と実行は、`index` の元の名前を使う）。
//! 各部分は、文字の装飾（`Decor`。 要件 14）を持つ。 この段階の変換は、既定の装飾を付ける。 規則の適用は `decor`。

use super::textstyle::Decor;
use std::ops::Range;

/// 表示の部分の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// 通常の文字。
    Plain,
    /// 拡張子（`.` を含む）。
    Ext,
    /// 可視化した記号。
    Mark,
}

/// 同じ種類の文字列の部分。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seg {
    /// 表示する文字列。
    pub text: String,
    /// 種類。
    pub style: Style,
    /// 飾りと色。 可視化した記号（`Style::Mark`）は、規則の対象にしないため、既定のままである。
    pub decor: Decor,
}

/// 表示用に変換した結果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    /// 部分の列。
    pub segs: Vec<Seg>,
}

impl Rendered {
    /// 部分をつないだ文字列。
    #[must_use]
    pub fn text(&self) -> String {
        self.segs.iter().map(|s| s.text.as_str()).collect()
    }

    /// 拡張子として強調する部分（なければ `None`）。
    #[must_use]
    pub fn ext(&self) -> Option<String> {
        let ext: String = self
            .segs
            .iter()
            .filter(|s| s.style == Style::Ext)
            .map(|s| s.text.as_str())
            .collect();
        (!ext.is_empty()).then_some(ext)
    }

    /// 列の幅。 結合文字と、ZWJ で連なる絵文字は、1 つの塊として数える。
    #[must_use]
    pub fn cols(&self) -> usize {
        width_of(&to_atoms(self))
    }
}

/// 省略する側。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TruncateFrom {
    /// 末尾を省略する（先頭を残す）。 名前の既定。
    End,
    /// 先頭を省略する（末尾を残す）。 パスの既定。
    Start,
    /// 中央を省略する。
    Middle,
}

/// 文字の列の幅。 半角は 1、全角は 2、結合文字と異体字選択子と ZWJ は 0。
#[must_use]
pub fn cell_width(c: char) -> usize {
    let u = c as u32;
    if is_joiner_or_mark(c) {
        return 0;
    }
    let wide = matches!(u,
        0x1100..=0x115F
        | 0x231A..=0x231B
        | 0x2329..=0x232A
        | 0x23E9..=0x23EC
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE10..=0xFE19
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F
        | 0x1F680..=0x1F6FF
        | 0x1F900..=0x1F9FF
        | 0x1FA70..=0x1FAFF
        | 0x20000..=0x3FFFD);
    if wide { 2 } else { 1 }
}

/// 結合文字、異体字選択子、ZWJ、ZWNJ。 直前の文字と切り離さない。
fn is_joiner_or_mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF
        | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x200C | 0x200D | 0xE0100..=0xE01EF)
}

/// 常に可視化する文字（ZWJ と ZWNJ を除く）。
fn is_always_marked(c: char) -> bool {
    matches!(c as u32,
        0x0000..=0x001F | 0x007F..=0x009F
        | 0x00AD | 0x034F | 0x061C
        | 0x115F | 0x1160 | 0x180E
        | 0x200B | 0x200E | 0x200F
        | 0x2028 | 0x2029 | 0x202A..=0x202E
        | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0x3164 | 0xFEFF | 0xFFA0
        | 0xFDD0..=0xFDEF | 0xFFF9..=0xFFFB
        | 0xE0000..=0xE007F)
        || (c as u32 & 0xFFFE) == 0xFFFE
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F300..=0x1FAFF | 0x2600..=0x27BF | 0x1F1E6..=0x1F1FF | 0x2B00..=0x2BFF)
}

/// ZWNJ を使う文字（アラビア文字とインド系の文字）。
fn is_zwnj_script(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x0900..=0x0DFF)
}

/// 可視化の記号。 コードポイントを 16 進数の大文字で、4 桁以上で示す。
fn mark_text(c: char) -> String {
    format!("‹U+{:04X}›", c as u32)
}

/// ZWJ は前後が絵文字のとき、ZWNJ は前後が ZWNJ を使う文字のとき、正当な用法として可視化しない。
fn joiner_is_legitimate(chars: &[char], index: usize) -> bool {
    // 絵文字の表示形式の指定（VS16。 `U+FE0F`）は、ZWJ の直前にあっても、基底の絵文字として見る（`❤️‍🔥`、`🏳️‍🌈`）。
    let mut before_at = index.checked_sub(1);
    if before_at.and_then(|j| chars.get(j)) == Some(&'\u{FE0F}') {
        before_at = before_at.and_then(|j| j.checked_sub(1));
    }
    let before = before_at.and_then(|j| chars.get(j)).copied();
    let after = chars.get(index + 1).copied();
    match (chars.get(index).copied(), before, after) {
        (Some('\u{200D}'), Some(b), Some(a)) => is_emoji(b) && is_emoji(a),
        (Some('\u{200C}'), Some(b), Some(a)) => is_zwnj_script(b) && is_zwnj_script(a),
        _ => false,
    }
}

/// 拡張子の開始位置（最後の `.`）。 先頭の `.` だけの名前と、末尾の `.` は、拡張子なし。
fn extension_start(chars: &[char]) -> Option<usize> {
    let dot = chars.iter().rposition(|&c| c == '.')?;
    (dot > 0 && dot + 1 < chars.len()).then_some(dot)
}

fn render_chars(name: &str, with_ext: bool, decor_of: &dyn Fn(usize) -> Decor) -> Rendered {
    let chars: Vec<char> = name.chars().collect();
    let ext_start = if with_ext {
        extension_start(&chars)
    } else {
        None
    };
    let mut segs: Vec<Seg> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let marked = if c == '\u{200C}' || c == '\u{200D}' {
            !joiner_is_legitimate(&chars, i)
        } else {
            is_always_marked(c)
        };
        if marked {
            segs.push(Seg {
                text: mark_text(c),
                style: Style::Mark,
                decor: Decor::default(),
            });
            continue;
        }
        let style = if ext_start.is_some_and(|s| i >= s) {
            Style::Ext
        } else {
            Style::Plain
        };
        let decor = decor_of(i);
        match segs.last_mut() {
            Some(last) if last.style == style && last.decor == decor => last.text.push(c),
            _ => segs.push(Seg {
                text: c.to_string(),
                style,
                decor,
            }),
        }
    }
    Rendered { segs }
}

/// 名前を表示用に変換する。 制御文字などを可視化し、拡張子に `Style::Ext` を付ける。
#[must_use]
pub fn render_name(name: &str) -> Rendered {
    render_chars(name, true, &|_| Decor::default())
}

/// パスを表示用に変換する。 可視化だけを行う（拡張子の強調はしない）。
#[must_use]
pub fn render_dir(path: &str) -> Rendered {
    render_chars(path, false, &|_| Decor::default())
}

/// 文字ごとの装飾（`decor_of(元の文字の位置)`）を付けて変換する。 `with_ext` が真なら、拡張子に `Style::Ext` を付ける。
/// 可視化した記号は、装飾を持たない（要件 14.8）。 位置は、`name` の文字（`char`）の位置である。
#[must_use]
pub fn render_decorated(name: &str, with_ext: bool, decor_of: &dyn Fn(usize) -> Decor) -> Rendered {
    render_chars(name, with_ext, decor_of)
}

/// `chars` の `k` 番目の文字が、直前の文字と切り離せない（結合文字、ZWJ の前後）か。
fn joins_previous(chars: &[char], k: usize) -> bool {
    k > 0
        && match (chars.get(k - 1), chars.get(k)) {
            (Some(&prev), Some(&cur)) => is_joiner_or_mark(cur) || prev == '\u{200D}',
            _ => false,
        }
}

/// 範囲（`chars` の文字の位置）を、結合文字と ZWJ で連なる文字の塊の境界まで、前後に広げる。 範囲の末尾は、`chars` の長さに収める。
#[must_use]
pub fn widen_to_clusters(chars: &[char], range: Range<usize>) -> Range<usize> {
    let mut start = range.start.min(chars.len());
    let mut end = range.end.min(chars.len());
    // `joins_previous` は、先頭（0）と末尾の外で偽を返すため、範囲の端の検査は要らない。
    while joins_previous(chars, start) {
        start -= 1;
    }
    while joins_previous(chars, end) {
        end += 1;
    }
    start..end.max(start)
}

/// 拡張子の開始位置（文字の位置）。 `render_name` が強調する範囲の始まり。 先頭の `.` だけの名前と、末尾の `.` は、なし。
#[must_use]
pub fn extension_start_index(name: &str) -> Option<usize> {
    let chars: Vec<char> = name.chars().collect();
    extension_start(&chars)
}

/// UTF-16 の列を、表示用の文字列にする。 孤立したサロゲートは U+FFFD にする（表示専用。 元の名前は別に保持する）。
#[must_use]
pub fn name_from_utf16_display(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
}

/// 切り離せない文字の塊。 基底の文字と、結合文字、ZWJ でつながる文字。 可視化した記号は 1 つの塊。
#[derive(Clone, Debug)]
struct Atom {
    text: String,
    style: Style,
    decor: Decor,
    width: usize,
}

fn to_atoms(r: &Rendered) -> Vec<Atom> {
    let mut atoms: Vec<Atom> = Vec::new();
    for seg in &r.segs {
        if seg.style == Style::Mark {
            atoms.push(Atom {
                text: seg.text.clone(),
                style: Style::Mark,
                decor: seg.decor,
                width: seg.text.chars().count(),
            });
            continue;
        }
        for (k, c) in seg.text.chars().enumerate() {
            let joins = k > 0
                && atoms.last().is_some_and(|a| {
                    a.style == seg.style
                        && a.decor == seg.decor
                        && (is_joiner_or_mark(c) || a.text.ends_with('\u{200D}'))
                });
            if joins {
                if let Some(a) = atoms.last_mut() {
                    a.text.push(c);
                }
            } else {
                atoms.push(Atom {
                    text: c.to_string(),
                    style: seg.style,
                    decor: seg.decor,
                    width: cell_width(c),
                });
            }
        }
    }
    atoms
}

fn atoms_to_rendered(atoms: Vec<Atom>) -> Rendered {
    let mut segs: Vec<Seg> = Vec::new();
    for a in atoms {
        // 空の文字列（`ellipsis = ""` の省略記号など）は、区間にしない（空の区間が、値があることを示してしまう）。
        if a.text.is_empty() {
            continue;
        }
        match segs.last_mut() {
            Some(last)
                if last.style == a.style && last.decor == a.decor && a.style != Style::Mark =>
            {
                last.text.push_str(&a.text)
            }
            _ => segs.push(Seg {
                text: a.text,
                style: a.style,
                decor: a.decor,
            }),
        }
    }
    Rendered { segs }
}

/// 先頭から、幅が `budget` 以内に収まる塊の数。
fn head_len(atoms: &[Atom], budget: usize) -> usize {
    let mut used = 0usize;
    for (i, a) in atoms.iter().enumerate() {
        if used + a.width > budget {
            return i;
        }
        used += a.width;
    }
    atoms.len()
}

/// 末尾から、幅が `budget` 以内に収まる塊の数。
fn tail_len(atoms: &[Atom], budget: usize) -> usize {
    let mut used = 0usize;
    for (i, a) in atoms.iter().rev().enumerate() {
        if used + a.width > budget {
            return i;
        }
        used += a.width;
    }
    atoms.len()
}

fn width_of(atoms: &[Atom]) -> usize {
    atoms.iter().map(|a| a.width).sum()
}

fn ellipsis_atom(ellipsis: &str) -> Atom {
    Atom {
        text: ellipsis.to_string(),
        style: Style::Plain,
        decor: Decor::default(),
        width: ellipsis.chars().map(cell_width).sum(),
    }
}

/// 省略の記号に、隣の文字の装飾を付ける（要件 14.8）。
///
/// `before`（残した先頭側の最後の文字）、なければ `after`（残した後ろ側の最初の文字）、
/// それもなければ `fallback`（省略前の最初の文字）の装飾を使う。
fn ellipsis_with_neighbor_decor(
    mut ell: Atom,
    before: Option<&Atom>,
    after: Option<&Atom>,
    fallback: Decor,
) -> Atom {
    ell.decor = before.or(after).map_or(fallback, |a| a.decor);
    ell
}

/// `truncate`（`keep_ext` が真、`from` が `End`）が、拡張子を残し始める、最小の列の幅 `max_cols`。 拡張子（`Style::Ext`）が
/// なければ `None`。 これより小さい幅では、先頭から削るだけで、拡張子を残さない。 この境を、画素の幅は、またぐと、
/// 増減が逆になる（「W…」より、「….iii」のほうが狭いことがある）。
#[must_use]
pub fn min_ext_keep_cols(r: &Rendered, ellipsis: &str) -> Option<usize> {
    let atoms = to_atoms(r);
    let first = atoms.iter().position(|a| a.style == Style::Ext)?;
    let end = atoms
        .iter()
        .rposition(|a| a.style == Style::Ext)
        .map_or(first, |i| i + 1);
    let ext_w = width_of(atoms.get(first..end).unwrap_or(&[]));
    Some(ext_w + ellipsis_atom(ellipsis).width)
}

/// 列の幅 `max_cols` に収まるように省略する。 結合文字と、ZWJ で連なる絵文字は、途中で切らない。
///
/// `keep_ext` が真で、`from` が `End` のとき、拡張子を省略せず、拡張子の前の部分から削る。
/// 拡張子の後ろの記号は、幅に余裕があるときだけ残す。 拡張子と省略の記号が幅に収まらないときは、拡張子も削る。
#[must_use]
pub fn truncate(
    r: &Rendered,
    max_cols: usize,
    from: TruncateFrom,
    ellipsis: &str,
    keep_ext: bool,
) -> Rendered {
    let atoms = to_atoms(r);
    if width_of(&atoms) <= max_cols {
        return r.clone();
    }
    let ell = ellipsis_atom(ellipsis);
    if max_cols == 0 {
        return Rendered::default();
    }
    if ell.width > max_cols {
        return Rendered::default();
    }
    let budget = max_cols - ell.width;
    let fallback = atoms.first().map_or_else(Decor::default, |a| a.decor);
    let out: Vec<Atom> = match from {
        TruncateFrom::Start => {
            let n = tail_len(&atoms, budget);
            let kept = atoms.get(atoms.len() - n..).unwrap_or(&[]);
            let mut v = vec![ellipsis_with_neighbor_decor(
                ell,
                None,
                kept.first(),
                fallback,
            )];
            v.extend(kept.iter().cloned());
            v
        }
        TruncateFrom::Middle => {
            let head_budget = budget.div_ceil(2);
            let h = head_len(&atoms, head_budget);
            let rest = atoms.get(h..).unwrap_or(&[]);
            let t = tail_len(rest, budget - width_of(atoms.get(..h).unwrap_or(&[])));
            let head = atoms.get(..h).unwrap_or(&[]);
            let tail = rest.get(rest.len() - t..).unwrap_or(&[]);
            let mut v: Vec<Atom> = head.to_vec();
            v.push(ellipsis_with_neighbor_decor(
                ell,
                head.last(),
                tail.first(),
                fallback,
            ));
            v.extend(tail.iter().cloned());
            v
        }
        TruncateFrom::End => truncate_end(&atoms, budget, ell, keep_ext, fallback),
    };
    atoms_to_rendered(out)
}

fn truncate_end(
    atoms: &[Atom],
    budget: usize,
    ell: Atom,
    keep_ext: bool,
    fallback: Decor,
) -> Vec<Atom> {
    let ext_idx = if keep_ext {
        atoms.iter().position(|a| a.style == Style::Ext)
    } else {
        None
    };
    if let Some(ext_idx) = ext_idx {
        let last_ext = atoms
            .iter()
            .rposition(|a| a.style == Style::Ext)
            .map_or(ext_idx, |i| i + 1);
        let ext_w = width_of(atoms.get(ext_idx..last_ext).unwrap_or(&[]));
        let after_w = width_of(atoms.get(last_ext..).unwrap_or(&[]));
        if ext_w <= budget {
            let tail_end = if ext_w + after_w <= budget {
                atoms.len()
            } else {
                last_ext
            };
            let tail = atoms.get(ext_idx..tail_end).unwrap_or(&[]);
            let head_all = atoms.get(..ext_idx).unwrap_or(&[]);
            let h = head_len(head_all, budget - width_of(tail));
            let head = head_all.get(..h).unwrap_or(&[]);
            let mut v: Vec<Atom> = head.to_vec();
            v.push(ellipsis_with_neighbor_decor(
                ell,
                head.last(),
                tail.first(),
                fallback,
            ));
            v.extend(tail.iter().cloned());
            return v;
        }
    }
    let h = head_len(atoms, budget);
    let head = atoms.get(..h).unwrap_or(&[]);
    let mut v: Vec<Atom> = head.to_vec();
    v.push(ellipsis_with_neighbor_decor(
        ell,
        head.last(),
        None,
        fallback,
    ));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::textstyle::Attrs;

    fn seg(text: &str, style: Style) -> Seg {
        Seg {
            text: text.to_string(),
            style,
            decor: Decor::default(),
        }
    }

    /// `min_ext_keep_cols`: 拡張子の幅と省略の記号の幅の和。 拡張子の前後の記号は、含めない。 拡張子がなければ `None`。
    /// 全体レビュー UIR-10: 表示形式の指定（`U+FE0F`）つきの絵文字の ZWJ 連結は、正当な用法として可視化しない。
    #[test]
    fn ui_4_2_a_zwj_after_a_variation_selector_is_legitimate_between_emoji() {
        let visible = |s: &str| render_dir(s).text();
        for s in ["❤\u{FE0F}\u{200D}🔥", "🏳\u{FE0F}\u{200D}🌈", "👨\u{200D}👩"] {
            assert!(!visible(s).contains('‹'), "{s:?}: {}", visible(s));
        }
        // 絵文字でない文字の後の VS16 付きの ZWJ は、可視化する。 VS16 が 2 つ続く場合も、1 つだけを読み飛ばす。
        for s in [
            "a\u{FE0F}\u{200D}🔥",
            "❤\u{FE0F}\u{FE0F}\u{200D}🔥",
            "\u{FE0F}\u{200D}🔥",
            "❤\u{FE0F}\u{200D}a",
        ] {
            assert!(visible(s).contains("‹U+200D›"), "{s:?}: {}", visible(s));
        }
    }

    #[test]
    fn ui_8_7_the_extension_keeping_threshold_is_the_extension_plus_the_ellipsis_width() {
        let r = Rendered {
            segs: vec![seg("name", Style::Plain), seg(".tar.gz", Style::Ext)],
        };
        // 拡張子 `.tar.gz`（7 桁）+ 省略の記号 `…`（1 桁）。 2 文字の記号は、2 桁。
        assert_eq!(min_ext_keep_cols(&r, "…"), Some(8));
        assert_eq!(min_ext_keep_cols(&r, ".."), Some(9));
        let after = Rendered {
            segs: vec![
                seg("n", Style::Plain),
                seg(".iii", Style::Ext),
                seg("!!", Style::Plain),
            ],
        };
        assert_eq!(
            min_ext_keep_cols(&after, "…"),
            Some(5),
            "後ろの記号は、含めない"
        );
        let plain = Rendered {
            segs: vec![seg("name", Style::Plain)],
        };
        assert_eq!(min_ext_keep_cols(&plain, "…"), None);
    }

    enum Check {
        Contains(&'static str),
        NoChar(char),
        Ext(Option<&'static str>),
        NoMarkOf(char),
        NoRawInvisible,
    }

    fn cases() -> Vec<(&'static str, &'static str, String, Vec<Check>)> {
        use Check::{Contains, Ext, NoChar, NoMarkOf, NoRawInvisible};
        let mut v: Vec<(&'static str, &'static str, String, Vec<Check>)> = Vec::new();
        let mut add = |id, kind, input: &str, checks| v.push((id, kind, input.to_string(), checks));
        add(
            "D01",
            "攻撃",
            "invoice\u{202E}txt.exe",
            vec![
                Contains("‹U+202E›"),
                NoChar('\u{202E}'),
                Ext(Some(".exe")),
                NoRawInvisible,
            ],
        );
        add(
            "D02",
            "攻撃",
            "doc\u{2066}fdp.exe\u{2069}",
            vec![Contains("‹U+2066›"), Contains("‹U+2069›"), NoRawInvisible],
        );
        add(
            "D03",
            "攻撃",
            "pay\u{200B}pal.exe",
            vec![Contains("‹U+200B›"), NoRawInvisible],
        );
        add(
            "D04",
            "攻撃",
            "a\u{2060}b.txt",
            vec![Contains("‹U+2060›"), NoRawInvisible],
        );
        add(
            "D05",
            "攻撃",
            "\u{FEFF}name.txt",
            vec![Contains("‹U+FEFF›"), NoRawInvisible],
        );
        add(
            "D06",
            "攻撃",
            "ctl\u{0007}name\u{001B}.txt",
            vec![Contains("‹U+0007›"), Contains("‹U+001B›"), NoRawInvisible],
        );
        add(
            "D07",
            "攻撃",
            "c1\u{0085}.txt",
            vec![Contains("‹U+0085›"), NoRawInvisible],
        );
        add(
            "D08",
            "攻撃",
            "del\u{007F}.txt",
            vec![Contains("‹U+007F›"), NoRawInvisible],
        );
        add(
            "D09",
            "攻撃",
            "tag\u{E0041}x.txt",
            vec![Contains("‹U+E0041›"), NoRawInvisible],
        );
        add("D10", "攻撃", "invoice.pdf.exe", vec![Ext(Some(".exe"))]);
        add(
            "D11",
            "攻撃",
            "ls\u{2028}x.exe",
            vec![Contains("‹U+2028›"), Ext(Some(".exe"))],
        );
        add(
            "D12",
            "攻撃",
            "hangul\u{3164}fill.exe",
            vec![Contains("‹U+3164›"), NoRawInvisible],
        );
        add(
            "D13",
            "攻撃",
            "\u{202D}gnp.exe",
            vec![Contains("‹U+202D›"), Ext(Some(".exe"))],
        );
        add(
            "D14",
            "攻撃",
            "x\u{202E}\u{2066}y.exe",
            vec![Contains("‹U+202E›"), Contains("‹U+2066›"), NoRawInvisible],
        );
        add(
            "D15",
            "攻撃",
            "pay\u{200D}pal.exe",
            vec![Contains("‹U+200D›"), Ext(Some(".exe"))],
        );
        add(
            "D16",
            "攻撃",
            "a\u{200C}b.exe",
            vec![Contains("‹U+200C›"), Ext(Some(".exe"))],
        );
        add(
            "L01",
            "正当",
            "報告書_2026.docx",
            vec![Contains("報告書"), Ext(Some(".docx"))],
        );
        add(
            "L02",
            "正当",
            "שלום.txt",
            vec![Contains("שלום"), Ext(Some(".txt"))],
        );
        add(
            "L03",
            "正当",
            "مرحبا\u{200F}.txt",
            vec![Contains("مرحبا"), Contains("‹U+200F›")],
        );
        add(
            "L04",
            "正当",
            "می\u{200C}خواهم.txt",
            vec![Contains("می\u{200C}خواهم"), NoMarkOf('\u{200C}')],
        );
        add(
            "L05",
            "正当",
            "👨\u{200D}👩\u{200D}👧.png",
            vec![Contains("👨\u{200D}👩")],
        );
        add(
            "L06",
            "正当",
            "e\u{0301}clair.txt",
            vec![Contains("e\u{0301}clair")],
        );
        add(
            "L07",
            "正当",
            "ＡＢＣ１２３.txt",
            vec![Contains("ＡＢＣ１２３")],
        );
        add("L08", "正当", "README", vec![Ext(None)]);
        add("L09", "正当", ".gitignore", vec![Ext(None)]);
        add("L10", "正当", "archive.tar.gz", vec![Ext(Some(".gz"))]);
        add("L11", "正当", "name.", vec![Ext(None)]);
        add(
            "L12",
            "正当",
            "𠮷野家.lnk",
            vec![Contains("𠮷野家"), Ext(Some(".lnk"))],
        );
        add(
            "L13",
            "正当",
            "ひらがな カタカナ.txt",
            vec![Contains("ひらがな カタカナ")],
        );
        add("L14", "正当", "a.b.c.d", vec![Ext(Some(".d"))]);
        add(
            "L15",
            "正当",
            "é.txt",
            vec![Contains("é"), Ext(Some(".txt"))],
        );
        v
    }

    #[test]
    fn ui_4_1_and_4_2_poc04_31_cases_pass() {
        let all = cases();
        assert_eq!(all.len(), 31);
        for (id, kind, input, checks) in all {
            let r = render_name(&input);
            let text = r.text();
            for c in checks {
                match c {
                    Check::Contains(s) => {
                        assert!(text.contains(s), "{id} {kind}: {s} not in {text}")
                    }
                    Check::NoChar(ch) => assert!(!text.contains(ch), "{id}: {ch:?} remains"),
                    Check::Ext(e) => assert_eq!(r.ext().as_deref(), e, "{id}: {text}"),
                    Check::NoMarkOf(ch) => {
                        assert!(!text.contains(&format!("‹U+{:04X}›", ch as u32)), "{id}")
                    }
                    Check::NoRawInvisible => {
                        assert!(!text.chars().any(is_always_marked), "{id}: {text}")
                    }
                }
            }
        }
    }

    #[test]
    fn ui_4_2_every_target_character_is_marked_and_none_remains() {
        let mut targets: Vec<u32> = Vec::new();
        targets.extend(0x00..=0x1F);
        targets.extend(0x7F..=0x9F);
        targets.extend([
            0x2028, 0x2029, 0x061C, 0x200E, 0x200F, 0x00AD, 0x034F, 0x115F, 0x1160, 0x180E, 0x200B,
            0x3164, 0xFEFF, 0xFFA0,
        ]);
        targets.extend(0x202A..=0x202E);
        targets.extend(0x2060..=0x2064);
        targets.extend(0x2066..=0x206F);
        targets.extend(0xE0000..=0xE007F);
        targets.extend(0xFDD0..=0xFDEF);
        targets.extend([
            0xFFF9, 0xFFFA, 0xFFFB, 0xFFFE, 0xFFFF, 0x1FFFE, 0x1FFFF, 0x10FFFE, 0x10FFFF,
        ]);
        for u in targets {
            let Some(c) = char::from_u32(u) else { continue };
            let r = render_name(&format!("a{c}b.txt"));
            let text = r.text();
            assert!(!text.contains(c), "U+{u:04X} remains");
            assert!(text.contains(&format!("‹U+{u:04X}›")), "U+{u:04X}: {text}");
            assert!(r.segs.iter().any(|s| s.style == Style::Mark));
        }
        // 5 桁と 6 桁のコードポイントも、4 桁以上の 16 進数の大文字。
        assert!(render_name("\u{E0041}").text().contains("‹U+E0041›"));
        assert!(render_name("\u{10FFFF}").text().contains("‹U+10FFFF›"));
    }

    #[test]
    fn ui_4_2_zwj_and_zwnj_are_kept_only_in_legitimate_positions() {
        assert!(!render_name("👨\u{200D}👩.png").text().contains("‹U+200D›"));
        assert!(render_name("a\u{200D}b").text().contains("‹U+200D›"));
        assert!(render_name("👨\u{200D}b").text().contains("‹U+200D›"));
        assert!(render_name("\u{200D}👨").text().contains("‹U+200D›"));
        assert!(render_name("👨\u{200D}").text().contains("‹U+200D›"));
        assert!(!render_name("می\u{200C}خ").text().contains("‹U+200C›"));
        assert!(render_name("a\u{200C}b").text().contains("‹U+200C›"));
        assert!(render_name("می\u{200C}b").text().contains("‹U+200C›"));
        assert!(render_name("a\u{200C}خ").text().contains("‹U+200C›"));
    }

    #[test]
    fn ui_4_1_extension_rules() {
        let ext = |s: &str| render_name(s).ext();
        assert_eq!(ext(".gitignore"), None);
        assert_eq!(ext("a.tar.gz").as_deref(), Some(".gz"));
        assert_eq!(ext("a."), None);
        assert_eq!(ext("."), None);
        assert_eq!(ext(".."), None);
        assert_eq!(ext("a.b."), None);
        assert_eq!(ext("a.exe").as_deref(), Some(".exe"));
        // 拡張子の中の記号は Mark で、記号の後ろも拡張子に含める。
        let r = render_name("a.ex\u{202E}e");
        assert_eq!(r.ext().as_deref(), Some(".exe"));
        assert_eq!(r.text(), "a.ex‹U+202E›e");
        // 末尾の記号は、記号のまま。
        let r = render_name("a.exe\u{202E}");
        assert_eq!(r.ext().as_deref(), Some(".exe"));
        assert!(r.text().ends_with("‹U+202E›"));
        // パスは、拡張子を強調しない。
        assert_eq!(render_dir("C:\\a.b\\c.d").ext(), None);
        assert!(render_dir("C:\\a\u{202E}b").text().contains("‹U+202E›"));
    }

    #[test]
    fn ui_4_6_lone_surrogates_become_replacement_characters_for_display_only() {
        let units: Vec<u16> = vec![0x61, 0xD800, 0x62, 0xDC00, 0xD83D, 0xDC4D];
        assert_eq!(name_from_utf16_display(&units), "a\u{FFFD}b\u{FFFD}👍");
        assert_eq!(name_from_utf16_display(&[]), "");
        // 置換した文字は、表示の対象文字ではない（そのまま描画する）。
        assert_eq!(render_name("a\u{FFFD}.txt").text(), "a\u{FFFD}.txt");
    }

    #[test]
    fn ui_4_7_rendering_does_not_modify_the_input_and_is_deterministic() {
        let input = String::from("invoice\u{202E}txt.exe");
        let before = input.clone();
        let a = render_name(&input);
        let b = render_name(&input);
        assert_eq!(a, b);
        assert_eq!(input, before);
    }

    #[test]
    fn ui_4_5_cell_width_counts_half_and_full_width() {
        assert_eq!(cell_width('a'), 1);
        assert_eq!(cell_width('ｱ'), 1, "半角カナ");
        assert_eq!(cell_width('あ'), 2);
        assert_eq!(cell_width('漢'), 2);
        assert_eq!(cell_width('Ａ'), 2, "全角英字");
        assert_eq!(cell_width('𠮷'), 2);
        assert_eq!(cell_width('😀'), 2);
        assert_eq!(cell_width('\u{0301}'), 0);
        assert_eq!(cell_width('\u{200D}'), 0);
        assert_eq!(cell_width('…'), 1);
    }

    fn truncation_inputs() -> Vec<String> {
        let mut v: Vec<String> = cases().into_iter().map(|c| c.2).collect();
        v.push(format!("{}.exe", "長い名前".repeat(30)));
        v.push(format!("{}.exe", "e\u{0301}".repeat(60)));
        v.push(format!("{}.pdf", "👨\u{200D}👩\u{200D}👧".repeat(20)));
        v.push(format!("{}.ex\u{202E}e\u{202E}", "abc".repeat(30)));
        v
    }

    #[test]
    fn ui_4_5_truncation_keeps_the_extension_and_never_cuts_inside_a_cluster() {
        let widths = [8usize, 12, 16, 24, 40];
        let mut checked = 0;
        for input in truncation_inputs() {
            let full = render_name(&input);
            for w in widths {
                let t = truncate(&full, w, TruncateFrom::End, "…", true);
                checked += 1;
                assert!(
                    t.cols() <= w,
                    "幅 {w} を超えた: {} ({})",
                    t.text(),
                    t.cols()
                );
                if let Some(ext) = full.ext() {
                    let atoms = to_atoms(&full);
                    let first = atoms.iter().position(|a| a.style == Style::Ext).unwrap();
                    let last = atoms.iter().rposition(|a| a.style == Style::Ext).unwrap() + 1;
                    let ext_w = width_of(&atoms[first..last]);
                    if ext_w < w && full.cols() > w {
                        assert_eq!(
                            t.ext().as_deref(),
                            Some(ext.as_str()),
                            "{input:?} 幅 {w}: {}",
                            t.text()
                        );
                    }
                }
                let text = t.text();
                if let Some(pos) = text.find('…') {
                    let next = text[pos + '…'.len_utf8()..].chars().next();
                    assert!(
                        !next.is_some_and(is_joiner_or_mark),
                        "結合文字の途中で切れた: {text}"
                    );
                    let prev = text[..pos].chars().last();
                    assert!(prev != Some('\u{200D}'), "ZWJ の直後で切れた: {text}");
                }
                // 可視化した記号は、途中で切れない。
                assert!(
                    !text.contains('‹') || text.matches('‹').count() == text.matches('›').count(),
                    "{text}"
                );
            }
        }
        assert!(checked >= 175, "{checked}");
    }

    #[test]
    fn ui_4_5_short_names_are_not_changed_and_degenerate_widths_do_not_panic() {
        let r = render_name("abc.txt");
        assert_eq!(truncate(&r, 7, TruncateFrom::End, "…", true), r);
        assert_eq!(truncate(&r, 100, TruncateFrom::End, "…", true), r);
        assert_eq!(truncate(&r, 0, TruncateFrom::End, "…", true).text(), "");
        let long = render_name("abcdefghij.txt");
        for w in 0..16 {
            for from in [TruncateFrom::End, TruncateFrom::Start, TruncateFrom::Middle] {
                for keep in [true, false] {
                    let t = truncate(&long, w, from, "…", keep);
                    assert!(t.cols() <= w, "w {w} {from:?}: {}", t.text());
                }
            }
        }
        // 幅が拡張子に足りない場合は、拡張子も削る（幅を超えない）。
        let t = truncate(&long, 4, TruncateFrom::End, "…", true);
        assert!(t.cols() <= 4);
    }

    /// 幅をちょうど使い切る。 省略の記号だけが入る幅では、記号だけを表示する。
    #[test]
    fn ui_4_5_truncation_fills_the_width_exactly() {
        let r = render_dir("abcdefgh");
        for (from, cols, want) in [
            (TruncateFrom::End, 5, "abcd…"),
            (TruncateFrom::Start, 5, "…efgh"),
            (TruncateFrom::Middle, 5, "ab…gh"),
            (TruncateFrom::End, 1, "…"),
        ] {
            assert_eq!(
                truncate(&r, cols, from, "…", false).text(),
                want,
                "{from:?} {cols}"
            );
        }
    }

    /// 省略した結果は、隣り合う同じ種類の文字をまとめ、可視化した記号は 1 つずつの部分にする。
    #[test]
    fn ui_4_5_truncation_merges_plain_text_but_keeps_each_mark_separate() {
        let r = render_dir("ab\u{7}\u{7}cdefghijklmnop");
        let seg = |text: &str, style| Seg {
            text: text.to_string(),
            style,
            decor: Decor::default(),
        };
        assert_eq!(
            truncate(&r, 19, TruncateFrom::End, "…", false).segs,
            vec![
                seg("ab", Style::Plain),
                seg("‹U+0007›", Style::Mark),
                seg("‹U+0007›", Style::Mark),
                seg("…", Style::Plain),
            ]
        );
    }

    #[test]
    fn ui_4_5_trailing_marks_after_the_extension_are_kept_only_when_they_fit() {
        let r = render_name("abcdefghijklmnop.exe\u{202E}");
        let wide = truncate(&r, 20, TruncateFrom::End, "…", true);
        assert!(wide.text().ends_with(".exe‹U+202E›"), "{}", wide.text());
        let narrow = truncate(&r, 8, TruncateFrom::End, "…", true);
        assert!(
            narrow.text().ends_with(".exe") && !narrow.text().contains('‹'),
            "{}",
            narrow.text()
        );
    }

    #[test]
    fn ui_4_5_start_and_middle_truncation_keep_the_tail() {
        let p = render_dir("C:\\Users\\someone\\Documents\\Project\\src");
        let t = truncate(&p, 16, TruncateFrom::Start, "…", false);
        assert!(
            t.text().starts_with('…') && t.text().ends_with("Project\\src"),
            "{}",
            t.text()
        );
        assert!(t.cols() <= 16);
        let m = truncate(&p, 16, TruncateFrom::Middle, "…", false);
        assert!(
            m.text().starts_with("C:\\") && m.text().ends_with("src") && m.text().contains('…'),
            "{}",
            m.text()
        );
        assert!(m.cols() <= 16);
        let j = render_dir("あいうえおかきくけこさしすせそ");
        let t = truncate(&j, 11, TruncateFrom::Start, "…", false);
        assert!(t.cols() <= 11, "全角は 2 列: {}", t.text());
    }

    #[test]
    fn ui_4_5_fullwidth_names_are_counted_in_columns() {
        let r = render_name("あいうえおかきくけこ.txt");
        assert_eq!(r.cols(), 20 + 4);
        let t = truncate(&r, 12, TruncateFrom::End, "…", true);
        assert!(t.cols() <= 12 && t.text().ends_with(".txt"), "{}", t.text());
    }

    fn bold() -> Decor {
        Decor {
            attrs: Attrs::default().with(Attrs::BOLD, true),
            ..Decor::default()
        }
    }

    fn italic() -> Decor {
        Decor {
            attrs: Attrs::default().with(Attrs::ITALIC, true),
            ..Decor::default()
        }
    }

    fn dseg(text: &str, decor: Decor) -> Seg {
        Seg {
            text: text.to_string(),
            style: Style::Plain,
            decor,
        }
    }

    /// 省略した結果は、同じ装飾の文字をまとめ、装飾が異なる文字は、別の部分にする。
    #[test]
    fn ui_14_8_truncation_merges_only_chars_with_the_same_decor() {
        let r = Rendered {
            segs: vec![dseg("abc", bold()), dseg("defgh", Decor::default())],
        };
        let out = truncate(&r, 5, TruncateFrom::End, "…", false);
        assert_eq!(
            out.segs,
            vec![dseg("abc", bold()), dseg("d…", Decor::default())]
        );
    }

    /// 装飾が異なる境界では、結合文字を、前の文字に結合しない（装飾は、塊ごとに 1 つ）。
    #[test]
    fn ui_14_8_combining_mark_with_another_decor_is_a_separate_atom() {
        let same = Rendered {
            segs: vec![dseg("a", bold()), dseg("\u{301}", bold())],
        };
        let other = Rendered {
            segs: vec![dseg("a", bold()), dseg("\u{301}", italic())],
        };
        assert_eq!(
            to_atoms(&same).len(),
            2,
            "same-decor segs are still separate segs"
        );
        assert_eq!(to_atoms(&other).len(), 2);
        let joined = Rendered {
            segs: vec![dseg("a\u{301}", bold())],
        };
        assert_eq!(to_atoms(&joined).len(), 1);
    }

    /// 省略の記号は、残した先頭側の最後の文字の装飾を使う。
    #[test]
    fn ui_14_8_ellipsis_takes_the_decor_of_the_last_kept_head_char() {
        let r = Rendered {
            segs: vec![dseg("ab", bold()), dseg("cdefgh", italic())],
        };
        let out = truncate(&r, 4, TruncateFrom::End, "…", false);
        assert_eq!(out.segs, vec![dseg("ab", bold()), dseg("c…", italic())]);
    }

    /// 先頭側がないときは、後ろ側の最初の文字の装飾を使う（先頭を省略する場合）。
    #[test]
    fn ui_14_8_ellipsis_takes_the_decor_of_the_first_kept_tail_char_when_no_head() {
        let r = Rendered {
            segs: vec![dseg("abcd", bold()), dseg("efgh", italic())],
        };
        let out = truncate(&r, 4, TruncateFrom::Start, "…", false);
        assert_eq!(out.segs, vec![dseg("…fgh", italic())]);
    }

    /// 中央を省略するとき、記号は、先頭側の最後の文字の装飾を使う。
    #[test]
    fn ui_14_8_middle_ellipsis_takes_the_decor_of_the_head() {
        let r = Rendered {
            segs: vec![dseg("abcd", bold()), dseg("efgh", italic())],
        };
        let out = truncate(&r, 5, TruncateFrom::Middle, "…", false);
        assert_eq!(out.segs, vec![dseg("ab…", bold()), dseg("gh", italic())]);
    }

    /// 先頭側も後ろ側も残らないときは、省略前の最初の文字の装飾を使う。
    #[test]
    fn ui_14_8_ellipsis_alone_takes_the_decor_of_the_first_char() {
        let r = Rendered {
            segs: vec![dseg("abcd", bold()), dseg("efgh", italic())],
        };
        let out = truncate(&r, 1, TruncateFrom::End, "…", false);
        assert_eq!(out.segs, vec![dseg("…", bold())]);
    }

    /// 拡張子を残す省略でも、記号は、先頭側の最後の文字の装飾を使い、拡張子の装飾を保つ。
    #[test]
    fn ui_14_8_keep_ext_truncation_keeps_the_decor_of_head_and_ext() {
        let mut r = render_name("abcdefgh.txt");
        for seg in &mut r.segs {
            seg.decor = if seg.style == Style::Ext {
                italic()
            } else {
                bold()
            };
        }
        let out = truncate(&r, 9, TruncateFrom::End, "…", true);
        assert_eq!(out.text(), "abcd….txt");
        assert_eq!(
            out.segs
                .iter()
                .map(|s| (s.text.as_str(), s.decor))
                .collect::<Vec<_>>(),
            vec![("abcd…", bold()), (".txt", italic())]
        );
    }

    /// 装飾を付けても、文字列の連結と列の幅は、可視化後の名前と同じである（要件 14.17）。
    #[test]
    fn ui_14_17_property_decor_never_changes_text_or_width() {
        for (id, _, input, _) in cases() {
            let plain = render_name(&input);
            // 装飾は、塊（結合文字と ZWJ の連なり）の途中で切り替えない（`decor` が範囲を広げる。 13.4）。
            let decorated = Rendered {
                segs: to_atoms(&plain)
                    .into_iter()
                    .enumerate()
                    .map(|(i, a)| Seg {
                        text: a.text,
                        style: a.style,
                        decor: match (a.style, i % 2) {
                            (Style::Mark, _) => Decor::default(),
                            (_, 0) => bold(),
                            _ => italic(),
                        },
                    })
                    .collect(),
            };
            let round_trip = atoms_to_rendered(to_atoms(&decorated));
            assert_eq!(round_trip.text(), plain.text(), "{id}");
            assert_eq!(round_trip.cols(), plain.cols(), "{id}");
            let cut = truncate(&decorated, plain.cols() + 4, TruncateFrom::End, "…", true);
            assert_eq!(cut.text(), plain.text(), "{id}: fits, so no truncation");
        }
    }

    /// 範囲の拡張: 結合文字と ZWJ の連なりの途中で、範囲が切れない。
    #[test]
    fn ui_14_2_widen_to_clusters_never_cuts_a_combining_or_zwj_sequence() {
        let chars: Vec<char> = "ae\u{301}b👨\u{200D}👩c".chars().collect();
        // "a" "e" "\u{301}" "b" "👨" ZWJ "👩" "c"（位置 0〜7）
        assert_eq!(
            widen_to_clusters(&chars, 1..2),
            1..3,
            "base char takes its mark"
        );
        assert_eq!(
            widen_to_clusters(&chars, 2..3),
            1..3,
            "mark alone takes its base"
        );
        assert_eq!(widen_to_clusters(&chars, 0..1), 0..1, "no mark follows");
        assert_eq!(
            widen_to_clusters(&chars, 4..5),
            4..7,
            "emoji takes ZWJ and the next emoji"
        );
        assert_eq!(
            widen_to_clusters(&chars, 6..7),
            4..7,
            "after ZWJ takes the whole sequence"
        );
        assert_eq!(widen_to_clusters(&chars, 3..4), 3..4, "plain char alone");
        assert_eq!(widen_to_clusters(&chars, 0..8), 0..8);
        assert_eq!(
            widen_to_clusters(&chars, 7..99),
            7..8,
            "end is clamped to the length"
        );
        assert_eq!(
            widen_to_clusters(&chars, 5..5),
            4..7,
            "empty range inside a cluster"
        );
        assert_eq!(widen_to_clusters(&[], 0..0), 0..0);
        // 先頭の位置の範囲（直前の文字がない）。 先頭は広がらない。
        assert_eq!(widen_to_clusters(&chars, 0..0), 0..0);
        assert_eq!(widen_to_clusters(&['a'], 1..1), 1..1, "end of text");
    }
}
