//! 実行の対象と選択（`actions/1.3`、`5.1`）。

/// 絶対パスの検証の失敗。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetError {
    /// ドライブ文字または UNC で始まる絶対パスでない。
    NotAbsolute,
}

/// 絶対パス。 ドライブ文字（`C:\`）または UNC（`\\server\share`）で始まるものだけを受け付ける。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbsPath(String);

impl AbsPath {
    /// 検証して作る。 相対パス、名前だけ、先頭が区切りのパス、デバイス名前空間（`\\?\`、`\\.\`）は拒否する。
    ///
    /// # Errors
    /// 絶対パスでないとき [`TargetError::NotAbsolute`]。
    pub fn new(s: &str) -> Result<Self, TargetError> {
        if s.contains('\0') {
            return Err(TargetError::NotAbsolute);
        }
        let b = s.as_bytes();
        let drive = b.len() >= 3
            && b.first().is_some_and(u8::is_ascii_alphabetic)
            && b.get(1) == Some(&b':')
            && b.get(2) == Some(&b'\\');
        // UNC は、`\\サーバー\共有` の形（共有の名前が必要。 `\\??\` もデバイス名前空間として拒否する。 全体レビュー A26）。
        let unc = s.starts_with("\\\\")
            && !s.starts_with("\\\\?\\")
            && !s.starts_with("\\\\.\\")
            && !s.starts_with("\\\\??\\")
            && s.get(2..).is_some_and(|r| {
                r.split_once('\\')
                    .is_some_and(|(server, share)| !server.is_empty() && !share.is_empty())
            });
        if drive || unc {
            Ok(Self(s.to_string()))
        } else {
            Err(TargetError::NotAbsolute)
        }
    }

    /// 文字列。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 親のディレクトリ。 ドライブの根（`C:\`）と UNC の共有の根は `None`。
    #[must_use]
    pub fn parent(&self) -> Option<&str> {
        let s = self.0.trim_end_matches('\\');
        let idx = s.rfind('\\')?;
        let parent = s.get(..idx)?;
        if parent.len() == 2 && parent.ends_with(':') {
            // `C:\file` の親は `C:\`。
            return self.0.get(..3);
        }
        if let Some(unc) = parent.strip_prefix("\\\\") {
            // `\\server\share\file` の親は `\\server\share`。 `\\server\share` の親は、なし。
            return unc.contains('\\').then_some(parent);
        }
        (!parent.is_empty()).then_some(parent)
    }

    /// 拡張子（最後の `.` 以降）。 なければ `None`。
    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        let name = self.0.rsplit('\\').next()?;
        let (_, ext) = name.rsplit_once('.')?;
        (!ext.is_empty()).then_some(ext)
    }
}

/// 実行の対象 1 件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// 絶対パス。
    pub path: AbsPath,
    /// 孤立したサロゲートを含む名前の、元の UTF-16（最後の成分）。
    pub exact: Option<Box<[u16]>>,
    /// 種類（`actions/3.12`）。 候補から選んだ対象は、インデックスの印から決める。
    pub kind: TargetKind,
}

/// 対象の種類。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TargetKind {
    /// ファイル。
    File,
    /// フォルダー（ジャンクションを含む）。
    Folder,
    /// 分からない（種類を受け付けるかの検査では、すべてを受け付ける定義だけが受け付ける）。
    #[default]
    Unknown,
}

impl Target {
    /// 孤立したサロゲートを含まない対象。
    ///
    /// # Errors
    /// 絶対パスでないとき [`TargetError::NotAbsolute`]。
    pub fn new(path: &str) -> Result<Self, TargetError> {
        Ok(Self {
            path: AbsPath::new(path)?,
            exact: None,
            kind: TargetKind::Unknown,
        })
    }
}

/// 選択。 順序つきの集合で、キーはパス（ASCII の大文字小文字を区別しない）。
/// 検索語の変化では解除しない。 実行の後と、ウィンドウを閉じたときに、`clear` を呼ぶのは `ui` である。
#[derive(Clone, Debug, Default)]
pub struct Selection {
    items: Vec<Target>,
}

impl Selection {
    /// 空の選択。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn position(&self, path: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|t| t.path.as_str().eq_ignore_ascii_case(path))
    }

    /// 選択に加える。 すでにあれば、解除する。
    pub fn toggle(&mut self, t: Target) {
        match self.position(t.path.as_str()) {
            Some(i) => {
                self.items.remove(i);
            }
            None => self.items.push(t),
        }
    }

    /// 選択に含まれるか。
    #[must_use]
    pub fn contains(&self, path: &str) -> bool {
        self.position(path).is_some()
    }

    /// すべて解除する。
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// 選択した順の対象。
    #[must_use]
    pub fn targets(&self) -> &[Target] {
        &self.items
    }

    /// 件数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// 空か。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_5_1_only_absolute_drive_or_unc_paths_are_accepted() {
        for ok in [
            "C:\\a",
            "c:\\a\\b.txt",
            "C:\\",
            "\\\\srv\\share\\a",
            "\\\\srv\\share",
        ] {
            assert!(AbsPath::new(ok).is_ok(), "{ok}");
        }
        for bad in [
            "a.txt",
            "a\\b",
            "C:a",
            "C:",
            "\\a",
            "\\\\",
            "\\\\\\a",
            "\\\\?\\C:\\a",
            "\\\\.\\COM1",
            "",
            "C:\\a\0b",
            "1:\\a",
            "http://x/y",
        ] {
            assert_eq!(AbsPath::new(bad), Err(TargetError::NotAbsolute), "{bad:?}");
        }
    }

    #[test]
    fn actions_2_4_parent_and_extension() {
        let p = |s: &str| AbsPath::new(s).unwrap();
        assert_eq!(p("C:\\a\\b.txt").parent(), Some("C:\\a"));
        assert_eq!(p("C:\\file").parent(), Some("C:\\"));
        assert_eq!(p("C:\\").parent(), None);
        assert_eq!(p("C:\\a\\").parent(), Some("C:\\"));
        // ドライブの根とみなすのは、`C:` の 2 文字だけ（`:` で終わる長い成分は、根でない）。
        assert_eq!(p("C:\\a:\\f").parent(), Some("C:\\a:"));
        assert_eq!(
            p("\\\\srv\\share\\a\\b").parent(),
            Some("\\\\srv\\share\\a")
        );
        assert_eq!(p("\\\\srv\\share\\f").parent(), Some("\\\\srv\\share"));
        assert_eq!(p("\\\\srv\\share").parent(), None);
        assert_eq!(p("C:\\a\\b.TXT").extension(), Some("TXT"));
        assert_eq!(p("C:\\a.b\\c").extension(), None);
        assert_eq!(p("C:\\a\\x.").extension(), None);
        assert_eq!(p("C:\\a\\.git").extension(), Some("git"));
    }

    /// 共有の名前がない UNC と、`\\??\\` で始まるパスは拒否する（全体レビュー A26）。
    #[test]
    fn actions_2_1_unc_needs_a_share_and_the_nt_namespace_is_rejected() {
        assert!(AbsPath::new("\\\\srv\\share\\f.txt").is_ok());
        assert!(AbsPath::new("\\\\srv\\share").is_ok());
        assert!(AbsPath::new("\\\\srv").is_err());
        assert!(AbsPath::new("\\\\srv\\").is_err());
        assert!(AbsPath::new("\\\\??\\C:\\x").is_err());
        assert!(AbsPath::new("\\\\?\\C:\\x").is_err());
    }

    #[test]
    fn actions_5_1_lone_surrogate_names_keep_the_exact_utf16() {
        let t = Target {
            path: AbsPath::new("C:\\d\\a\u{FFFD}").unwrap(),
            exact: Some(vec![0x61, 0xD800].into_boxed_slice()),
            kind: TargetKind::Unknown,
        };
        assert_eq!(t.exact.as_deref(), Some(&[0x61u16, 0xD800][..]));
        assert!(Target::new("rel").is_err());
    }

    #[test]
    fn actions_1_3_selection_toggles_keeps_order_and_ignores_case() {
        let t = |s: &str| Target::new(s).unwrap();
        let mut s = Selection::new();
        s.toggle(t("C:\\b"));
        s.toggle(t("C:\\a"));
        s.toggle(t("C:\\c"));
        assert!(!s.is_empty());
        assert_eq!(
            s.targets()
                .iter()
                .map(|x| x.path.as_str())
                .collect::<Vec<_>>(),
            vec!["C:\\b", "C:\\a", "C:\\c"]
        );
        s.toggle(t("c:\\A"));
        assert!(!s.contains("C:\\a") && s.contains("C:\\B") && s.len() == 2);
        s.toggle(t("C:\\a"));
        assert_eq!(s.targets().last().map(|x| x.path.as_str()), Some("C:\\a"));
        s.clear();
        assert!(s.is_empty());
    }
}
