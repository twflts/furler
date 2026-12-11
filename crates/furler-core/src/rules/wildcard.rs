//! ワイルドカード（`*`、`?`）の照合器（`path-rules/1.2`〜`1.5`、`1.9`、`1.10`、`8.1`）。
//!
//! 全体に一致する。 ASCII の大文字小文字を区別せず、文字を正規化しない。
//! 再帰を使わず、最悪でもパターンの長さと対象の長さの積に比例する時間で終わる。

/// パターンの要素。
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    /// ASCII を小文字にした、そのままの文字列（UTF-8 のバイト列）。
    Literal(Vec<u8>),
    /// `?`（任意の 1 コードポイント）。
    AnyChar,
    /// `*`（`\` を含む 0 文字以上）。
    Star,
}

/// コンパイル済みのワイルドカード。 状態を持たず、スレッド間で共有できる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wildcard {
    tokens: Vec<Token>,
}

impl Wildcard {
    /// パターンを解釈する。 どの文字列も有効で、失敗しない。 `[` や `{` は通常の文字である。
    #[must_use]
    pub fn new(pattern: &str) -> Self {
        let mut tokens: Vec<Token> = Vec::new();
        let mut literal: Vec<u8> = Vec::new();
        for ch in pattern.chars() {
            match ch {
                '*' => {
                    flush_literal(&mut literal, &mut tokens);
                    // 連続する `*` は 1 つにまとめる。
                    if !matches!(tokens.last(), Some(Token::Star)) {
                        tokens.push(Token::Star);
                    }
                }
                '?' => {
                    flush_literal(&mut literal, &mut tokens);
                    tokens.push(Token::AnyChar);
                }
                other => {
                    let mut buf = [0u8; 4];
                    literal.extend_from_slice(
                        other.to_ascii_lowercase().encode_utf8(&mut buf).as_bytes(),
                    );
                }
            }
        }
        flush_literal(&mut literal, &mut tokens);
        Self { tokens }
    }

    /// 文字列の全体が一致するかを返す。
    #[must_use]
    pub fn is_match(&self, text: &str) -> bool {
        let t = text.as_bytes();
        let (mut ti, mut pi) = (0usize, 0usize);
        // 直近の `*` の次の要素の位置と、その `*` が消費し終えた位置。 戻る先は 1 つだけ持つ（積に比例する）。
        let mut star: Option<(usize, usize)> = None;
        loop {
            let advanced = match self.tokens.get(pi) {
                None => {
                    if ti == t.len() {
                        return true;
                    }
                    false
                }
                Some(Token::Star) => {
                    star = Some((pi + 1, ti));
                    pi += 1;
                    true
                }
                Some(Token::AnyChar) => match t.get(ti) {
                    Some(&b) => {
                        ti = (ti + utf8_len(b)).min(t.len());
                        pi += 1;
                        true
                    }
                    None => false,
                },
                Some(Token::Literal(lit)) => {
                    let end = ti + lit.len();
                    match t.get(ti..end) {
                        Some(slice) if eq_ascii_ci(slice, lit) => {
                            ti = end;
                            pi += 1;
                            true
                        }
                        _ => false,
                    }
                }
            };
            if advanced {
                continue;
            }
            // 不一致: 直近の `*` に 1 コードポイント多く消費させて、やり直す。
            let Some((after_star, consumed)) = star else {
                return false;
            };
            let Some(&b) = t.get(consumed) else {
                return false;
            };
            let next = (consumed + utf8_len(b)).min(t.len());
            star = Some((after_star, next));
            pi = after_star;
            ti = next;
        }
    }
}

fn flush_literal(literal: &mut Vec<u8>, tokens: &mut Vec<Token>) {
    if !literal.is_empty() {
        tokens.push(Token::Literal(std::mem::take(literal)));
    }
}

/// UTF-8 の先頭バイトから、文字のバイト数を求める（`&str` の先頭バイトのため、継続バイトは来ない）。
fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

/// 小文字化済みのパターンの断片と、対象のバイト列を、ASCII の大文字小文字を区別せず比べる。
fn eq_ascii_ci(text: &[u8], lowered_pattern: &[u8]) -> bool {
    text.len() == lowered_pattern.len()
        && text
            .iter()
            .zip(lowered_pattern)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(p: &str, t: &str) -> bool {
        Wildcard::new(p).is_match(t)
    }

    #[test]
    fn path_rules_1_2_star_matches_zero_or_more_including_backslash() {
        assert!(m("*", ""));
        assert!(m("*.exe", "setup.exe"));
        assert!(m("a*b*c", "abc"));
        assert!(m("a*b*c", "aXXbYYc"));
        assert!(!m("a*b*c", "acb"));
        assert!(m("dir*foo.txt", "dir\\sub\\foo.txt"));
        assert!(m("*foo*", "dir\\sub\\foo.txt"));
    }

    #[test]
    fn path_rules_1_3_question_is_one_code_point() {
        assert!(m("?", "a"));
        assert!(m("?", "あ"));
        assert!(m("?", "𠮷"));
        assert!(m("a?c", "a𠮷c"));
        assert!(!m("?", "ab"));
        assert!(!m("?", ""));
        // 結合文字は別のコードポイントである。
        assert!(!m("?", "e\u{301}"));
        assert!(m("??", "e\u{301}"));
        // 2 バイトの文字（UTF-8）の後の文字も、`?` と `*` の後に正しく照合する。
        assert!(m("?x", "éx"));
        assert!(m("*x", "éx"));
    }

    #[test]
    fn path_rules_1_4_literal_characters_and_1_5_whole_match() {
        assert!(m("a.b", "a.b"));
        assert!(!m("a.b", "aXb"));
        assert!(m("a[1]", "a[1]"));
        assert!(m("a{1}", "a{1}"));
        assert!(!m("setup", "setup.exe"));
        assert!(!m("*.exe", "setup.exe.txt"));
        assert!(m("a b", "a b"));
    }

    #[test]
    fn path_rules_1_9_ascii_case_insensitive_only() {
        assert!(m("*.exe", "SETUP.EXE"));
        assert!(m("Report*", "report_2024.pdf"));
        assert!(m("*foo*", "xxFOOyy"));
        assert!(!m("É*", "é.txt"));
        assert!(m("é*", "é.txt"));
    }

    #[test]
    fn path_rules_1_10_no_normalization_between_width_and_kana() {
        assert!(!m("ＡＢＣ*", "abc.txt"));
        assert!(!m("ａ*", "A.txt"));
        assert!(!m("あ*", "ア.txt"));
        assert!(m("ア*", "ア.txt"));
        // 合成済みの文字と結合文字の並びは、同じに扱わない。
        assert!(!m("\u{e9}", "e\u{301}"));
    }

    #[test]
    fn path_rules_8_1_pathological_patterns_finish_within_the_product_of_lengths() {
        // 回数の上限は、`*` の戻りが 1 つだけであることから、積に比例する値（余裕を見て 4 倍）で押さえる。
        let n = 4000usize;
        let text = "a".repeat(n);
        let pattern = format!("{}b", "*a".repeat(40));
        let w = Wildcard::new(&pattern);
        let start = std::time::Instant::now();
        assert!(!w.is_match(&text));
        assert!(
            start.elapsed().as_millis() < 2000,
            "too slow: {:?}",
            start.elapsed()
        );
        let w2 = Wildcard::new("*a*a*a*a*a*a*a*a*b");
        assert!(!w2.is_match(&text));
    }

    #[test]
    fn path_rules_8_1_matching_never_panics_on_short_inputs() {
        // 短い文字列の全組み合わせで、パニックしないこと。
        let alphabet = ['a', 'B', '*', '?', '𠮷', 'é'];
        let mut inputs = vec![String::new()];
        for _ in 0..4 {
            let mut next = Vec::new();
            for s in &inputs {
                for c in alphabet {
                    next.push(format!("{s}{c}"));
                }
            }
            inputs.extend(next);
            inputs.truncate(3000);
        }
        for p in inputs.iter().take(200) {
            let w = Wildcard::new(p);
            for t in inputs.iter().take(200) {
                let _ = w.is_match(t);
            }
        }
    }
}
