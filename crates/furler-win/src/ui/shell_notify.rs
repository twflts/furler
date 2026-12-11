//! ファイルの関連付けとシステムのイメージ リストの変更の通知（`ui/3.15`）。
//!
//! `SHChangeNotifyRegister` で、`SHCNE_ASSOCCHANGED` と `SHCNE_UPDATEIMAGE` を、メイン ウィンドウへのメッセージ
//! （[`WM_APP_SHELLNOTIFY`]）で受ける。 `SHCNRF_NewDelivery` では、メッセージの `wparam` と `lparam` を
//! `SHChangeNotification_Lock` に渡して、イベントの種類を得る（Microsoft Learn の `SHChangeNotifyRegister`）。

use windows_sys::Win32::Foundation::{HANDLE, HWND};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    CSIDL_DESKTOP, ILFree, SHCNE_ASSOCCHANGED, SHCNE_UPDATEIMAGE, SHCNRF_NewDelivery,
    SHCNRF_ShellLevel, SHChangeNotification_Lock, SHChangeNotification_Unlock,
    SHChangeNotifyDeregister, SHChangeNotifyEntry, SHChangeNotifyRegister,
    SHGetSpecialFolderLocation,
};
use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

/// 通知を受けるメッセージ。
pub const WM_APP_SHELLNOTIFY: u32 = WM_APP + 9;

/// 通知の登録。 破棄で、登録を解除し、PIDL を解放する。
#[derive(Debug)]
pub struct ShellNotify {
    id: u32,
    pidl: *mut ITEMIDLIST,
}

impl ShellNotify {
    /// `hwnd` に通知を登録する。 失敗した場合は `None`（通知なしで動く）。
    #[must_use]
    pub fn register(hwnd: HWND) -> Option<Self> {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: 出力先は書き込み可能。 成功時の `pidl` は、呼び出し側が `ILFree` で解放する。
        let hr = unsafe {
            SHGetSpecialFolderLocation(std::ptr::null_mut(), CSIDL_DESKTOP as i32, &raw mut pidl)
        };
        if hr < 0 || pidl.is_null() {
            return None;
        }
        let entry = SHChangeNotifyEntry {
            pidl,
            fRecursive: 1,
        };
        // SAFETY: `hwnd` は、このスレッドのウィンドウ。 `entry` は、呼び出しの間、有効。 `pidl` は、登録の間、保持する。
        let id = unsafe {
            SHChangeNotifyRegister(
                hwnd,
                SHCNRF_ShellLevel | SHCNRF_NewDelivery,
                (SHCNE_ASSOCCHANGED | SHCNE_UPDATEIMAGE) as i32,
                WM_APP_SHELLNOTIFY,
                1,
                &raw const entry,
            )
        };
        if id == 0 {
            // SAFETY: `SHGetSpecialFolderLocation` が返した PIDL。 1 回だけ解放する。
            unsafe { ILFree(pidl) };
            return None;
        }
        Some(Self { id, pidl })
    }
}

impl Drop for ShellNotify {
    fn drop(&mut self) {
        // SAFETY: `register` が返した登録の番号と PIDL。 解除と解放は、破棄の 1 回だけ。
        unsafe {
            SHChangeNotifyDeregister(self.id);
            ILFree(self.pidl);
        }
    }
}

/// 通知のメッセージから、アイコンを取得し直すべきかを返す（関連付けか、イメージ リストの画像の変更）。
#[must_use]
pub fn icons_changed(wparam: usize, lparam: isize) -> bool {
    let mut pidls: *mut *mut ITEMIDLIST = std::ptr::null_mut();
    let mut event: i32 = 0;
    // SAFETY: `SHCNRF_NewDelivery` の通知の `wparam`（共有メモリのハンドル）と `lparam`（プロセスの番号）を、
    // そのまま渡す。 戻り値のハンドルは、`SHChangeNotification_Unlock` で 1 回だけ解放する。
    let lock = unsafe {
        SHChangeNotification_Lock(
            wparam as HANDLE,
            lparam as u32,
            &raw mut pidls,
            &raw mut event,
        )
    };
    if lock.is_null() {
        // 種類が分からない場合も、取得し直す（古いアイコンを残すより、取得し直す方が安全）。
        return true;
    }
    // SAFETY: 直前に得たハンドル。
    unsafe { SHChangeNotification_Unlock(lock) };
    (event as u32) & (SHCNE_ASSOCCHANGED | SHCNE_UPDATEIMAGE) != 0
}
