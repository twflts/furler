//! 全仕様に共通の基盤（`nfr` の設計）。
//!
//! 上限値、診断、文字列の変換、環境変数の展開、設定の読み取り、保存、ログを置く。
//! 他の仕様のモジュールに依存しない。

pub mod cli;
pub mod config_legacy;
pub mod config_read;
pub mod crc32;
pub mod default_config;
pub mod diag;
pub mod env_expand;
pub mod hash;
pub mod limits;
pub mod log;
pub mod startup;
pub mod store;
pub mod text;
pub mod trace;
