//! 複数の仕様が参照する上限値の正本（`nfr` の設計の「limits」）。
//!
//! 他の仕様の上限（パターンの長さ、件数の上限など）は、各仕様が持ち、ここに複製しない。

/// 設定ファイルの大きさの上限（バイト）。 超える場合は、読まずに既定値で起動する（`nfr/5.7`）。
pub const CONFIG_MAX_BYTES: u64 = 1024 * 1024;

/// ログの大きさの上限（バイト）。 達したときに、古い内容を退避する（`nfr/6.2`）。
pub const LOG_MAX_BYTES: u64 = 1024 * 1024;

/// 退避したログを残す世代数（`nfr/6.2`）。
pub const LOG_GENERATIONS: u8 = 2;

/// 環境変数の展開後のパスの長さの上限（UTF-16 の符号単位。 Win32 のパスの上限）。
pub const EXPANDED_PATH_MAX_UNITS: usize = 32_767;

/// 診断の詳細に含める、設定ファイル由来の文字列の長さの上限（文字数）。
pub const DIAG_TEXT_MAX_CHARS: usize = 64;

/// 診断の詳細に含める、読めなかったフォルダーのパスの長さの上限（文字数。 `Detail::Path`）。
pub const DIAG_PATH_MAX_CHARS: usize = 260;

/// 1 回の実行で保持する診断の数の上限。 超えた分は、数だけ数える。
pub const DIAG_BAG_MAX: usize = 1000;
