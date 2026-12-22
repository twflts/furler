//! 単一インスタンスの制御（`ui/1.9`）。
//!
//! 名前つきミューテックスで、2 つ目の起動を判定する。 2 つ目のプロセスは、既存のメイン ウィンドウに「表示」の登録メッセージを送り、
//! 終了する。 メッセージは表示の要求だけで、データを渡さない。 判定は、保存先の初期化より前に行う
//! （後から起動したプロセスが、一時ファイルを削除しないため）。

use super::app::CLASS_NAME;
use crate::fs_path::wide;
use furler_core::common::cli::object_name;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, FindWindowW, PostMessageW, RegisterWindowMessageW,
};

/// 「表示」の登録メッセージの名前。
pub const SHOW_MESSAGE: &str = "Furler.ShowWindow";
/// 「終了」の登録メッセージの名前（`--quit`）。
pub const QUIT_MESSAGE: &str = "Furler.Quit";
/// ミューテックスの名前。 データ フォルダーが既定でない場合は、接尾辞を付ける（`command-line/3.2`）。
pub const MUTEX_NAME: &str = "Local\\Furler.SingleInstance";

/// 単一インスタンスの保持。 破棄するとき、ミューテックスを閉じる。
#[derive(Debug)]
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // ミューテックスを作れなかったとき（判定できず、起動を続けた場合）は、閉じるものがない。
        if self.0.is_null() {
            return;
        }
        // SAFETY: `CreateMutexW` が返したハンドルを、ここで 1 回だけ閉じる。
        unsafe { CloseHandle(self.0) };
    }
}

/// 起動の判定。
#[derive(Debug)]
pub enum Acquire {
    /// 最初のインスタンス。
    First(InstanceGuard),
    /// すでに起動している（既存のウィンドウに、表示を要求した）。
    AlreadyRunning,
}

/// ミューテックスを作る。 すでに存在すれば、既存のウィンドウに表示を要求する。 送れない場合（ハング、権限の違い）は、何もしない。
#[must_use]
pub fn acquire(suffix: Option<&str>) -> Acquire {
    let name = wide(&object_name(MUTEX_NAME, suffix));
    // SAFETY: 名前は NUL で終わる UTF-16。 `GetLastError` は、直前の呼び出しの結果を、同じスレッドで読む。
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        let error = GetLastError();
        if !handle.is_null() && error != ERROR_ALREADY_EXISTS {
            return Acquire::First(InstanceGuard(handle));
        }
        if handle.is_null() {
            if error == ERROR_ACCESS_DENIED {
                // 同じ名前のミューテックスが、権限の高いプロセス（管理者として起動した Furler）にあり、開けない。
                // 起動中とみなす（続けると、2 つのプロセスが同じ保存先に書く。 全体レビュー U7）。
                return Acquire::AlreadyRunning;
            }
            // それ以外で作れなかった場合は、判定できない。 起動を続ける（ミューテックスなし）。
            return Acquire::First(InstanceGuard(std::ptr::null_mut()));
        }
        let class = wide(&object_name(CLASS_NAME, suffix));
        let existing = FindWindowW(class.as_ptr(), std::ptr::null());
        if !existing.is_null() {
            AllowSetForegroundWindow(ASFW_ANY);
            let msg = RegisterWindowMessageW(wide(SHOW_MESSAGE).as_ptr());
            // 登録できなかったとき（0）は、`WM_NULL` を送らない。
            if msg != 0 {
                PostMessageW(existing, msg, 0, 0);
            }
        }
        CloseHandle(handle);
        Acquire::AlreadyRunning
    }
}
