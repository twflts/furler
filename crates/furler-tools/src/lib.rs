//! Furler の診断ツールの共通部分。 `furler-inspect`（保存ファイルの表示）と `furler-report`（状態のレポート）が使う。
//!
//! OS を呼ぶ処理は、バイナリ（`src/bin/`）に置く。 この crate の lib は、Linux でも試験できる。

pub mod inspect;
pub mod migrate;
pub mod redact;
pub mod report;
