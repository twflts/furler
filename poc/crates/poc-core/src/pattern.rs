//! 検索モード（部分一致、ワイルドカード、正規表現）のクエリ。

use crate::wildcard::Wildcard;

/// 検索モード。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Partial,
    Wildcard,
    Regex,
}

/// クエリの解釈の設定。
#[derive(Debug, Clone)]
pub struct Options {
    /// 正規表現でも、半角スペース区切りの AND にするか。
    pub regex_and: bool,
    /// 検索語の長さの上限（文字数）。
    pub max_len: usize,
    /// 正規表現の AND の語数の上限。
    pub max_terms: usize,
    /// 正規表現のコンパイル後の大きさの上限（バイト）。
    pub size_limit: usize,
    /// 正規表現の入れ子の上限。
    pub nest_limit: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            regex_and: false,
            max_len: 1024,
            max_terms: 8,
            size_limit: 1 << 20,
            nest_limit: 50,
        }
    }
}

/// クエリが不正な理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    TooLong,
    TooManyTerms,
    BadRegex(String),
}

enum Matcher {
    Partial(Vec<String>),
    Wildcard(Vec<Wildcard>),
    Regex(Vec<regex_lite::Regex>),
}

/// 解釈済みのクエリ。
pub struct Query {
    matcher: Matcher,
}

/// 半角スペースで語に分ける。連続、先頭、末尾のスペースは空の語を作らない。
pub fn split_terms(input: &str) -> Vec<&str> {
    input.split(' ').filter(|t| !t.is_empty()).collect()
}

impl Query {
    /// クエリを解釈する。
    ///
    /// Args:
    ///     mode: 検索モード。
    ///     input: 入力された検索語。
    ///     options: 上限と正規表現の AND の設定。
    ///
    /// Returns:
    ///     解釈済みのクエリ。不正な場合はその理由。
    pub fn compile(mode: Mode, input: &str, options: &Options) -> Result<Self, QueryError> {
        if input.chars().count() > options.max_len {
            return Err(QueryError::TooLong);
        }
        let matcher = match mode {
            Mode::Partial => Matcher::Partial(
                split_terms(input).iter().map(|t| t.to_ascii_lowercase()).collect(),
            ),
            Mode::Wildcard => {
                Matcher::Wildcard(split_terms(input).iter().map(|t| Wildcard::new(t)).collect())
            }
            Mode::Regex => {
                let sources: Vec<&str> = if options.regex_and {
                    let terms = split_terms(input);
                    if terms.len() > options.max_terms {
                        return Err(QueryError::TooManyTerms);
                    }
                    terms
                } else if input.is_empty() {
                    Vec::new()
                } else {
                    vec![input]
                };
                let mut compiled = Vec::with_capacity(sources.len());
                for source in sources {
                    let regex = regex_lite::RegexBuilder::new(source)
                        .case_insensitive(true)
                        .size_limit(options.size_limit)
                        .nest_limit(options.nest_limit)
                        .build()
                        .map_err(|e| QueryError::BadRegex(e.to_string()))?;
                    compiled.push(regex);
                }
                Matcher::Regex(compiled)
            }
        };
        Ok(Self { matcher })
    }

    /// 名前が、すべての語に一致するかを返す。
    pub fn is_match(&self, name: &str) -> bool {
        match &self.matcher {
            Matcher::Partial(terms) => {
                let lowered = name.to_ascii_lowercase();
                terms.iter().all(|t| lowered.contains(t.as_str()))
            }
            Matcher::Wildcard(patterns) => patterns.iter().all(|p| p.is_match(name)),
            Matcher::Regex(regexes) => regexes.iter().all(|r| r.is_match(name)),
        }
    }
}

/// 期待する結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    Match,
    NoMatch,
    Invalid,
}

/// 意味の確認の事例。
pub struct SemanticCase {
    pub id: &'static str,
    pub mode: Mode,
    pub regex_and: bool,
    pub query: String,
    pub name: &'static str,
    pub expect: Expect,
    pub note: &'static str,
}

/// 事例を評価し、実際の結果を返す。
pub fn evaluate(case: &SemanticCase) -> Expect {
    let options = Options { regex_and: case.regex_and, ..Options::default() };
    match Query::compile(case.mode, &case.query, &options) {
        Err(_) => Expect::Invalid,
        Ok(q) if q.is_match(case.name) => Expect::Match,
        Ok(_) => Expect::NoMatch,
    }
}

/// 意味の確認の事例の一覧（要件 `path-rules/1`、`search/2` に対応）。
pub fn semantic_cases() -> Vec<SemanticCase> {
    use Expect::{Invalid, Match, NoMatch};
    use Mode::{Partial as P, Regex as R, Wildcard as W};
    let mut v = Vec::new();
    let mut add = |id, mode, and, q: &str, name, expect, note| {
        v.push(SemanticCase { id, mode, regex_and: and, query: q.to_string(), name, expect, note });
    };
    // ワイルドカード
    add("W01", W, false, "*.exe", "setup.exe", Match, "拡張子");
    add("W02", W, false, "*.exe", "SETUP.EXE", Match, "ASCII の大文字小文字を区別しない");
    add("W03", W, false, "*.exe", "setup.exe.txt", NoMatch, "全体一致");
    add("W04", W, false, "setup", "setup.exe", NoMatch, "全体一致のため部分一致しない");
    add("W05", W, false, "?", "a", Match, "? は 1 文字");
    add("W06", W, false, "?", "あ", Match, "? は日本語 1 文字");
    add("W07", W, false, "?", "𠮷", Match, "? はサロゲート ペアを 1 文字");
    add("W08", W, false, "?", "ab", NoMatch, "? は 2 文字に一致しない");
    add("W09", W, false, "?", "", NoMatch, "? は 0 文字に一致しない");
    add("W10", W, false, "a?c", "a𠮷c", Match, "? は 1 文字（4 バイト）");
    add("W11", W, false, "*", "", Match, "* は 0 文字");
    add("W12", W, false, "a*b*c", "aXXbYYc", Match, "複数の *");
    add("W13", W, false, "a*b*c", "abc", Match, "* は 0 文字でもよい");
    add("W14", W, false, "a*b*c", "acb", NoMatch, "順序");
    add("W15", W, false, "*foo*", "xxFOOyy", Match, "部分一致の書き方");
    add("W16", W, false, "ＡＢＣ*", "abc.txt", NoMatch, "全角と半角を区別");
    add("W17", W, false, "ａ*", "A.txt", NoMatch, "全角の小文字は ASCII の A と別");
    add("W18", W, false, "あ*", "ア.txt", NoMatch, "ひらがなとカタカナを区別");
    add("W19", W, false, "ア*", "ア.txt", Match, "同じ文字");
    add("W20", W, false, "*foo*", "dir\\sub\\foo.txt", Match, "* は \\ に一致");
    add("W21", W, false, "dir*foo.txt", "dir\\sub\\foo.txt", Match, "* は \\ に一致");
    add("W22", W, false, "a.b", "aXb", NoMatch, "正規表現の . は特別でない");
    add("W23", W, false, "a.b", "a.b", Match, "リテラルの .");
    add("W24", W, false, "a[1]", "a[1]", Match, "角括弧はリテラル");
    add("W25", W, false, "Report*", "report_2024.pdf", Match, "先頭の ASCII の大文字小文字");
    add("W26", W, false, "É*", "é.txt", NoMatch, "非 ASCII は大文字小文字を区別");
    add("W27", W, false, "a b", "a b", NoMatch, "半角スペースは AND の区切り");
    add("W28", W, false, "a* *b", "axxb", Match, "AND のワイルドカード");
    // 部分一致
    add("P01", P, false, "ab cd", "xxabyycdzz", Match, "AND");
    add("P02", P, false, "ab cd", "cdab", Match, "順序は問わない");
    add("P03", P, false, "ab cd", "ab", NoMatch, "すべての語が必要");
    add("P04", P, false, "  ab  ", "ab", Match, "先頭と末尾のスペース");
    add("P05", P, false, "a  b", "ab", Match, "連続したスペースは 1 つの区切り");
    add("P06", P, false, "ab　cd", "ab　cd", Match, "全角スペースは通常の文字");
    add("P07", P, false, "ab　cd", "abcd", NoMatch, "全角スペースは区切りでない");
    add("P08", P, false, "FOO", "foo.txt", Match, "ASCII の大文字小文字");
    add("P09", P, false, "ａｂｃ", "abc", NoMatch, "全角と半角を区別");
    add("P10", P, false, "*.exe", "a.exe", NoMatch, "部分一致では * はリテラル");
    add("P11", P, false, "*", "a*b", Match, "リテラルの *（名前に * は現れない）");
    add("P12", P, false, "", "anything", Match, "空の検索語はすべてに一致");
    add("P13", P, false, "あ", "ア", NoMatch, "ひらがなとカタカナ");
    add("P14", P, false, "ア", "あ", NoMatch, "ひらがなとカタカナ");
    add("P15", P, false, "𠮷", "𠮷野家", Match, "非 BMP の文字");
    add("P16", P, false, "É", "é", NoMatch, "非 ASCII は大文字小文字を区別");
    // 正規表現（AND なし）
    add("R01", R, false, "exe$", "SETUP.EXE", Match, "ASCII の大文字小文字を区別しない");
    add("R02", R, false, "^foo", "foobar", Match, "先頭");
    add("R03", R, false, "^foo", "xfoo", NoMatch, "先頭");
    add("R04", R, false, "foo.*bar", "FOO--BAR", Match, "部分一致");
    add("R05", R, false, "\\d+", "a123", Match, "ASCII の数字");
    add("R06", R, false, "\\d+", "a１２３", NoMatch, "\\d は ASCII のみ");
    add("R07", R, false, "\\w+", "あいう", NoMatch, "\\w は ASCII のみ");
    add("R08", R, false, "\\s", "a b", Match, "ASCII の空白");
    add("R09", R, false, "\\s", "a　b", NoMatch, "\\s は全角スペースに一致しない");
    add("R10", R, false, "\\p{L}", "abc", Invalid, "\\p は非対応");
    add("R11", R, false, "(", "a", Invalid, "括弧の不一致");
    add("R12", R, false, "[a-", "a", Invalid, "文字クラスの不一致");
    add("R13", R, false, "*a", "a", Invalid, "繰り返す対象がない");
    add("R14", R, false, "^.$", "𠮷", Match, ". は 1 つのコードポイント");
    add("R15", R, false, "^.$", "ab", NoMatch, ". は 1 つのコードポイント");
    add("R16", R, false, "ＡＢＣ", "ａｂｃ", NoMatch, "Unicode の大文字小文字は無視しない");
    add("R17", R, false, "a b", "a b", Match, "AND なしでは空白もパターン");
    add("R18", R, false, "a b", "ab", NoMatch, "AND なしでは空白もパターン");
    add("R19", R, false, "a\\x20b", "a b", Match, "\\x20 でスペース");
    add("R20", R, false, "É", "é", NoMatch, "非 ASCII は大文字小文字を区別");
    add("R21", R, false, "^$", "", Match, "空の名前");
    add("R22", R, false, "\\.(exe|lnk)$", "a.LNK", Match, "選択");
    add("R23", R, false, "", "anything", Match, "空のパターンはすべてに一致");
    add("R24", R, false, "あ", "ア", NoMatch, "ひらがなとカタカナ");
    // 正規表現（AND あり）
    add("A01", R, true, "foo bar", "bar foo", Match, "AND");
    add("A02", R, true, "foo bar", "foo", NoMatch, "すべての語が必要");
    add("A03", R, true, "a\\x20b c", "a b c", Match, "語の中のスペースは \\x20");
    add("A04", R, true, "a\\x20b c", "ab c", NoMatch, "語の中のスペース");
    add("A05", R, true, "a b c d e f g h i", "abcdefghi", Invalid, "語数の上限 8 を超える");
    add("A06", R, true, "a b c d e f g h", "abcdefgh", Match, "語数 8 は有効");
    add("A07", R, true, "foo (", "foo", Invalid, "1 つでも不正なら全体が不正");
    add("A08", R, true, "  foo  ", "foo", Match, "先頭と末尾のスペース");
    // 上限
    v.push(SemanticCase {
        id: "L01", mode: P, regex_and: false, query: "a".repeat(1025), name: "a",
        expect: Invalid, note: "長さの上限 1,024 文字を超える",
    });
    v.push(SemanticCase {
        id: "L02", mode: P, regex_and: false, query: "a".repeat(1024), name: "a",
        expect: NoMatch, note: "長さ 1,024 文字は有効（一致はしない）",
    });
    v
}
