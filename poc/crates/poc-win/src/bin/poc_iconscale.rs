//! PoC-13: アイコンの縮小の方式の比較。 Windows 専用。 Windows 以外では、メッセージを出して終了する。

#[cfg(windows)]
fn main() {
    std::process::exit(poc_win::iconscale::main_entry());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("この PoC は Windows 専用です。");
}
