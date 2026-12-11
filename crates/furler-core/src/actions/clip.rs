//! フルパスの文字列（`actions/6.7`）。

use super::target::AbsPath;

/// 対象のフルパスを、1 件ごとに改行（`\r\n`）で区切った文字列にする。 末尾に区切りを付けない。
#[must_use]
pub fn path_text(paths: &[AbsPath]) -> String {
    paths
        .iter()
        .map(AbsPath::as_str)
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> AbsPath {
        AbsPath::new(s).unwrap()
    }

    #[test]
    fn actions_6_7_one_many_and_empty() {
        assert_eq!(path_text(&[p("C:\\a\\b.txt")]), "C:\\a\\b.txt");
        assert_eq!(path_text(&[p("C:\\a"), p("D:\\b c")]), "C:\\a\r\nD:\\b c");
        assert_eq!(path_text(&[]), "");
    }

    #[test]
    fn actions_6_7_names_with_surrogate_pairs_and_newlines_in_other_positions_are_kept() {
        let s = path_text(&[p("C:\\𠮷野家.txt"), p("C:\\e\u{301}")]);
        assert_eq!(s.matches("\r\n").count(), 1);
        assert!(s.starts_with("C:\\𠮷野家.txt") && !s.ends_with("\r\n"));
        assert_eq!(
            s.encode_utf16().count(),
            "C:\\𠮷野家.txt\r\nC:\\e\u{301}".encode_utf16().count()
        );
    }
}
