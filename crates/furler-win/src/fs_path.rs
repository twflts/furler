//! パスを受け取るファイル システムの呼び出しに付ける、長いパス用の接頭辞（`nfr/7.3`）。
//!
//! `LongPathsEnabled` が 0 の環境では、通常の表記の 260 文字を超えるパスを、列挙も、フォルダーを開くこともできない
//! （PoC-07 の A25）。 そのため、絶対パスは、`\\?\` を付けて渡す。 接頭辞つきのパスは、Windows が正規化しない
//! ため、呼び出し側は、正準な（`.` と `..` と重複した区切りがない）パスを渡す。
//! 純粋な文字列の処理で、どの OS でも試験できる。

/// Win32 のパスの長さの上限（UTF-16 の符号単位）。 超える場合は、接頭辞を付けても扱えない。
const PATH_MAX_UNITS: usize = 32_767;

/// 絶対パスに、長いパス用の接頭辞を付ける。 すでに付いているパス、相対パス、接頭辞を付けると上限を超えるパス、
/// サーバー名のない UNC は、そのまま返す。
#[must_use]
pub fn to_extended(path: &str) -> String {
    if path.starts_with(r"\\?\") || path.starts_with(r"\\.\") {
        return path.to_string();
    }
    let units = path.encode_utf16().count();
    if let Some(rest) = path.strip_prefix(r"\\") {
        // `\\` が `\\?\UNC\` に変わり、6 単位増える。
        if rest.is_empty() || rest.starts_with('\\') || units + 6 > PATH_MAX_UNITS {
            return path.to_string();
        }
        return format!(r"\\?\UNC\{rest}");
    }
    let b = path.as_bytes();
    let drive_abs = b.len() >= 3
        && b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && b.get(2) == Some(&b'\\');
    if drive_abs && units + 4 <= PATH_MAX_UNITS {
        format!(r"\\?\{path}")
    } else {
        path.to_string()
    }
}

/// 親のフォルダーのパスと、子の名前（UTF-16。孤立したサロゲートを含み得る）から、接頭辞つきのパスを作る（NUL なし）。
/// ドライブ直下の親は、`C:`（区切りなし）で渡される。 `C:` のままでは、絶対パスと見なされず、接頭辞が付かない。
#[must_use]
pub fn extended_child(parent: &str, name: &[u16]) -> Vec<u16> {
    let b = parent.as_bytes();
    let is_drive_only = b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    let mut units: Vec<u16> = if is_drive_only {
        to_extended(&format!("{parent}\\"))
    } else {
        to_extended(parent)
    }
    .encode_utf16()
    .collect();
    if units.last() != Some(&u16::from(b'\\')) {
        units.push(u16::from(b'\\'));
    }
    units.extend_from_slice(name);
    units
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

    /// 接頭辞を付けた後も、上限（32,767 単位）に収まるときだけ、付ける（WATCH-19）。
    #[test]
    fn nfr_7_3_prefix_is_added_only_when_the_result_fits_the_limit() {
        // `\\?\` は 4 単位、`\\?\UNC\`（`\\` の置換）は 6 単位増える。
        let drive_fit = format!(r"C:\{}", "x".repeat(PATH_MAX_UNITS - 4 - 3));
        assert_eq!(
            to_extended(&drive_fit).encode_utf16().count(),
            PATH_MAX_UNITS
        );
        let drive_over = format!(r"C:\{}", "x".repeat(PATH_MAX_UNITS - 4 - 3 + 1));
        assert_eq!(to_extended(&drive_over), drive_over);
        let unc_fit = format!(r"\\s\{}", "x".repeat(PATH_MAX_UNITS - 6 - 4));
        assert_eq!(to_extended(&unc_fit).encode_utf16().count(), PATH_MAX_UNITS);
        let unc_over = format!(r"\\s\{}", "x".repeat(PATH_MAX_UNITS - 6 - 4 + 1));
        assert_eq!(to_extended(&unc_over), unc_over);
    }

    /// サーバー名のない UNC は、変換しない（変換しても、開けない）（WATCH-19）。
    #[test]
    fn nfr_7_3_malformed_unc_paths_are_unchanged() {
        for p in [r"\\", r"\\\x", r"\\\"] {
            assert_eq!(to_extended(p), p, "{p:?}");
        }
    }

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// ドライブ直下の子は、親の `C:` に区切りを足してから接頭辞を付ける（WATCH-11）。
    #[test]
    fn nfr_7_3_child_of_a_drive_root_keeps_the_extended_prefix() {
        let name = [0x61, 0xD800, 0x62];
        let mut want = units(r"\\?\C:\");
        want.extend_from_slice(&name);
        assert_eq!(extended_child("C:", &name), want);
    }

    #[test]
    fn nfr_7_3_child_of_a_folder_joins_with_one_separator() {
        assert_eq!(
            extended_child(r"C:\a\b", &units("x")),
            units(r"\\?\C:\a\b\x")
        );
        assert_eq!(
            extended_child(r"\\srv\share", &units("x")),
            units(r"\\?\UNC\srv\share\x")
        );
        // 親がすでに区切りで終わるとき、重ねない。
        assert_eq!(extended_child(r"C:\", &units("x")), units(r"\\?\C:\x"));
    }

    #[test]
    fn nfr_1_6_wide_is_nul_terminated_utf16() {
        assert_eq!(wide("a"), vec![0x61, 0]);
        assert_eq!(wide("😀"), vec![0xD83D, 0xDE00, 0]);
        assert_eq!(wide(""), vec![0]);
    }
}
