//! 検索（`search` の設計）。 検索語の解釈、3 つの検索モード、インデックスの走査、結果の順位付け。

pub mod config;
pub mod engine;
pub mod matcher;
pub mod mode;
pub mod query;
pub mod rank;
pub mod scan;

#[cfg(test)]
mod engine_tests;
