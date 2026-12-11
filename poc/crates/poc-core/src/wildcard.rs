//! ワイルドカード（`*`、`?`）の照合器。全体一致で、ASCII の大文字小文字を区別しない。

/// パターンの要素。
enum Token {
    /// 小文字にした ASCII を含む、そのままの文字列。
    Literal(Vec<u8>),
    /// `?`（任意の 1 文字。サロゲート ペアの文字も 1 文字）。
    AnyChar,
    /// `*`（0 文字以上。`\` も含む）。
    Star,
}

/// コンパイル済みのワイルドカード。
pub struct Wildcard {
    tokens: Vec<Token>,
}

impl Wildcard {
    /// パターンを解釈する。どの文字列も有効で、失敗しない。
    pub fn new(pattern: &str) -> Self {
        let mut tokens: Vec<Token> = Vec::new();
        let mut literal: Vec<u8> = Vec::new();
        let flush = |literal: &mut Vec<u8>, tokens: &mut Vec<Token>| {
            if !literal.is_empty() {
                tokens.push(Token::Literal(std::mem::take(literal)));
            }
        };
        for ch in pattern.chars() {
            match ch {
                '*' => {
                    flush(&mut literal, &mut tokens);
                    if !matches!(tokens.last(), Some(Token::Star)) {
                        tokens.push(Token::Star);
                    }
                }
                '?' => {
                    flush(&mut literal, &mut tokens);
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
        flush(&mut literal, &mut tokens);
        Self { tokens }
    }

    /// 文字列の全体が一致するかを返す。
    pub fn is_match(&self, text: &str) -> bool {
        let t = text.as_bytes();
        let (mut ti, mut pi) = (0usize, 0usize);
        // 直近の `*` の次の要素の位置と、その `*` が消費し終えた位置。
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
                Some(Token::AnyChar) => {
                    if ti < t.len() {
                        ti = (ti + utf8_len(t[ti])).min(t.len());
                        pi += 1;
                        true
                    } else {
                        false
                    }
                }
                Some(Token::Literal(lit)) => {
                    let end = ti + lit.len();
                    if end <= t.len() && eq_ascii_ci(&t[ti..end], lit) {
                        ti = end;
                        pi += 1;
                        true
                    } else {
                        false
                    }
                }
            };
            if advanced {
                continue;
            }
            // 不一致。直近の `*` に 1 文字多く消費させてやり直す。
            let Some((after_star, consumed)) = star else { return false };
            if consumed >= t.len() {
                return false;
            }
            let next = (consumed + utf8_len(t[consumed])).min(t.len());
            star = Some((after_star, next));
            pi = after_star;
            ti = next;
        }
    }
}

/// UTF-8 の先頭バイトから、文字のバイト数を求める。
fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

/// `lowered_pattern` は小文字化済みとして、ASCII の大文字小文字を区別せず比べる。
fn eq_ascii_ci(text: &[u8], lowered_pattern: &[u8]) -> bool {
    text.iter().zip(lowered_pattern).all(|(a, b)| a.to_ascii_lowercase() == *b)
}
