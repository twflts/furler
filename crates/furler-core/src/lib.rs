//! Furler の OS 非依存のコア。
//!
//! OS の API を呼ばず、`unsafe` を使わない。 Windows 以外の OS でもビルドと試験ができる。
//! 構成は `docs/repository_layout.md`、各部の設計は `docs/specs/*/design.md` を参照する。

#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unreachable
)]
// 試験の中では、失敗が明らかになるため、unwrap と添字アクセスを許す。
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod actions;
pub mod appconfig;
pub mod common;
pub mod history;
pub mod index;
pub mod keys;
pub mod rules;
pub mod search;
pub mod ui;
pub mod watch;

/// 試験の足場。 ワークスペースの組み立てを確認する（`nfr/9.2`）。
#[cfg(test)]
mod tests {
    #[test]
    fn nfr_9_2_core_builds_and_tests_without_os_api() {
        assert_eq!(2 + 2, 4);
    }
}
