//! パスを受け取るファイル システムの呼び出しに付ける、長いパス用の接頭辞（`nfr/7.3`）。
//!
//! `LongPathsEnabled` が 0 の環境では、通常の表記の 260 文字を超えるパスを、列挙も、フォルダーを開くこともできない
//! （PoC-07 の A25）。 そのため、絶対パスは、`\\?\` を付けて渡す。 接頭辞つきのパスは、Windows が正規化しない
//! ため、呼び出し側は、正準な（`.` と `..` と重複した区切りがない）パスを渡す。
//! 純粋な文字列の処理で、どの OS でも試験できる。

/// Win32 のパスの長さの上限（UTF-16 の符号単位）。 超える場合は、接頭辞を付けても扱えない。
const PATH_MAX_UNITS: usize = 32_767;

/// 絶対パスに、長いパス用の接頭辞を付ける。 すでに付いているパス、相対パス、長すぎるパスは、そのまま返す。
#[must_use]
pub fn to_extended(path: &str) -> String {
    if path.starts_with(r"\\?\")
        || path.starts_with(r"\\.\")
        || path.encode_utf16().count() > PATH_MAX_UNITS
    {
        return path.to_string();
    }
    if let Some(rest) = path.strip_prefix(r"\\") {
        return format!(r"\\?\UNC\{rest}");
    }
    let b = path.as_bytes();
    let drive_abs = b.len() >= 3
        && b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && b.get(2) == Some(&b'\\');
    if drive_abs {
        format!(r"\\?\{path}")
    } else {
        path.to_string()
    }
}

/// NUL で終わる UTF-16 の列にする（Win32 の `*W` 関数に渡す）。
#[must_use]
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfr_7_3_drive_paths_get_the_extended_prefix() {
        assert_eq!(to_extended(r"C:\a\b.txt"), r"\\?\C:\a\b.txt");
        assert_eq!(to_extended(r"c:\"), r"\\?\c:\");
        let long = format!(r"C:\{}", "d\\".repeat(200));
        assert!(to_extended(&long).starts_with(r"\\?\C:\d\"));
    }

    #[test]
    fn nfr_7_3_unc_paths_use_the_unc_form() {
        assert_eq!(
            to_extended(r"\\srv\share\f.txt"),
            r"\\?\UNC\srv\share\f.txt"
        );
    }

    #[test]
    fn nfr_7_3_prefixed_relative_and_oversized_paths_are_unchanged() {
        assert_eq!(to_extended(r"\\?\C:\a"), r"\\?\C:\a");
        assert_eq!(to_extended(r"\\.\COM1"), r"\\.\COM1");
        for p in ["", "a.txt", r"a\b", r"C:a", r"C:", r"\a", "日本語"] {
            assert_eq!(to_extended(p), p, "{p:?}");
        }
        let huge = format!(r"C:\{}", "x".repeat(40_000));
        assert_eq!(to_extended(&huge), huge);
    }

    #[test]
    fn nfr_1_6_wide_is_nul_terminated_utf16() {
        assert_eq!(wide("a"), vec![0x61, 0]);
        assert_eq!(wide("😀"), vec![0xD83D, 0xDE00, 0]);
        assert_eq!(wide(""), vec![0]);
    }
}
