//! 検索の設定（`search/1.7`、`2.6`、`2.7`、`2.10`、`3.3`）。

use super::mode::Mode;
use crate::common::config_read::ConfigDoc;
use crate::common::diag::{CommonDiag, Detail, Diag, DiagBag, DiagKind, SafeText, Severity};
use crate::rules::pattern::SEARCH_PATTERN_MAX_CHARS;

/// `search` の診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchDiag {
    /// `modes` が、空、未知の名前を含む、重複している。
    ModesInvalid,
    /// 検索のスレッドを作れなかった。 検索の要求は、実行されない。
    EngineNotStarted,
    /// `regex_and` が `off` なのに、`regex_and_max_terms` が書かれている（使われない）。
    RegexAndUnused,
}

impl DiagKind for SearchDiag {
    fn id(self) -> &'static str {
        match self {
            Self::ModesInvalid => "search.modes_invalid",
            Self::EngineNotStarted => "search.engine_not_started",
            Self::RegexAndUnused => "search.regex_and_unused",
        }
    }

    fn severity(self) -> Severity {
        match self {
            Self::ModesInvalid | Self::RegexAndUnused => Severity::Warn,
            Self::EngineNotStarted => Severity::Error,
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::ModesInvalid => {
                "Invalid search modes. The default list (substring, wildcard, regex) is used."
            }
            Self::EngineNotStarted => {
                "The search thread could not be started. Search is unavailable."
            }
            Self::RegexAndUnused => {
                "regex_and_max_terms has no effect while regex_and is \"off\". Set regex_and to \"space\" or \"bracket_aware\"."
            }
        }
    }
}

/// `[search]` の設定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchConfig {
    /// モードの配列。 先頭が既定。
    pub modes: Vec<Mode>,
    /// 検索語の文字数の上限。
    pub max_query_chars: usize,
    /// 正規表現のモードでの、AND の動作。
    pub regex_and: RegexAnd,
    /// `regex_and` が `Off` でないときの、語の数の上限。
    pub regex_and_max_terms: usize,
    /// 種類の並び（`search/5.5`）。
    pub kind_order: KindOrder,
}

/// 正規表現のモードでの、AND の動作（`[search] regex_and`。 `config-redesign/5.1`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RegexAnd {
    /// AND にしない。 検索語の全体を 1 つのパターンにする（既定）。
    #[default]
    Off,
    /// 半角スペースで区切り、すべてに一致する。
    Space,
    /// 半角スペースで区切る。 `[ ]` の内側と、`\` の次の 1 文字は、区切りにしない。
    BracketAware,
}

impl RegexAnd {
    /// 設定の語彙（`get_enum` に渡す）。
    const NAMES: &'static [(&'static str, Self)] = &[
        ("off", Self::Off),
        ("space", Self::Space),
        ("bracket_aware", Self::BracketAware),
    ];
}

/// 種類の並び（`[search] kind_order`）。 履歴の値の次に比べる。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KindOrder {
    /// 種類で並べない（既定）。
    #[default]
    None,
    /// フォルダーを先にする。
    FoldersFirst,
    /// ファイルを先にする。
    FilesFirst,
}

impl KindOrder {
    /// 設定の値から。 大文字と小文字を区別しない。 未知の値は `None`（呼び出し側が既定にして警告する）。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        [
            ("none", Self::None),
            ("folders_first", Self::FoldersFirst),
            ("files_first", Self::FilesFirst),
        ]
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(s.trim()))
        .map(|(_, k)| k)
    }
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            modes: Mode::default_order(),
            max_query_chars: 1_024,
            regex_and: RegexAnd::Off,
            regex_and_max_terms: 8,
            kind_order: KindOrder::None,
        }
    }
}

/// `[search]` を読む。 誤りは、その項目だけ既定にして、警告する。
pub fn read_search(doc: &ConfigDoc, bag: &mut DiagBag) -> SearchConfig {
    let d = SearchConfig::default();
    let sec = doc.section("search", bag);
    let modes = match sec.get_str_array("modes", bag) {
        None => d.modes.clone(),
        Some(names) => parse_modes(&names).unwrap_or_else(|| {
            bag.push(Diag::new(
                SearchDiag::ModesInvalid,
                Detail::Key {
                    key: SafeText::from_config("search.modes"),
                    line: None,
                },
            ));
            d.modes.clone()
        }),
    };
    let max_query_chars = sec.get_int(
        "max_query_chars",
        1..=i64::try_from(SEARCH_PATTERN_MAX_CHARS).unwrap_or(1_024),
        d.max_query_chars as i64,
        bag,
    );
    let regex_and = sec
        .get_enum("regex_and", RegexAnd::NAMES, bag)
        .unwrap_or(d.regex_and);
    let max_terms = sec.get_int(
        "regex_and_max_terms",
        1..=1_000,
        d.regex_and_max_terms as i64,
        bag,
    );
    if regex_and == RegexAnd::Off && sec.contains("regex_and_max_terms") {
        bag.push(Diag::new(
            SearchDiag::RegexAndUnused,
            Detail::Key {
                key: SafeText::from_config("search.regex_and_max_terms"),
                line: None,
            },
        ));
    }
    let kind_order = match sec.get_opt_str("kind_order", bag) {
        None => d.kind_order,
        Some(s) => KindOrder::from_name(&s).unwrap_or_else(|| {
            bag.push(Diag::new(
                CommonDiag::ConfigInvalidValue,
                Detail::Key {
                    key: SafeText::from_config("search.kind_order"),
                    line: None,
                },
            ));
            d.kind_order
        }),
    };
    SearchConfig {
        modes,
        max_query_chars: usize::try_from(max_query_chars).unwrap_or(d.max_query_chars),
        regex_and,
        regex_and_max_terms: usize::try_from(max_terms).unwrap_or(d.regex_and_max_terms),
        kind_order,
    }
}

/// 名前の配列を、モードの配列にする。 空、未知の名前、重複があれば `None`。
fn parse_modes(names: &[String]) -> Option<Vec<Mode>> {
    if names.is_empty() {
        return None;
    }
    let mut out: Vec<Mode> = Vec::new();
    for n in names {
        let m = Mode::from_name(n)?;
        if out.contains(&m) {
            return None;
        }
        out.push(m);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};

    fn read(text: &str) -> (SearchConfig, DiagBag) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!()
        };
        let c = read_search(&doc, &mut bag);
        doc.report_unknown(&mut bag);
        (c, bag)
    }

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    #[test]
    fn search_2_6_defaults_when_the_section_is_absent() {
        let (c, bag) = read("");
        assert_eq!(c, SearchConfig::default());
        assert!(bag.all().is_empty());
        assert_eq!(c.regex_and, RegexAnd::Off);
        assert_eq!((c.max_query_chars, c.regex_and_max_terms), (1024, 8));
    }

    /// `max_query_chars` の上限は、パターンの上限（1,024）である。 超える値は、既定にして警告する（全体レビュー SRCH-03）。
    #[test]
    fn search_1_7_max_query_chars_is_limited_to_the_pattern_limit() {
        let (c, bag) = read("[search]\nmax_query_chars = 1024\n");
        assert_eq!(c.max_query_chars, 1024);
        assert!(bag.all().is_empty());
        let (c, bag) = read("[search]\nmax_query_chars = 1025\n");
        assert_eq!(c.max_query_chars, 1024);
        assert_eq!(ids(&bag), vec!["config.invalid_value"]);
    }

    #[test]
    fn search_3_3_valid_orders_and_subsets_are_accepted() {
        let (c, bag) = read(
            "[search]\nmodes = [\"regex\", \"Substring\"]\nregex_and = \"Bracket_Aware\"\nregex_and_max_terms = 3\nmax_query_chars = 50\n",
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(c.modes, vec![Mode::Regex, Mode::Substring]);
        assert_eq!(c.regex_and, RegexAnd::BracketAware);
        assert_eq!((c.max_query_chars, c.regex_and_max_terms), (50, 3));
    }

    #[test]
    fn search_3_3_empty_unknown_and_duplicate_mode_arrays_fall_back_with_one_warning() {
        for text in [
            "modes = []",
            "modes = [\"glob\"]",
            "modes = [\"regex\", \"regex\"]",
            "modes = [\"substring\", \"nope\"]",
        ] {
            let (c, bag) = read(&format!("[search]\n{text}\n"));
            assert_eq!(c.modes, Mode::default_order(), "{text}");
            assert_eq!(ids(&bag), vec!["search.modes_invalid"], "{text}");
        }
        let (c, bag) = read("[search]\nmodes = \"regex\"\n");
        assert_eq!(c.modes, Mode::default_order());
        assert_eq!(ids(&bag), vec!["config.invalid_value"]);
    }

    #[test]
    fn search_1_7_out_of_range_numbers_use_the_default_for_that_item_only() {
        let (c, bag) =
            read("[search]\nmax_query_chars = 0\nregex_and_max_terms = 0\nregex_and = \"space\"\n");
        assert_eq!((c.max_query_chars, c.regex_and_max_terms), (1024, 8));
        assert_eq!(c.regex_and, RegexAnd::Space);
        assert_eq!(
            ids(&bag),
            vec!["config.invalid_value", "config.invalid_value"]
        );
        let (c, _) = read("[search]\nmax_query_chars = \"x\"\n");
        assert_eq!(c.max_query_chars, 1024);
    }

    /// config-redesign/5.1: `regex_and` は、3 つの値のどれかである。 前後の空白と大文字小文字を区別しない。
    #[test]
    fn config_redesign_5_1_regex_and_takes_the_three_values() {
        for (text, want) in [
            ("off", RegexAnd::Off),
            ("space", RegexAnd::Space),
            (" Bracket_Aware ", RegexAnd::BracketAware),
        ] {
            let (c, bag) = read(&format!("[search]\nregex_and = \"{text}\"\n"));
            assert_eq!(c.regex_and, want, "{text}");
            assert!(bag.all().is_empty(), "{text}: {:?}", ids(&bag));
        }
    }

    /// config-redesign/5.1: 未知の値と型の誤りは、その項目だけ `off` にして、型の誤りとして 1 回警告する。
    #[test]
    fn config_redesign_5_1_an_unknown_regex_and_is_off_with_one_warning() {
        for text in ["\"on\"", "\"\"", "2", "[\"space\"]"] {
            let (c, bag) = read(&format!("[search]\nregex_and = {text}\n"));
            assert_eq!(c.regex_and, RegexAnd::Off, "{text}");
            assert_eq!(ids(&bag), vec!["config.invalid_value"], "{text}");
        }
    }

    /// config-redesign/5.2: `off` のとき（書かない場合を含む）に `regex_and_max_terms` を書くと、使われないことを警告する。
    #[test]
    fn config_redesign_5_2_max_terms_with_regex_and_off_warns_that_it_is_unused() {
        for text in [
            "regex_and_max_terms = 5\n",
            "regex_and = \"off\"\nregex_and_max_terms = 5\n",
        ] {
            let (c, bag) = read(&format!("[search]\n{text}"));
            assert_eq!(c.regex_and_max_terms, 5, "{text}");
            assert_eq!(ids(&bag), vec!["search.regex_and_unused"], "{text}");
            assert!(bag.all()[0].render().contains("search.regex_and_max_terms"));
        }
        for text in [
            "regex_and = \"space\"\nregex_and_max_terms = 5\n",
            "regex_and = \"off\"\n",
            "",
        ] {
            let (_, bag) = read(&format!("[search]\n{text}"));
            assert!(bag.all().is_empty(), "{text}: {:?}", ids(&bag));
        }
    }

    /// config-redesign/2.1: 旧い真偽値の `regex_and` は、型の誤りでなく、移行の案内になる。 旧い `regex_and_bracket` も同じ。
    #[test]
    fn config_redesign_2_1_old_boolean_regex_and_is_reported_as_migrated_only() {
        use crate::common::config_legacy::report_legacy;
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(
            b"[search]\nregex_and = true\nregex_and_bracket = true\n",
            &mut bag,
        ) else {
            panic!()
        };
        report_legacy(&doc, &mut bag);
        let c = read_search(&doc, &mut bag);
        doc.report_unknown(&mut bag);
        assert_eq!(c.regex_and, RegexAnd::Off);
        assert_eq!(
            ids(&bag),
            vec!["config.migrated_key", "config.migrated_key"],
            "{:?}",
            bag.all().iter().map(|d| d.render()).collect::<Vec<_>>()
        );
    }

    /// 診断の文は、種類ごとに異なる、空でない英語の文である（同じ文なら、利用者が原因を区別できない）。
    #[test]
    fn search_3_3_diagnostic_messages_are_distinct_english_sentences() {
        let a = SearchDiag::ModesInvalid.message();
        let b = SearchDiag::EngineNotStarted.message();
        let c = SearchDiag::RegexAndUnused.message();
        assert!(c.is_ascii() && c.contains("regex_and_max_terms"), "{c}");
        assert!(c != a && c != b);
        assert!(a.is_ascii() && a.contains("modes"), "{a}");
        assert!(b.is_ascii() && b.contains("search thread"), "{b}");
        assert_ne!(a, b);
    }

    #[test]
    fn search_2_6_unknown_keys_are_reported() {
        let (_, bag) = read("[search]\nmodez = []\n");
        assert_eq!(ids(&bag), vec!["config.unknown_key"]);
    }

    #[test]
    fn search_5_5_kind_order_is_read_case_insensitively_and_errors_fall_back() {
        let read = |text: &str| {
            let (c, bag) = read(text);
            (c.kind_order, ids(&bag))
        };
        assert_eq!(read(""), (KindOrder::None, vec![]));
        for (value, want) in [
            ("\"none\"", KindOrder::None),
            ("\"folders_first\"", KindOrder::FoldersFirst),
            ("\"Files_First\"", KindOrder::FilesFirst),
        ] {
            assert_eq!(
                read(&format!("[search]\nkind_order = {value}\n")),
                (want, vec![])
            );
        }
        for bad in ["\"folders\"", "1", "true"] {
            let (order, ids) = read(&format!("[search]\nkind_order = {bad}\n"));
            assert_eq!(order, KindOrder::None, "{bad}");
            assert_eq!(ids.len(), 1, "{bad}: {ids:?}");
        }
    }
}
