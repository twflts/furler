//! PoC-15: クラウド上のファイルの属性と、アイコンの取得によるダウンロードの有無。 Windows 専用。

#[cfg(windows)]
fn main() {
    std::process::exit(poc_win::cloudattr::main_entry());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("この PoC は Windows 専用です。");
}
