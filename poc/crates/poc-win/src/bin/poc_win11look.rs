//! PoC-16: Windows 11 の見た目（角丸、ダーク モード、背景の素材）。 Windows 専用。 Windows 以外では、メッセージを出して終了する。

#[cfg(windows)]
fn main() {
    std::process::exit(poc_win::win11look::main_entry());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("この PoC は Windows 専用です。");
}
