//! OS と実行環境の情報を、読み取りだけで得る（診断ツール `furler-report` が使う。 `nfr/10.6`）。
//!
//! レジストリは、読み取りのみ。 書き込まず、キーを作らない。 読めない項目は `None`（診断ツールは「不明」と書く）。

use crate::fs_path::wide;
use crate::ui::instance::MUTEX_NAME;
use furler_core::common::cli::object_name;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, GetLastError,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::System::Threading::OpenMutexW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;

/// ミューテックスを開くための最小の権利（`SYNCHRONIZE`）。
const SYNCHRONIZE: u32 = 0x0010_0000;
/// 文字列の値を読む領域（UTF-16 の単位数）。
const STRING_UNITS: usize = 128;

/// レジストリの文字列の値を読む。
fn reg_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buf = [0u16; STRING_UNITS];
    let mut size = (STRING_UNITS * 2) as u32;
    // SAFETY: キーと値の名前は NUL で終わる UTF-16。 出力先は `size` バイトの配列。 足りなければ、失敗が返る。
    let rc = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    if rc != 0 {
        return None;
    }
    let end = buf.iter().position(|&u| u == 0).unwrap_or(STRING_UNITS);
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// レジストリの DWORD の値を読む。
fn reg_dword(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: キーと値の名前は NUL で終わる UTF-16。 出力先は 4 バイトの `u32`。
    let rc = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &raw mut size,
        )
    };
    (rc == 0).then_some(value)
}

/// OS の版の情報。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OsVersion {
    /// ビルド番号（`CurrentBuildNumber`。 例: `26300`）。
    pub build: Option<String>,
    /// 更新番号（`UBR`）。
    pub revision: Option<u32>,
    /// 表示の版（`DisplayVersion`。 例: `26H2`）。
    pub display_version: Option<String>,
    /// 製品名（`ProductName`）。
    pub product_name: Option<String>,
}

/// OS の版を読む（`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`）。
#[must_use]
pub fn os_version() -> OsVersion {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    OsVersion {
        build: reg_string(HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber"),
        revision: reg_dword(HKEY_LOCAL_MACHINE, key, "UBR"),
        display_version: reg_string(HKEY_LOCAL_MACHINE, key, "DisplayVersion"),
        product_name: reg_string(HKEY_LOCAL_MACHINE, key, "ProductName"),
    }
}

/// 設定アプリの「透明効果」が有効か（`EnableTransparency`）。 読めないときは `None`。
#[must_use]
pub fn transparency_enabled() -> Option<bool> {
    reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "EnableTransparency",
    )
    .map(|v| v != 0)
}

/// システムの DPI（96 が 100 %）。
#[must_use]
pub fn system_dpi() -> u32 {
    // SAFETY: 引数なしで、システムの DPI を返す。
    unsafe { GetDpiForSystem() }
}

/// Furler が起動中か（単一インスタンスのミューテックスが存在するか）。 開くだけで、作らない。 `suffix` は、データ フォルダーが
/// 既定でない場合の接尾辞。 権限の違いで開けなかった場合（管理者として起動した Furler）は、起動中とみなす。
/// 判定できないときは `None`。
#[must_use]
pub fn furler_running(suffix: Option<&str>) -> Option<bool> {
    let name = wide(&object_name(MUTEX_NAME, suffix));
    // SAFETY: 名前は NUL で終わる UTF-16。 開いたハンドルは、ここで閉じる。 `GetLastError` は、直前の呼び出しの結果を、同じスレッドで読む。
    unsafe {
        let handle = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if !handle.is_null() {
            CloseHandle(handle);
            return Some(true);
        }
        match GetLastError() {
            ERROR_FILE_NOT_FOUND => Some(false),
            ERROR_ACCESS_DENIED => Some(true),
            _ => None,
        }
    }
}
