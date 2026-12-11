//! 受け取ったコマンド行と引数を、ファイルと標準出力に書く。引用の確認（PoC-08）に使う。
//!
//! 出力先は、環境変数 ARGECHO_OUT のファイル。なければ、実行ファイルの隣の argecho_out.txt。

use std::io::Write;

fn main() {
    let mut text = String::new();
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        // SAFETY: GetCommandLineW は、プロセスの生存中、有効な NUL 終端の文字列を返す。
        let raw = unsafe {
            let p = windows_sys::Win32::System::Environment::GetCommandLineW();
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len))
        };
        text.push_str(&format!("RAW\t{:?}\n", raw));
    }
    for (i, arg) in std::env::args_os().enumerate() {
        text.push_str(&format!("ARG{i}\t{:?}\n", arg));
    }
    print!("{text}");
    let path = std::env::var_os("ARGECHO_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .map(|p| p.with_file_name("argecho_out.txt"))
                .unwrap_or_else(|_| "argecho_out.txt".into())
        });
    if let Ok(mut f) = std::fs::File::create(path) {
        let _ = f.write_all(text.as_bytes());
    }
}
