//! 出力する文字列の、個人を特定できる部分の置き換え（`nfr/10.7`）。
//!
//! ユーザー名、コンピューター名、ユーザー プロファイル配下のパスを、固定の語に置き換える。 大文字と小文字（Unicode の小文字化）を区別せず、
//! `\` と `/` の違いを吸収する。 置き換えた文字列は、再び走査しない（1 回の走査で、長い語を優先する）。
//! 区切りを含まない語は、前後の文字の条件を満たす位置だけを置き換える（2 バイトの語は、前後が英数字、`_`、非 ASCII の文字でない位置。 3 バイト以上の語は、前後が ASCII の英字でない位置。 無関係な語の一部を壊さないため）。

/// この長さ（バイト）以上の語は、区切りを含めば、位置を問わず置き換える（区切りを含まなければ、前後が英字でない位置）。 これより短い語は、語の境界の位置だけを置き換える。
pub const MIN_NEEDLE_BYTES: usize = 3;
/// これより短い語（1 バイト）は、置き換えない（`a` のような語が、文章の中の無関係な位置に一致するため）。
pub const MIN_WORD_NEEDLE_BYTES: usize = 2;

/// 規則の一致の位置の条件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Boundary {
    /// 位置を問わず置き換える（区切りを含む、パスの規則）。
    Any,
    /// 前後が、英数字、`_`、非 ASCII の文字でない位置だけを置き換える（2 バイトの語。 無関係な語の一部を壊さないため）。
    Word,
    /// 前後が、ASCII の英字でない位置だけを置き換える（3 バイト以上の、区切りを含まない語。 ユーザー名、コンピューター名）。
    /// `win` が、`Windows` の一部を置き換えない。 `alice2`、`alice_pc` のような、ユーザー名に続く数字と `_` は、置き換える。
    Letter,
}

/// 置き換えの 1 つの規則。
#[derive(Clone, Debug)]
struct Rule {
    /// 正規化した検索語（1 文字ずつ）。
    needle: Vec<char>,
    /// 置き換え後の語。
    replacement: String,
    /// 一致する位置の条件。
    boundary: Boundary,
}

/// 置き換えの規則の一覧。
#[derive(Clone, Debug, Default)]
pub struct Redactor {
    /// 検索語の長い順。
    rules: Vec<Rule>,
}

/// 1 文字を比較用に正規化する（小文字にする。 `/` を `\` に）。 文字数を変えない（大文字の小文字化で複数の文字になる場合は、
/// 先頭の 1 文字）。 ASCII 以外の文字（`É` と `é`）も、同じ文字として扱う（全体レビュー CFG-03）。
fn fold(c: char) -> char {
    if c == '/' {
        '\\'
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

fn normalize(s: &str) -> Vec<char> {
    s.chars().map(fold).collect()
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii()
}

impl Redactor {
    /// 規則から作る。 `(置き換える対象, 置き換え後の語)`。 空の対象と、1 バイトの対象は、無視する。
    #[must_use]
    pub fn new(pairs: &[(String, String)]) -> Self {
        let mut rules: Vec<Rule> = pairs
            .iter()
            .map(|(from, to)| (from.trim_end_matches(['\\', '/']), to))
            .filter(|(from, _)| from.len() >= MIN_WORD_NEEDLE_BYTES)
            .map(|(from, to)| {
                let needle = normalize(from);
                let boundary = if from.len() < MIN_NEEDLE_BYTES {
                    Boundary::Word
                } else if needle.contains(&'\\') {
                    Boundary::Any
                } else {
                    Boundary::Letter
                };
                Rule {
                    needle,
                    replacement: to.clone(),
                    boundary,
                }
            })
            .collect();
        rules.sort_by_key(|r| std::cmp::Reverse(r.needle.len()));
        Self { rules }
    }

    /// 位置 `at`（文字の添字）に、規則が一致するか。
    fn matches_at(norm: &[char], at: usize, rule: &Rule) -> bool {
        if !norm[at..].starts_with(&rule.needle) {
            return false;
        }
        let blocked: fn(char) -> bool = match rule.boundary {
            Boundary::Any => return true,
            Boundary::Word => is_word_char,
            Boundary::Letter => |c| c.is_ascii_alphabetic(),
        };
        let before_ok = at == 0 || !blocked(norm[at - 1]);
        let after_ok = norm
            .get(at + rule.needle.len())
            .is_none_or(|&c| !blocked(c));
        before_ok && after_ok
    }

    /// 文字列の、該当する部分を置き換える。
    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        if self.rules.is_empty() {
            return text.to_string();
        }
        let norm = normalize(text);
        // 文字の添字から、元の文字列のバイト位置へ。
        let mut offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        offsets.push(text.len());
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        let mut copied = 0;
        while at < norm.len() {
            match self.rules.iter().find(|r| Self::matches_at(&norm, at, r)) {
                Some(rule) => {
                    out.push_str(&text[copied..offsets[at]]);
                    out.push_str(&rule.replacement);
                    at += rule.needle.len();
                    copied = offsets[at];
                }
                None => at += 1,
            }
        }
        out.push_str(&text[copied..]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(pairs: &[(&str, &str)]) -> Redactor {
        let v: Vec<(String, String)> = pairs
            .iter()
            .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
            .collect();
        Redactor::new(&v)
    }

    /// `nfr/10.7`: 長い対象を先に置き換える（プロファイルの中の `AppData\Local` は、`%LOCALAPPDATA%` になる）。
    #[test]
    fn nfr_10_7_longer_rules_win_and_replacements_are_not_rescanned() {
        let r = rules(&[
            (r"C:\Users\alice", "%USERPROFILE%"),
            (r"C:\Users\alice\AppData\Local", "%LOCALAPPDATA%"),
            ("alice", "<user>"),
        ]);
        assert_eq!(
            r.apply(r"open C:\Users\alice\AppData\Local\Furler\furler.log by alice"),
            r"open %LOCALAPPDATA%\Furler\furler.log by <user>"
        );
        assert_eq!(r.apply(r"C:\Users\alice\Desktop"), r"%USERPROFILE%\Desktop");
        // 置き換えた語に含まれる語を、再び置き換えない。
        let r = rules(&[("user", "<user>")]);
        assert_eq!(r.apply("user user"), "<user> <user>");
    }

    #[test]
    fn nfr_10_7_case_and_separators_are_ignored_when_matching() {
        let r = rules(&[
            (r"C:\Users\Alice", "%USERPROFILE%"),
            ("PC-ALICE", "<computer>"),
        ]);
        assert_eq!(
            r.apply("c:/users/alice/x pc-alice"),
            "%USERPROFILE%/x <computer>"
        );
        assert_eq!(r.apply(r"\\?\C:\USERS\ALICE\x"), r"\\?\%USERPROFILE%\x");
        // 末尾の区切りを持つ対象も、同じ位置に一致する。
        let r = rules(&[(r"C:\Users\Alice\", "%USERPROFILE%")]);
        assert_eq!(r.apply(r"C:\Users\Alice\x"), r"%USERPROFILE%\x");
    }

    #[test]
    fn nfr_10_7_empty_and_one_byte_rules_are_ignored() {
        let r = rules(&[("", "<empty>"), ("a", "<short>"), (r"\", "<sep>")]);
        assert_eq!(r.apply("a a\\b"), "a a\\b");
        assert_eq!(Redactor::default().apply("keep"), "keep");
        // 3 バイト以上の、区切りを含まない語は、前後が英字でない位置を置き換える。
        let r = rules(&[("abc", "<x>")]);
        assert_eq!(r.apply("zabcz"), "zabcz");
        assert_eq!(r.apply("1abc2 abc_x (abc)"), "1<x>2 <x>_x (<x>)");
    }

    /// 2 バイトの語は、前後が語を構成する文字でない位置だけを置き換える（`H1` は、`H1`、`(h1)` を置き換え、`H10`、`xh1`、`h1x` は、そのまま）。
    #[test]
    fn nfr_10_7_two_byte_names_are_replaced_only_as_whole_words() {
        let r = rules(&[("H1", "<computer>")]);
        assert_eq!(r.apply("H1"), "<computer>");
        assert_eq!(
            r.apply("host h1 (H1) \\\\H1\\x"),
            "host <computer> (<computer>) \\\\<computer>\\x"
        );
        assert_eq!(
            r.apply("H10 xh1 h1x h1_ _h1 9h1 日h1"),
            "H10 xh1 h1x h1_ _h1 9h1 日h1"
        );
        assert_eq!(r.apply("h1 h1"), "<computer> <computer>");
        // 語の境界が、行頭と行末でも成り立つ。
        assert_eq!(r.apply("h1\nh1"), "<computer>\n<computer>");
        // 長い規則は、短い規則より先に一致する（`h1` が、長い語の一部を壊さない）。
        let r = rules(&[("H1", "<c>"), ("C:\\Users\\h1", "%USERPROFILE%")]);
        assert_eq!(r.apply("C:\\Users\\h1\\x h1"), "%USERPROFILE%\\x <c>");
    }

    #[test]
    fn nfr_10_7_non_ascii_text_is_kept_intact() {
        let r = rules(&[("太郎さん", "<user>"), ("alice", "<user>")]);
        assert_eq!(
            r.apply("日本語 太郎さん と Alice の ö"),
            "日本語 <user> と <user> の ö"
        );
        // 一致しない非 ASCII の文字列は、そのまま。
        assert_eq!(r.apply("ÀÉ"), "ÀÉ");
    }

    /// 全体レビュー CFG-03: 3 文字のユーザー名が、レポートの定型文（`Windows`、`ui.window.backdrop`）を壊さない。
    #[test]
    fn nfr_10_7_a_short_user_name_does_not_break_words_of_the_report() {
        let r = rules(&[("win", "<user>")]);
        assert_eq!(
            r.apply("- OS: Windows 11 Pro、ui.window.backdrop、user win"),
            "- OS: Windows 11 Pro、ui.window.backdrop、user <user>"
        );
        assert_eq!(r.apply(r"C:\Users\win\x"), r"C:\Users\<user>\x");
    }

    /// 全体レビュー CFG-03: ASCII 以外の大文字と小文字（`É` と `é`）を区別せず、置き換えの前後の文字を壊さない。
    #[test]
    fn nfr_10_7_non_ascii_case_is_folded_and_offsets_stay_correct() {
        let r = rules(&[("Éric", "<user>"), (r"C:\Users\Éric", "%USERPROFILE%")]);
        assert_eq!(
            r.apply(r"日本 éRIC と C:\Users\éric\ö ÉRIC"),
            r"日本 <user> と %USERPROFILE%\ö <user>"
        );
        // 文字数が変わる大文字（`İ`）でも、位置がずれない。
        let r = rules(&[("abc", "<x>")]);
        assert_eq!(r.apply("İ abc İ"), "İ <x> İ");
    }
}
