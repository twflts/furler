//! パターン（ワイルドカードと正規表現）の共通の型（`path-rules/1.1`、`1.6`〜`1.10`、`7.3`、`7.4`、`8.1`）。
//!
//! `search` の検索モードも、この型を使う（`path-rules/9.1`）。 独自の構文を持たない。

use super::wildcard::Wildcard;
use regex_lite::{Regex, RegexBuilder};
use std::ops::Range;

/// `Pattern::find_ranges` が返す一致の上限。 `find_iter` の最悪が `O(m * n^2)` のため、`find_at` を繰り返して打ち切る（`ui/14.6`）。
pub const MAX_FIND_RANGES: usize = 16;

/// パターンの種別。 省略時はワイルドカードである。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PatternKind {
    /// ワイルドカード（全体に一致）。
    #[default]
    Wildcard,
    /// 正規表現（一部に一致）。
    Regex,
}

/// パターンを作れない理由。 利用者向けの警告には、パターンの内容を含めない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternError {
    /// 文字数が上限を超えた。
    TooLong,
    /// 構文の誤り、非対応の構文（`\p{..}`、大文字小文字の区別を戻すフラグ）、大きさまたは入れ子の上限の超過。
    Invalid,
    /// 種別の指定が未知の値。
    UnknownKind,
}

/// パターンの上限。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatternLimits {
    /// パターンの文字数（`char` の数）の上限。
    pub max_chars: usize,
    /// 正規表現のコンパイル後の大きさの上限（バイト）。
    pub regex_size: usize,
    /// 正規表現の入れ子の上限。
    pub regex_nest: u32,
}

impl PatternLimits {
    /// `ui` の文字の装飾の規則（要件 14）の上限。 描画のたびに評価するため、検索の既定より小さい（PoC-18）。
    #[must_use]
    pub const fn decor_rule() -> Self {
        Self {
            max_chars: 128,
            regex_size: 16 * 1024,
            regex_nest: 20,
        }
    }
}

/// 検索のパターンの文字数の上限（`PatternLimits::default().max_chars`）。 設定 `max_query_chars` の上限も、これに揃える
/// （これを超える語は、パターンとして受け付けないため。 全体レビュー SRCH-03）。
pub const SEARCH_PATTERN_MAX_CHARS: usize = 1_024;

impl Default for PatternLimits {
    fn default() -> Self {
        Self {
            max_chars: SEARCH_PATTERN_MAX_CHARS,
            regex_size: 256 * 1024,
            regex_nest: 50,
        }
    }
}

#[derive(Clone, Debug)]
enum Compiled {
    Wildcard(Wildcard),
    Regex(Regex),
}

/// コンパイル済みのパターン。
#[derive(Clone, Debug)]
pub struct Pattern {
    kind: PatternKind,
    source: String,
    limits: PatternLimits,
    compiled: Compiled,
}

impl Pattern {
    /// パターンをコンパイルする。
    ///
    /// # Errors
    /// 文字数の超過は [`PatternError::TooLong`]、正規表現の誤りと上限の超過は [`PatternError::Invalid`]。
    pub fn compile(
        kind: PatternKind,
        source: &str,
        limits: &PatternLimits,
    ) -> Result<Self, PatternError> {
        if source.chars().count() > limits.max_chars {
            return Err(PatternError::TooLong);
        }
        let compiled = match kind {
            PatternKind::Wildcard => Compiled::Wildcard(Wildcard::new(source)),
            PatternKind::Regex => Compiled::Regex(build_regex(source, limits)?),
        };
        Ok(Self {
            kind,
            source: source.to_string(),
            limits: *limits,
            compiled,
        })
    }

    /// 照合する。 ワイルドカードは全体に、正規表現は一部に一致すれば真である。
    #[must_use]
    pub fn is_match(&self, text: &str) -> bool {
        match &self.compiled {
            Compiled::Wildcard(w) => w.is_match(text),
            Compiled::Regex(r) => r.is_match(text),
        }
    }

    /// 一致した部分（バイトの範囲）を、前から最大 `MAX_FIND_RANGES` 個返す。 空の一致は含めない。
    /// ワイルドカードは全体に一致するため、一致した部分を持たず、空を返す。
    #[must_use]
    pub fn find_ranges(&self, text: &str) -> Vec<Range<usize>> {
        let Compiled::Regex(re) = &self.compiled else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut pos = 0usize;
        while found.len() < MAX_FIND_RANGES && pos <= text.len() {
            let Some(m) = re.find_at(text, pos) else {
                break;
            };
            if m.is_empty() {
                // 空の一致は、次の文字の境界へ進む（同じ位置で止まらない）。
                let step = text
                    .get(m.end()..)
                    .and_then(|rest| rest.chars().next())
                    .map_or(1, char::len_utf8);
                pos = m.end() + step;
                continue;
            }
            found.push(m.start()..m.end());
            pos = m.end();
        }
        found
    }

    /// スレッドごとの複製を作る。 正規表現は、共有しても速くならないため、ソースから作り直す（PoC-03）。
    /// ワイルドカードは状態を持たないため、複製だけである。
    #[must_use]
    pub fn thread_local_clone(&self) -> Self {
        match &self.compiled {
            Compiled::Wildcard(_) => self.clone(),
            Compiled::Regex(r) => {
                // 同じソースと上限で作るため、失敗しない。 万一失敗した場合は、共有する複製に戻す。
                let rebuilt = build_regex(&self.source, &self.limits).unwrap_or_else(|_| r.clone());
                Self {
                    kind: self.kind,
                    source: self.source.clone(),
                    limits: self.limits,
                    compiled: Compiled::Regex(rebuilt),
                }
            }
        }
    }

    /// 元の文字列。
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// 種別。
    #[must_use]
    pub fn kind(&self) -> PatternKind {
        self.kind
    }
}

fn build_regex(source: &str, limits: &PatternLimits) -> Result<Regex, PatternError> {
    if disables_case_insensitivity(source) {
        return Err(PatternError::Invalid);
    }
    RegexBuilder::new(source)
        .case_insensitive(true)
        .size_limit(limits.regex_size)
        .nest_limit(limits.regex_nest)
        .build()
        .map_err(|_| PatternError::Invalid)
}

/// インライン フラグで、大文字小文字の区別を戻す指定（`(?-i)`、`(?i-i)`、`(?-i:..)` など）、または、空白と `#` のコメントを
/// 解釈する `x` フラグ（`(?x)`、`(?ix:..)`）を含むか。
///
/// `x` フラグは、コメントの中の `[` や `(?-i)` を、字面の走査では、正しく追えないため、受け付けない（全体レビュー IDX-11）。
///
/// `search` は、ASCII を小文字にした名前の領域を走査するため、区別を戻すと、同じパターンの結果が変わる。
/// 構文の字面で検出する。 `\(` のようにエスケープされた括弧は、検出しない。
fn disables_case_insensitivity(source: &str) -> bool {
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0usize;
    while let Some(&c) = chars.get(i) {
        match c {
            '\\' => i += 2,
            // 文字クラスの中の `(?-i)` は、フラグではなく、通常の文字である（全体レビュー S22）。
            '[' => i = class_end(&chars, i).map_or(i + 1, |end| end + 1),
            '(' if chars.get(i + 1) == Some(&'?') => {
                let mut j = i + 2;
                let mut negated = false;
                while let Some(&f) = chars.get(j) {
                    match f {
                        '-' => negated = true,
                        'i' if negated => return true,
                        'x' if !negated => return true,
                        'i' | 'm' | 's' | 'U' | 'u' | 'x' | 'R' => {}
                        _ => break,
                    }
                    j += 1;
                }
                i = j;
            }
            _ => i += 1,
        }
    }
    false
}

/// POSIX 文字クラスの名前（`[:alpha:]` の `alpha`）。 `regex-lite` が受け付けるもの。
const POSIX_CLASS_NAMES: [&str; 14] = [
    "alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower", "print", "punct",
    "space", "upper", "word", "xdigit",
];

/// `chars[at]` が `[` のとき、そこから始まる POSIX 文字クラス（`[:alpha:]`、`[:^alpha:]`）の終わりの次の位置。 そうでなければ `None`。
fn posix_class_end(chars: &[char], at: usize) -> Option<usize> {
    if chars.get(at + 1) != Some(&':') {
        return None;
    }
    let mut i = at + 2;
    if chars.get(i) == Some(&'^') {
        i += 1;
    }
    let start = i;
    while chars.get(i).is_some_and(char::is_ascii_lowercase) {
        i += 1;
    }
    let name: String = chars.get(start..i)?.iter().collect();
    (chars.get(i) == Some(&':')
        && chars.get(i + 1) == Some(&']')
        && POSIX_CLASS_NAMES.contains(&name.as_str()))
    .then_some(i + 2)
}

/// `chars[open]` が `[` のとき、対応する `]` の位置。 閉じなければ `None`。
/// `[` の直後の `]`（`^` があれば、その後）は、文字クラスの一部。 `\` の次の 1 文字は、閉じる記号にならない。
/// 内側の POSIX 文字クラス（`[:digit:]`）は、1 つの要素として飛ばす（`regex-lite` が、この形だけを受け付けるため。
/// 一般の入れ子の文字クラスは、`regex-lite` が拒否する。 全体レビュー IDX-11、SRCH-04）。
#[must_use]
pub fn class_end(chars: &[char], open: usize) -> Option<usize> {
    let mut i = open + 1;
    if chars.get(i) == Some(&'^') {
        i += 1;
    }
    if chars.get(i) == Some(&']') {
        i += 1;
    }
    while let Some(&c) = chars.get(i) {
        match c {
            '\\' => i += 2,
            '[' => i = posix_class_end(chars, i).unwrap_or(i + 1),
            ']' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> PatternLimits {
        PatternLimits::default()
    }

    fn rx(s: &str) -> Result<Pattern, PatternError> {
        Pattern::compile(PatternKind::Regex, s, &limits())
    }

    fn rx_match(p: &str, t: &str) -> bool {
        rx(p).unwrap().is_match(t)
    }

    /// 文字クラスの中の `(?-i)` は検出せず、外にあるものは検出する（全体レビュー S22）。
    #[test]
    fn path_rules_1_3_a_case_flag_inside_a_character_class_is_not_a_flag() {
        assert!(rx("[(?-i)]").is_ok());
        assert!(rx("[^(?-i)]x").is_ok());
        assert_eq!(rx("(?-i)a").unwrap_err(), PatternError::Invalid);
        assert_eq!(rx("[a](?-i)b").unwrap_err(), PatternError::Invalid);
        assert_eq!(rx("[a(?-i)").unwrap_err(), PatternError::Invalid);
    }

    /// POSIX 文字クラスの後の `(?-i)` は、クラスの内側なら、フラグでない。 `x` フラグは、受け付けない（全体レビュー IDX-11）。
    #[test]
    fn path_rules_1_9_posix_classes_and_the_verbose_flag() {
        assert!(rx("[[:alpha:](?-i)]").is_ok());
        assert!(rx("[[:^digit:]a(?-i)]").is_ok());
        // 名前が違う `[:...:]` は、POSIX 文字クラスでなく、クラスは、最初の `]` で閉じる。
        assert_eq!(rx("[[:nope:](?-i)]").unwrap_err(), PatternError::Invalid);
        assert_eq!(rx("[[:alpha:]](?-i)a").unwrap_err(), PatternError::Invalid);
        // `x` フラグ: コメントで `[` を隠し、次の行の `(?-i)` を、クラスの内側に見せる細工が、すり抜けない。
        assert_eq!(
            rx("(?x)#[\n(?-i)FOO\n#]").unwrap_err(),
            PatternError::Invalid
        );
        assert_eq!(rx("(?x)a b").unwrap_err(), PatternError::Invalid);
        assert_eq!(rx("(?ix:a b)").unwrap_err(), PatternError::Invalid);
        // `x` を打ち消す指定は、受け付ける。
        assert!(rx("(?-x)a").is_ok());
        assert!(rx("(?i-x)a").is_ok());
    }

    /// 文字クラスの終わりの位置: 先頭の `]`（`^` の後を含む）と、`\` の次の文字は、閉じる記号にならない。
    #[test]
    fn path_rules_1_3_class_end_skips_a_leading_bracket_and_escaped_characters() {
        for (src, open, want) in [
            ("[a]", 0, Some(2)),
            ("[]a]", 0, Some(3)),
            ("x[]a]", 1, Some(4)),
            ("[^]a]", 0, Some(4)),
            ("[\\]]", 0, Some(3)),
            ("[a", 0, None),
            ("[[:digit:]a]", 0, Some(11)),
            ("[[:^digit:]]", 0, Some(11)),
            ("[[:nope:]]", 0, Some(8)),
            ("[a[b]c]d", 0, Some(4)),
        ] {
            let chars: Vec<char> = src.chars().collect();
            assert_eq!(class_end(&chars, open), want, "{src}");
        }
    }

    /// `(` の直後が `?` でない括弧は、フラグの指定ではない（`(x-i)` は、文字の並び `x-i` の組）。
    /// 文字クラスの後の走査は、クラスの `]` の次から再開する（`[[]` の `[` を、新しいクラスの始まりと読み直さない）。
    #[test]
    fn path_rules_1_9_a_group_without_question_mark_is_not_a_flag() {
        assert!(disables_case_insensitivity("[[](?-i)]"));
        assert!(!disables_case_insensitivity("(x-i)"));
        assert!(rx_match("(x-i)", "X-I"));
    }

    #[test]
    fn path_rules_1_1_default_kind_is_wildcard() {
        assert_eq!(PatternKind::default(), PatternKind::Wildcard);
    }

    #[test]
    fn path_rules_1_6_regex_matches_a_part() {
        assert!(rx_match("^foo", "foobar"));
        assert!(!rx_match("^foo", "xfoo"));
        assert!(rx_match("foo.*bar", "FOO--BAR"));
        assert!(rx_match("", "anything"));
        assert!(rx_match("^$", ""));
    }

    #[test]
    fn path_rules_1_7_digit_space_word_are_ascii_only() {
        assert!(rx_match("\\d+", "a123"));
        assert!(!rx_match("\\d+", "a１２３"));
        assert!(!rx_match("\\w+", "あいう"));
        assert!(rx_match("\\s", "a b"));
        assert!(!rx_match("\\s", "a　b"));
        assert!(rx_match("a\\x20b", "a b"));
    }

    #[test]
    fn path_rules_1_8_unicode_property_is_rejected() {
        assert_eq!(rx("\\p{L}").unwrap_err(), PatternError::Invalid);
        assert_eq!(rx("(").unwrap_err(), PatternError::Invalid);
        assert_eq!(rx("[a-").unwrap_err(), PatternError::Invalid);
        assert_eq!(rx("*a").unwrap_err(), PatternError::Invalid);
    }

    #[test]
    fn path_rules_1_9_and_1_10_regex_case_and_normalization() {
        assert!(rx_match("exe$", "SETUP.EXE"));
        assert!(rx_match("\\.(exe|lnk)$", "a.LNK"));
        assert!(!rx_match("É", "é"));
        assert!(!rx_match("ＡＢＣ", "ａｂｃ"));
        assert!(!rx_match("あ", "ア"));
        assert!(rx_match("^.$", "𠮷"));
        assert!(!rx_match("^.$", "ab"));
        assert!(rx_match("a b", "a b"));
        assert!(!rx_match("a b", "ab"));
    }

    #[test]
    fn path_rules_1_9_flags_that_restore_case_sensitivity_are_rejected() {
        for s in [
            "(?-i)a", "(?i-i)a", "(?-i:a)", "(?s-i)a", "x(?-i)", "(?m-i:a)",
        ] {
            assert_eq!(rx(s).unwrap_err(), PatternError::Invalid, "{s}");
        }
        // 受け入れるもの: `i` を有効にする、別のフラグを外す、エスケープされた括弧。
        for s in ["(?i)a", "(?s)a", "(?-s)a", "\\(?-i\\)", "(?i:a)"] {
            assert!(rx(s).is_ok(), "{s}");
        }
        assert!(rx_match("(?i)ABC", "abc"));
    }

    #[test]
    fn path_rules_7_3_length_limit_counts_chars() {
        let ok = "a".repeat(1_024);
        let long = "a".repeat(1_025);
        assert!(Pattern::compile(PatternKind::Wildcard, &ok, &limits()).is_ok());
        assert_eq!(
            Pattern::compile(PatternKind::Wildcard, &long, &limits()).unwrap_err(),
            PatternError::TooLong
        );
        assert_eq!(
            Pattern::compile(PatternKind::Regex, &long, &limits()).unwrap_err(),
            PatternError::TooLong
        );
        // 1,024 文字のサロゲート ペア（バイト数は 4,096）は、受理する。
        let wide = "𠮷".repeat(1_024);
        assert!(Pattern::compile(PatternKind::Wildcard, &wide, &limits()).is_ok());
    }

    #[test]
    fn path_rules_7_4_size_and_nest_limits() {
        assert_eq!(rx("(a{100}){100}").unwrap_err(), PatternError::Invalid);
        assert!(rx("[a-z]{500}").is_ok());
        let nest = |n: usize| format!("{}a{}", "(".repeat(n), ")".repeat(n));
        assert!(rx(&nest(50)).is_ok());
        assert_eq!(rx(&nest(51)).unwrap_err(), PatternError::Invalid);
    }

    #[test]
    fn path_rules_8_1_pathological_regex_is_linear() {
        let p = rx("(a*)*b").unwrap();
        let text = "a".repeat(50_000);
        let start = std::time::Instant::now();
        assert!(!p.is_match(&text));
        assert!(
            start.elapsed().as_millis() < 3000,
            "too slow: {:?}",
            start.elapsed()
        );
        let q = rx("(x+x+)+y").unwrap();
        assert!(!q.is_match(&"x".repeat(50_000)));
    }

    #[test]
    fn path_rules_thread_local_clone_gives_same_results() {
        let p = rx("^foo\\d+$").unwrap();
        let c = p.thread_local_clone();
        for t in ["foo1", "FOO22", "foo", "xfoo1"] {
            assert_eq!(p.is_match(t), c.is_match(t), "{t}");
        }
        assert_eq!(c.source(), p.source());
        let w = Pattern::compile(PatternKind::Wildcard, "*.TXT", &limits()).unwrap();
        assert!(w.thread_local_clone().is_match("a.txt"));
    }

    // PoC-03 の意味の確認の事例のうち、ワイルドカード（W）と正規表現（R、AND なし）を移した。
    // 部分一致（P）と AND（A）は、`search` の検索語の解釈の試験が持つ。 W27 は、パターンに AND がないため、期待を逆にした。
    #[test]
    fn path_rules_poc03_wildcard_cases() {
        let cases: &[(&str, &str, bool)] = &[
            ("*.exe", "setup.exe", true),
            ("*.exe", "SETUP.EXE", true),
            ("*.exe", "setup.exe.txt", false),
            ("setup", "setup.exe", false),
            ("?", "a", true),
            ("?", "あ", true),
            ("?", "𠮷", true),
            ("?", "ab", false),
            ("?", "", false),
            ("a?c", "a𠮷c", true),
            ("*", "", true),
            ("a*b*c", "aXXbYYc", true),
            ("a*b*c", "abc", true),
            ("a*b*c", "acb", false),
            ("*foo*", "xxFOOyy", true),
            ("ＡＢＣ*", "abc.txt", false),
            ("ａ*", "A.txt", false),
            ("あ*", "ア.txt", false),
            ("ア*", "ア.txt", true),
            ("*foo*", "dir\\sub\\foo.txt", true),
            ("dir*foo.txt", "dir\\sub\\foo.txt", true),
            ("a.b", "aXb", false),
            ("a.b", "a.b", true),
            ("a[1]", "a[1]", true),
            ("Report*", "report_2024.pdf", true),
            ("É*", "é.txt", false),
            ("a b", "a b", true),
        ];
        for (p, t, want) in cases {
            let pat = Pattern::compile(PatternKind::Wildcard, p, &limits()).unwrap();
            assert_eq!(pat.is_match(t), *want, "wildcard {p:?} vs {t:?}");
        }
    }

    #[test]
    fn path_rules_poc03_regex_cases() {
        let cases: &[(&str, &str, Option<bool>)] = &[
            ("exe$", "SETUP.EXE", Some(true)),
            ("^foo", "foobar", Some(true)),
            ("^foo", "xfoo", Some(false)),
            ("foo.*bar", "FOO--BAR", Some(true)),
            ("\\d+", "a123", Some(true)),
            ("\\d+", "a１２３", Some(false)),
            ("\\w+", "あいう", Some(false)),
            ("\\s", "a b", Some(true)),
            ("\\s", "a　b", Some(false)),
            ("\\p{L}", "abc", None),
            ("(", "a", None),
            ("[a-", "a", None),
            ("*a", "a", None),
            ("^.$", "𠮷", Some(true)),
            ("^.$", "ab", Some(false)),
            ("ＡＢＣ", "ａｂｃ", Some(false)),
            ("a b", "a b", Some(true)),
            ("a b", "ab", Some(false)),
            ("a\\x20b", "a b", Some(true)),
            ("É", "é", Some(false)),
            ("^$", "", Some(true)),
            ("\\.(exe|lnk)$", "a.LNK", Some(true)),
            ("", "anything", Some(true)),
            ("あ", "ア", Some(false)),
        ];
        for (p, t, want) in cases {
            match (rx(p), want) {
                (Ok(pat), Some(w)) => assert_eq!(pat.is_match(t), *w, "regex {p:?} vs {t:?}"),
                (Err(PatternError::Invalid), None) => {}
                (other, w) => panic!("regex {p:?}: {other:?} / {w:?}"),
            }
        }
    }

    /// 一致した部分: 複数、空の一致の除外、上限、ワイルドカードは空（`ui/14.6`）。
    #[test]
    fn ui_14_6_find_ranges_returns_non_empty_matches_up_to_the_cap() {
        let r = rx("ab").unwrap();
        assert_eq!(r.find_ranges("xabyabz"), vec![1..3, 4..6]);
        assert!(r.find_ranges("xyz").is_empty());
        // 空の一致（`x*`）は含めず、止まる。
        let empty = rx("x*").unwrap();
        assert_eq!(empty.find_ranges("aaxxa"), vec![2..4]);
        assert!(empty.find_ranges("").is_empty());
        // 日本語の文字の境界で止まる。
        assert_eq!(rx("い*").unwrap().find_ranges("あいい"), vec![3..9]);
        // 上限は 16 個。
        let many = "a".repeat(40);
        let found = rx("a").unwrap().find_ranges(&many);
        assert_eq!(found.len(), MAX_FIND_RANGES);
        assert_eq!(found.last(), Some(&(15..16)));
        // 大文字小文字を区別しない（`search` の照合と同じ）。
        assert_eq!(rx("AB").unwrap().find_ranges("xaBy"), vec![1..3]);
        // ワイルドカードは、一致した部分を持たない。
        let w = Pattern::compile(PatternKind::Wildcard, "a*", &limits()).unwrap();
        assert!(w.find_ranges("abc").is_empty());
    }

    /// `^` は、文字列の先頭だけに一致する（`find_at` の開始位置が、先頭の判定を変えない）。
    #[test]
    fn ui_14_6_find_ranges_anchor_matches_only_at_the_start() {
        assert_eq!(rx("^a").unwrap().find_ranges("aaa"), vec![0..1]);
        assert_eq!(rx("a$").unwrap().find_ranges("aaa"), vec![2..3]);
    }

    /// 装飾の規則の上限: 128 文字、コンパイル後 16 KiB、入れ子 20（`ui/14.14`）。
    #[test]
    fn ui_14_14_decor_rule_limits_are_smaller_than_the_search_defaults() {
        let l = PatternLimits::decor_rule();
        assert!(Pattern::compile(PatternKind::Regex, &"a".repeat(128), &l).is_ok());
        assert_eq!(
            Pattern::compile(PatternKind::Regex, &"a".repeat(129), &l).unwrap_err(),
            PatternError::TooLong
        );
        let nested = format!("{}a{}", "(".repeat(21), ")".repeat(21));
        assert_eq!(
            Pattern::compile(PatternKind::Regex, &nested, &l).unwrap_err(),
            PatternError::Invalid
        );
        let nested20 = format!("{}a{}", "(".repeat(20), ")".repeat(20));
        assert!(Pattern::compile(PatternKind::Regex, &nested20, &l).is_ok());
        assert_eq!(
            Pattern::compile(PatternKind::Regex, "(?-i)a", &l).unwrap_err(),
            PatternError::Invalid
        );
        assert!(Pattern::compile(PatternKind::Regex, "a{200}", &l).is_ok());
        assert_eq!(
            Pattern::compile(PatternKind::Regex, "[a-z]{500}", &l).unwrap_err(),
            PatternError::Invalid
        );
    }
}
