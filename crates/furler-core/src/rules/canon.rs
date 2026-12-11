//! パスの正準化（`path-rules/5.1`、`5.2`、`5.4`、`6.1`、`6.2`）。
//!
//! 辞書的な処理だけで、ファイル システムに触れない。 文字の正規化（NFC など）はしない。
//! 大文字小文字は、ドライブ文字以外で変更しない（照合が ASCII の大文字小文字を区別しないため）。
//! ディスク上の綴り（短い名前の展開を含む）は、`RootProbe` が得る。

/// 正準化できない理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    /// 絶対パスでない（相対、ドライブの相対、先頭が区切りだけ）。
    NotAbsolute,
    /// ネットワーク上のパス（`\\server\share`、`\\?\UNC\..`）。
    Network,
    /// デバイス名前空間（`\\.\`）。
    Device,
    /// 成分に使えない文字（`<>"|?*`、制御文字、コロン）を含む、または成分が空になる。
    InvalidChar,
    /// `..` がドライブの根を越える。
    AboveRoot,
    /// 空の入力。
    Empty,
}

/// パスを正準形にする。 戻り値は、`C:\dir\file` の形（根は `C:\`）である。
///
/// - 区切りの `/` を `\` にそろえ、連続する区切りを 1 つにし、`.` を除き、`..` で直前の成分を除く
/// - 末尾の区切りを除く（根を除く）。 ドライブ文字を大文字にする
/// - 成分の末尾のピリオドと空白を除く（Win32 の扱いに合わせる）
/// - `\\?\C:\..` は、接頭辞を除いて通常の形に扱う
///
/// # Errors
/// 正準化できない入力は、[`PathError`] の種類で返す。
pub fn canonicalize_path(input: &str) -> Result<String, PathError> {
    if input.is_empty() {
        return Err(PathError::Empty);
    }
    let unified: String = input
        .chars()
        .map(|c| if c == '/' { '\\' } else { c })
        .collect();
    let body = strip_prefix(&unified)?;

    let mut chars = body.chars();
    let drive = chars
        .next()
        .filter(char::is_ascii_alphabetic)
        .ok_or(PathError::NotAbsolute)?;
    if chars.next() != Some(':') || chars.next() != Some('\\') {
        return Err(PathError::NotAbsolute);
    }
    let rest = body.get(3..).unwrap_or("");

    let mut stack: Vec<&str> = Vec::new();
    for component in rest.split('\\') {
        match component {
            "" | "." => {}
            ".." => {
                stack.pop().ok_or(PathError::AboveRoot)?;
            }
            other => {
                check_component(other)?;
                let trimmed = other.trim_end_matches(['.', ' ']);
                if trimmed.is_empty() {
                    return Err(PathError::InvalidChar);
                }
                stack.push(trimmed);
            }
        }
    }
    let mut out = String::new();
    out.push(drive.to_ascii_uppercase());
    out.push_str(":\\");
    out.push_str(&stack.join("\\"));
    Ok(out)
}

/// `\\?\`、`\\.\`、`\\` の接頭辞を判定する。 通常の形に扱える場合は、接頭辞を除いた残りを返す。
fn strip_prefix(s: &str) -> Result<&str, PathError> {
    if let Some(rest) = s.strip_prefix("\\\\?\\") {
        if starts_with_ignore_case(rest, "UNC\\") {
            return Err(PathError::Network);
        }
        return Ok(rest);
    }
    if s.starts_with("\\\\.\\") {
        return Err(PathError::Device);
    }
    if s.starts_with("\\\\") {
        return Err(PathError::Network);
    }
    Ok(s)
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// 成分に使えない文字を含むか。 コロンは、代替データ ストリームを指す表記を受け付けないために拒否する。
fn check_component(component: &str) -> Result<(), PathError> {
    let bad = component
        .chars()
        .any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | ':') || (c as u32) < 0x20);
    if bad {
        Err(PathError::InvalidChar)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> String {
        canonicalize_path(s).unwrap()
    }

    #[test]
    fn path_rules_6_1_separators_dots_duplicates_and_trailing_are_normalized() {
        assert_eq!(ok("C:\\a\\b"), "C:\\a\\b");
        assert_eq!(ok("C:/a/b"), "C:\\a\\b");
        assert_eq!(ok("C:\\a\\\\b"), "C:\\a\\b");
        assert_eq!(ok("C:\\a\\.\\b"), "C:\\a\\b");
        assert_eq!(ok("C:\\a\\x\\..\\b"), "C:\\a\\b");
        assert_eq!(ok("C:\\a\\b\\"), "C:\\a\\b");
        assert_eq!(ok("C:\\a\\b\\\\"), "C:\\a\\b");
        assert_eq!(ok("c:\\a"), "C:\\a");
        assert_eq!(ok("C:\\"), "C:\\");
        assert_eq!(ok("C:/"), "C:\\");
        assert_eq!(ok("C:\\a\\.."), "C:\\");
        assert_eq!(ok("\\\\?\\C:\\a\\b"), "C:\\a\\b");
        assert_eq!(ok("\\\\?\\c:\\a/b"), "C:\\a\\b");
    }

    #[test]
    fn path_rules_5_4_case_is_kept_except_the_drive_letter() {
        assert_eq!(ok("c:\\Users\\Foo"), "C:\\Users\\Foo");
    }

    #[test]
    fn path_rules_6_2_trailing_periods_and_spaces_are_trimmed_like_win32() {
        assert_eq!(ok("C:\\a\\b. "), "C:\\a\\b");
        assert_eq!(ok("C:\\a\\b..."), "C:\\a\\b");
        assert_eq!(ok("C:\\a \\b"), "C:\\a\\b");
        assert_eq!(canonicalize_path("C:\\a\\..."), Err(PathError::InvalidChar));
        assert_eq!(canonicalize_path("C:\\a\\ "), Err(PathError::InvalidChar));
    }

    #[test]
    fn path_rules_5_2_not_absolute_is_rejected() {
        for s in [
            "a\\b", "C:", "C:a\\b", "\\a\\b", ".\\a", "..\\a", "a", "1:\\a", "ab:\\a",
        ] {
            assert_eq!(canonicalize_path(s), Err(PathError::NotAbsolute), "{s}");
        }
        assert_eq!(canonicalize_path(""), Err(PathError::Empty));
    }

    #[test]
    fn path_rules_5_2_network_and_device_are_distinguished() {
        assert_eq!(
            canonicalize_path("\\\\server\\share\\a"),
            Err(PathError::Network)
        );
        assert_eq!(canonicalize_path("//server/share"), Err(PathError::Network));
        assert_eq!(
            canonicalize_path("\\\\?\\UNC\\server\\share"),
            Err(PathError::Network)
        );
        assert_eq!(
            canonicalize_path("\\\\?\\unc\\server\\share"),
            Err(PathError::Network)
        );
        assert_eq!(canonicalize_path("\\\\.\\COM1"), Err(PathError::Device));
    }

    #[test]
    fn path_rules_5_1_invalid_characters_and_streams_are_rejected() {
        for c in ['<', '>', '"', '|', '?', '*', '\u{0}', '\u{1f}', '\n'] {
            assert_eq!(
                canonicalize_path(&format!("C:\\a{c}b")),
                Err(PathError::InvalidChar),
                "{c:?}"
            );
        }
        assert_eq!(
            canonicalize_path("C:\\a\\b:stream"),
            Err(PathError::InvalidChar)
        );
        assert_eq!(
            canonicalize_path("C:\\a\\b:$DATA"),
            Err(PathError::InvalidChar)
        );
        assert_eq!(
            canonicalize_path("\\\\?\\C:\\a?b"),
            Err(PathError::InvalidChar)
        );
    }

    #[test]
    fn path_rules_5_1_dotdot_above_root_is_rejected() {
        assert_eq!(canonicalize_path("C:\\.."), Err(PathError::AboveRoot));
        assert_eq!(
            canonicalize_path("C:\\a\\..\\.."),
            Err(PathError::AboveRoot)
        );
    }

    #[test]
    fn path_rules_6_1_non_ascii_names_pass_through_unnormalized() {
        assert_eq!(ok("C:\\日本語\\𠮷野家"), "C:\\日本語\\𠮷野家");
        // NFC と NFD は、同じにしない。
        assert_ne!(ok("C:\\\u{e9}"), ok("C:\\e\u{301}"));
    }

    #[test]
    fn path_rules_6_2_notations_pointing_to_the_same_place_have_the_same_canonical_form() {
        let group = [
            "C:\\Users\\a\\docs",
            "c:/Users/a/docs",
            "C:\\Users\\a\\docs\\",
            "C:\\Users\\\\a\\docs",
            "C:\\Users\\.\\a\\docs",
            "C:\\Users\\x\\..\\a\\docs",
            "\\\\?\\C:\\Users\\a\\docs",
            "C:\\Users\\a\\docs...",
            "C:/Users/a/./docs//",
        ];
        let first = ok(group[0]);
        for g in group {
            assert_eq!(ok(g), first, "{g}");
        }
    }

    #[test]
    fn path_rules_6_1_canonical_form_is_idempotent_for_generated_inputs() {
        let parts = ["a", "B", "..", ".", "", "c.d", "日本", "x "];
        let mut count = 0;
        for i in 0..parts.len() {
            for j in 0..parts.len() {
                for k in 0..parts.len() {
                    let input = format!("c:/{}/{}\\{}/", parts[i], parts[j], parts[k]);
                    if let Ok(once) = canonicalize_path(&input) {
                        assert_eq!(canonicalize_path(&once), Ok(once.clone()), "{input}");
                        count += 1;
                    }
                }
            }
        }
        assert!(count > 100);
    }

    #[test]
    fn path_rules_5_1_long_paths_are_accepted() {
        let comp = "a".repeat(200);
        let long = format!("C:\\{}", vec![comp.as_str(); 160].join("\\"));
        assert!(long.encode_utf16().count() > 32_000);
        assert_eq!(ok(&long), long);
    }
}
