//! アイコンの画素の取り出しと、事前乗算した画素の描画（`ui/12.5`、`12.6`）。
//!
//! 縮小の計算は、core の `downscale_area` などの純粋な関数が行う。 ここは、GDI の呼び出しだけを持つ。

use crate::sysdll::AlphaBlend;
use furler_core::ui::iconscale::{apply_mask_alpha, mask_transparency, premultiply};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC,
    GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows_sys::Win32::UI::Controls::{HIMAGELIST, ILD_TRANSPARENT, ImageList_GetIcon};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

/// 取り出す画像の一辺の上限（ジャンボの 256 画素）。 これを超える画像は、取り出さない。
const MAX_SOURCE_SIZE: i32 = 256;

fn header(w: i32, h: i32, bit_count: u16) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        // 負の高さは、上から下の行順。
        biHeight: -h,
        biPlanes: 1,
        biBitCount: bit_count,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    }
}

/// 1 bpp の取り出しに使う、色の表（2 色）を持つ `BITMAPINFO`。
#[repr(C)]
struct MonoInfo {
    header: BITMAPINFOHEADER,
    colors: [u32; 2],
}

/// システムのイメージ リストの 1 つの画像を、事前乗算した画素（上から下）で取り出す。 戻り値は (画素, 一辺)。
/// 失敗した場合（アイコンを得られない、単色のアイコン、正方形でない、GDI の失敗）は `None`。
#[must_use]
pub fn image_pixels(himl: HIMAGELIST, index: i32) -> Option<(Vec<u32>, usize)> {
    // SAFETY: `himl` は有効なシステムのイメージ リスト。 返されたアイコンは、取り出しの後に 1 回だけ破棄する。
    let icon = unsafe { ImageList_GetIcon(himl, index, ILD_TRANSPARENT) };
    if icon.is_null() {
        return None;
    }
    let result = icon_pixels(icon);
    // SAFETY: 直前に `ImageList_GetIcon` が返したアイコン。
    unsafe { DestroyIcon(icon) };
    result
}

fn icon_pixels(icon: HICON) -> Option<(Vec<u32>, usize)> {
    // SAFETY: すべて 0 の `ICONINFO` は有効な値。 成功時の 2 つのビットマップは、この関数の終わりで 1 回だけ破棄する。
    let mut ii: ICONINFO = unsafe { std::mem::zeroed() };
    // SAFETY: `icon` は有効なアイコン。 出力先は書き込み可能。
    if unsafe { GetIconInfo(icon, &raw mut ii) } == 0 {
        return None;
    }
    let result = if ii.hbmColor.is_null() {
        None
    } else {
        color_pixels(ii.hbmColor, ii.hbmMask)
    };
    // SAFETY: `GetIconInfo` が作ったビットマップ（null は無視される）。
    unsafe {
        DeleteObject(ii.hbmColor as HGDIOBJ);
        DeleteObject(ii.hbmMask as HGDIOBJ);
    }
    result
}

fn color_pixels(color: HBITMAP, mask: HBITMAP) -> Option<(Vec<u32>, usize)> {
    // SAFETY: すべて 0 の `BITMAP` は有効な値。
    let mut bm: BITMAP = unsafe { std::mem::zeroed() };
    // SAFETY: `color` は有効なビットマップ。 出力先の大きさを渡している。
    let got = unsafe {
        GetObjectW(
            color as HGDIOBJ,
            std::mem::size_of::<BITMAP>() as i32,
            (&raw mut bm).cast(),
        )
    };
    let size = bm.bmWidth;
    if got == 0 || size <= 0 || size != bm.bmHeight || size > MAX_SOURCE_SIZE {
        return None;
    }
    let side = size as usize;
    let mut px = vec![0u32; side * side];
    let mut info = BITMAPINFO {
        bmiHeader: header(size, size, 32),
        bmiColors: [windows_sys::Win32::Graphics::Gdi::RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };
    // SAFETY: 画面の DC は、この関数の終わりで 1 回だけ解放する。
    let screen = unsafe { GetDC(std::ptr::null_mut()) };
    if screen.is_null() {
        return None;
    }
    // SAFETY: `px` は 32 bpp で `size` 行分の大きさ。 `info` は、呼び出しの間、有効。
    let ok = unsafe {
        GetDIBits(
            screen,
            color,
            0,
            size as u32,
            px.as_mut_ptr().cast(),
            &raw mut info,
            DIB_RGB_COLORS,
        )
    } != 0;
    // アルファがすべて 0 のアイコンは、マスク（1 が透明）から不透明度を作る。
    if ok && px.iter().all(|p| p >> 24 == 0) && !mask.is_null() {
        let stride = side.div_ceil(32) * 4;
        let mut bits = vec![0u8; stride * side];
        let mut mono = MonoInfo {
            header: header(size, size, 1),
            colors: [0; 2],
        };
        // SAFETY: `bits` は 1 bpp（行は 4 バイト境界）で `size` 行分の大きさ。 `mono` は 2 色の表を持つ。
        let mask_ok = unsafe {
            GetDIBits(
                screen,
                mask,
                0,
                size as u32,
                bits.as_mut_ptr().cast(),
                (&raw mut mono).cast(),
                DIB_RGB_COLORS,
            )
        } != 0;
        if mask_ok {
            apply_mask_alpha(&mut px, &mask_transparency(&bits, side, side));
        }
    }
    // SAFETY: 上で得た画面の DC。
    unsafe { ReleaseDC(std::ptr::null_mut(), screen) };
    ok.then(|| (px.into_iter().map(premultiply).collect(), side))
}

/// 作業用の DIB セクション（32 bpp、上から下）を選択したメモリ DC。 描く大きさごとに 1 つを使い回す。
#[derive(Debug)]
pub struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    size: i32,
}

impl Canvas {
    /// `size` 画素の正方形の作業用の画像を作る。 失敗した場合は `None`。
    #[must_use]
    pub fn new(size: i32) -> Option<Self> {
        if size <= 0 || size > MAX_SOURCE_SIZE {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: header(size, size, 32),
            bmiColors: [windows_sys::Win32::Graphics::Gdi::RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: メモリ DC と DIB セクションは、失敗時はここで、成功時は破棄で、1 回だけ解放する。
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let bmp = CreateDIBSection(
                dc,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits.is_null() {
                DeleteObject(bmp as HGDIOBJ);
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp as HGDIOBJ);
            Some(Self {
                dc,
                bmp,
                old,
                bits: bits.cast(),
                size,
            })
        }
    }

    /// 一辺の画素数。
    #[must_use]
    pub fn size(&self) -> i32 {
        self.size
    }

    /// 事前乗算した画素（`size` × `size`）を写し、`hdc` の (`x`, `y`) に `AlphaBlend` で描く。 画素の数が合わなければ描かない。
    pub fn blend(&mut self, hdc: HDC, x: i32, y: i32, px: &[u32]) {
        let n = (self.size * self.size) as usize;
        if px.len() != n {
            return;
        }
        let bf = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: `bits` は、`size` × `size` 画素の DIB セクションの先頭（`new` で確かめた）。 GDI の書き込みを
        // `GdiFlush` で終えてから写す。 `hdc` は描画中の DC。
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, n).copy_from_slice(px);
            AlphaBlend(
                hdc, x, y, self.size, self.size, self.dc, 0, 0, self.size, self.size, bf,
            );
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: `new` で作った DC とビットマップ。 解放は 1 回だけ。
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp as HGDIOBJ);
            DeleteDC(self.dc);
        }
    }
}
