//! 引数の引用と、`cmd.exe` のメタ文字（`actions/3.5`、`3.6`、`3.8`）。
//!
//! 引用は、Microsoft の C ランタイムの引数の分割の規則に従う。 規則の原文: 「偶数個の `\` の後の `"` は、`\` の半分を
//! 引数に入れ、区切りとして解釈する。 奇数個の `\` の後の `"` は、`\` の半分を引数に入れ、リテラルの `"` とする」
//! （Microsoft Learn、Parsing C command-line arguments）。

/// コマンド ラインの長さの上限（UTF-16 の符号単位。 終端の NUL を除く）。 `CreateProcess` の `lpCommandLine` の上限（32,767）に合わせる。
pub const COMMAND_LINE_MAX_UNITS: usize = 32_766;
/// `cmd.exe` が解釈するコマンド ラインの上限（文字数）。 出典: Microsoft Learn「Command prompt line string limitation」。
pub const CMD_COMMAND_LINE_MAX_UNITS: usize = 8_191;

/// 1 つの引数を引用する。 空の引数、空白、タブ、二重引用符を含む引数は、二重引用符で囲む。
/// `force` が真なら、必ず囲む。
#[must_use]
pub fn argv_quote(arg: &str, force: bool) -> String {
    if !force && !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{b}', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                // `"` の直前の `\` は 2 倍にし、`\` を足して `"` をエスケープする。
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(c);
            }
        }
    }
    // 末尾の `\` は、閉じの引用符の前で 2 倍にする。
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// 引数を、空白で連結したコマンド ラインにする。
#[must_use]
pub fn join_args(args: &[String], force: bool) -> String {
    args.iter()
        .map(|a| argv_quote(a, force))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `cmd.exe` が特別に扱う文字（`& | < > ^ ( ) % ! @ "`）のうち、最初に見つかったもの。
/// 根拠: `cmd` の公式文書が、`&`、`|`、`( )` は `^` か引用符が要る、引用符を残す条件に `& < > ( ) @ ^ |` を含まない、
/// と記すこと、およびバッチの引数の展開（`%`）、遅延展開（`!`）、引用符の対応を壊す `"`。
#[must_use]
pub fn cmd_meta_in(path: &str) -> Option<char> {
    path.chars().find(|c| {
        matches!(
            c,
            '&' | '|' | '<' | '>' | '^' | '(' | ')' | '%' | '!' | '@' | '"' | '\r' | '\n'
        )
    })
}

/// UTF-16 の符号単位の数。
#[must_use]
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 引数入力モードで入力された文字列を、引数に分ける（`actions/6.16`）。 Microsoft の C ランタイムの規則と同じ:
/// 空白とタブで区切り、`"` で囲んだ部分は 1 つにまとめる（`"` は取り除く）。 `\"` は `"` の文字、
/// 閉じていない `"` は、末尾までを 1 つにまとめる。 起動されたプログラムが、同じ規則で引数を分けるため、挙動が一致する。
#[must_use]
pub fn split_typed_args(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut args: Vec<String> = Vec::new();
    let mut i = 0usize;
    loop {
        while chars.get(i).is_some_and(|c| *c == ' ' || *c == '\t') {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut arg = String::new();
        let mut in_quotes = false;
        loop {
            let mut backslashes = 0usize;
            while chars.get(i) == Some(&'\\') {
                backslashes += 1;
                i += 1;
            }
            if chars.get(i) == Some(&'"') {
                arg.push_str(&"\\".repeat(backslashes / 2));
                if backslashes % 2 == 1 {
                    arg.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
                i += 1;
            } else {
                arg.push_str(&"\\".repeat(backslashes));
                match chars.get(i) {
                    None => break,
                    Some(c) if (*c == ' ' || *c == '\t') && !in_quotes => break,
                    Some(c) => {
                        arg.push(*c);
                        i += 1;
                    }
                }
            }
        }
        args.push(arg);
    }
    args
}

/// 引数入力モードで入力された引数に、`cmd.exe` が解釈する文字（`& | < > ^ % !`）があるとき、その文字。
/// `cmd.exe` が解釈する実行（`.bat`、`.cmd`）に、入力を渡す前の検査（`actions/6.10`）。 位置（引用符の中か外か）は、問わない。
/// 引用符の中の `&` は、`cmd.exe` が解釈しないが、Furler の分割（`\"` は引用符の文字）と `cmd.exe`（`"` は常に切り替え）で、
/// 引用符の対応が食い違いうるため、判定に使わない。 根拠（実機。 PoC-19 の `--cmdchars`）: `& | < >` は解釈され、`%` は引用符の中でも
/// 展開され、`^` は引用符の外で消える。 `!` は既定では解釈されないが、遅延展開を有効にした環境があるため拒否する。
/// `( ) @ , ; =` と、対にならない `"` は、そのまま渡る（拒否しない）。 `"` は、`& | < > ^ % !` を拒否するため、injection の経路にならない。
#[must_use]
pub fn cmd_meta_in_typed(text: &str) -> Option<char> {
    // 改行は、`cmd.exe` が、コマンドの終わりとして解釈する（全体レビュー ACT-03）。
    text.chars()
        .find(|c| matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '!' | '\r' | '\n'))
}

/// 入力に、閉じていない `"` があるか。 `split_typed_args` と同じ規則（偶数個の `\` の後の `"` が、囲みの開始と終了）。
/// `{args}` の後ろに要素が続くと、閉じていない引用符が、後続の引数を巻き込む。
#[must_use]
pub fn has_unclosed_quote(text: &str) -> bool {
    let mut in_quotes = false;
    let mut backslashes = 0usize;
    for c in text.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                if backslashes.is_multiple_of(2) {
                    in_quotes = !in_quotes;
                }
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
    }
    in_quotes
}

#[cfg(test)]
pub(crate) fn split_command_line(cmd: &str) -> Vec<String> {
    split_typed_args(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 入力の分割（actions/6.16）: 空白とタブで区切り、`"` で囲んだ部分は 1 つにまとめて `"` を取り除く。
    #[test]
    fn actions_6_16_split_typed_args_follows_the_c_runtime_rules() {
        let v = |a: &[&str]| a.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        assert_eq!(split_typed_args(""), Vec::<String>::new());
        assert_eq!(split_typed_args("   \t "), Vec::<String>::new());
        assert_eq!(split_typed_args("a b"), v(&["a", "b"]));
        assert_eq!(split_typed_args("  a \t b  "), v(&["a", "b"]));
        assert_eq!(split_typed_args(r#""vim: mode" x"#), v(&["vim: mode", "x"]));
        // 引用符が、語の途中で、囲みを始める。
        assert_eq!(split_typed_args(r#"a"b c"d"#), v(&["ab cd"]));
        // 空の引数は、残る。
        assert_eq!(split_typed_args(r#"a "" b"#), v(&["a", "", "b"]));
        // `\"` は `"` の文字。 偶数個の `\` の後の `"` は、区切り。 `"` の前でない `\` は、そのまま。
        assert_eq!(split_typed_args(r#"a\"b"#), v(&["a\"b"]));
        assert_eq!(split_typed_args(r#""a\\" b"#), v(&["a\\", "b"]));
        assert_eq!(split_typed_args(r"C:\dir\x y"), v(&["C:\\dir\\x", "y"]));
        // 閉じていない `"` は、末尾までを 1 つにまとめる。
        assert_eq!(split_typed_args(r#"a "b c"#), v(&["a", "b c"]));
        assert_eq!(
            split_typed_args("日本語 \"全 角\""),
            v(&["日本語", "全 角"])
        );
    }

    /// 引数入力モードの入力の、`cmd.exe` の特殊文字（actions/6.10）。
    #[test]
    fn actions_6_10_cmd_meta_in_typed_rejects_special_characters_and_odd_quotes() {
        for c in ['&', '|', '<', '>', '^', '%', '!'] {
            assert_eq!(cmd_meta_in_typed(&format!("a{c}b")), Some(c), "{c}");
        }
        // 引数の位置では、特別な意味を持たない文字と、通常の文字は、許す。
        for ok in [
            "",
            "a b",
            "( ) @ , ; =",
            r#""a b" c"#,
            r#""a" "b""#,
            "日本語",
        ] {
            assert_eq!(cmd_meta_in_typed(ok), None, "{ok}");
        }
        // 対にならない `"` は、拒否しない（実機: そのまま渡る）。
        for ok in [r#"a "b"#, r#"""""#, r#"""#, r#"a "b c"#] {
            assert_eq!(cmd_meta_in_typed(ok), None, "{ok}");
        }
        // 引用符の中の特殊文字も、拒否する（位置を問わない）。
        for (text, want) in [(r#""a&b" c"#, '&'), (r#""%X%""#, '%'), (r#"a "b&c"#, '&')] {
            assert_eq!(cmd_meta_in_typed(text), Some(want), "{text}");
        }
        // 先に見つかる特殊文字を返す。
        assert_eq!(cmd_meta_in_typed("a|b&c"), Some('|'));
    }

    /// PoC-08 の 39 事例。
    pub(crate) fn poc_cases() -> Vec<String> {
        let s = |x: &str| x.to_string();
        vec![
            s("plain.txt"),
            s("a b.txt"),
            s("a  b.txt"),
            s("a&b.txt"),
            s("a^b.txt"),
            s("a%PATH%b.txt"),
            s("a!b.txt"),
            s("a=b.txt"),
            s("a;b.txt"),
            s("a,b.txt"),
            s("a\u{3000}b.txt"),
            s("-rf.txt"),
            s("--help"),
            s("/c"), // check_win_api: allow（引用の試験データ）
            s("{path}"),
            s("@file"),
            s("'q'"),
            s("(p)"),
            s("[b]"),
            s("a`b"),
            s("$var"),
            s("~t"),
            s("a#b"),
            s("C:\\dir with space\\file name.txt"),
            s("C:\\dir\\"),
            s("C:\\a b\\"),
            s("\"quoted\""),
            s("a\"b"),
            s("trailing\\"),
            s("\\\\server\\share\\x y.txt"),
            s(""),
            s("日本語.txt"),
            s("𠮷野家.lnk"),
            s("e\u{0301}.txt"),
            s("a|b"),
            s("a<b"),
            s("a>b"),
            s("a&calc.exe"),
            s("x\" & calc & \""),
        ]
    }

    #[test]
    fn actions_3_5_all_39_poc_cases_round_trip_through_the_microsoft_splitting_rules() {
        let cases = poc_cases();
        assert_eq!(cases.len(), 39);
        for c in &cases {
            for force in [false, true] {
                assert_eq!(
                    split_command_line(&argv_quote(c, force)),
                    vec![c.clone()],
                    "{c:?} force={force}"
                );
            }
        }
        // 複数の引数の連結も、元の列に戻る。
        let joined = join_args(&cases, false);
        assert_eq!(split_command_line(&joined), cases);
        assert_eq!(split_command_line(&join_args(&cases, true)), cases);
    }

    #[test]
    fn actions_3_5_quoting_shapes() {
        assert_eq!(argv_quote("plain", false), "plain");
        assert_eq!(argv_quote("plain", true), "\"plain\"");
        assert_eq!(argv_quote("", false), "\"\"");
        assert_eq!(argv_quote("a b", false), "\"a b\"");
        assert_eq!(argv_quote("a\"b", false), "\"a\\\"b\"");
        assert_eq!(argv_quote("C:\\a b\\", false), "\"C:\\a b\\\\\"");
        assert_eq!(argv_quote("a\\\"b", false), "\"a\\\\\\\"b\"");
        assert_eq!(
            argv_quote("x\\y", false),
            "x\\y",
            "引用符の前でない `\\` は、そのまま"
        );
    }

    #[test]
    fn actions_3_5_generated_arguments_round_trip() {
        let alphabet = ['a', ' ', '\\', '"', '\t', '&', 'é'];
        let mut inputs = vec![String::new()];
        for _ in 0..6 {
            let mut next = Vec::new();
            for s in &inputs {
                for c in alphabet {
                    next.push(format!("{s}{c}"));
                }
            }
            inputs = next;
        }
        for a in &inputs {
            assert_eq!(
                split_command_line(&argv_quote(a, false)),
                vec![a.clone()],
                "{a:?}"
            );
        }
    }

    #[test]
    fn actions_3_8_cmd_meta_characters_are_detected() {
        for c in ['&', '|', '<', '>', '^', '(', ')', '%', '!', '@', '"'] {
            assert_eq!(cmd_meta_in(&format!("a{c}b")), Some(c), "{c}");
        }
        for ok in [
            "plain",
            "a b",
            "a=b;c,d",
            "[x]{y}'z`~+#$",
            "日本語\\パス",
            "a\u{3000}b",
        ] {
            assert_eq!(cmd_meta_in(ok), None, "{ok}");
        }
        assert_eq!(cmd_meta_in("a&b|c"), Some('&'));
    }

    #[test]
    fn actions_3_6_length_limit_is_counted_in_utf16_units() {
        assert_eq!(utf16_len("a𠮷"), 3);
        assert_eq!(COMMAND_LINE_MAX_UNITS, 32_766);
    }
}
