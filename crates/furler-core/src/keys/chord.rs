//! キーの表記（`keybindings-modes/2.3`）。
//!
//! 表記は Emacs 風だけで、`C-S-k` のように、修飾キーの接頭辞（`C-` Ctrl、`S-` Shift、`A-` Alt、`W-` Win）の後にキー名を書く。
//! キー名は大文字小文字を区別しない。 `vk:0xE2` で仮想キーコードも指定できる。
//! 同じキーの別の表記（`C-S-k`、`S-C-K`、`C-S-<k>`）は、同じ [`KeyChord`] になる（重複の判定のため）。 `+` でつなぐ表記は、
//! 受け付けない。

use std::fmt;

/// 修飾キーの集合。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mods(u8);

impl Mods {
    /// 修飾キーなし。
    pub const NONE: Self = Self(0);
    /// Ctrl。
    pub const CTRL: Self = Self(1);
    /// Alt。
    pub const ALT: Self = Self(2);
    /// Shift。
    pub const SHIFT: Self = Self(4);
    /// Windows キー。
    pub const WIN: Self = Self(8);

    /// 和集合。
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// 共通部分。
    #[must_use]
    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// `other` の修飾キーをすべて含むか。
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0 && other.0 != 0
    }

    /// 修飾キーがないか。
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// 修飾キーの数。
    #[must_use]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }
}

/// キー（修飾キーを除く）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// 名前のないキーの仮想キーコード（`vk:0xE2` の指定）。 名前のあるキーのコードは、そのキーになる。
    Vk(u8),
    /// `A`〜`Z`（大文字の ASCII）。
    Letter(u8),
    /// `0`〜`9`（ASCII の数字）。
    Digit(u8),
    /// `F1`〜`F24`。
    F(u8),
    /// Enter。
    Enter,
    /// Esc。
    Esc,
    /// Space。
    Space,
    /// Tab。
    Tab,
    /// Backspace。
    Backspace,
    /// Delete。
    Delete,
    /// Insert。
    Insert,
    /// Home。
    Home,
    /// End。
    End,
    /// PageUp。
    PageUp,
    /// PageDown。
    PageDown,
    /// 上。
    Up,
    /// 下。
    Down,
    /// 左。
    Left,
    /// 右。
    Right,
    /// `+` と `=` のキー（同じ仮想キー `VK_OEM_PLUS`）。
    Plus,
    /// `-`。
    Minus,
    /// `,`。
    Comma,
    /// `.`。
    Period,
    /// `/`。
    Slash,
    /// `\`。
    Backslash,
    /// `;`。
    Semicolon,
    /// `'`。
    Quote,
    /// `` ` ``。
    Backquote,
    /// `[`。
    LBracket,
    /// `]`。
    RBracket,
}

/// 名前をもつキー（英数字と F キーを除く）。 先頭の名前が正規の表記。
const NAMED: &[(Key, &[&str])] = &[
    (Key::Enter, &["Enter", "Return", "RET"]),
    (Key::Esc, &["Esc", "Escape"]),
    (Key::Space, &["Space", "SPC"]),
    (Key::Tab, &["Tab"]),
    (Key::Backspace, &["Backspace", "BS"]),
    // Emacs の `DEL` は Backspace だが、Furler では `Del` と同じ Delete（設計の注意）。
    (Key::Delete, &["Delete", "Del"]),
    (Key::Insert, &["Insert", "Ins"]),
    (Key::Home, &["Home"]),
    (Key::End, &["End"]),
    (Key::PageUp, &["PageUp", "PgUp"]),
    (Key::PageDown, &["PageDown", "PgDn"]),
    (Key::Up, &["Up"]),
    (Key::Down, &["Down"]),
    (Key::Left, &["Left"]),
    (Key::Right, &["Right"]),
    (Key::Plus, &["Plus", "Equal"]),
    (Key::Minus, &["Minus"]),
    (Key::Comma, &["Comma"]),
    (Key::Period, &["Period"]),
    (Key::Slash, &["Slash"]),
    (Key::Backslash, &["Backslash"]),
    (Key::Semicolon, &["Semicolon"]),
    (Key::Quote, &["Quote"]),
    (Key::Backquote, &["Backquote"]),
    (Key::LBracket, &["LBracket"]),
    (Key::RBracket, &["RBracket"]),
];

/// 記号のキーの文字（米国配列の位置）。 `+` と `=` は、同じキー。
const SYMBOLS: &[(char, Key)] = &[
    ('+', Key::Plus),
    ('=', Key::Plus),
    ('-', Key::Minus),
    (',', Key::Comma),
    ('.', Key::Period),
    ('/', Key::Slash),
    ('\\', Key::Backslash),
    (';', Key::Semicolon),
    ('\'', Key::Quote),
    ('`', Key::Backquote),
    ('[', Key::LBracket),
    (']', Key::RBracket),
];

/// 割り当てに使えない仮想キーコードか。 修飾キー、マウスのボタン、IME の処理中の印（`VK_PROCESSKEY`）、範囲外。
fn is_unassignable_vk(vk: u32) -> bool {
    !(1..=254).contains(&vk)
        || (0x01..=0x06).contains(&vk)
        || (0x10..=0x12).contains(&vk)
        || vk == 0x5B
        || vk == 0x5C
        || (0xA0..=0xA5).contains(&vk)
        || vk == 0xE5
}

impl Key {
    /// キー名から。 大文字小文字を区別しない。 `<` と `>` で囲んだ名前は、囲みを除いて読む。 `vk:` は扱わない（`parse_chord`）。
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = unwrap_angle(name);
        let mut chars = name.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if c.is_ascii_alphabetic() {
                return u8::try_from(c.to_ascii_uppercase()).ok().map(Self::Letter);
            }
            if c.is_ascii_digit() {
                return u8::try_from(c).ok().map(Self::Digit);
            }
            return SYMBOLS.iter().find(|(s, _)| *s == c).map(|(_, k)| *k);
        }
        if let Some(n) = name.strip_prefix(['f', 'F']) {
            // `F` の後が ASCII の数字だけのとき（`F+1` や `F٣` のような別の形を受けない）。
            if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                return n
                    .parse::<u8>()
                    .ok()
                    .filter(|v| (1..=24).contains(v))
                    .map(Self::F);
            }
            return None;
        }
        NAMED
            .iter()
            .find(|(_, names)| names.iter().any(|x| x.eq_ignore_ascii_case(name)))
            .map(|(k, _)| *k)
    }

    /// すべてのキー（`A`〜`Z`、`0`〜`9`、`F1`〜`F24`、名前をもつキー）。 `Key::Vk` は含まない。
    #[must_use]
    pub fn all() -> Vec<Self> {
        let mut v: Vec<Self> = (b'A'..=b'Z')
            .map(Self::Letter)
            .chain((b'0'..=b'9').map(Self::Digit))
            .chain((1..=24).map(Self::F))
            .collect();
        v.extend(NAMED.iter().map(|(k, _)| *k));
        v
    }

    /// 正規のキー名。
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Letter(b) => char::from(b.to_ascii_lowercase()).to_string(),
            Self::Digit(b) => char::from(b).to_string(),
            Self::F(n) => format!("F{n}"),
            Self::Vk(n) => format!("vk:0x{n:02X}"),
            other => NAMED
                .iter()
                .find(|(k, _)| *k == other)
                .and_then(|(_, names)| names.first())
                .map_or_else(String::new, |s| (*s).to_string()),
        }
    }

    /// 仮想キーコード。 値は、Microsoft の「Virtual-Key Codes」の表による。 記号のキーは、米国配列の位置（`VK_OEM_*`）。
    #[must_use]
    pub fn vk_code(self) -> u32 {
        match self {
            Self::Vk(n) => u32::from(n),
            Self::Letter(b) | Self::Digit(b) => u32::from(b),
            Self::F(n) => 0x6F + u32::from(n),
            Self::Enter => 0x0D,
            Self::Esc => 0x1B,
            Self::Space => 0x20,
            Self::Tab => 0x09,
            Self::Backspace => 0x08,
            Self::Delete => 0x2E,
            Self::Insert => 0x2D,
            Self::Home => 0x24,
            Self::End => 0x23,
            Self::PageUp => 0x21,
            Self::PageDown => 0x22,
            Self::Left => 0x25,
            Self::Up => 0x26,
            Self::Right => 0x27,
            Self::Down => 0x28,
            Self::Plus => 0xBB,
            Self::Comma => 0xBC,
            Self::Minus => 0xBD,
            Self::Period => 0xBE,
            Self::Semicolon => 0xBA,
            Self::Slash => 0xBF,
            Self::Backquote => 0xC0,
            Self::LBracket => 0xDB,
            Self::Backslash => 0xDC,
            Self::RBracket => 0xDD,
            Self::Quote => 0xDE,
        }
    }

    /// 仮想キーコードに対応するキー。 名前のあるキーはそのキー、それ以外は `Key::Vk`。 修飾キー、マウスのボタン、
    /// `VK_PROCESSKEY`、範囲外は `None`。
    #[must_use]
    pub fn from_vk(vk: u32) -> Option<Self> {
        if is_unassignable_vk(vk) {
            return None;
        }
        let n = u8::try_from(vk).ok()?;
        Some(match n {
            0x30..=0x39 => Self::Digit(n),
            0x41..=0x5A => Self::Letter(n),
            0x70..=0x87 => Self::F(n - 0x6F),
            _ => NAMED
                .iter()
                .map(|(k, _)| *k)
                .find(|k| k.vk_code() == vk)
                .unwrap_or(Self::Vk(n)),
        })
    }

    /// 文字を入力するキーか（`Space` と、英数字と、記号のキー）。 `Key::Vk` は、記号のキーに当たるコード
    /// （0xBA〜0xC0、0xDB〜0xDF、0xE2）と、テンキーの数字と演算子（0x60〜0x6F）のとき真（全体レビュー KEY-06）。
    #[must_use]
    pub fn is_character_key(self) -> bool {
        match self {
            Self::Vk(n) => matches!(n, 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2),
            other => matches!(
                other,
                Self::Letter(_)
                    | Self::Digit(_)
                    | Self::Space
                    | Self::Plus
                    | Self::Minus
                    | Self::Comma
                    | Self::Period
                    | Self::Slash
                    | Self::Backslash
                    | Self::Semicolon
                    | Self::Quote
                    | Self::Backquote
                    | Self::LBracket
                    | Self::RBracket
            ),
        }
    }
}

/// 修飾キーとキーの組。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyChord {
    /// 修飾キー。
    pub mods: Mods,
    /// キー。
    pub key: Key,
}

/// 解析の失敗。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChordError {
    /// 空（空白だけを含む）。
    Empty,
    /// キー名がない（`C-`、`C-S-A-`）。
    MissingKey,
    /// 未知のキー名（小文字の接頭辞、`+` でつなぐ表記、未知の接頭辞を含む）。
    UnknownKey(String),
    /// 同じ修飾キーの接頭辞が 2 回ある。
    DuplicateModifier(String),
    /// 仮想キーコードの指定（`vk:`）が不正（数でない、範囲外、修飾キー、マウスのボタン、`VK_PROCESSKEY`）。
    InvalidVk(String),
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty"),
            Self::MissingKey => f.write_str("missing key"),
            Self::UnknownKey(_) => f.write_str("unknown key"),
            Self::DuplicateModifier(_) => f.write_str("duplicate modifier"),
            Self::InvalidVk(_) => f.write_str("invalid virtual key"),
        }
    }
}

/// `<` と `>` で囲んだ名前（`<f5>`）の、囲みを除いた中身。 囲みがない、中身が空（`<>`）のときは、そのまま。
fn unwrap_angle(name: &str) -> &str {
    name.strip_prefix('<')
        .and_then(|n| n.strip_suffix('>'))
        .filter(|n| !n.is_empty())
        .unwrap_or(name)
}

/// 先頭の修飾キーの接頭辞（`C-`、`S-`、`A-`、`W-`）と、その後ろ。
fn split_prefix(s: &str) -> Option<(Mods, &str)> {
    let bytes = s.as_bytes();
    let bit = match bytes.first()? {
        b'C' => Mods::CTRL,
        b'S' => Mods::SHIFT,
        b'A' => Mods::ALT,
        b'W' => Mods::WIN,
        _ => return None,
    };
    (bytes.get(1) == Some(&b'-')).then(|| (bit, &s[2..]))
}

/// `vk:` の後ろの数（10 進数、または `0x` の 16 進数）から、キーを求める。
fn parse_vk(spec: &str) -> Result<Key, ChordError> {
    let (digits, radix) = match spec.strip_prefix("0x").or_else(|| spec.strip_prefix("0X")) {
        Some(hex) => (hex, 16),
        None => (spec, 10),
    };
    let invalid = || ChordError::InvalidVk(spec.to_string());
    // `from_str_radix` は、先頭の `+` を受け、空を拒否する。 前者を、ここで除く（空は、次の行が拒否する）。
    if !digits.chars().all(|c| c.is_digit(radix)) {
        return Err(invalid());
    }
    let value = u32::from_str_radix(digits, radix).map_err(|_| invalid())?;
    Key::from_vk(value).ok_or_else(invalid)
}

/// 接頭辞を除いた、キー名の部分を解析する。
fn parse_key(name: &str) -> Result<Key, ChordError> {
    let inner = unwrap_angle(name);
    if let Some(spec) = inner
        .get(..3)
        .filter(|p| p.eq_ignore_ascii_case("vk:"))
        .map(|_| &inner[3..])
    {
        return parse_vk(spec);
    }
    Key::from_name(name).ok_or_else(|| ChordError::UnknownKey(name.to_string()))
}

/// キーの表記を解析する。
///
/// # Errors
/// 空、キー名がない、未知のキー名、修飾キーの重複、不正な仮想キーコード。
pub fn parse_chord(s: &str) -> Result<KeyChord, ChordError> {
    let mut rest = s.trim();
    if rest.is_empty() {
        return Err(ChordError::Empty);
    }
    let mut mods = Mods::NONE;
    while let Some((bit, after)) = split_prefix(rest) {
        if mods.contains(bit) {
            return Err(ChordError::DuplicateModifier(rest[..1].to_string()));
        }
        mods = mods.with(bit);
        rest = after;
    }
    if rest.is_empty() {
        return Err(ChordError::MissingKey);
    }
    Ok(KeyChord {
        mods,
        key: parse_key(rest)?,
    })
}

impl KeyChord {
    /// 正規の表記。 接頭辞の順序は `C-`、`A-`、`S-`、`W-`。
    #[must_use]
    pub fn canonical(&self) -> String {
        let mut out = String::new();
        for (bit, prefix) in [
            (Mods::CTRL, "C-"),
            (Mods::ALT, "A-"),
            (Mods::SHIFT, "S-"),
            (Mods::WIN, "W-"),
        ] {
            if self.mods.contains(bit) {
                out.push_str(prefix);
            }
        }
        out.push_str(&self.key.name());
        out
    }

    /// `Ctrl`、`Alt`、`Win` を持たず、文字を入力するキーだけの組み合わせか（`Shift` だけの組み合わせを含む）。
    /// 入力欄の文字入力を妨げるため、画面内の割り当てとして不正である。
    #[must_use]
    pub fn is_printable_only(&self) -> bool {
        !self.mods.contains(Mods::CTRL)
            && !self.mods.contains(Mods::ALT)
            && !self.mods.contains(Mods::WIN)
            && self.key.is_character_key()
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PoC-05 の 56 事例を、Emacs 風の表記に書き換えたもの。 `+` でつなぐ表記は、失敗の期待に変えた。
    fn cases() -> Vec<(&'static str, Option<&'static str>)> {
        let c = |i, e| (i, e);
        vec![
            c("Enter", Some("Enter")),
            c("enter", Some("Enter")),
            c("Return", Some("Enter")),
            c("Esc", Some("Esc")),
            c("Escape", Some("Esc")),
            c("Space", Some("Space")),
            c("C-k", Some("C-k")),
            c("C-K", Some("C-k")),
            c("C- k", None),
            c("C-S-k", Some("C-S-k")),
            c("S-C-k", Some("C-S-k")),
            c("A-C-S-k", Some("C-A-S-k")),
            c("W-Space", Some("W-Space")),
            c("W-l", Some("W-l")),
            c("A-Down", Some("A-Down")),
            c("PgUp", Some("PageUp")),
            c("PageDown", Some("PageDown")),
            c("C-Home", Some("C-Home")),
            c("F1", Some("F1")),
            c("f12", Some("F12")),
            c("F24", Some("F24")),
            c("F25", None),
            c("F0", None),
            c("CapsLock", None),
            c("capslock", None),
            c("C-Plus", Some("C-Plus")),
            c("C-+", Some("C-Plus")),
            c("C--", Some("C-Minus")),
            c("C-", None),
            c("+", Some("Plus")),
            c("", None),
            c("   ", None),
            c("C-C-k", None),
            c("C-M-k", None),
            c("C-ＫＫ", None),
            c("C-Ｋ", None),
            c("C-あ", None),
            c("H-k", None),
            c("C-A-Space", Some("C-A-Space")),
            c("A-Space", Some("A-Space")),
            c("Tab", Some("Tab")),
            c("S-Tab", Some("S-Tab")),
            c("C-1", Some("C-1")),
            c("C-9", Some("C-9")),
            c("C-z", Some("C-z")),
            c("Delete", Some("Delete")),
            c("Del", Some("Delete")),
            c("C-Backspace", Some("C-Backspace")),
            c("C-S-", None),
            c("C,k", None),
            c("Ctrl-k", None),
            c("k-C", None),
            c("C-Enter", Some("C-Enter")),
            c("Insert", Some("Insert")),
            c("C-Comma", Some("C-Comma")),
            c("C-;", Some("C-Semicolon")),
            c("C-S-F5", Some("C-S-F5")),
        ]
    }

    fn unknown(s: &str, name: &str) {
        assert_eq!(
            parse_chord(s),
            Err(ChordError::UnknownKey(name.into())),
            "{s:?}"
        );
    }

    fn invalid_vk(s: &str, spec: &str) {
        assert_eq!(
            parse_chord(s),
            Err(ChordError::InvalidVk(spec.into())),
            "{s:?}"
        );
    }

    #[test]
    fn keybindings_modes_2_3_poc05_cases_ported() {
        let cases = cases();
        // PoC-05 の 56 事例に、記号の文字で書く `C-+` を足した 57 件（事例の削除に気付くための確認）。
        assert_eq!(cases.len(), 57);
        for (input, expect) in cases {
            let got = parse_chord(input).ok().map(|c| c.canonical());
            assert_eq!(got.as_deref(), expect, "input: {input:?}");
        }
    }

    /// 誤った指定は、種類つきのエラーを返す（`C-S-A-` のように、修飾キーだけの指定を含む）。
    #[test]
    fn keybindings_modes_2_3_malformed_chords_return_errors() {
        for s in ["", " ", "\t"] {
            assert_eq!(parse_chord(s), Err(ChordError::Empty), "{s:?}");
        }
        for s in [
            "C-", "S-", "A-", "W-", "C-S-", "C-S-A-", "C-S-A-W-", " C-S-A- ",
        ] {
            assert_eq!(parse_chord(s), Err(ChordError::MissingKey), "{s:?}");
        }
        for (s, dup) in [
            ("C-C-a", "C"),
            ("C-S-C-a", "C"),
            ("S-S-", "S"),
            ("W-A-W-x", "W"),
        ] {
            assert_eq!(
                parse_chord(s),
                Err(ChordError::DuplicateModifier(dup.into())),
                "{s:?}"
            );
        }
        for (s, name) in [
            ("c-a", "c-a"),
            ("s-S-a", "s-S-a"),
            ("M-x", "M-x"),
            ("s-a", "s-a"),
            ("Ctrl+A", "Ctrl+A"),
            ("Ctrl+", "Ctrl+"),
            ("C-Ctrl", "Ctrl"),
            ("C-aa", "aa"),
            ("C-foo", "foo"),
            ("C-F0", "F0"),
            ("C-F25", "F25"),
            ("C-<f5", "<f5"),
            ("C-<>", "<>"),
            ("C---", "--"),
            ("C- a", " a"),
            ("a-", "a-"),
            ("C-S-A-x-", "x-"),
        ] {
            unknown(s, name);
        }
    }

    #[test]
    fn keybindings_modes_2_3_virtual_key_specs() {
        // 正常: 名前のないコードは `Key::Vk`、名前のあるコードはそのキーになる。
        for s in ["vk:0xE2", "vk:226", "VK:0xe2", "<vk:0xE2>", "vk:0XE2"] {
            let c = parse_chord(s).unwrap_or_else(|e| panic!("{s}: {e:?}"));
            assert_eq!(c.key, Key::Vk(0xE2), "{s}");
            assert_eq!(c.canonical(), "vk:0xE2", "{s}");
        }
        assert_eq!(
            parse_chord("C-S-vk:0xE2").unwrap().canonical(),
            "C-S-vk:0xE2"
        );
        for (s, key) in [
            ("vk:0x41", Key::Letter(b'A')),
            ("vk:0x30", Key::Digit(b'0')),
            ("vk:0x70", Key::F(1)),
            ("vk:0x0D", Key::Enter),
            ("vk:0xBB", Key::Plus),
            ("vk:0xBD", Key::Minus),
            ("vk:0xDC", Key::Backslash),
        ] {
            assert_eq!(parse_chord(s).unwrap().key, key, "{s}");
        }
        // 不正: 数でない、範囲外、修飾キー、マウスのボタン、`VK_PROCESSKEY`。
        for (s, spec) in [
            ("vk:", ""),
            ("vk:0x", "0x"),
            ("vk:0", "0"),
            ("vk:255", "255"),
            ("vk:256", "256"),
            ("vk:-1", "-1"),
            ("vk:abc", "abc"),
            ("vk:0xG", "0xG"),
            ("vk:0x10", "0x10"),
            ("vk:0x11", "0x11"),
            ("vk:0x12", "0x12"),
            ("vk:0x5B", "0x5B"),
            ("vk:0xA0", "0xA0"),
            ("vk:0xA5", "0xA5"),
            ("vk:0xE5", "0xE5"),
            ("vk:0x01", "0x01"),
            ("vk:0x06", "0x06"),
            ("vk:99999999999", "99999999999"),
            ("C-vk:0xE5", "0xE5"),
        ] {
            invalid_vk(s, spec);
        }
    }

    #[test]
    fn keybindings_modes_2_3_aliases_of_one_key_are_equal_values() {
        let groups: [&[&str]; 12] = [
            &["C-S-k", "S-C-K", "C-S-<k>", " C-S-k ", "S-C-<K>"],
            &["Enter", "Return", "ENTER", "RET", "<Enter>", "<ret>"],
            &["PageUp", "PgUp", "pageup"],
            &["W-l", "W-L"],
            &["Backspace", "BS", "bs"],
            &["Insert", "Ins"],
            &["Delete", "Del", "DEL"],
            &["Space", "SPC", "<spc>"],
            &["C-+", "C-=", "C-Plus", "C-Equal", "C-vk:0xBB", "C-vk:187"],
            &["C--", "C-Minus", "C-vk:0xBD", "C-<minus>"],
            &["C-\\", "C-Backslash", "C-vk:0xDC"],
            &["F5", "f5", "<f5>", "<F5>", "vk:0x74"],
        ];
        for g in groups {
            let first = parse_chord(g[0]).unwrap();
            for s in g {
                assert_eq!(parse_chord(s).unwrap(), first, "{s}");
            }
        }
    }

    #[test]
    fn keybindings_modes_2_3_symbol_characters_map_to_their_keys() {
        for (ch, key) in SYMBOLS {
            let c = parse_chord(&format!("C-{ch}")).unwrap();
            assert_eq!(c.key, *key, "C-{ch}");
            // 修飾キーなしでも、文字そのものが、キー名になる。
            assert_eq!(parse_chord(&ch.to_string()).unwrap().key, *key, "{ch}");
        }
        // 米国配列の位置が、記号の組と一致する。
        assert_eq!(parse_chord("C-;").unwrap().key.vk_code(), 0xBA);
        assert_eq!(parse_chord("C-/").unwrap().key.vk_code(), 0xBF);
        assert_eq!(parse_chord("C-`").unwrap().key.vk_code(), 0xC0);
        assert_eq!(parse_chord("C-[").unwrap().key.vk_code(), 0xDB);
        assert_eq!(parse_chord("C-]").unwrap().key.vk_code(), 0xDD);
        assert_eq!(parse_chord("C-'").unwrap().key.vk_code(), 0xDE);
    }

    #[test]
    fn keybindings_modes_2_3_canonical_round_trips_for_every_key() {
        let mut keys = Key::all();
        keys.extend([Key::Vk(0xE2), Key::Vk(0x19), Key::Vk(0x1C), Key::Vk(0xFE)]);
        for k in keys {
            for bits in 0..16u8 {
                let mut mods = Mods::NONE;
                for (i, m) in [Mods::CTRL, Mods::ALT, Mods::SHIFT, Mods::WIN]
                    .into_iter()
                    .enumerate()
                {
                    if bits >> i & 1 == 1 {
                        mods = mods.with(m);
                    }
                }
                let c = KeyChord { mods, key: k };
                assert_eq!(parse_chord(&c.canonical()), Ok(c), "{}", c.canonical());
            }
        }
    }

    #[test]
    fn keybindings_modes_2_3_virtual_key_table_round_trips_and_is_unique() {
        let all = Key::all();
        let mut codes: Vec<u32> = all.iter().map(|k| k.vk_code()).collect();
        for k in &all {
            assert_eq!(Key::from_vk(k.vk_code()), Some(*k), "{k:?}");
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len(), "同じ仮想キーのキーが 2 つある");
        // 修飾キー、マウスのボタン、`VK_PROCESSKEY`、範囲外は、割り当てられない。
        for vk in [
            0, 1, 6, 0x10, 0x11, 0x12, 0x5B, 0x5C, 0xA0, 0xA5, 0xE5, 255, 256,
        ] {
            assert_eq!(Key::from_vk(vk), None, "{vk:#x}");
        }
        // 名前のないコードは `Key::Vk`。
        assert_eq!(Key::from_vk(0xE2), Some(Key::Vk(0xE2)));
        assert_eq!(Key::from_vk(0x07), Some(Key::Vk(0x07)));
        assert_eq!(Key::from_vk(0xFE), Some(Key::Vk(0xFE)));
        // 既知の値（Microsoft の表）。
        assert_eq!(Key::Letter(b'A').vk_code(), 0x41);
        assert_eq!(Key::F(1).vk_code(), 0x70);
        assert_eq!(Key::F(24).vk_code(), 0x87);
        assert_eq!(Key::Plus.vk_code(), 0xBB);
        assert_eq!(Key::Backslash.vk_code(), 0xDC);
    }

    #[test]
    fn keybindings_modes_2_6_printable_only_detection() {
        let p = |s: &str| parse_chord(s).unwrap().is_printable_only();
        for s in [
            "a",
            "1",
            "Space",
            "S-a",
            "S-Space",
            "Comma",
            "S-Plus",
            "Semicolon",
            "vk:0xE2",
            "S-vk:0xBA",
            // テンキーの数字と演算子（0x60〜0x6F。 全体レビュー KEY-06）。
            "vk:0x60",
            "vk:0x69",
            "vk:0x6F",
        ] {
            assert!(p(s), "{s}");
        }
        for s in [
            "C-a",
            "A-1",
            "W-a",
            "Enter",
            "Tab",
            "S-Tab",
            "F2",
            "S-F3",
            "Up",
            "Insert",
            "Esc",
            "C-S-a",
            "Delete",
            "S-Delete",
            "Home",
            "C-vk:0xE2",
            "vk:0x19",
            "vk:0x1C",
            "C-vk:0x60",
            "vk:0x5F",
        ] {
            assert!(!p(s), "{s}");
        }
    }

    #[test]
    fn keybindings_modes_2_3_modifier_union_and_emptiness() {
        assert!(Mods::NONE.is_empty());
        assert!(!Mods::CTRL.is_empty());
        // 同じ修飾キーを重ねても、消えない。
        assert_eq!(Mods::CTRL.with(Mods::CTRL), Mods::CTRL);
    }

    #[test]
    fn keybindings_modes_2_3_f_key_names_take_only_ascii_digits_after_f() {
        // `u8` の解析は、先頭の `+` を受けるため、数字だけかを先に確かめる。
        assert_eq!(Key::from_name("F+1"), None);
        assert_eq!(Key::from_name("f7"), Some(Key::F(7)));
        unknown("C-F٣", "F٣");
    }

    #[test]
    fn keybindings_modes_2_3_all_keys_cover_every_kind_of_key_once() {
        let all = Key::all();
        for k in [
            Key::Letter(b'A'),
            Key::Letter(b'Z'),
            Key::Digit(b'0'),
            Key::Digit(b'9'),
            Key::F(1),
            Key::F(24),
            Key::Enter,
            Key::Plus,
        ] {
            assert!(all.contains(&k), "{k:?}");
        }
        let mut unique = all.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), all.len());
    }

    #[test]
    fn keybindings_modes_2_3_error_kinds_have_distinct_descriptions() {
        let errors = [
            ChordError::Empty,
            ChordError::MissingKey,
            ChordError::UnknownKey("x".into()),
            ChordError::DuplicateModifier("x".into()),
            ChordError::InvalidVk("x".into()),
        ];
        let mut texts: Vec<String> = errors.iter().map(ToString::to_string).collect();
        assert!(texts.iter().all(|t| !t.is_empty()));
        texts.sort_unstable();
        texts.dedup();
        assert_eq!(texts.len(), errors.len());
    }
}
