//! 環境変数（`%NAME%`）の展開（`nfr/5.8`、`nfr/5.9`）。
//!
//! 環境変数の取得は、呼び出し側が関数で渡す（OS に依存しないため）。 展開した結果は、再度展開しない。

use super::limits::EXPANDED_PATH_MAX_UNITS;

/// 展開の失敗。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpandError {
    /// 環境変数が未定義。 名前を持つ（設定ファイルに書かれた名前）。
    Undefined(String),
    /// 展開後の長さが上限を超えた。
    TooLong,
}

/// 環境変数の名前として許す文字か。 パスに使えない文字と空白は、名前に含めない（`50% off` などを誤って展開しないため）。
fn is_name_char(c: char) -> bool {
    !c.is_whitespace()
        && !matches!(
            c,
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '%'
        )
        && !c.is_control()
}

/// 展開の結果の 1 区間。
enum Piece<'a> {
    /// そのまま出す文字列。
    Text(&'a str),
    /// 環境変数の参照（名前、元の表記）。
    Var(&'a str, &'a str),
}

fn split(input: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let rest = input;
    let mut literal_start = 0usize;
    let mut idx = 0usize;
    while let Some(off) = rest.get(idx..).and_then(|s| s.find('%')) {
        let open = idx + off;
        let after = open + 1;
        let close = rest
            .get(after..)
            .and_then(|s| s.find('%'))
            .map(|o| after + o);
        let name = close.and_then(|c| rest.get(after..c));
        match (close, name) {
            (Some(c), Some(n)) if !n.is_empty() && n.chars().all(is_name_char) => {
                if let Some(t) = rest.get(literal_start..open) {
                    out.push(Piece::Text(t));
                }
                if let Some(orig) = rest.get(open..=c) {
                    out.push(Piece::Var(n, orig));
                }
                idx = c + 1;
                literal_start = idx;
            }
            (Some(c), Some("")) => idx = c + 1, // `%%` は、そのまま文字として残す
            _ => idx = after,
        }
    }
    if let Some(t) = rest.get(literal_start..) {
        out.push(Piece::Text(t));
    }
    out
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 環境変数を展開する。 未定義と長さの超過は、失敗にする。
///
/// # Errors
/// 未定義の変数があれば [`ExpandError::Undefined`]、結果が上限を超えれば [`ExpandError::TooLong`]。
pub fn expand_env(
    input: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ExpandError> {
    let mut out = String::new();
    // 区間ごとに全体を数え直さず、長さを加算する（全体レビュー A23）。
    let mut len = 0usize;
    for p in split(input) {
        let piece = match p {
            Piece::Text(t) => t.to_string(),
            Piece::Var(name, _) => match lookup(name) {
                Some(v) => v,
                None => return Err(ExpandError::Undefined(name.to_string())),
            },
        };
        len += units(&piece);
        out.push_str(&piece);
        if len > EXPANDED_PATH_MAX_UNITS {
            return Err(ExpandError::TooLong);
        }
    }
    Ok(out)
}

/// 環境変数を展開する。 未定義の変数は、そのまま残す。 結果が上限を超える場合は、入力のまま返す（実行モード用）。
#[must_use]
pub fn expand_env_lenient(input: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut len = 0usize;
    for p in split(input) {
        let piece = match p {
            Piece::Text(t) => t.to_string(),
            Piece::Var(name, orig) => lookup(name).unwrap_or_else(|| orig.to_string()),
        };
        len += units(&piece);
        out.push_str(&piece);
        if len > EXPANDED_PATH_MAX_UNITS {
            return input.to_string();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<String> {
        match name.to_ascii_uppercase().as_str() {
            "USERPROFILE" => Some(r"C:\Users\me".to_string()),
            "APPDATA" => Some(r"C:\Users\me\AppData\Roaming".to_string()),
            "TRICKY" => Some("%USERPROFILE%".to_string()),
            "PROGRAMFILES(X86)" => Some(r"C:\Program Files (x86)".to_string()),
            _ => None,
        }
    }

    #[test]
    fn nfr_5_8_expands_one_and_many_and_is_case_insensitive_via_lookup() {
        assert_eq!(
            expand_env(r"%USERPROFILE%\x", &env).as_deref(),
            Ok(r"C:\Users\me\x")
        );
        assert_eq!(
            expand_env(r"%userprofile%;%APPDATA%", &env).as_deref(),
            Ok(r"C:\Users\me;C:\Users\me\AppData\Roaming")
        );
        assert_eq!(
            expand_env("%ProgramFiles(x86)%", &env).as_deref(),
            Ok(r"C:\Program Files (x86)")
        );
        assert_eq!(expand_env("no vars", &env).as_deref(), Ok("no vars"));
        assert_eq!(expand_env("", &env).as_deref(), Ok(""));
    }

    #[test]
    fn nfr_5_9_undefined_variable_is_an_error_with_its_name() {
        assert_eq!(
            expand_env(r"%NOPE%\x", &env),
            Err(ExpandError::Undefined("NOPE".to_string()))
        );
        assert_eq!(
            expand_env(r"%USERPROFILE%\%NOPE%", &env),
            Err(ExpandError::Undefined("NOPE".to_string()))
        );
    }

    #[test]
    fn nfr_5_8_unclosed_empty_and_non_name_percent_are_literal() {
        assert_eq!(expand_env("100%", &env).as_deref(), Ok("100%"));
        assert_eq!(expand_env("a%%b", &env).as_deref(), Ok("a%%b"));
        assert_eq!(
            expand_env("50% of 100%", &env).as_deref(),
            Ok("50% of 100%")
        );
        assert_eq!(
            expand_env("%USERPROFILE", &env).as_deref(),
            Ok("%USERPROFILE")
        );
        assert_eq!(
            expand_env("%%USERPROFILE%", &env).as_deref(),
            Ok("%%USERPROFILE%")
        );
    }

    #[test]
    fn nfr_5_8_expansion_is_not_recursive() {
        assert_eq!(expand_env("%TRICKY%", &env).as_deref(), Ok("%USERPROFILE%"));
    }

    #[test]
    fn nfr_5_8_too_long_result_is_rejected() {
        let big = |n: &str| (n == "BIG").then(|| "x".repeat(20_000));
        assert_eq!(expand_env("%BIG%", &big).map(|s| s.len()), Ok(20_000));
        assert_eq!(expand_env("%BIG%%BIG%", &big), Err(ExpandError::TooLong));
    }

    /// 上限ちょうどの長さは、受け付ける（超えたときだけ失敗にする）。
    #[test]
    fn nfr_5_8_a_result_of_exactly_the_maximum_length_is_accepted() {
        let max = |n: &str| (n == "MAX").then(|| "x".repeat(32_767));
        assert_eq!(expand_env("%MAX%", &max).map(|s| s.len()), Ok(32_767));
        assert_eq!(expand_env_lenient("%MAX%", &max).len(), 32_767);
        assert_eq!(expand_env("%MAX%y", &max), Err(ExpandError::TooLong));
    }

    #[test]
    fn actions_4_2_lenient_keeps_undefined_and_too_long_input() {
        assert_eq!(
            expand_env_lenient(r"%USERPROFILE%\%NOPE%", &env),
            r"C:\Users\me\%NOPE%"
        );
        let big = |n: &str| (n == "BIG").then(|| "x".repeat(20_000));
        assert_eq!(expand_env_lenient("%BIG%%BIG%", &big), "%BIG%%BIG%");
    }

    #[test]
    fn nfr_7_2_multibyte_and_odd_inputs_do_not_panic() {
        for s in [
            "%日本語%",
            "%%%",
            "%",
            "%%",
            "あ%い%う",
            "%\u{0}%",
            "%a%b%c%",
        ] {
            let _ = expand_env(s, &env);
            let _ = expand_env_lenient(s, &env);
        }
    }
}
