//! 対象ディレクトリの検証の契約（`path-rules/5.3`、`5.5`、`6.3`）。
//!
//! コアは、ファイル システムに触れない。 実装は `furler-win` の `root_probe` が持つ。

/// 対象ディレクトリの検証の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootStatus {
    /// 存在するディレクトリ。 短い名前（8.3 形式）を長い名前に展開した結果を持つ。
    Ok {
        /// 長い名前に展開したパス（正準形でなくてもよい。 呼び出し側が再度正準化する）。
        long_path: String,
    },
    /// 存在しない、または調べられない。
    NotFound,
    /// ディレクトリでない（ファイルなど）。
    NotDirectory,
    /// ネットワーク ドライブ。
    Network,
    /// その他の OS のエラー（エラー番号）。
    Error(u32),
}

/// 対象ディレクトリの検証。
pub trait RootProbe {
    /// 正準化したパスを検証する。
    fn probe(&self, canonical: &str) -> RootStatus;
}
