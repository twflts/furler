// 画面を持つ PoC。コンソールを出さない。
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(poc_win::gui::main_entry(poc_win::gui::Mode::Mock));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("この PoC は Windows 専用です。");
}
