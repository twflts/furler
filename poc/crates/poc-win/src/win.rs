//! Windows の共通部品（文字列、時刻、ログ、エラー、権限、キー）。

use std::ffi::OsStr;
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS, FormatMessageW,
};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// NUL 終端の UTF-16 にする。
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// OsStr を NUL 終端の UTF-16 にする（孤立したサロゲートも保つ）。
pub fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// NUL までの UTF-16 を文字列にする。
pub fn from_wide(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// NUL までの UTF-16 を OsString にする。
pub fn from_wide_os(units: &[u16]) -> std::ffi::OsString {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    std::ffi::OsString::from_wide(&units[..end])
}

/// 直前の Win32 エラーコード。
pub fn last_error() -> u32 {
    // SAFETY: 引数なしの取得。
    unsafe { GetLastError() }
}

/// エラーコードの説明（システムの言語）。
pub fn error_text(code: u32) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: バッファの長さを渡している。
    let n = unsafe {
        FormatMessageW(
            FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
            std::ptr::null(),
            code,
            0,
            buf.as_mut_ptr(),
            buf.len() as u32,
            std::ptr::null(),
        )
    };
    if n == 0 {
        return format!("（説明なし）");
    }
    from_wide(&buf[..n as usize]).trim().to_string()
}

/// 「コード (説明)」の形にする。
pub fn describe_error(code: u32) -> String {
    format!("{code} ({})", error_text(code))
}

/// 高精度の時刻（ミリ秒）。起動後の相対値として使う。
pub fn now_ms() -> f64 {
    static FREQ: OnceLock<i64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut f = 0i64;
        // SAFETY: 有効なポインターを渡している。
        unsafe { QueryPerformanceFrequency(&mut f) };
        f.max(1)
    });
    let mut c = 0i64;
    // SAFETY: 有効なポインターを渡している。
    unsafe { QueryPerformanceCounter(&mut c) };
    c as f64 * 1000.0 / freq as f64
}

/// 結果の出力先（実行ファイルの隣の poc-results）。
pub fn results_dir() -> PathBuf {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("poc-results")))
        .unwrap_or_else(|| PathBuf::from("poc-results"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

struct LogFile {
    file: std::fs::File,
    start_ms: f64,
}

static LOG: OnceLock<Mutex<LogFile>> = OnceLock::new();

/// ログファイルを開く（poc-results\<名前>.log）。先頭に環境を書く。
pub fn log_init(name: &str) {
    let path = results_dir().join(format!("{name}.log"));
    if let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = LOG.set(Mutex::new(LogFile {
            file,
            start_ms: now_ms(),
        }));
        log(&format!(
            "--- 開始 ---  昇格: {}  OS 引数: {:?}",
            if is_elevated() { "はい" } else { "いいえ" },
            std::env::args().collect::<Vec<_>>()
        ));
    }
}

/// ログに 1 行書く（開始からの経過ミリ秒つき）。
pub fn log(message: &str) {
    if let Some(m) = LOG.get() {
        if let Ok(mut l) = m.lock() {
            let t = now_ms() - l.start_ms;
            let _ = writeln!(l.file, "{t:10.3} ms  {message}");
        }
    }
}

/// 自プロセスが昇格されているか。
pub fn is_elevated() -> bool {
    // SAFETY: トークンのハンドルは使用後に閉じる。
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// コマンド行から `--key value` を取り出す。
pub fn opt(args: &[String], key: &str) -> Option<String> {
    let flag = format!("--{key}");
    args.iter()
        .position(|a| *a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// コマンド行から `--key value` をすべて取り出す（繰り返し可）。
pub fn opts(args: &[String], key: &str) -> Vec<String> {
    let flag = format!("--{key}");
    args.windows(2)
        .filter(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .collect()
}

/// キー表記から、RegisterHotKey の修飾キーと仮想キーコードを求める。
pub fn hotkey_parts(spec: &str) -> Result<(u32, u32), String> {
    let key = poc_core::keys::parse_key(spec).map_err(|e| format!("{e:?}"))?;
    let mut mods = 0x4000u32; // MOD_NOREPEAT
    for (bit, flag) in [(1u8, 0x2u32), (2, 0x1), (4, 0x4), (8, 0x8)] {
        if key.mods & bit != 0 {
            mods |= flag;
        }
    }
    let vk = match key.key.as_str() {
        "Enter" => 0x0D,
        "Esc" => 0x1B,
        "Space" => 0x20,
        "Tab" => 0x09,
        "Backspace" => 0x08,
        "Delete" => 0x2E,
        "Insert" => 0x2D,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Up" => 0x26,
        "Down" => 0x28,
        "Left" => 0x25,
        "Right" => 0x27,
        "CapsLock" => 0x14,
        "Plus" => 0xBB,
        "Minus" => 0xBD,
        "Comma" => 0xBC,
        "Period" => 0xBE,
        k if k.len() == 1 => k.as_bytes()[0] as u32,
        k if k.starts_with('F') => 0x70 + k[1..].parse::<u32>().map_err(|e| e.to_string())? - 1,
        other => return Err(format!("未対応のキー: {other}")),
    };
    Ok((mods, vk))
}
