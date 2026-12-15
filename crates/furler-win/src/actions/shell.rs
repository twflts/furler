//! `ShellExecuteExW` による実行（`actions/2.1`〜`2.3`、`4.1`、`4.5`）。
//!
//! 動詞は指定しない（既定の動詞）。 昇格の確認は OS に任せ、`runas` を使わない（要件 2.8）。
//! `cmd.exe` を経由するコマンド ラインを組み立てない（要件 5.4）。

use crate::fs_path::{to_extended, wide};
use furler_core::actions::plan::LaunchStep;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// `ERROR_FILE_NOT_FOUND`、`ERROR_PATH_NOT_FOUND`、`ERROR_FILENAME_EXCED_RANGE`。 長いパスの再試行の対象。
const LONG_PATH_RETRY_ERRORS: [u32; 3] = [2, 3, 206];
/// 長いパス用の接頭辞を付けて、再試行する長さの下限（UTF-16 の符号単位）。 `file` と作業ディレクトリのどちらかが超えたとき（全体レビュー ACT-10）。
const LONG_PATH_MIN_UNITS: usize = 260;

/// 段階の `file` を、NUL で終わる UTF-16 にする。 孤立したサロゲートを含む名前は、元の UTF-16 を使う。
fn file_wide(step: &LaunchStep, extended: bool) -> Vec<u16> {
    let base = match &step.exact {
        Some(exact) => {
            let parent = step.file.rsplit_once('\\').map_or("", |(p, _)| p);
            let mut v: Vec<u16> = if extended {
                to_extended(parent)
            } else {
                parent.to_string()
            }
            .encode_utf16()
            .collect();
            v.push(u16::from(b'\\'));
            v.extend_from_slice(exact);
            v.push(0);
            return v;
        }
        None => step.file.clone(),
    };
    wide(&if extended { to_extended(&base) } else { base })
}

/// 1 回の呼び出し。 失敗は、`GetLastError` の値。 `allow_ui` が偽のとき、OS のエラーと確認の画面を出さない（`SEE_MASK_FLAG_NO_UI`）。
fn call(
    file: &[u16],
    params: Option<&[u16]>,
    dir: Option<&[u16]>,
    allow_ui: bool,
) -> Result<(), u32> {
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: if allow_ui {
            SEE_MASK_NOASYNC
        } else {
            SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC
        },
        lpFile: file.as_ptr(),
        lpParameters: params.map_or(std::ptr::null(), <[u16]>::as_ptr),
        lpDirectory: dir.map_or(std::ptr::null(), <[u16]>::as_ptr),
        nShow: SW_SHOWNORMAL,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: `info` は初期化した `SHELLEXECUTEINFOW`。 `file`、`params`、`dir` は NUL で終わる UTF-16 の列（または NULL）で、
    // 呼び出しの間、有効である。 動詞は NULL（既定の動詞）。 呼び出し元のスレッドは、COM を初期化済み。
    let ok = unsafe { ShellExecuteExW(&raw mut info) };
    if ok != 0 {
        return Ok(());
    }
    // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
    Err(unsafe { GetLastError() })
}

/// 段階を実行する。 260 文字以上のパスが、見つからない系のエラーで失敗したときだけ、`\\?\` を付けて 1 回だけ再試行する。
/// `allow_ui` が真のとき、OS の画面（リンクの追跡、見つからないときの表示）を許す（`actions/5.9`）。
///
/// # Errors
/// `ShellExecuteExW` のエラー番号。
pub fn execute_step(step: &LaunchStep, allow_ui: bool) -> Result<(), u32> {
    let params = step.params.as_deref().map(wide);
    let dir = (!step.dir.is_empty()).then(|| wide(&step.dir));
    let first = file_wide(step, false);
    let result = call(&first, params.as_deref(), dir.as_deref(), allow_ui);
    match result {
        Err(code)
            if LONG_PATH_RETRY_ERRORS.contains(&code)
                && (first.len() > LONG_PATH_MIN_UNITS
                    || dir.as_ref().is_some_and(|d| d.len() > LONG_PATH_MIN_UNITS)) =>
        {
            let long_dir = (!step.dir.is_empty()).then(|| wide(&to_extended(&step.dir)));
            call(
                &file_wide(step, true),
                params.as_deref(),
                long_dir.as_deref(),
                allow_ui,
            )
        }
        other => other,
    }
}
