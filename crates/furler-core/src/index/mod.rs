//! インデックス（`index` の設計）。

pub mod apply;
pub mod build;
pub mod cap;
pub mod config;
pub mod data;
pub mod diag;
pub mod event;
pub mod flags;
pub mod lookup;
pub mod memtree;
pub mod names;
pub mod set;
pub mod snapshot;
pub mod snapshot_mgr;

#[cfg(test)]
mod apply_tests;

#[cfg(test)]
mod set_tests;

#[cfg(test)]
mod snapshot_mgr_tests;
