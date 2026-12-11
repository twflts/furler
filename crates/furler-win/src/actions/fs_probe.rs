//! ファイル システムの確認（`actions/5.2`）。

use crate::fs_path::{to_extended, wide};
use furler_core::actions::Fs;
use std::io::Read;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, GetDriveTypeW, GetFileAttributesW, GetFullPathNameW,
    INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;

/// `GetFileAttributesW` による実装。
#[derive(Clone, Copy, Debug, Default)]
pub struct WinFs;

/// `GetFullPathNameW` で、`.`、`..`、`/`、末尾のピリオドと空白を正規化する。 `\\?\` を付けた呼び出しは、Windows が正規化しないため、
/// 先に行う。 行わないと、`ShellExecuteExW`（正規化する）と、別のファイルを指す（全体レビュー A15）。 失敗したときは、そのまま返す。
fn normalized(path: &str) -> String {
    if path.starts_with(r"\\?\") || path.starts_with(r"\\.\") {
        return path.to_string();
    }
    let w = wide(path);
    // SAFETY: `w` は NUL で終わる UTF-16 の列。 長さの問い合わせ（バッファなし）で、必要な長さを得る。
    let needed =
        unsafe { GetFullPathNameW(w.as_ptr(), 0, std::ptr::null_mut(), std::ptr::null_mut()) };
    if needed == 0 {
        return path.to_string();
    }
    let mut buf = vec![0u16; needed as usize];
    // SAFETY: `buf` は `needed` 個の書き込み可能な領域。 `w` は NUL で終わる。
    let written =
        unsafe { GetFullPathNameW(w.as_ptr(), needed, buf.as_mut_ptr(), std::ptr::null_mut()) };
    if written == 0 || written >= needed {
        return path.to_string();
    }
    String::from_utf16_lossy(buf.get(..written as usize).unwrap_or(&[]))
}

fn attributes(path: &str) -> Option<u32> {
    attributes_wide(&wide(&to_extended(&normalized(path))))
}

/// NUL で終わる UTF-16 のパスの属性。
fn attributes_wide(w: &[u16]) -> Option<u32> {
    debug_assert_eq!(w.last(), Some(&0));
    // SAFETY: `w` は NUL で終わる UTF-16 の列で、呼び出しの間、有効である。
    let a = unsafe { GetFileAttributesW(w.as_ptr()) };
    (a != INVALID_FILE_ATTRIBUTES).then_some(a)
}

impl Fs for WinFs {
    fn exists(&self, path: &str) -> bool {
        attributes(path).is_some()
    }

    fn is_dir(&self, path: &str) -> bool {
        attributes(path).is_some_and(|a| a & FILE_ATTRIBUTE_DIRECTORY != 0)
    }

    fn exists_exact(&self, parent: &str, name: &[u16]) -> bool {
        let mut w: Vec<u16> = to_extended(parent).encode_utf16().collect();
        w.push(u16::from(b'\\'));
        w.extend_from_slice(name);
        w.push(0);
        attributes_wide(&w).is_some()
    }

    fn read_prefix(&self, path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let file = std::fs::File::open(to_extended(&normalized(path))).ok()?;
        let mut bytes = Vec::new();
        file.take(max_bytes as u64).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// 固定ドライブ（`DRIVE_FIXED`）だけを真にする。 `GetDriveTypeW` は、ドライブの根（`C:\`）を渡す。
    /// ネットワーク ドライブ（接続が切れていると、確認で待たされる）、リムーバブル、存在しないドライブは偽。
    fn on_fixed_drive(&self, path: &str) -> bool {
        let b = path.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return false;
        }
        let root = wide(&path[..3]);
        // SAFETY: `root` は NUL で終わる UTF-16 の列（`C:\`）。
        unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED }
    }
}
