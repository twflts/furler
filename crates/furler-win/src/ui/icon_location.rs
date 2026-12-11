//! アイコンの場所（アイコンを持つファイルと、その中の番号）と、照合に使うファイルの情報の取得（`ui/12.9`、`12.10`）。
//!
//! `SHGetFileInfoW` の `SHGFI_ICONLOCATION` は、アイコン ハンドラーの `IExtractIcon::GetIconLocation` が返す、アイコンを
//! 持つファイルの名前を `szDisplayName` に、ファイルの中の番号を `iIcon` に返す（Microsoft Learn の `SHGetFileInfoW`）。
//! ワーカーのスレッドで呼ぶ（COM は初期化済み）。

use crate::fs_path::{to_extended, wide};
use furler_core::ui::iconcache::IconLocation;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileAttributesExW, GetFileExInfoStandard, WIN32_FILE_ATTRIBUTE_DATA,
};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_ICONLOCATION, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
};

const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
/// 環境変数の展開の結果の上限（UTF-16 の単位）。
const MAX_EXPANDED_UNITS: u32 = 32_767;

/// 拡張子で決まる種類のアイコンの場所（候補のファイルを読まない）。
#[must_use]
pub fn for_extension(ext: &str) -> Option<IconLocation> {
    query(
        &wide(&format!(".{ext}")),
        FILE_ATTRIBUTE_NORMAL,
        SHGFI_USEFILEATTRIBUTES,
    )
}

/// パスごとの種類のアイコンの場所。
#[must_use]
pub fn for_path(path: &str) -> Option<IconLocation> {
    query(&wide(path), 0, 0)
}

/// 場所を得て、そのファイルの大きさと最終更新日時を加える。 場所が空、ファイルでない、情報が得られない場合は `None`
/// （起動中の鍵だけで保持し、保存しない）。
fn query(path: &[u16], attrs: u32, flags: u32) -> Option<IconLocation> {
    // SAFETY: すべて 0 の `SHFILEINFOW` は有効な値。
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    // SAFETY: `path` は NUL で終わる UTF-16。 `info` は、呼び出しの間、有効で、大きさを渡している。
    let ok = unsafe {
        SHGetFileInfoW(
            path.as_ptr(),
            attrs,
            &raw mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICONLOCATION | flags,
        )
    };
    if ok == 0 {
        return None;
    }
    let end = info
        .szDisplayName
        .iter()
        .position(|&u| u == 0)
        .unwrap_or(info.szDisplayName.len());
    let name = info.szDisplayName.get(..end)?;
    if name.is_empty() {
        return None;
    }
    let file = expand(name)?;
    let (file_size, last_write) = file_info(&file)?;
    Some(IconLocation {
        path: file,
        index: info.iIcon,
        file_size,
        last_write,
    })
}

/// `%SystemRoot%` などの環境変数を含む場所を展開する（含まなければ、そのまま）。
fn expand(name: &[u16]) -> Option<Vec<u16>> {
    if !name.contains(&u16::from(b'%')) {
        return Some(name.to_vec());
    }
    let src: Vec<u16> = name.iter().copied().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 1024];
    // バッファーが足りない場合は、返された長さで 1 回だけ取り直す。
    for _ in 0..2 {
        let cap = u32::try_from(buf.len()).ok()?;
        // SAFETY: `src` は NUL で終わる。 `buf` は `cap` 単位の書き込み可能な領域。
        let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), cap) };
        if n == 0 {
            return None;
        }
        if n <= cap {
            // `n` は、終端の NUL を含む長さ。
            buf.truncate(n.saturating_sub(1) as usize);
            return Some(buf);
        }
        if n > MAX_EXPANDED_UNITS {
            return None;
        }
        buf = vec![0u16; n as usize];
    }
    None
}

/// ファイルの大きさと最終更新日時（FILETIME）。 フォルダーと、情報が得られない場合は `None`。
fn file_info(file: &[u16]) -> Option<(u64, u64)> {
    let text = String::from_utf16(file).ok()?;
    let path = wide(&to_extended(&text));
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    // SAFETY: `path` は NUL で終わる UTF-16。 `data` は `GetFileExInfoStandard` が書き込む `WIN32_FILE_ATTRIBUTE_DATA`。
    let ok = unsafe {
        GetFileAttributesExW(path.as_ptr(), GetFileExInfoStandard, (&raw mut data).cast())
    };
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    if ok == 0 || data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return None;
    }
    let size = (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow);
    let written = (u64::from(data.ftLastWriteTime.dwHighDateTime) << 32)
        | u64::from(data.ftLastWriteTime.dwLowDateTime);
    Some((size, written))
}
