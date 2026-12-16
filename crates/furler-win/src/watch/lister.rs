//! ディレクトリの列挙（`watcher-scanner/3.4`、`4.1`、`4.2`、`4.4`）。
//!
//! `FindFirstFileExW`（`FindExInfoBasic`、`FIND_FIRST_EX_LARGE_FETCH`）で、1 つのディレクトリの直下を列挙する。
//! パスには、長いパス用の接頭辞を付ける（`LongPathsEnabled` が 0 の環境でも、260 文字を超えるパスを扱うため）。

use crate::fs_path::{to_extended, wide};
use furler_core::common::text::name_from_utf16;
use furler_core::index::event::{Attrs, EntryKind, ListError, Lister, RawEntry};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES,
    ERROR_PATH_NOT_FOUND, GetLastError, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW,
    FindNextFileW, GetFileInformationByHandle, OPEN_EXISTING, WIN32_FIND_DATAW,
};

/// 列挙の実装。 リンクを辿る定義の循環の検出のため、訪れたディレクトリの実体を記録する。
#[derive(Debug, Default)]
pub struct WinLister<'a> {
    visited: HashSet<(u32, u64)>,
    /// 走査の中断の印（走査のスレッドの `cancel`）。
    cancel: Option<&'a AtomicBool>,
}

impl<'a> WinLister<'a> {
    /// 中断の印を持つ列挙を作る。
    #[must_use]
    pub fn with_cancel(cancel: &'a AtomicBool) -> Self {
        Self {
            visited: HashSet::new(),
            cancel: Some(cancel),
        }
    }
}

/// ディレクトリの実体の識別子（ボリュームのシリアル番号とファイル ID）。 リンクは、リンク先の実体になる。
fn dir_identity(dir: &str) -> Option<(u32, u64)> {
    let path = wide(&to_extended(dir));
    // SAFETY: `path` は NUL で終わる UTF-16 の列。 属性の読み取りだけの権限で開く（ディレクトリのため、バックアップの意味づけを指定する）。
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `handle` は開いたばかりの有効なハンドル。 `info` は書き込み可能。
    let ok = unsafe { GetFileInformationByHandle(handle, &raw mut info) };
    // SAFETY: `handle` は有効で、ここで 1 回だけ閉じる。
    unsafe { CloseHandle(handle) };
    (ok != 0).then(|| {
        (
            info.dwVolumeSerialNumber,
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        )
    })
}

/// `GetLastError` の値を、列挙の失敗に分ける。
fn classify(code: u32) -> ListError {
    match code {
        ERROR_ACCESS_DENIED => ListError::AccessDenied,
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => ListError::NotFound,
        other => ListError::Other(other),
    }
}

/// 列挙の 1 件を、`RawEntry` にする。 `.` と `..` は `None`。
fn entry_from(data: &WIN32_FIND_DATAW) -> Option<RawEntry> {
    let len = data
        .cFileName
        .iter()
        .position(|&u| u == 0)
        .unwrap_or(data.cFileName.len());
    let units = data.cFileName.get(..len)?;
    if units == [u16::from(b'.')] || units == [u16::from(b'.'), u16::from(b'.')] {
        return None;
    }
    let conv = name_from_utf16(units);
    let attr = data.dwFileAttributes;
    Some(RawEntry {
        exact: (!conv.lossless).then(|| units.to_vec().into_boxed_slice()),
        name: conv.text,
        kind: if attr & FILE_ATTRIBUTE_DIRECTORY != 0 {
            EntryKind::Dir
        } else {
            EntryKind::File
        },
        attrs: Attrs::from_file_attributes(attr),
    })
}

impl Lister for WinLister<'_> {
    fn should_stop(&self) -> bool {
        self.cancel.is_some_and(|c| c.load(Ordering::Acquire))
    }

    fn begin_walk(&mut self) {
        self.visited.clear();
    }

    fn first_visit(&mut self, dir: &str) -> bool {
        // 識別子を得られない場合は、辿らない。 循環を検出できず、リンクの多重で、走査が指数的に増えるため（全体レビュー W17）。
        dir_identity(dir).is_some_and(|id| self.visited.insert(id))
    }

    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
        let base = to_extended(dir);
        let pattern = wide(&if base.ends_with('\\') {
            format!("{base}*")
        } else {
            format!("{base}\\*")
        });
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `pattern` は NUL で終わる UTF-16 の列。 `data` は `WIN32_FIND_DATAW` で、`FindExInfoBasic` に対応する。
        // 検索フィルターは使わない（NULL）。
        let handle = unsafe {
            FindFirstFileExW(
                pattern.as_ptr(),
                FindExInfoBasic,
                (&raw mut data).cast(),
                FindExSearchNameMatch,
                std::ptr::null(),
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
            let code = unsafe { GetLastError() };
            // 空のドライブのルート（`.` と `..` がない）は、一致する項目がないために `ERROR_FILE_NOT_FOUND` になる。 ディレクトリが
            // 実在するなら、空のディレクトリとして扱う（`NotFound` にすると、差分走査が、削除済みの項目を残す。 全体レビュー
            // WATCH-04）。
            if code == ERROR_FILE_NOT_FOUND && super::probe::dir_exists(dir) {
                return Ok(());
            }
            return Err(classify(code));
        }
        let mut result = Ok(());
        loop {
            if let Some(e) = entry_from(&data) {
                out.push(e);
            }
            // SAFETY: `handle` は、成功した `FindFirstFileExW` が返した有効な検索ハンドル。 `data` は書き込み可能。
            if unsafe { FindNextFileW(handle, &raw mut data) } == 0 {
                // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
                let code = unsafe { GetLastError() };
                if code != ERROR_NO_MORE_FILES {
                    result = Err(classify(code));
                }
                break;
            }
        }
        // SAFETY: `handle` は有効な検索ハンドルで、ここで 1 回だけ閉じる。
        unsafe { FindClose(handle) };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watcher_scanner_4_2_error_codes_map_to_list_errors() {
        assert_eq!(classify(5), ListError::AccessDenied);
        assert_eq!(classify(2), ListError::NotFound);
        assert_eq!(classify(3), ListError::NotFound);
        assert_eq!(classify(1450), ListError::Other(1450));
    }
}
