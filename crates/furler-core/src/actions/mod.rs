//! 選択した対象の実行（`actions` の設計）。 実行の計画は、OS に依存しない関数で作る。

pub mod args_policy;
pub mod clip;
pub mod external;
pub mod lnk;
pub mod plan;
pub mod quote;
pub mod report;
pub mod runmode;
pub mod target;

/// ファイル システムの確認（試験では、メモリ上の集合で実装する）。
pub trait Fs {
    /// パスが、存在するか（ファイルまたはフォルダー）。
    fn exists(&self, path: &str) -> bool;
    /// パスが、フォルダーか。
    fn is_dir(&self, path: &str) -> bool;
    /// `parent` の直下の、元の UTF-16 の名前 `name`（孤立したサロゲートを含みうる）が、存在するか。
    /// `String` への置換（U+FFFD）を経ると、別の名前になるため、`&str` では確かめられない。
    fn exists_exact(&self, parent: &str, name: &[u16]) -> bool;
    /// ファイルの先頭から、最大 `max_bytes` バイトを読む。 読めない場合は `None`（既定。 `.lnk` のリンク先を確認しない）。
    fn read_prefix(&self, _path: &str, _max_bytes: usize) -> Option<Vec<u8>> {
        None
    }
    /// パスのドライブが、固定ドライブ（ローカルのディスク）か。 既定は偽（`.lnk` のリンク先を確認しない）。
    /// ネットワーク、リムーバブル、存在しないドライブは、確認で待たされるため、偽にする。
    fn on_fixed_drive(&self, _path: &str) -> bool {
        false
    }
}
