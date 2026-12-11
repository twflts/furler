//! Windows 専用の PoC（概念実証）。Windows 以外では、空のライブラリになる。
#![allow(unsafe_op_in_unsafe_fn)]
//!
//! 製品のコード（crates/）には流用しない。unsafe は、PoC のため各所に使う。

#![cfg_attr(not(windows), allow(unused))]

#[cfg(windows)]
pub mod cloudattr;
#[cfg(windows)]
pub mod exec_cmd;
#[cfg(windows)]
pub mod footprint;
#[cfg(windows)]
pub mod gui;
#[cfg(windows)]
pub mod iconkind;
#[cfg(windows)]
pub mod iconscale;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
pub mod transparent;
#[cfg(windows)]
pub mod watch_cmd;
#[cfg(windows)]
pub mod win;
#[cfg(windows)]
pub mod win11look;
