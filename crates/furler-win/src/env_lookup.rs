//! 環境変数の取得（Unicode。 `nfr/5.8`）。

use crate::fs_path::wide;
use furler_core::common::text::name_from_utf16;
use windows_sys::Win32::System::Environment::GetEnvironmentVariableW;

/// 環境変数の値の長さの上限（UTF-16 の符号単位）。
const VALUE_MAX_UNITS: usize = 32_767;

/// 環境変数の値を返す。 未定義と空の値は、`None`（パスに使う用途で、空の値は未定義と同じ扱いにする）。
#[must_use]
pub fn get_env(name: &str) -> Option<String> {
    let name_w = wide(name);
    let mut buf: Vec<u16> = vec![0; 512];
    for _ in 0..3 {
        // SAFETY: `name_w` は NUL で終わる。 `buf` は、渡した長さ（要素数）の書き込み先である。
        let n =
            unsafe { GetEnvironmentVariableW(name_w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
                as usize;
        if n == 0 {
            return None;
        }
        if n < buf.len() {
            return Some(name_from_utf16(buf.get(..n)?).text);
        }
        if n > VALUE_MAX_UNITS + 1 {
            return None;
        }
        buf.resize(n, 0);
    }
    None
}
