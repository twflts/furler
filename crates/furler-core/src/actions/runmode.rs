//! 実行モードの入力の解釈（`actions/4.2`〜`4.4`、`4.6`）。

use super::Fs;
use crate::common::env_expand::expand_env_lenient;

/// 実行モードの入力を、対象と引数に分けたもの。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunInput {
    /// 実行する対象（パス、コマンド名、URL）。 形は判定しない。
    pub target: String,
    /// 引数（前の空白を除いただけで、入力のまま）。
    pub params: String,
}

/// 実行モードの入力を解釈する。 空の入力は `None`。
///
/// 前後の空白を除き、環境変数を展開する（未定義は、そのまま残す）。 全体が存在するパスなら、全体を対象にする。
/// そうでなければ、先頭が `"` なら、対応する `"` までを対象（引用符を除く）、その後を引数にする。
/// それ以外は、最初の空白までを対象、残りを引数にする。
#[must_use]
pub fn parse_run_input(
    input: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
    fs: &dyn Fs,
) -> Option<RunInput> {
    let expanded = expand_env_lenient(input.trim(), lookup);
    let expanded = expanded.trim();
    if expanded.is_empty() {
        return None;
    }
    if fs.exists(expanded) {
        return Some(RunInput {
            target: expanded.to_string(),
            params: String::new(),
        });
    }
    if let Some(rest) = expanded.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return Some(RunInput {
            target: rest.get(..end)?.to_string(),
            params: rest.get(end + 1..)?.trim_start().to_string(),
        });
    }
    match expanded.split_once(char::is_whitespace) {
        Some((first, rest)) => Some(RunInput {
            target: first.to_string(),
            params: rest.trim_start().to_string(),
        }),
        None => Some(RunInput {
            target: expanded.to_string(),
            params: String::new(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct SetFs(HashSet<String>);

    impl Fs for SetFs {
        fn exists(&self, p: &str) -> bool {
            self.0.contains(p)
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            false
        }
    }

    fn env(n: &str) -> Option<String> {
        match n {
            "SystemRoot" => Some("C:\\Windows".to_string()),
            "SP" => Some("C:\\a b".to_string()),
            _ => None,
        }
    }

    fn p(input: &str, existing: &[&str]) -> Option<RunInput> {
        parse_run_input(
            input,
            &env,
            &SetFs(existing.iter().map(|s| (*s).to_string()).collect()),
        )
    }

    fn ri(t: &str, a: &str) -> Option<RunInput> {
        Some(RunInput {
            target: t.to_string(),
            params: a.to_string(),
        })
    }

    #[test]
    fn actions_4_6_empty_and_blank_input_runs_nothing() {
        assert_eq!(p("", &[]), None);
        assert_eq!(p("   \t ", &[]), None);
    }

    #[test]
    fn actions_4_2_environment_variables_expand_and_undefined_ones_stay() {
        assert_eq!(
            p("%SystemRoot%\\notepad.exe -x", &[]),
            ri("C:\\Windows\\notepad.exe", "-x")
        );
        assert_eq!(p("%NOPE%\\x.exe", &[]), ri("%NOPE%\\x.exe", ""));
    }

    #[test]
    fn actions_4_3_a_whole_input_that_exists_is_the_target_even_with_spaces() {
        assert_eq!(
            p(
                "C:\\Program Files\\App\\a.exe",
                &["C:\\Program Files\\App\\a.exe"]
            ),
            ri("C:\\Program Files\\App\\a.exe", "")
        );
        assert_eq!(p("  %SP%\\x  ", &["C:\\a b\\x"]), ri("C:\\a b\\x", ""));
        // 存在しないときは、先頭の語。
        assert_eq!(
            p("C:\\Program Files\\App\\a.exe", &[]),
            ri("C:\\Program", "Files\\App\\a.exe")
        );
    }

    #[test]
    fn actions_4_4_quoted_head_or_first_word_with_arguments_kept_verbatim() {
        assert_eq!(
            p("\"C:\\Program Files\\a.exe\" --flag  two", &[]),
            ri("C:\\Program Files\\a.exe", "--flag  two")
        );
        assert_eq!(p("\"C:\\a.exe\"", &[]), ri("C:\\a.exe", ""));
        assert_eq!(p("notepad   a b  c ", &[]), ri("notepad", "a b  c"));
        assert_eq!(p("calc", &[]), ri("calc", ""));
        assert_eq!(
            p("https://example.com/a b", &[]),
            ri("https://example.com/a", "b")
        );
        assert_eq!(
            p("https://example.com/?q=1&x=2", &[]),
            ri("https://example.com/?q=1&x=2", "")
        );
    }

    #[test]
    fn actions_4_4_an_unclosed_quote_falls_back_to_the_first_word() {
        assert_eq!(p("\"C:\\a b.exe -x", &[]), ri("\"C:\\a", "b.exe -x"));
        assert_eq!(p("\"", &[]), ri("\"", ""));
        assert_eq!(p("\"\" x", &[]), ri("", "x"));
    }
}
