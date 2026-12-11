//! クリップボードへの設定（`actions/6.7`、`6.8`）。

use std::time::Duration;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

/// `OpenClipboard` の再試行の回数と間隔（他のプロセスが開いていると、失敗するため）。
const OPEN_ATTEMPTS: u32 = 3;
const OPEN_RETRY_INTERVAL: Duration = Duration::from_millis(20);

/// 文字列を、Unicode のテキストとして、クリップボードに設定する。 失敗したら、確保した資源を解放して、`false`。
///
/// `owner` は、クリップボードの所有者になるウィンドウ。 NULL で開くと、`EmptyClipboard` は成功するが、所有者が NULL になり、
/// `SetClipboardData` が失敗する（Microsoft Learn の `EmptyClipboard` の Remarks。 全体レビュー A8）。
#[must_use]
pub fn set_text(owner: isize, text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * 2;
    let mut opened = false;
    for attempt in 0..OPEN_ATTEMPTS {
        // SAFETY: `owner` は、このスレッドが作ったウィンドウ。 成功したら、`CloseClipboard` で閉じる。
        if unsafe { OpenClipboard(owner as HWND) } != 0 {
            opened = true;
            break;
        }
        if attempt + 1 < OPEN_ATTEMPTS {
            std::thread::sleep(OPEN_RETRY_INTERVAL);
        }
    }
    if !opened {
        return false;
    }
    let ok = fill_clipboard(&units, bytes);
    // SAFETY: `OpenClipboard` に成功したスレッドで、1 回だけ閉じる。
    unsafe { CloseClipboard() };
    ok
}

fn fill_clipboard(units: &[u16], bytes: usize) -> bool {
    // SAFETY: クリップボードは、このスレッドが開いている。
    if unsafe { EmptyClipboard() } == 0 {
        return false;
    }
    // SAFETY: 移動可能なメモリを、`bytes` バイト確保する。
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) };
    if hmem.is_null() {
        return false;
    }
    // SAFETY: `hmem` は、確保したばかりの有効なメモリ。 ロックして、先頭のポインターを得る。
    let ptr = unsafe { GlobalLock(hmem) }.cast::<u16>();
    if ptr.is_null() {
        // SAFETY: `hmem` は、まだクリップボードに渡していない、自分が確保したメモリ。
        unsafe { GlobalFree(hmem) };
        return false;
    }
    // SAFETY: `ptr` は `bytes` バイトの書き込み可能な領域で、`units` は同じ長さ（`bytes / 2` 個）。 領域は重ならない。
    unsafe { std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len()) };
    // SAFETY: 直前に `GlobalLock` したメモリ。
    unsafe { GlobalUnlock(hmem) };
    // SAFETY: クリップボードを開いている。 成功すると、メモリの所有権は、システムに移る。
    let set = unsafe { SetClipboardData(u32::from(CF_UNICODETEXT), hmem as HANDLE) };
    if set.is_null() {
        // SAFETY: 設定に失敗したため、メモリの所有権は、まだ自分にある。
        unsafe { GlobalFree(hmem) };
        return false;
    }
    true
}
