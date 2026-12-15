//! 検索語の解釈（`search/1.1`〜`1.4`、`1.7`、`2.7`、`2.10`）。
//!
//! 部分一致とワイルドカードは、半角スペース（U+0020）だけで語に区切り、空の語を作らない。 全角スペースは通常の文字である。
//! 正規表現は、`regex_and` が無効なら、検索語の全体を 1 つの語にし、有効なら、半角スペースで区切る。

use super::config::SearchConfig;
use super::mode::Mode;

/// 検索語を、実行せずに拒否する理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryError {
    /// 文字数が上限を超えた。
    TooLong,
    /// 語の数が上限を超えた（正規表現の AND）。
    TooManyTerms,
    /// パターンの構文の誤り、または複雑すぎる。
    InvalidPattern,
}

/// 解釈済みの検索語。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    /// 入力された検索語。
    pub raw: String,
    /// 語。 空なら、すべての項目に一致する。
    pub terms: Vec<String>,
    /// モード。
    pub mode: Mode,
}

/// 同じ語を、最初の 1 つだけ残して除く（順序を保つ）。 同じ語の AND は、1 語と同じ結果になるため、照合の回数を減らす
/// （全体レビュー S17、SRCH-04）。
fn dedup_terms(terms: Vec<String>) -> Vec<String> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    terms
        .into_iter()
        .filter(|t| seen.insert(t.clone()))
        .collect()
}

/// 半角スペースだけで区切る。 連続、先頭、末尾のスペースから、空の語を作らない。 同じ語は、1 つにする。
#[must_use]
pub fn split_spaces(raw: &str) -> Vec<String> {
    dedup_terms(
        raw.split(' ')
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// `chars[open]` が `[` のとき、対応する `]` の位置。 閉じなければ `None`。
/// `[` の直後の `]`（`^` があれば、その後）は、文字クラスの一部。 `\` の次の 1 文字は、閉じる記号にならない。
/// 内側の `[`（入れ子の文字クラスと、`[:digit:]` の POSIX 文字クラス）は、対応する `]` までを、内側として数える。
fn class_end(chars: &[char], open: usize) -> Option<usize> {
    let mut i = open + 1;
    if chars.get(i) == Some(&'^') {
        i += 1;
    }
    if chars.get(i) == Some(&']') {
        i += 1;
    }
    let mut depth = 1usize;
    while let Some(&c) = chars.get(i) {
        match c {
            '\\' => i += 2,
            '[' => {
                depth += 1;
                i += 1;
            }
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

/// 半角スペースで区切る。 `[ ]`（文字クラス）の内側のスペースは、区切りにしない。
/// `\` の次の 1 文字は、区切りにも括弧にもならない。 同じ語は、1 つにする。
#[must_use]
pub fn split_spaces_bracket_aware(raw: &str) -> Vec<String> {
    dedup_terms(split_bracket_aware(raw))
}

fn split_bracket_aware(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut terms: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut i = 0usize;
    while let Some(&c) = chars.get(i) {
        match c {
            '\\' => {
                cur.push(c);
                if let Some(&n) = chars.get(i + 1) {
                    cur.push(n);
                }
                i += 2;
            }
            '[' => match class_end(&chars, i) {
                Some(end) => {
                    cur.extend(chars.get(i..=end).unwrap_or(&[]));
                    i = end + 1;
                }
                None => {
                    cur.push(c);
                    i += 1;
                }
            },
            ' ' => {
                if !cur.is_empty() {
                    terms.push(std::mem::take(&mut cur));
                }
                i += 1;
            }
            _ => {
                cur.push(c);
                i += 1;
            }
        }
    }
    if !cur.is_empty() {
        terms.push(cur);
    }
    terms
}

/// 検索語を解釈する。
///
/// # Errors
/// 文字数の超過は [`QueryError::TooLong`]、語の数の超過（正規表現の AND）は [`QueryError::TooManyTerms`]。
pub fn parse_query(raw: &str, mode: Mode, cfg: &SearchConfig) -> Result<Query, QueryError> {
    if raw.chars().count() > cfg.max_query_chars {
        return Err(QueryError::TooLong);
    }
    let terms = match mode {
        Mode::Substring | Mode::Wildcard => split_spaces(raw),
        Mode::Regex if !cfg.regex_and => {
            if raw.is_empty() {
                Vec::new()
            } else {
                vec![raw.to_string()]
            }
        }
        Mode::Regex => {
            let t = if cfg.regex_and_bracket {
                split_spaces_bracket_aware(raw)
            } else {
                split_spaces(raw)
            };
            if t.len() > cfg.regex_and_max_terms {
                return Err(QueryError::TooManyTerms);
            }
            t
        }
    };
    Ok(Query {
        raw: raw.to_string(),
        terms,
        mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> SearchConfig {
        SearchConfig::default()
    }

    fn terms(raw: &str, mode: Mode, c: &SearchConfig) -> Vec<String> {
        parse_query(raw, mode, c).unwrap().terms
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn search_1_2_spaces_never_make_empty_terms() {
        for mode in [Mode::Substring, Mode::Wildcard] {
            assert_eq!(terms("ab cd", mode, &cfg()), s(&["ab", "cd"]));
            assert_eq!(terms("  ab   cd  ", mode, &cfg()), s(&["ab", "cd"]));
            assert!(terms("", mode, &cfg()).is_empty());
            assert!(terms("     ", mode, &cfg()).is_empty());
        }
    }

    #[test]
    fn search_1_3_full_width_space_is_an_ordinary_character() {
        assert_eq!(
            terms("ab\u{3000}cd", Mode::Substring, &cfg()),
            s(&["ab\u{3000}cd"])
        );
        assert_eq!(terms("\u{3000}", Mode::Wildcard, &cfg()), s(&["\u{3000}"]));
    }

    #[test]
    fn search_1_7_length_limit_counts_chars_and_is_inclusive() {
        let c = cfg();
        assert!(parse_query(&"a".repeat(1024), Mode::Substring, &c).is_ok());
        assert_eq!(
            parse_query(&"a".repeat(1025), Mode::Substring, &c).unwrap_err(),
            QueryError::TooLong
        );
        assert!(parse_query(&"𠮷".repeat(1024), Mode::Regex, &c).is_ok());
        assert_eq!(
            parse_query(&"𠮷".repeat(1025), Mode::Regex, &c).unwrap_err(),
            QueryError::TooLong
        );
        let small = SearchConfig {
            max_query_chars: 3,
            ..SearchConfig::default()
        };
        assert!(parse_query("abc", Mode::Wildcard, &small).is_ok());
        assert_eq!(
            parse_query("abcd", Mode::Wildcard, &small).unwrap_err(),
            QueryError::TooLong
        );
    }

    #[test]
    fn search_2_4_regex_without_and_keeps_the_whole_query_as_one_term() {
        let c = cfg();
        assert_eq!(terms("a b  c", Mode::Regex, &c), s(&["a b  c"]));
        assert_eq!(terms(" a ", Mode::Regex, &c), s(&[" a "]));
        assert!(terms("", Mode::Regex, &c).is_empty());
    }

    /// 同じ語の繰り返しは 1 語にする。 順序は、最初の出現のまま（全体レビュー S17）。
    #[test]
    fn search_1_2_repeated_terms_are_removed_keeping_the_first_occurrence() {
        assert_eq!(split_spaces("a b a  c b"), s(&["a", "b", "c"]));
        assert_eq!(split_spaces("A a"), s(&["A", "a"]));
    }

    #[test]
    fn search_2_5_regex_and_splits_by_spaces_and_limits_the_number_of_terms() {
        let c = SearchConfig {
            regex_and: true,
            ..SearchConfig::default()
        };
        assert_eq!(terms(" foo  bar ", Mode::Regex, &c), s(&["foo", "bar"]));
        assert_eq!(terms("a\\x20b c", Mode::Regex, &c), s(&["a\\x20b", "c"]));
        assert!(parse_query("a b c d e f g h", Mode::Regex, &c).is_ok());
        assert_eq!(
            parse_query("a b c d e f g h i", Mode::Regex, &c).unwrap_err(),
            QueryError::TooManyTerms
        );
        // 部分一致とワイルドカードには、語の数の上限がない。
        assert_eq!(terms("a b c d e f g h i", Mode::Substring, &c).len(), 9);
    }

    #[test]
    fn search_2_10_spaces_inside_brackets_are_kept_when_enabled() {
        let c = SearchConfig {
            regex_and: true,
            regex_and_bracket: true,
            ..SearchConfig::default()
        };
        assert_eq!(terms("[a b] c", Mode::Regex, &c), s(&["[a b]", "c"]));
        assert_eq!(terms("[]a b] c", Mode::Regex, &c), s(&["[]a b]", "c"]));
        assert_eq!(terms("[^ ] x", Mode::Regex, &c), s(&["[^ ]", "x"]));
        assert_eq!(terms("[^]a b] x", Mode::Regex, &c), s(&["[^]a b]", "x"]));
        // `\` の次の 1 文字は、括弧にも、区切りにもならない。
        assert_eq!(terms("\\[ a] b", Mode::Regex, &c), s(&["\\[", "a]", "b"]));
        assert_eq!(terms("a\\ b", Mode::Regex, &c), s(&["a\\ b"]));
        assert_eq!(terms("[a\\] b] c", Mode::Regex, &c), s(&["[a\\] b]", "c"]));
        assert_eq!(terms("[\\] b] c", Mode::Regex, &c), s(&["[\\] b]", "c"]));
        // 閉じない `[` は、特別に扱わない。
        assert_eq!(terms("[a b", Mode::Regex, &c), s(&["[a", "b"]));
        // 無効のとき（既定）は、括弧の内側でも区切る。
        let off = SearchConfig {
            regex_and: true,
            ..SearchConfig::default()
        };
        assert_eq!(terms("[a b] c", Mode::Regex, &off), s(&["[a", "b]", "c"]));
    }

    #[test]
    fn search_2_10_bracket_splitting_never_panics_and_never_loses_characters() {
        let alphabet = ['[', ']', '\\', ' ', 'a', '^'];
        let mut inputs: Vec<String> = vec![String::new()];
        for _ in 0..6 {
            let mut next = Vec::new();
            for s in &inputs {
                for c in alphabet {
                    next.push(format!("{s}{c}"));
                }
            }
            inputs = next;
        }
        for raw in &inputs {
            let got = split_bracket_aware(raw);
            let joined: String = got.concat();
            let without_spaces: String = raw.chars().filter(|&c| c != ' ').collect();
            // 区切りのスペースを除いた文字は、保たれる（クラスの内側のスペースが残る分、結合した結果は長いことがある）。
            assert!(
                joined.chars().filter(|&c| c != ' ').collect::<String>() == without_spaces,
                "{raw:?}"
            );
            assert!(got.iter().all(|t| !t.is_empty()));
        }
    }

    /// POSIX 文字クラス（`[:digit:]`）と入れ子の文字クラスを、1 つの語として扱う（全体レビュー SRCH-04）。
    #[test]
    fn search_2_5_bracket_aware_split_keeps_nested_and_posix_classes_in_one_term() {
        assert_eq!(
            split_spaces_bracket_aware("[[:digit:] a] foo"),
            vec!["[[:digit:] a]", "foo"]
        );
        assert_eq!(
            split_spaces_bracket_aware("[a[b c]d] e"),
            vec!["[a[b c]d]", "e"]
        );
        // 閉じない `[` は、これまでどおり、その文字だけ。
        assert_eq!(split_spaces_bracket_aware("[a b"), vec!["[a", "b"]);
        // `\` の次の `]` は、閉じない。
        assert_eq!(
            split_spaces_bracket_aware("[a\\] b] c"),
            vec!["[a\\] b]", "c"]
        );
    }

    /// 同じ語の AND は、1 語と同じ結果のため、重複を除く（`[ ]` の識別も同じ。 全体レビュー SRCH-04）。
    #[test]
    fn search_2_5_bracket_aware_split_removes_duplicate_terms_in_order() {
        assert_eq!(
            split_spaces_bracket_aware("a a [x y] b [x y] a"),
            vec!["a", "[x y]", "b"]
        );
        assert_eq!(split_spaces_bracket_aware(""), Vec::<String>::new());
    }
}
