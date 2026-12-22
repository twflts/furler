//! 既知のフォルダーの解決（`nfr/4.1`、`nfr/4.2`）。
//!
//! 環境変数の `%APPDATA%` は読まない（上書きや未設定の影響を避けるため）。
//! `SHGetKnownFolderPath` は、成功と失敗のどちらでも、返された文字列を `CoTaskMemFree` で解放する（公式文書）。

use furler_core::common::store::StorageLayout;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath,
};
use windows_sys::core::{GUID, PWSTR};

/// アプリのフォルダー名（`%APPDATA%` と `%LOCALAPPDATA%` の直下）。
const APP_DIR: &str = "Furler";

/// 既知のフォルダーのパスを得る。 失敗は、HRESULT を `u32` にした値。
fn known_folder(id: &GUID) -> Result<PathBuf, u32> {
    let mut path: PWSTR = null_mut();
    // SAFETY: `id` は有効な GUID への参照。 `path` は書き込み先の有効なポインタ。 トークンは NULL（現在の利用者）。
    let hr = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT as u32, null_mut(), &mut path) };
    let result = if hr >= 0 && !path.is_null() {
        // SAFETY: 成功したとき、`path` は、NUL で終わる UTF-16 の文字列を指す。 長さを数えてから、その範囲だけを読む。
        let units = unsafe {
            let mut len = 0usize;
            while *path.add(len) != 0 {
                len += 1;
            }
            std::slice::from_raw_parts(path, len)
        };
        Ok(PathBuf::from(OsString::from_wide(units)))
    } else {
        Err(hr as u32)
    };
    // SAFETY: `path` は、`SHGetKnownFolderPath` が確保した（または NULL の）ポインタ。 成功と失敗のどちらでも解放する。
    unsafe { CoTaskMemFree(path as *const c_void) };
    result
}

/// 保存先（設定用とローカル用）を解決する。
///
/// # Errors
/// どちらかの既知のフォルダーを得られないとき、OS のエラー番号（HRESULT）。
pub fn resolve_storage() -> Result<StorageLayout, u32> {
    Ok(StorageLayout {
        config_dir: known_folder(&FOLDERID_RoamingAppData)?.join(APP_DIR),
        config_file: None,
        local_dir: known_folder(&FOLDERID_LocalAppData)?.join(APP_DIR),
    })
}

/// 利用者のプロファイル フォルダー（実行モードの作業ディレクトリ）。
///
/// # Errors
/// フォルダーを得られないとき、OS のエラー番号（HRESULT）。
pub fn profile_dir() -> Result<String, u32> {
    Ok(known_folder(&FOLDERID_Profile)?
        .to_string_lossy()
        .into_owned())
}
