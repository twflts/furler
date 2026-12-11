//! KnownDLLs でない OS の DLL を、System32 から実行時に読み込んで呼ぶ（`nfr/1.7`）。
//!
//! `dwmapi.dll`、`msimg32.dll`、`uxtheme.dll` を静的インポートにすると、`main` の前に解決され、
//! 実行ファイルのフォルダーに置かれた同名の DLL が読み込まれる（2026-12-08 の実機の確認）。
//! このため、`LoadLibraryExW` に `LOAD_LIBRARY_SEARCH_SYSTEM32` を指定して読み込み、`GetProcAddress` で呼ぶ。
//! 読み込みか関数の取得に失敗した場合は、失敗を表す戻り値を返す（呼び出し側は、失敗として扱う）。
//! 読み込んだ DLL は、プロセスの終了まで解放しない。
//!
//! 引数と戻り値の型は、`windows-sys` の宣言に合わせる。

#![allow(non_snake_case)] // Win32 の関数名と同じ名前にする

use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{BLENDFUNCTION, DRAW_TEXT_FORMAT, HDC, RGBQUAD};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::UI::Controls::{BP_BUFFERFORMAT, BP_PAINTPARAMS, DTTOPTS, HTHEME, MARGINS};
use windows_sys::core::{BOOL, HRESULT, PCWSTR};

/// System32 の DLL の関数の番地。 取得できなければ 0。 `name` は、NUL で終わる ASCII。
fn resolve(dll: &str, name: &str) -> usize {
    let wide: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: 文字列は NUL で終わり、呼び出しの間、生きている。 探索先は System32 だけ。
    unsafe {
        let module = LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return 0;
        }
        GetProcAddress(module, name.as_ptr()).map_or(0, |f| f as usize)
    }
}

/// 関数を 1 つ定義する。 番地は、最初の呼び出しで取得して保持する。
macro_rules! system32_fn {
    ($dll:literal, $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty, $failed:expr $(,)?) => {
        /// # Safety
        ///
        /// 同じ名前の Win32 の関数と同じ条件で呼ぶ。
        #[allow(clippy::too_many_arguments)] // 引数の数は、Win32 の関数の定義による
        pub unsafe fn $name($($arg: $ty),*) -> $ret {
            static ADDRESS: OnceLock<usize> = OnceLock::new();
            let address = *ADDRESS.get_or_init(|| resolve($dll, concat!(stringify!($name), "\0")));
            if address == 0 {
                return $failed;
            }
            // SAFETY: 番地は、System32 の DLL から取得した、同じ名前の関数。 型は、`windows-sys` の宣言と同じ。
            unsafe {
                let function: unsafe extern "system" fn($($ty),*) -> $ret =
                    std::mem::transmute::<usize, unsafe extern "system" fn($($ty),*) -> $ret>(address);
                function($($arg),*)
            }
        }
    };
}

system32_fn!(
    "dwmapi.dll",
    DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const MARGINS) -> HRESULT,
    E_FAIL
);
system32_fn!(
    "dwmapi.dll",
    DwmSetWindowAttribute(
        hwnd: HWND,
        attribute: u32,
        value: *const core::ffi::c_void,
        size: u32,
    ) -> HRESULT,
    E_FAIL
);
system32_fn!(
    "msimg32.dll",
    AlphaBlend(
        dest: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        blend: BLENDFUNCTION,
    ) -> BOOL,
    0
);
system32_fn!(
    "uxtheme.dll",
    BeginBufferedPaint(
        target: HDC,
        rect: *const RECT,
        format: BP_BUFFERFORMAT,
        params: *const BP_PAINTPARAMS,
        dc: *mut HDC,
    ) -> isize,
    0
);
system32_fn!("uxtheme.dll", BufferedPaintInit() -> HRESULT, E_FAIL);
system32_fn!(
    "uxtheme.dll",
    BufferedPaintSetAlpha(buffer: isize, rect: *const RECT, alpha: u8) -> HRESULT,
    E_FAIL
);
system32_fn!("uxtheme.dll", BufferedPaintUnInit() -> HRESULT, E_FAIL);
system32_fn!(
    "uxtheme.dll",
    CloseThemeData(theme: HTHEME) -> HRESULT,
    E_FAIL
);
system32_fn!(
    "uxtheme.dll",
    DrawThemeTextEx(
        theme: HTHEME,
        dc: HDC,
        part: i32,
        state: i32,
        text: PCWSTR,
        length: i32,
        flags: DRAW_TEXT_FORMAT,
        rect: *mut RECT,
        options: *const DTTOPTS,
    ) -> HRESULT,
    E_FAIL
);
system32_fn!(
    "uxtheme.dll",
    EndBufferedPaint(buffer: isize, update: BOOL) -> HRESULT,
    E_FAIL
);
system32_fn!(
    "uxtheme.dll",
    GetBufferedPaintBits(buffer: isize, bits: *mut *mut RGBQUAD, row: *mut i32) -> HRESULT,
    E_FAIL
);
system32_fn!(
    "uxtheme.dll",
    GetThemeColor(theme: HTHEME, part: i32, state: i32, property: i32, color: *mut u32) -> HRESULT,
    E_FAIL
);
system32_fn!(
    "uxtheme.dll",
    OpenThemeData(hwnd: HWND, classes: PCWSTR) -> HTHEME,
    0
);
