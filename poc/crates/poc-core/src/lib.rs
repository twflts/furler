//! PoC（概念実証）の共通部品。OS に依存しない測定と検証の対象を持つ。
//!
//! 製品のコード（crates/）には流用しない。設計の承認後に書き直す。

pub mod display;
pub mod iconscale;
pub mod index;
pub mod keys;
pub mod mem;
pub mod pattern;
pub mod report;
pub mod snapshot;
pub mod stats;
pub mod synth;
pub mod uiconf;
pub mod toml_lab;
pub mod wildcard;
