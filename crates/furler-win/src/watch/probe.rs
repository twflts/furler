//! 属性の取得と、対象の存在の確認（`watcher-scanner/1.1`）。

use crate::fs_path::{to_extended, wide};
use furler_core::index::event::{Attrs, EntryKind, Probe};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, GetFileAttributesExW, GetFileExInfoStandard,
    WIN32_FILE_ATTRIBUTE_DATA,
};

/// 属性の取得の実装。 状態を持たない。
#[derive(Clone, Copy, Debug, Default)]
pub struct WinProbe;

/// NUL で終わる UTF-16 のパスの、種別と属性を得る。 存在しなければ `None`。
fn query(path_wide: &[u16]) -> Option<(EntryKind, Attrs)> {
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    // SAFETY: `path_wide` は NUL で終わる UTF-16 の列。 `data` は `GetFileExInfoStandard` が書き込む `WIN32_FILE_ATTRIBUTE_DATA`。
    let ok = unsafe {
        GetFileAttributesExW(
            path_wide.as_ptr(),
            GetFileExInfoStandard,
            (&raw mut data).cast(),
        )
    };
    if ok == 0 {
        return None;
    }
    let a = data.dwFileAttributes;
    Some((
        if a & FILE_ATTRIBUTE_DIRECTORY != 0 {
            EntryKind::Dir
        } else {
            EntryKind::File
        },
        Attrs::from_file_attributes(a),
    ))
}

/// ディレクトリとして存在するか（対象の存在の確認）。
#[must_use]
pub fn dir_exists(path: &str) -> bool {
    matches!(query(&wide(&to_extended(path))), Some((EntryKind::Dir, _)))
}

impl Probe for WinProbe {
    fn probe(&mut self, path: &str) -> Option<(EntryKind, Attrs)> {
        query(&wide(&to_extended(path)))
    }

    fn probe_exact(&mut self, path: &str, exact: &[u16]) -> Option<(EntryKind, Attrs)> {
        // 親のディレクトリのパスに、元の UTF-16 の名前を連結する（置換した名前では、存在しないため）。
        let parent = path.rsplit_once('\\').map_or("", |(p, _)| p);
        let mut units: Vec<u16> = to_extended(parent).encode_utf16().collect();
        units.push(u16::from(b'\\'));
        units.extend_from_slice(exact);
        units.push(0);
        query(&units)
    }
}
