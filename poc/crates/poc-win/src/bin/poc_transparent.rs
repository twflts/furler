//! PoC-20: ウィンドウの透過（方式 A のフレームの拡張、方式 B のレイヤード ウィンドウ）。 Windows 専用。 Windows 以外では、メッセージを出して終了する。

#[cfg(windows)]
fn main() {
    std::process::exit(poc_win::transparent::main_entry());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("この PoC は Windows 専用です。");
}
