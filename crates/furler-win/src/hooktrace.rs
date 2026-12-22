//! フックの診断ログ（機能 `hook-trace`。 診断用のビルドだけ。 配布するビルドには含めない）。
//!
//! `hook_keys` の呼び出しキーが、特定のアプリケーション（例: Emacs）の前面で働かない原因を調べるために、フックの手続きと
//! ウィンドウの前面化の経過を、ローカル用フォルダーの `hook_trace.log` に追記する。
//!
//! 記録する内容は、次のとおりである。
//! - 修飾キー（Ctrl、Alt、Shift、Win）と、`hook_keys` に指定したキーの、押下と離し（仮想キー コード、注入の印、押されている修飾キー）
//! - 判定の結果（呼び出しキーの成立、飲み込み、マスク キー）と、通知の投稿の結果
//! - 呼び出しキーを受けたときの前面のウィンドウ（クラス名、プロセスの実行ファイル名、番号。 タイトルは記録しない）と、前面化の結果
//!
//! 上記以外のキーは、記録しない。 記録は、書き込み専用のスレッドへ渡し、フックの手続きの中でファイルを操作しない
//! （低レベル フックには、時間切れがあるため）。

use crate::known_folders::resolve_storage;
use std::fmt::Arguments;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId};

/// 記録のファイル名（ローカル用フォルダー）。
pub const FILE_NAME: &str = "hook_trace.log";

static SENDER: OnceLock<Sender<String>> = OnceLock::new();
static ORIGIN: OnceLock<Instant> = OnceLock::new();
static DIR: OnceLock<PathBuf> = OnceLock::new();

/// 記録を置くデータ フォルダー（起動のオプションで指定した場合。 `command-line/6.4`）。 最初の記録の前に呼ぶ。
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// 書き込み専用のスレッドを、始める。 最初の記録の前に呼ぶ（フックの手続きの中で、スレッドを作らないため）。
pub fn init() {
    let _ = SENDER.get_or_init(spawn_writer);
    let _ = ORIGIN.get_or_init(Instant::now);
}

/// 1 行を記録する。 時刻（UTC）と、記録の開始からの経過のミリ秒を、先頭に付ける。
pub fn trace(args: Arguments<'_>) {
    init();
    let ms = ORIGIN.get().map_or(0, |o| o.elapsed().as_millis());
    if let Some(tx) = SENDER.get() {
        let _ = tx.send(format!("{} +{ms}ms {args}\n", utc_clock()));
    }
}

fn spawn_writer() -> Sender<String> {
    let (tx, rx) = channel::<String>();
    let _ = std::thread::Builder::new()
        .name("furler-hooktrace".to_string())
        .spawn(move || {
            let dir = DIR
                .get()
                .cloned()
                .or_else(|| resolve_storage().ok().map(|l| l.local_dir));
            let mut file = dir.and_then(|d| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(d.join(FILE_NAME))
                    .ok()
            });
            if let Some(f) = file.as_mut() {
                let _ = writeln!(
                    f,
                    "---- hook trace start (pid {}). Only modifier keys and hook_keys are recorded. ----",
                    std::process::id()
                );
            }
            for line in rx {
                if let Some(f) = file.as_mut() {
                    let _ = f.write_all(line.as_bytes());
                    let _ = f.flush();
                }
            }
        });
    tx
}

/// UTC の時刻（`hh:mm:ss.mmm`）。
fn utc_clock() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() % 86_400;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60,
        now.subsec_millis()
    )
}

/// ウィンドウの説明（クラス名、スレッドとプロセスの番号、実行ファイル名）。 タイトルは含めない。
/// `handle` は、ウィンドウ ハンドルの値（`HWND as usize`）。 無効なハンドルでも、API が失敗するだけである。
#[must_use]
pub fn describe_window(handle: usize) -> String {
    if handle == 0 {
        return "none".to_string();
    }
    let hwnd = handle as HWND;
    let mut class = [0u16; 64];
    // SAFETY: 長さ 64 の書き込み可能なバッファと、その長さを渡す。
    let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), 64) };
    let class = String::from_utf16_lossy(&class[..usize::try_from(n).unwrap_or(0)]);
    let mut pid = 0u32;
    // SAFETY: 出力先は、書き込み可能な `u32`。
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    format!(
        "hwnd={:#x} class={class} tid={tid} pid={pid} exe={}",
        handle,
        exe_name(pid)
    )
}

/// プロセスの実行ファイル名（フォルダーを除く）。 取れないときは `?`。
fn exe_name(pid: u32) -> String {
    // SAFETY: 取得に失敗すると null が返る。 成功したハンドルは、下で 1 回だけ閉じる。
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return "?".to_string();
    }
    let mut buf = [0u16; 520];
    let mut len = 520u32;
    // SAFETY: `buf` は長さ `len` の書き込み可能なバッファ。 `process` は上で開いたハンドル。
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &raw mut len) };
    // SAFETY: 上で開いたハンドルを、1 回だけ閉じる。
    unsafe { CloseHandle(process) };
    if ok == 0 {
        return "?".to_string();
    }
    let path = String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0)]);
    path.rsplit('\\').next().unwrap_or("?").to_string()
}
