//! 変更イベントと、列挙の入力の型（`index/4.1`〜`4.8`、`2.4`）。
//!
//! `watcher-scanner` が、これらの型で、変更と列挙の結果を `index` に渡す。 `path-rules` の判定は、
//! 種別と属性の型を使う。

/// 項目の種別。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// ファイル。
    File,
    /// ディレクトリ。
    Dir,
}

/// 項目の属性。 `path-rules` の対象のオプション（隠し、システム、リンク）の判定と、項目の種類と属性の記録
/// （`index/9.1`）に使う。 属性を加えるときは、[`Attrs::from_file_attributes`] と `ItemFlags::from_entry` に足す。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attrs {
    /// 隠し属性。
    pub hidden: bool,
    /// システム属性。
    pub system: bool,
    /// 再解析ポイント（ジャンクション、シンボリック リンク）。
    pub reparse: bool,
    /// 内容がローカルにない（クラウド上のファイル。 `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` か `FILE_ATTRIBUTE_OFFLINE`）。
    pub online_only: bool,
    /// ローカルに常に保持する（`FILE_ATTRIBUTE_PINNED`）。
    pub pinned: bool,
}

/// Windows のファイルの属性の値（`dwFileAttributes`）。 コアは OS の API を呼ばないため、値だけを持つ。
mod file_attribute {
    pub const HIDDEN: u32 = 0x0000_0002;
    pub const SYSTEM: u32 = 0x0000_0004;
    pub const REPARSE_POINT: u32 = 0x0000_0400;
    pub const OFFLINE: u32 = 0x0000_1000;
    pub const PINNED: u32 = 0x0008_0000;
    pub const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
}

impl Attrs {
    /// Windows の列挙（`WIN32_FIND_DATAW`）か `GetFileAttributesExW` の `dwFileAttributes` から作る。
    ///
    /// `FILE_ATTRIBUTE_RECALL_ON_OPEN`（`0x00040000`）は、`FILE_ATTRIBUTE_EA` と同じ値で、どちらの意味か区別できない
    /// ため使わない。
    #[must_use]
    pub fn from_file_attributes(a: u32) -> Self {
        use file_attribute as fa;
        Self {
            hidden: a & fa::HIDDEN != 0,
            system: a & fa::SYSTEM != 0,
            reparse: a & fa::REPARSE_POINT != 0,
            online_only: a & fa::RECALL_ON_DATA_ACCESS != 0 || a & fa::OFFLINE != 0,
            pinned: a & fa::PINNED != 0,
        }
    }
}

/// イベントのパス。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPath {
    /// 絶対パス。 区切りは `\`。 正準化は `path-rules` が行ったもの。 孤立したサロゲートは U+FFFD に置換済み。
    pub text: String,
    /// 孤立したサロゲートを含む場合の、最後の成分（名前）の元の UTF-16。
    pub exact: Option<Box<[u16]>>,
}

impl EventPath {
    /// 元の UTF-16 を持たないパス。
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            exact: None,
        }
    }
}

/// 変更イベント。 すべて冪等で、順序の逆転に耐える。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeEvent {
    /// 追加。 `kind` が `None` のとき、ファイルとして扱う。
    Added {
        /// 追加されたパス。
        path: EventPath,
        /// 種別（分からなければ `None`）。
        kind: Option<EntryKind>,
        /// 属性。
        attrs: Attrs,
    },
    /// 削除。 削除されたパスの種別は調べられない。
    Removed {
        /// 削除されたパス。
        path: EventPath,
    },
    /// 内容の変更。 何もしない。
    Modified {
        /// 変更されたパス。
        path: EventPath,
    },
    /// 名前の変更と移動。 `kind` が `None` のとき、`from` の節の有無で判定する。
    Renamed {
        /// 変更前のパス。
        from: EventPath,
        /// 変更後のパス。
        to: EventPath,
        /// 種別。
        kind: Option<EntryKind>,
        /// 変更後の属性。
        attrs: Attrs,
    },
    /// `scope` 配下を、列挙し直した結果で置き換える要求。
    Rescan {
        /// 範囲。
        scope: EventPath,
    },
}

/// 属性の取得。 存在しなければ `None`。 `watcher-scanner` が実装する。
pub trait Probe {
    /// パスの種別と属性を返す。
    fn probe(&mut self, path: &str) -> Option<(EntryKind, Attrs)>;

    /// 孤立したサロゲートを含む名前のパスの、種別と属性を返す。 `exact` は、最後の成分の元の UTF-16。
    /// 実装は、`path` の親のディレクトリに `exact` を連結した、元のパスで調べる。 既定は、置換した名前の `probe` である。
    fn probe_exact(&mut self, path: &str, exact: &[u16]) -> Option<(EntryKind, Attrs)> {
        let _ = exact;
        self.probe(path)
    }
}

/// 列挙の 1 項目。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEntry {
    /// 名前。 孤立したサロゲートは U+FFFD に置換済み。
    pub name: String,
    /// 孤立したサロゲートを含む場合の、元の UTF-16。
    pub exact: Option<Box<[u16]>>,
    /// 種別。
    pub kind: EntryKind,
    /// 属性。
    pub attrs: Attrs,
}

/// 列挙の失敗。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListError {
    /// ディレクトリが存在しない。
    NotFound,
    /// アクセスが拒否された。
    AccessDenied,
    /// その他の OS のエラー（エラー番号）。
    Other(u32),
}

/// ディレクトリの列挙。 `watcher-scanner` が `furler-win` で実装する。
pub trait Lister {
    /// `dir` の直下の項目を `out` に追加する。 再帰と枝刈りは、呼び出し側が行う。
    ///
    /// # Errors
    /// 列挙できないとき、[`ListError`]。
    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError>;

    /// 1 つの定義の走査の開始。 訪れたディレクトリの実体の記録を、消す。 既定は、何もしない。
    fn begin_walk(&mut self) {}

    /// リンクを辿る定義で、リンクのディレクトリを辿る前に呼ぶ。 同じ実体（ボリュームのシリアル番号とファイル ID）を、
    /// すでに訪れていれば偽（循環。 辿らない）。 既定は、常に真（実体を調べられない実装）。
    fn first_visit(&mut self, dir: &str) -> bool {
        let _ = dir;
        true
    }

    /// 走査の中断が要求されたか。 既定は、中断しない。 走査（`walk_definition`）は、ディレクトリごとに確かめ、途中で終える。
    /// 中断した走査の結果は、不完全である（呼び出し側は、置き換えに使わない）。
    fn should_stop(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 既定の実装だけを使う、最小の実装。
    struct Stub;

    impl Probe for Stub {
        fn probe(&mut self, path: &str) -> Option<(EntryKind, Attrs)> {
            (path == "C:\\a").then_some((EntryKind::File, Attrs::default()))
        }
    }

    impl Lister for Stub {
        fn list(&mut self, _dir: &str, _out: &mut Vec<RawEntry>) -> Result<(), ListError> {
            Ok(())
        }
    }

    #[test]
    fn index_2_4_default_probe_exact_uses_probe_and_default_first_visit_always_follows() {
        let mut s = Stub;
        assert_eq!(
            s.probe_exact("C:\\a", &[0xD800]),
            Some((EntryKind::File, Attrs::default()))
        );
        assert_eq!(s.probe_exact("C:\\b", &[0xD800]), None);
        // 実体を調べられない実装は、同じディレクトリでも辿る。
        assert!(s.first_visit("C:\\d"));
        assert!(s.first_visit("C:\\d"));
    }
}
