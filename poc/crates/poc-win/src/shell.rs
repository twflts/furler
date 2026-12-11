//! シェルによる実行と、引数の引用、実行モードの解釈（PoC-08、PoC-09）。

use crate::win::{last_error, now_ms, wide, wide_os};
use std::ffi::OsStr;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::Threading::{GetProcessId, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{SHELLEXECUTEINFOW, ShellExecuteExW};

const SEE_MASK_NOCLOSEPROCESS: u32 = 0x40;
const SEE_MASK_FLAG_NO_UI: u32 = 0x400;
const SW_SHOWNORMAL: i32 = 1;

/// 実行の結果。
#[derive(Debug, Clone)]
pub struct ExecOutcome {
    pub ok: bool,
    /// 失敗時の GetLastError。
    pub code: u32,
    /// hInstApp（32 以下はシェルのエラー コード）。
    pub inst_app: usize,
    pub pid: u32,
    pub elapsed_ms: f64,
}

/// ShellExecuteExW で実行する。
///
/// Args:
///     verb: 動詞（None で既定）。
///     file: 対象（完全修飾パスなど）。
///     params: パラメーター。
///     dir: 作業ディレクトリ。
///     wait: true なら、起動したプロセスの終了を待つ。
pub fn shell_execute(
    verb: Option<&str>,
    file: &OsStr,
    params: Option<&str>,
    dir: Option<&OsStr>,
    wait: bool,
) -> ExecOutcome {
    let verb_w = verb.map(wide);
    let file_w = wide_os(file);
    let params_w = params.map(wide);
    let dir_w = dir.map(wide_os);
    // SAFETY: 構造体を 0 で初期化し、必要な項目を設定する。文字列は呼び出しの間、生きている。
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI;
        info.lpVerb = verb_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
        info.lpFile = file_w.as_ptr();
        info.lpParameters = params_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
        info.lpDirectory = dir_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
        info.nShow = SW_SHOWNORMAL;
        let start = now_ms();
        let ok = ShellExecuteExW(&mut info) != 0;
        let code = if ok { 0 } else { last_error() };
        let mut pid = 0;
        if !info.hProcess.is_null() {
            pid = GetProcessId(info.hProcess);
            if wait {
                WaitForSingleObject(info.hProcess, 15_000);
            }
            CloseHandle(info.hProcess);
        }
        ExecOutcome {
            ok,
            code,
            inst_app: info.hInstApp as usize,
            pid,
            elapsed_ms: now_ms() - start,
        }
    }
}

/// Microsoft の規則に従って、1 つの引数を引用する。
pub fn argv_quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{b}', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// 環境変数（%VAR%）を展開する。
pub fn expand_env(text: &str) -> String {
    let src = wide(text);
    let mut buf = vec![0u16; 32_768];
    // SAFETY: バッファの長さを渡している。
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize > buf.len() {
        return text.to_string();
    }
    crate::win::from_wide(&buf)
}

/// 実行モードの解釈の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunPlan {
    pub target: String,
    pub params: String,
    pub reason: &'static str,
}

/// 実行モードの入力を、実行対象と引数に分ける（`actions/4` の案）。
pub fn plan_run(input: &str) -> Option<RunPlan> {
    let expanded = expand_env(input.trim());
    if expanded.is_empty() {
        return None;
    }
    if std::path::Path::new(&expanded).exists() {
        return Some(RunPlan {
            target: expanded,
            params: String::new(),
            reason: "入力の全体が存在するパス",
        });
    }
    if let Some(rest) = expanded.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return Some(RunPlan {
                target: rest[..end].to_string(),
                params: rest[end + 1..].trim_start().to_string(),
                reason: "引用符で囲まれた先頭の部分",
            });
        }
    }
    match expanded.split_once(char::is_whitespace) {
        Some((first, rest)) => Some(RunPlan {
            target: first.to_string(),
            params: rest.trim_start().to_string(),
            reason: "先頭の語",
        }),
        None => Some(RunPlan {
            target: expanded,
            params: String::new(),
            reason: "単独の語",
        }),
    }
}

/// 引用の確認に使う引数の事例。
pub fn quote_cases() -> Vec<String> {
    let s = |x: &str| x.to_string();
    vec![
        s("plain.txt"),
        s("a b.txt"),
        s("a  b.txt"),
        s("a&b.txt"),
        s("a^b.txt"),
        s("a%PATH%b.txt"),
        s("a!b.txt"),
        s("a=b.txt"),
        s("a;b.txt"),
        s("a,b.txt"),
        s("a\u{3000}b.txt"),
        s("-rf.txt"),
        s("--help"),
        s("/c"),
        s("{path}"),
        s("@file"),
        s("'q'"),
        s("(p)"),
        s("[b]"),
        s("a`b"),
        s("$var"),
        s("~t"),
        s("a#b"),
        s("C:\\dir with space\\file name.txt"),
        s("C:\\dir\\"),
        s("C:\\a b\\"),
        s("\"quoted\""),
        s("a\"b"),
        s("trailing\\"),
        s("\\\\server\\share\\x y.txt"),
        s(""),
        s("日本語.txt"),
        s("𠮷野家.lnk"),
        s("e\u{0301}.txt"),
        s("a|b"),
        s("a<b"),
        s("a>b"),
        s("a&calc.exe"),
        s("x\" & calc & \""),
    ]
}
