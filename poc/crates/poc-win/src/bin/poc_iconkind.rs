//! PoC-14: アイコンの種類の判定の検証。 Windows 専用。 Windows 以外では、メッセージを出して終了する。

#[cfg(windows)]
fn main() {
    std::process::exit(poc_win::iconkind::main_entry());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("この PoC は Windows 専用です。");
}
