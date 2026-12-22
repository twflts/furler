//! Furler の Win32 層。
//!
//! Windows の API を呼ぶ処理を、この crate に集約する。 Windows 以外では、API を呼ぶ部分を空にする
//! （`cargo test --workspace` が Linux で通るようにするため）。
//! `unsafe` のブロックには、安全である理由を `// SAFETY:` で書く。

#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

pub mod fs_path;
pub mod hook;
pub mod hotkey;
pub mod key_input;

#[cfg(windows)]
pub mod actions;
#[cfg(windows)]
pub mod cli;
#[cfg(windows)]
pub mod dll_search;
#[cfg(windows)]
pub mod env_lookup;
#[cfg(all(windows, feature = "hook-trace"))]
pub mod hooktrace;
#[cfg(windows)]
pub mod known_folders;
#[cfg(windows)]
pub mod monitors;
#[cfg(windows)]
pub mod root_probe;
#[cfg(windows)]
pub mod sysdll;
#[cfg(windows)]
pub mod sysinfo;
#[cfg(windows)]
pub mod thread_mode;
#[cfg(windows)]
pub mod ui;
#[cfg(windows)]
pub mod watch;

#[cfg(test)]
mod tests {
    #[test]
    fn nfr_9_2_win_layer_builds_on_every_os() {
        assert_eq!(1 + 1, 2);
    }
}
