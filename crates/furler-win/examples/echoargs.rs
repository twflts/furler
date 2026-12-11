//! 実機の確認用: 受け取った引数を、1 行 1 引数でファイルに書く（`actions/4.1`。 配布しない）。
//!
//! 出力先は、環境変数 `ECHOARGS_OUT` のパス。 なければ、`%TEMP%\echoargs.txt`。 追記する（複数回の起動を、順に残す）。
//! 各起動の先頭に `--- argc=N` を書く。 引数は、UTF-8 に変換して書く（孤立したサロゲートは、置換される）。
//! 出力先に `.cwd` を足したファイルには、起動ごとに「実行ファイル名、タブ、作業ディレクトリ」の 1 行を追記する
//! （`actions/2.4`、`3.7`、`4.5`）。

use std::io::Write;

fn main() {
    let out = std::env::var_os("ECHOARGS_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("echoargs.txt"));
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let mut text = format!("--- argc={}\n", args.len());
    for a in &args {
        text.push_str(&a.to_string_lossy());
        text.push('\n');
    }
    append(&out, &text);

    let name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let cwd = std::env::current_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut cwd_out = out.into_os_string();
    cwd_out.push(".cwd");
    append(cwd_out.as_ref(), &format!("{name}\t{cwd}\n"));
}

/// 追記する。 失敗は無視する（呼び出した側は、ファイルの有無で判定する）。
fn append(path: &std::path::Path, text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(text.as_bytes());
    }
}
