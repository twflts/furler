//! 対象ディレクトリの検証（`path-rules/5.3`、`5.5`、`6.3`）。
//!
//! 存在とディレクトリであることを `GetFileAttributesW` で、ネットワーク ドライブを `GetDriveTypeW` で確認し、
//! 短い名前（8.3 形式）を `GetLongPathNameW` で長い名前に展開する。
//! 公式文書は、`GetLongPathNameW` が、ファイルが存在しない場合などは 0 を返し、
//! 存在するが長いパスが見つからない場合は、入力をそのまま返して成功すると記す（Microsoft Learn）。

use crate::fs_path::{to_extended, wide};
use furler_core::rules::root::{RootProbe, RootStatus};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, GetDriveTypeW, GetFileAttributesW, GetLongPathNameW,
    INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;

/// 長いパスの取得に使う、バッファーの大きさの上限（UTF-16 の符号単位。 Win32 のパスの上限と同じ）。
const LONG_PATH_BUFFER_MAX: u32 = 32_768;

/// Windows の実装。
#[derive(Clone, Copy, Debug, Default)]
pub struct WinRootProbe;

impl RootProbe for WinRootProbe {
    fn probe(&self, canonical: &str) -> RootStatus {
        // ドライブの根（`C:\`）で、ネットワーク ドライブかを調べる。 `canonical` は、`C:\` で始まる正準形である。
        let Some(drive_root) = canonical.get(..3) else {
            return RootStatus::NotFound;
        };
        let drive_root_wide = wide(drive_root);
        // SAFETY: `drive_root_wide` は NUL で終わる UTF-16 の列で、呼び出しの間、有効である。
        if unsafe { GetDriveTypeW(drive_root_wide.as_ptr()) } == DRIVE_REMOTE {
            return RootStatus::Network;
        }

        let extended = wide(&to_extended(canonical));
        // SAFETY: `extended` は NUL で終わる UTF-16 の列で、呼び出しの間、有効である。
        let attrs = unsafe { GetFileAttributesW(extended.as_ptr()) };
        if attrs == INVALID_FILE_ATTRIBUTES {
            // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
            let code = unsafe { GetLastError() };
            return match code {
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => RootStatus::NotFound,
                other => RootStatus::Error(other),
            };
        }
        if attrs & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return RootStatus::NotDirectory;
        }
        // 長い名前の取得に失敗しても、存在は確認済みである。 展開せずに、そのまま使う
        // （親ディレクトリの権限がない場合など。 短い名前で指定された場合の展開だけが行われない）。
        let long_path = long_path_name(&extended).unwrap_or_else(|| canonical.to_string());
        RootStatus::Ok { long_path }
    }
}

/// `GetLongPathNameW` で長い名前を得る。 接頭辞 `\\?\` は除く。 失敗、または UTF-16 として不正なら `None`。
fn long_path_name(extended_wide: &[u16]) -> Option<String> {
    // SAFETY: 入力は NUL で終わる UTF-16 の列。 出力バッファーは NULL、長さ 0 で、必要な長さ（NUL を含む）だけを返させる。
    let needed = unsafe { GetLongPathNameW(extended_wide.as_ptr(), std::ptr::null_mut(), 0) };
    if needed == 0 || needed > LONG_PATH_BUFFER_MAX {
        return None;
    }
    let mut buf = vec![0u16; needed as usize];
    // SAFETY: `buf` は `needed` 個の書き込み可能な領域を持ち、その個数を渡している。
    let written = unsafe { GetLongPathNameW(extended_wide.as_ptr(), buf.as_mut_ptr(), needed) };
    // 成功時の戻り値は、NUL を含まない文字数である。 `needed` 以上は、長さの不足（呼び出しの間に変化した）。
    if written == 0 || written >= needed {
        return None;
    }
    let text = String::from_utf16(buf.get(..written as usize)?).ok()?;
    Some(
        text.strip_prefix(r"\\?\")
            .map_or_else(|| text.clone(), str::to_string),
    )
}
