//! `index` が発行する診断の種類。 詳細は、利用者が書いたインデックスの名前だけを使う。

use crate::common::diag::{DiagKind, Severity};

/// `index` の診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexDiag {
    /// インデックスの名前がない。
    NameMissing,
    /// インデックスの名前が重複している。
    NameDuplicate,
    /// 既定のインデックスの指定が、存在しない、または無効。
    DefaultMissing,
    /// 有効なインデックスが 0 件。
    NoneValid,
    /// 登録件数の上限に達した。
    LimitReached,
    /// 保存したインデックスが、破損している。
    SnapshotCorrupt,
    /// 保存したインデックスが、上限を超えている。
    SnapshotTooLarge,
    /// 保存したインデックスの版が、対応していない。
    SnapshotVersion,
}

impl DiagKind for IndexDiag {
    fn id(self) -> &'static str {
        match self {
            Self::NameMissing => "index.name_missing",
            Self::NameDuplicate => "index.name_duplicate",
            Self::DefaultMissing => "index.default_missing",
            Self::NoneValid => "index.none_valid",
            Self::LimitReached => "index.limit_reached",
            Self::SnapshotCorrupt => "index.snapshot_corrupt",
            Self::SnapshotTooLarge => "index.snapshot_too_large",
            Self::SnapshotVersion => "index.snapshot_version",
        }
    }

    fn severity(self) -> Severity {
        Severity::Warn
    }

    fn message(self) -> &'static str {
        match self {
            Self::NameMissing => "An index has no name. It is ignored.",
            Self::NameDuplicate => "Duplicate index name. The later definition is ignored.",
            Self::DefaultMissing => "The default index was not found. The first index is used.",
            Self::NoneValid => "No valid index is defined. Nothing can be searched.",
            Self::LimitReached => {
                "The index item limit was reached. Further files are not indexed."
            }
            Self::SnapshotCorrupt => "A saved index is damaged. It is rebuilt.",
            Self::SnapshotTooLarge => "A saved index is too large. It is rebuilt.",
            Self::SnapshotVersion => {
                "A saved index was created by a different version of Furler. It is discarded and rebuilt."
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [IndexDiag; 8] = [
        IndexDiag::NameMissing,
        IndexDiag::NameDuplicate,
        IndexDiag::DefaultMissing,
        IndexDiag::NoneValid,
        IndexDiag::LimitReached,
        IndexDiag::SnapshotCorrupt,
        IndexDiag::SnapshotTooLarge,
        IndexDiag::SnapshotVersion,
    ];

    #[test]
    fn nfr_1_5_index_messages_are_english_ascii_and_differ_by_kind() {
        let mut messages: Vec<&str> = ALL.iter().map(|k| k.message()).collect();
        assert!(messages.iter().all(|m| m.is_ascii() && !m.is_empty()));
        messages.sort_unstable();
        messages.dedup();
        assert_eq!(messages.len(), ALL.len());
    }
}
