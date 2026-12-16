//! モード別の照合器（`search/1.5`、`1.6`、`2.2`〜`2.5`、`2.8`、`2.9`）。
//!
//! 照合の対象の文字列は、ASCII の大文字を小文字にした UTF-8（インデックスの名前の領域と同じ）である。
//! 部分一致は、小文字にした語を `memmem` で探す。 ワイルドカードと正規表現は、`path-rules` の `Pattern` だけで照合する
//! （独自の構文を持たない。 `search/2.9`）。 文字を正規化しない。

use super::mode::Mode;
use super::query::{Query, QueryError};
use crate::rules::pattern::{Pattern, PatternError, PatternKind, PatternLimits};
use memchr::memmem::Finder;
use std::ops::Range;

#[derive(Clone, Debug)]
enum Kind {
    /// 語がない。 すべてに一致する。
    Empty,
    /// 部分一致。 小文字にした語（UTF-8 のバイト列）と、その探索器。
    Substring {
        needles: Vec<Vec<u8>>,
        finders: Vec<Finder<'static>>,
    },
    /// ワイルドカードまたは正規表現。 すべてのパターンに一致したとき、一致。
    Patterns(Vec<Pattern>),
}

/// 検索語を照合する器。
#[derive(Clone, Debug)]
pub struct Matcher {
    kind: Kind,
}

impl Matcher {
    /// 解釈済みの検索語から作る。
    ///
    /// # Errors
    /// ワイルドカードまたは正規表現のパターンが、不正なとき [`QueryError::InvalidPattern`]。 文字数の上限を超えたとき [`QueryError::TooLong`]。
    pub fn build(q: &Query) -> Result<Self, QueryError> {
        if q.terms.is_empty() {
            return Ok(Self { kind: Kind::Empty });
        }
        match q.mode {
            Mode::Substring => {
                // 大文字小文字だけが違う語は、同じ語である（照合の回数を減らす。 順序は保つ。 全体レビュー SRCH-17）。
                let mut needles: Vec<Vec<u8>> = Vec::with_capacity(q.terms.len());
                for t in &q.terms {
                    let lowered = t.to_ascii_lowercase().into_bytes();
                    if !needles.contains(&lowered) {
                        needles.push(lowered);
                    }
                }
                let finders = needles
                    .iter()
                    .map(|n| Finder::new(n).into_owned())
                    .collect();
                Ok(Self {
                    kind: Kind::Substring { needles, finders },
                })
            }
            Mode::Wildcard | Mode::Regex => {
                let kind = if q.mode == Mode::Wildcard {
                    PatternKind::Wildcard
                } else {
                    PatternKind::Regex
                };
                let limits = PatternLimits::default();
                let patterns = q
                    .terms
                    .iter()
                    .map(|t| {
                        Pattern::compile(kind, t, &limits).map_err(|e| match e {
                            PatternError::TooLong => QueryError::TooLong,
                            _ => QueryError::InvalidPattern,
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Self {
                    kind: Kind::Patterns(patterns),
                })
            }
        }
    }

    /// 語がない（すべてに一致する）か。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self.kind, Kind::Empty)
    }

    /// スレッドごとの複製。 正規表現は、作り直す（共有しても速くならない）。
    #[must_use]
    pub fn thread_local_clone(&self) -> Self {
        match &self.kind {
            Kind::Patterns(p) => Self {
                kind: Kind::Patterns(p.iter().map(Pattern::thread_local_clone).collect()),
            },
            other => Self {
                kind: other.clone(),
            },
        }
    }

    /// 文字列の全体に対する照合（名前、またはパス）。 文字列は、ASCII を小文字にしたもの。
    #[must_use]
    pub fn matches_text(&self, text: &str) -> bool {
        match &self.kind {
            Kind::Empty => true,
            Kind::Substring { finders, .. } => {
                finders.iter().all(|f| f.find(text.as_bytes()).is_some())
            }
            Kind::Patterns(p) => p.iter().all(|x| x.is_match(text)),
        }
    }

    /// 検索語に一致した部分（`text` のバイトの範囲）。 空でなく、前から並び、重なりと隣り合う範囲は併合する。
    ///
    /// 部分一致は、語ごとのすべての出現。 正規表現は、パターンごとの一致（`Pattern::find_ranges`）。
    /// ワイルドカード（全体に一致する）と、語がない検索は、空を返す。 照合は、検索と同じ ASCII を小文字にした文字列で行う
    /// （バイトの長さが変わらないため、範囲は、`text` のものと同じである）。
    #[must_use]
    pub fn hit_ranges(&self, text: &str) -> Vec<Range<usize>> {
        // 語がない検索は、小文字にした複製を作らず、空を返す。
        if matches!(self.kind, Kind::Empty) {
            return Vec::new();
        }
        let lowered = text.to_ascii_lowercase();
        let mut ranges: Vec<Range<usize>> = match &self.kind {
            Kind::Empty => Vec::new(),
            Kind::Substring { needles, finders } => finders
                .iter()
                .zip(needles)
                .flat_map(|(finder, needle)| {
                    finder
                        .find_iter(lowered.as_bytes())
                        .map(|start| start..start + needle.len())
                })
                .collect(),
            Kind::Patterns(patterns) => patterns
                .iter()
                .flat_map(|p| p.find_ranges(&lowered))
                .collect(),
        };
        merge_ranges(&mut ranges);
        ranges
    }

    /// 部分一致の、小文字にした語（走査の最適化に使う）。 部分一致でなければ `None`。
    #[must_use]
    pub fn substring_needles(&self) -> Option<&[Vec<u8>]> {
        match &self.kind {
            Kind::Substring { needles, .. } => Some(needles),
            _ => None,
        }
    }

    /// 部分一致の探索器（`substring_needles` と同じ順）。
    #[must_use]
    pub fn substring_finders(&self) -> Option<&[Finder<'static>]> {
        match &self.kind {
            Kind::Substring { finders, .. } => Some(finders),
            _ => None,
        }
    }

    /// 語の数。
    #[must_use]
    pub fn term_count(&self) -> usize {
        match &self.kind {
            Kind::Empty => 0,
            Kind::Substring { needles, .. } => needles.len(),
            Kind::Patterns(p) => p.len(),
        }
    }
}

/// 範囲を、始まりの順に並べ、重なる範囲と隣り合う範囲を 1 つにする。
fn merge_ranges(ranges: &mut Vec<Range<usize>>) {
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for r in ranges.drain(..) {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    *ranges = merged;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::config::{RegexAnd, SearchConfig};
    use crate::search::query::parse_query;

    fn build(raw: &str, mode: Mode, cfg: &SearchConfig) -> Result<Matcher, QueryError> {
        Matcher::build(&parse_query(raw, mode, cfg).unwrap())
    }

    fn m(raw: &str, mode: Mode) -> Matcher {
        build(raw, mode, &SearchConfig::default()).unwrap()
    }

    /// パターンの文字数の超過は、構文の誤りでなく、長すぎる語として報告する（全体レビュー SRCH-03）。
    #[test]
    fn search_1_7_a_term_over_the_pattern_limit_is_too_long_not_invalid() {
        let cfg = SearchConfig {
            max_query_chars: 5_000,
            ..SearchConfig::default()
        };
        let long = "a".repeat(1_100);
        for mode in [Mode::Wildcard, Mode::Regex] {
            assert!(matches!(build(&long, mode, &cfg), Err(QueryError::TooLong)));
        }
        assert!(matches!(
            build("(", Mode::Regex, &cfg),
            Err(QueryError::InvalidPattern)
        ));
    }

    /// 大文字小文字だけが違う語は、1 語にまとめる（全体レビュー SRCH-17）。
    #[test]
    fn search_1_5_terms_that_differ_only_in_ascii_case_are_one_needle() {
        let x = m("FOO foo Bar", Mode::Substring);
        assert_eq!(
            x.substring_needles().unwrap(),
            [b"foo".to_vec(), b"bar".to_vec()]
        );
        assert!(x.matches_text("a foo bar"));
        assert_eq!(m("", Mode::Substring).hit_ranges("anything"), Vec::new());
    }

    #[test]
    fn search_1_5_substring_ignores_ascii_case_and_requires_every_term() {
        let x = m("FOO bar", Mode::Substring);
        assert!(x.matches_text("xx foo_BAR".to_ascii_lowercase().as_str()));
        assert!(x.matches_text("bar foo"));
        assert!(!x.matches_text("foo"));
    }

    #[test]
    fn search_1_6_no_normalization_for_width_kana_and_non_ascii_case() {
        assert!(!m("ａｂｃ", Mode::Substring).matches_text("abc"));
        assert!(!m("あ", Mode::Substring).matches_text("ア"));
        assert!(!m("É", Mode::Substring).matches_text("é"));
        assert!(m("𠮷", Mode::Substring).matches_text("𠮷野家"));
    }

    #[test]
    fn search_2_2_substring_treats_star_and_question_as_ordinary_characters() {
        assert!(m("*.exe", Mode::Substring).matches_text("a*.exe"));
        assert!(!m("*.exe", Mode::Substring).matches_text("a.exe"));
        assert!(m("a?b", Mode::Substring).matches_text("xa?b"));
        assert!(!m("a?b", Mode::Substring).matches_text("axb"));
    }

    #[test]
    fn search_2_3_wildcard_matches_the_whole_text_for_every_term() {
        let x = m("*.exe a*", Mode::Wildcard);
        assert!(x.matches_text("a.exe"));
        assert!(!x.matches_text("b.exe"));
        assert!(!x.matches_text("a.exe.txt"));
        assert!(m("f?o", Mode::Wildcard).matches_text("foo"));
        assert!(!m("f?o", Mode::Wildcard).matches_text("fo"));
    }

    #[test]
    fn search_2_4_regex_without_and_is_one_pattern_matching_a_part() {
        let x = m("foo bar", Mode::Regex);
        assert!(x.matches_text("a foo bar b"));
        assert!(!x.matches_text("bar foo"));
        assert_eq!(x.term_count(), 1);
        assert!(m("^a.*z$", Mode::Regex).matches_text("abcz"));
    }

    #[test]
    fn search_2_5_regex_and_requires_every_pattern_and_keeps_spaces_via_x20() {
        let cfg = SearchConfig {
            regex_and: RegexAnd::Space,
            ..SearchConfig::default()
        };
        let x = build("foo bar", Mode::Regex, &cfg).unwrap();
        assert!(x.matches_text("bar foo") && !x.matches_text("foo"));
        let y = build("a\\x20b c", Mode::Regex, &cfg).unwrap();
        assert!(y.matches_text("a b c") && !y.matches_text("ab c"));
    }

    #[test]
    fn search_2_8_invalid_or_oversized_patterns_are_rejected_without_running() {
        for raw in ["(", "[a-", "*a", "\\p{L}", "(?-i)a", "(a{100}){100}"] {
            assert_eq!(
                build(raw, Mode::Regex, &SearchConfig::default()).unwrap_err(),
                QueryError::InvalidPattern,
                "{raw}"
            );
        }
        // ワイルドカードは、どの文字列も有効。
        assert!(build("(", Mode::Wildcard, &SearchConfig::default()).is_ok());
        let cfg = SearchConfig {
            regex_and: RegexAnd::Space,
            ..SearchConfig::default()
        };
        assert_eq!(
            build("ok (", Mode::Regex, &cfg).unwrap_err(),
            QueryError::InvalidPattern
        );
    }

    /// 部分一致の語は、小文字にして、走査の最適化に渡す。 部分一致でなければ、渡さない。
    #[test]
    fn search_1_5_substring_needles_are_the_lowercased_terms_only_in_substring_mode() {
        let x = m("FOO bar", Mode::Substring);
        assert_eq!(
            x.substring_needles(),
            Some(&[b"foo".to_vec(), b"bar".to_vec()][..])
        );
        assert!(m("foo", Mode::Wildcard).substring_needles().is_none());
        assert!(m("", Mode::Substring).substring_needles().is_none());
    }

    #[test]
    fn search_1_4_no_terms_matches_everything() {
        for mode in Mode::default_order() {
            let x = m("", mode);
            assert!(x.is_empty() && x.matches_text("anything") && x.term_count() == 0);
        }
        assert!(m("   ", Mode::Substring).is_empty());
    }

    #[test]
    fn search_2_4_thread_local_clones_give_identical_results() {
        let cfg = SearchConfig {
            regex_and: RegexAnd::Space,
            ..SearchConfig::default()
        };
        for (raw, mode) in [
            ("^a\\d+", Mode::Regex),
            ("foo bar", Mode::Substring),
            ("a* *b", Mode::Wildcard),
        ] {
            let x = build(raw, mode, &cfg).unwrap();
            let y = x.thread_local_clone();
            for t in ["a12", "foo bar", "axb", "bar", "", "ab"] {
                assert_eq!(x.matches_text(t), y.matches_text(t), "{raw} {t}");
            }
        }
    }

    /// 部分一致: 語ごとのすべての出現。 大文字小文字を区別せず、重なりと隣り合いは併合する（`ui/14.6`）。
    #[test]
    fn ui_14_6_substring_hit_ranges_cover_every_occurrence_of_every_term() {
        let h = m("ab cd", Mode::Substring);
        assert_eq!(h.hit_ranges("xABy_cd_ab"), vec![1..3, 5..7, 8..10]);
        // 重なる範囲（abc と bcd）と、隣り合う範囲（ab と cd）は 1 つにする。
        assert_eq!(m("abc bcd", Mode::Substring).hit_ranges("abcd"), vec![0..4]);
        assert_eq!(h.hit_ranges("abcd"), vec![0..4]);
        // 同じ語が複数回。
        assert_eq!(m("a", Mode::Substring).hit_ranges("aXa"), vec![0..1, 2..3]);
        assert!(h.hit_ranges("zzz").is_empty());
        assert!(h.hit_ranges("").is_empty());
    }

    /// 日本語の名前: 範囲は、元の文字列のバイトの位置で、文字の境界に一致する。
    #[test]
    fn ui_14_6_hit_ranges_are_byte_ranges_on_char_boundaries() {
        let text = "報告書_ABC_最終.txt";
        let hits = m("abc 最終", Mode::Substring).hit_ranges(text);
        assert_eq!(hits.len(), 2);
        for r in &hits {
            assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
        }
        assert_eq!(text.get(hits[0].clone()), Some("ABC"));
        assert_eq!(text.get(hits[1].clone()), Some("最終"));
    }

    /// 正規表現: 空の一致を含めず、複数のパターンの一致を併合する。
    #[test]
    fn ui_14_6_regex_hit_ranges_merge_matches_of_all_patterns() {
        let and_cfg = SearchConfig {
            regex_and: RegexAnd::Space,
            ..SearchConfig::default()
        };
        let h = build("[0-9]+ x*", Mode::Regex, &and_cfg).unwrap();
        // `[0-9]+` は 2 か所、`x*` は空の一致を除いて 1 か所。
        assert_eq!(h.hit_ranges("a12b345xx"), vec![1..3, 4..9]);
        let single = build("a.", Mode::Regex, &SearchConfig::default()).unwrap();
        assert_eq!(single.hit_ranges("zabzac"), vec![1..3, 4..6]);
        assert!(single.hit_ranges("zzz").is_empty());
    }

    /// ワイルドカードと、語がない検索は、一致した部分を持たない。
    #[test]
    fn ui_14_6_wildcard_and_empty_queries_have_no_hit_ranges() {
        assert!(m("a*", Mode::Wildcard).hit_ranges("abc").is_empty());
        assert!(m("", Mode::Substring).hit_ranges("abc").is_empty());
        assert!(m("", Mode::Regex).hit_ranges("abc").is_empty());
    }

    /// ASCII を小文字にしても、バイトの長さが変わらない（範囲を、元の文字列で使えるため）。
    #[test]
    fn ui_14_6_property_ascii_lowercase_keeps_byte_length() {
        for text in ["ABC", "報告書", "Ａ１", "İx", "ǅ", "ΑΒΓ", "\u{10FFFF}Z"] {
            assert_eq!(text.to_ascii_lowercase().len(), text.len(), "{text}");
        }
    }

    /// 併合: 並べ替え、重なり、隣り合い、包含。
    #[test]
    fn ui_14_6_merge_ranges_sorts_and_unions_overlapping_and_adjacent() {
        let mut r = vec![5..7, 0..2, 2..3, 6..9, 20..21, 4..5, 22..24];
        merge_ranges(&mut r);
        assert_eq!(r, vec![0..3, 4..9, 20..21, 22..24]);
        let mut inner = vec![0..10, 2..3];
        merge_ranges(&mut inner);
        assert_eq!(inner, vec![0..10]);
    }
}
