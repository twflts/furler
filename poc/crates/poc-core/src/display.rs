//! ファイル名の安全な表示（制御文字の可視化、拡張子の強調、省略）。

/// ZWJ（U+200D）と ZWNJ（U+200C）の扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZwjPolicy {
    /// 常に可視化する。
    AlwaysShow,
    /// 可視化しない。
    NeverShow,
    /// 絵文字どうし、または ZWNJ を使う文字の間では可視化しない。
    EmojiAware,
}

/// 可視化の記号の形式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkStyle {
    /// `‹U+202E›`
    Code,
    /// `‹RLO›`（名前がある文字のみ。ない文字は Code）
    Name,
}

/// 表示の設定。
#[derive(Debug, Clone, Copy)]
pub struct DisplayOptions {
    pub zwj: ZwjPolicy,
    pub style: MarkStyle,
}

impl Default for DisplayOptions {
    fn default() -> Self {
        Self { zwj: ZwjPolicy::EmojiAware, style: MarkStyle::Code }
    }
}

/// 表示の部分の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegKind {
    Plain,
    /// 可視化した制御文字などの記号。
    Mark,
    /// 拡張子（`.` を含む）。
    Ext,
    /// 省略の記号。
    Ellipsis,
}

/// 表示の部分。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seg {
    pub text: String,
    pub kind: SegKind,
}

/// 表示用に変換した結果。
#[derive(Debug, Clone)]
pub struct Rendered {
    pub segments: Vec<Seg>,
}

impl Rendered {
    /// 部分をつないだ文字列。
    pub fn text(&self) -> String {
        self.segments.iter().map(|s| s.text.as_str()).collect()
    }

    /// 拡張子として強調される部分。
    pub fn ext(&self) -> Option<String> {
        let ext: String = self
            .segments
            .iter()
            .filter(|s| s.kind == SegKind::Ext)
            .map(|s| s.text.as_str())
            .collect();
        (!ext.is_empty()).then_some(ext)
    }
}

/// 文字の名前（Name 形式で使う）。
fn mark_name(ch: char) -> Option<&'static str> {
    Some(match ch as u32 {
        0x061C => "ALM",
        0x200B => "ZWSP",
        0x200C => "ZWNJ",
        0x200D => "ZWJ",
        0x200E => "LRM",
        0x200F => "RLM",
        0x202A => "LRE",
        0x202B => "RLE",
        0x202C => "PDF",
        0x202D => "LRO",
        0x202E => "RLO",
        0x2060 => "WJ",
        0x2066 => "LRI",
        0x2067 => "RLI",
        0x2068 => "FSI",
        0x2069 => "PDI",
        0xFEFF => "BOM",
        0x00AD => "SHY",
        _ => return None,
    })
}

/// 可視化の対象かを判定する（ZWJ と ZWNJ は呼び出し側で扱う）。
fn is_always_marked(ch: char) -> bool {
    matches!(ch as u32,
        0x0000..=0x001F | 0x007F..=0x009F
        | 0x00AD | 0x034F | 0x061C
        | 0x115F | 0x1160 | 0x180E
        | 0x200B | 0x200E | 0x200F
        | 0x2028 | 0x2029 | 0x202A..=0x202E
        | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0x3164 | 0xFEFF | 0xFFA0
        | 0xFDD0..=0xFDEF | 0xFFF9..=0xFFFB
        | 0xE0000..=0xE007F)
        || (ch as u32 & 0xFFFE) == 0xFFFE
}

/// 絵文字とみなす範囲。
fn is_emoji(ch: char) -> bool {
    matches!(ch as u32, 0x1F300..=0x1FAFF | 0x2600..=0x27BF | 0x1F1E6..=0x1F1FF | 0x2B00..=0x2BFF)
}

/// ZWNJ を使う文字（アラビア文字とインド系の文字）とみなす範囲。
fn is_zwnj_script(ch: char) -> bool {
    matches!(ch as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x0900..=0x0DFF)
}

/// 結合文字など、直前の文字と切り離せない文字か。
fn is_joiner_or_mark(ch: char) -> bool {
    matches!(ch as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF
        | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x200C | 0x200D | 0xE0100..=0xE01EF)
}

fn mark_text(ch: char, style: MarkStyle) -> String {
    match (style, mark_name(ch)) {
        (MarkStyle::Name, Some(name)) => format!("‹{name}›"),
        _ => format!("‹U+{:04X}›", ch as u32),
    }
}

/// 名前を表示用に変換する。制御文字を可視化し、拡張子を印付けする。
///
/// Args:
///     name: ファイル名（UTF-8）。
///     options: ZWJ の扱いと記号の形式。
///
/// Returns:
///     部分に分けた表示。元の名前は変更しない。
pub fn render(name: &str, options: &DisplayOptions) -> Rendered {
    let chars: Vec<char> = name.chars().collect();
    let ext_start = extension_start(&chars);
    let mut segments: Vec<Seg> = Vec::new();
    let mut push = |text: String, kind: SegKind| {
        match segments.last_mut() {
            Some(last) if last.kind == kind && kind != SegKind::Mark => last.text.push_str(&text),
            _ => segments.push(Seg { text, kind }),
        }
    };
    for (i, &ch) in chars.iter().enumerate() {
        let in_ext = ext_start.is_some_and(|s| i >= s);
        let marked = if ch == '\u{200C}' || ch == '\u{200D}' {
            match options.zwj {
                ZwjPolicy::AlwaysShow => true,
                ZwjPolicy::NeverShow => false,
                ZwjPolicy::EmojiAware => !zwj_is_legitimate(&chars, i),
            }
        } else {
            is_always_marked(ch)
        };
        if marked {
            push(mark_text(ch, options.style), SegKind::Mark);
        } else {
            push(ch.to_string(), if in_ext { SegKind::Ext } else { SegKind::Plain });
        }
    }
    Rendered { segments }
}

/// ZWJ または ZWNJ が、正当な用法の位置にあるかを判定する。
fn zwj_is_legitimate(chars: &[char], index: usize) -> bool {
    let before = index.checked_sub(1).map(|j| chars[j]);
    let after = chars.get(index + 1).copied();
    match (chars[index], before, after) {
        ('\u{200D}', Some(b), Some(a)) => is_emoji(b) && is_emoji(a),
        ('\u{200C}', Some(b), Some(a)) => is_zwnj_script(b) && is_zwnj_script(a),
        _ => false,
    }
}

/// 拡張子の開始位置（`.` の位置）を返す。先頭の `.` と末尾の `.` は拡張子としない。
fn extension_start(chars: &[char]) -> Option<usize> {
    let dot = chars.iter().rposition(|&c| c == '.')?;
    (dot > 0 && dot + 1 < chars.len()).then_some(dot)
}

/// 切り離せない文字の塊（基底の文字と、結合文字や ZWJ でつながる文字）。
struct Atom {
    text: String,
    kind: SegKind,
    width: usize,
}

/// 表示を、省略の単位である塊に分ける。可視化した記号は 1 つの塊にする。
fn to_atoms(rendered: &Rendered) -> Vec<Atom> {
    let mut atoms: Vec<Atom> = Vec::new();
    for seg in &rendered.segments {
        if seg.kind == SegKind::Mark {
            atoms.push(Atom { text: seg.text.clone(), kind: seg.kind, width: seg.text.chars().count() });
            continue;
        }
        let mut seg_started = false;
        for ch in seg.text.chars() {
            let joins_previous = seg_started
                && atoms.last().is_some_and(|a| {
                    a.kind == seg.kind && (is_joiner_or_mark(ch) || a.text.ends_with('\u{200D}'))
                });
            if joins_previous {
                atoms.last_mut().unwrap().text.push(ch);
            } else {
                atoms.push(Atom { text: ch.to_string(), kind: seg.kind, width: 1 });
            }
            seg_started = true;
        }
    }
    atoms
}

/// 塊を、同じ種類ごとに部分へまとめる。
fn atoms_to_segments(atoms: Vec<Atom>) -> Vec<Seg> {
    let mut segs: Vec<Seg> = Vec::new();
    for atom in atoms {
        match segs.last_mut() {
            Some(last) if last.kind == atom.kind && atom.kind != SegKind::Mark => {
                last.text.push_str(&atom.text)
            }
            _ => segs.push(Seg { text: atom.text, kind: atom.kind }),
        }
    }
    segs
}

/// 長い名前を、拡張子を残して中央を省略する。
///
/// Args:
///     rendered: `render` の結果。
///     max_chars: 表示できる幅。結合文字の塊は 1、可視化した記号は文字数で数える。
///
/// Returns:
///     max_chars に収まるように省略した表示。拡張子は常に残り、
///     省略の位置が結合文字の途中にならない。
pub fn truncate_keep_ext(rendered: &Rendered, max_chars: usize) -> Rendered {
    let atoms = to_atoms(rendered);
    let total: usize = atoms.iter().map(|a| a.width).sum();
    if total <= max_chars {
        return rendered.clone();
    }
    // 拡張子の最初の塊から末尾までを残す。拡張子を優先し、拡張子の後ろの
    // 可視化した記号は、幅に余裕があるときだけ残す。
    let tail_start = atoms.iter().position(|a| a.kind == SegKind::Ext).unwrap_or(atoms.len());
    let tail_budget = max_chars.saturating_sub(2);
    let mut iter = atoms.into_iter();
    let head_candidates: Vec<Atom> = iter.by_ref().take(tail_start).collect();
    let tail_candidates: Vec<Atom> = iter.collect();
    let last_ext = tail_candidates.iter().rposition(|a| a.kind == SegKind::Ext).map_or(0, |i| i + 1);
    let after_width: usize = tail_candidates[last_ext..].iter().map(|a| a.width).sum();
    let ext_width: usize = tail_candidates[..last_ext].iter().map(|a| a.width).sum();
    let keep_after = ext_width + after_width <= tail_budget;
    let usable = if keep_after { &tail_candidates[..] } else { &tail_candidates[..last_ext] };
    let mut tail: Vec<Atom> = Vec::new();
    let mut tail_width = 0usize;
    for atom in usable.iter().rev() {
        if tail_width + atom.width > tail_budget {
            break;
        }
        tail_width += atom.width;
        tail.push(Atom { text: atom.text.clone(), kind: atom.kind, width: atom.width });
    }
    tail.reverse();
    let head_budget = max_chars.saturating_sub(tail_width + 1);
    let mut head: Vec<Atom> = Vec::new();
    let mut used = 0usize;
    for atom in head_candidates {
        if used + atom.width > head_budget {
            break;
        }
        used += atom.width;
        head.push(atom);
    }
    head.push(Atom { text: "…".to_string(), kind: SegKind::Ellipsis, width: 1 });
    head.extend(tail);
    Rendered { segments: atoms_to_segments(head) }
}

/// UTF-16 の列を文字列にする。孤立したサロゲートは U+FFFD にする。
///
/// Returns:
///     変換した文字列と、置き換えた数。
pub fn from_utf16_marked(units: &[u16]) -> (String, usize) {
    let mut replaced = 0usize;
    let text: String = char::decode_utf16(units.iter().copied())
        .map(|r| {
            r.unwrap_or_else(|_| {
                replaced += 1;
                '\u{FFFD}'
            })
        })
        .collect();
    (text, replaced)
}

/// 期待する検査。
pub enum Check {
    /// 表示に含まれる文字列。
    Contains(&'static str),
    /// 表示に含まれてはならない文字。
    NoChar(char),
    /// 強調される拡張子。
    Ext(Option<&'static str>),
    /// その文字の可視化の記号が含まれないこと（正当な位置で、そのまま残る場合）。
    NoMarkOf(char),
    /// 表示の中に、制御文字や幅のない文字が残っていないこと。
    NoRawInvisible,
}

/// 表示の事例。
pub struct DisplayCase {
    pub id: &'static str,
    pub kind: &'static str,
    pub input: String,
    pub checks: Vec<Check>,
}

/// 表示の事例の一覧（要件 `ui/4` に対応）。
pub fn display_cases() -> Vec<DisplayCase> {
    use Check::{Contains, Ext, NoChar, NoMarkOf, NoRawInvisible};
    let mut v: Vec<DisplayCase> = Vec::new();
    let mut add = |id, kind, input: &str, checks| {
        v.push(DisplayCase { id, kind, input: input.to_string(), checks });
    };
    add("D01", "攻撃", "invoice\u{202E}txt.exe", vec![
        Contains("‹U+202E›"), NoChar('\u{202E}'), Ext(Some(".exe")), NoRawInvisible]);
    add("D02", "攻撃", "doc\u{2066}fdp.exe\u{2069}", vec![
        Contains("‹U+2066›"), Contains("‹U+2069›"), NoRawInvisible]);
    add("D03", "攻撃", "pay\u{200B}pal.exe", vec![Contains("‹U+200B›"), NoRawInvisible]);
    add("D04", "攻撃", "a\u{2060}b.txt", vec![Contains("‹U+2060›"), NoRawInvisible]);
    add("D05", "攻撃", "\u{FEFF}name.txt", vec![Contains("‹U+FEFF›"), NoRawInvisible]);
    add("D06", "攻撃", "ctl\u{0007}name\u{001B}.txt", vec![
        Contains("‹U+0007›"), Contains("‹U+001B›"), NoRawInvisible]);
    add("D07", "攻撃", "c1\u{0085}.txt", vec![Contains("‹U+0085›"), NoRawInvisible]);
    add("D08", "攻撃", "del\u{007F}.txt", vec![Contains("‹U+007F›"), NoRawInvisible]);
    add("D09", "攻撃", "tag\u{E0041}x.txt", vec![Contains("‹U+E0041›"), NoRawInvisible]);
    add("D10", "攻撃", "invoice.pdf.exe", vec![Ext(Some(".exe"))]);
    add("D11", "攻撃", "ls\u{2028}x.exe", vec![Contains("‹U+2028›"), Ext(Some(".exe"))]);
    add("D12", "攻撃", "hangul\u{3164}fill.exe", vec![Contains("‹U+3164›"), NoRawInvisible]);
    add("D13", "攻撃", "\u{202D}gnp.exe", vec![Contains("‹U+202D›"), Ext(Some(".exe"))]);
    add("D14", "攻撃", "x\u{202E}\u{2066}y.exe", vec![
        Contains("‹U+202E›"), Contains("‹U+2066›"), NoRawInvisible]);
    add("D15", "攻撃", "pay\u{200D}pal.exe", vec![Contains("‹U+200D›"), Ext(Some(".exe"))]);
    add("D16", "攻撃", "a\u{200C}b.exe", vec![Contains("‹U+200C›"), Ext(Some(".exe"))]);
    // 正当
    add("L01", "正当", "報告書_2026.docx", vec![Contains("報告書"), Ext(Some(".docx"))]);
    add("L02", "正当", "שלום.txt", vec![Contains("שלום"), Ext(Some(".txt"))]);
    add("L03", "正当", "مرحبا\u{200F}.txt", vec![Contains("مرحبا"), Contains("‹U+200F›")]);
    add("L04", "正当", "می\u{200C}خواهم.txt", vec![Contains("می\u{200C}خواهم"), NoMarkOf('\u{200C}')]);
    add("L05", "正当", "👨\u{200D}👩\u{200D}👧.png", vec![Contains("👨\u{200D}👩")]);
    add("L06", "正当", "e\u{0301}clair.txt", vec![Contains("e\u{0301}clair")]);
    add("L07", "正当", "ＡＢＣ１２３.txt", vec![Contains("ＡＢＣ１２３")]);
    add("L08", "正当", "README", vec![Ext(None)]);
    add("L09", "正当", ".gitignore", vec![Ext(None)]);
    add("L10", "正当", "archive.tar.gz", vec![Ext(Some(".gz"))]);
    add("L11", "正当", "name.", vec![Ext(None)]);
    add("L12", "正当", "𠮷野家.lnk", vec![Contains("𠮷野家"), Ext(Some(".lnk"))]);
    add("L13", "正当", "ひらがな カタカナ.txt", vec![Contains("ひらがな カタカナ")]);
    add("L14", "正当", "a.b.c.d", vec![Ext(Some(".d"))]);
    add("L15", "正当", "é.txt", vec![Contains("é"), Ext(Some(".txt"))]);
    v
}

/// 事例を検査し、失敗した検査の説明を返す。空なら合格。
pub fn run_case(case: &DisplayCase, options: &DisplayOptions) -> Vec<String> {
    let rendered = render(&case.input, options);
    let text = rendered.text();
    let mut failures = Vec::new();
    for check in &case.checks {
        match check {
            Check::Contains(s) if !text.contains(s) => failures.push(format!("含まれない: {s}")),
            Check::NoChar(c) if text.contains(*c) => failures.push(format!("残っている: U+{:04X}", *c as u32)),
            Check::Ext(expected) if rendered.ext().as_deref() != *expected => {
                failures.push(format!("拡張子 {:?} (期待 {:?})", rendered.ext(), expected));
            }
            Check::NoMarkOf(c) if text.contains(&format!("‹U+{:04X}›", *c as u32)) => {
                failures.push(format!("可視化された: U+{:04X}", *c as u32));
            }
            Check::NoRawInvisible => {
                if let Some(c) = text.chars().find(|c| is_always_marked(*c)) {
                    failures.push(format!("可視化されていない: U+{:04X}", c as u32));
                }
            }
            _ => {}
        }
    }
    failures
}
