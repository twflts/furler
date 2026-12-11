//! PoC-13: アイコンの縮小の方式の比較（画質と処理時間）。 計画は docs/poc/poc13_icon_scale.md。
//!
//! 方式:
//! - `drawiconex`: 現在の製品。 大きいリストから `ImageList_GetIcon` で取り出し、`DrawIconEx` で縮小する
//! - `ild_scale`: 案 C。 `ImageList_DrawIndirect` に `ILD_SCALE`（プロセスの comctl32 を使う。 製品と同じく v6 のマニフェストなし）
//! - `iimagelist`: 案 C の変形。 イメージ リスト自身の `IImageList::Draw` に `ILD_SCALE`（リストを作った comctl32 の実装）
//! - `area`: 案 A。 画素を取り出し、面積平均（`poc_core::iconscale`）で縮小して、`AlphaBlend` で描く（描くたびに縮小）
//! - `area_cached`: 案 A で、縮小した画像を保持し、`AlphaBlend` だけを行う（時間の比較用）
//! - `wic_fant`、`wic_hqcubic`: 一般的な方法（WIC の `IWICBitmapScaler`）。 Fant と HighQualityCubic
//!
//! 出力（`--out` の下）: `size_<N>.bmp`（等倍）、`size_<N>_x4.bmp` か `_x3.bmp`（拡大）、`timing.csv`、`summary.txt`。

use crate::win::{now_ms, wide};
use poc_core::iconscale::{downscale_area, premultiply};
use std::ffi::c_void;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::COLORREF;
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, AlphaBlend, BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GdiFlush, GetDC, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ, ReleaseDC, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows_sys::Win32::UI::Controls::{
    HIMAGELIST, ILD_SCALE, ILD_TRANSPARENT, IMAGELISTDRAWPARAMS, ImageList_DrawIndirect,
    ImageList_GetIcon, ImageList_GetIconSize,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_SYSICONINDEX, SHGetFileInfoW, SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO,
    SHIL_LARGE, SHIL_SMALL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, GetIconInfo, HICON, ICONINFO,
};
use windows_sys::core::GUID;

// windows-sys は COM のインタフェースを定義しないため、値を書く（Microsoft の windows-rs で確認した値）。
const IID_IIMAGELIST: GUID = GUID::from_u128(0x46eb_5926_582e_4017_9fdf_e899_8daa_0950);
const CLSID_WIC_FACTORY: GUID = GUID::from_u128(0xcaca_f262_9370_4615_a13b_9f55_39da_4c0a);
const IID_WIC_FACTORY: GUID = GUID::from_u128(0xec5e_c8a9_c395_4314_9c77_54d7_a935_ff70);
const WIC_PBGRA: GUID = GUID::from_u128(0x6fdd_c324_4e03_4bfe_b185_3d77_768d_c910);
const WIC_FANT: u32 = 3;
const WIC_HQ_CUBIC: u32 = 4;
// 仮想関数表の位置（IUnknown の 3 つを含めて 0 から数える）。
const SLOT_RELEASE: usize = 2;
const SLOT_IIMAGELIST_DRAW: usize = 8;
const SLOT_FACTORY_CONVERTER: usize = 10;
const SLOT_FACTORY_SCALER: usize = 11;
const SLOT_FACTORY_FROM_HICON: usize = 22;
const SLOT_SOURCE_COPY_PIXELS: usize = 7;
const SLOT_INITIALIZE: usize = 8;

const METHODS: [&str; 7] = [
    "drawiconex",
    "ild_scale",
    "iimagelist",
    "area",
    "area_cached",
    "wic_fant",
    "wic_hqcubic",
];
const PAD: i32 = 6;
const LABEL_W: i32 = 120;
const BACKGROUNDS: [(u32, u32, &str); 2] = [
    (0xFFFF_FFFF, 0x0000_0000, "white"),
    (0xFF20_2020, 0x00E0_E0E0, "dark"),
];

/// COM の仮想関数表の `i` 番目の関数を取り出す。
///
/// # Safety
/// `obj` は有効な COM のインタフェースで、`T` は、その位置の関数の型と一致すること。
unsafe fn slot<T: Copy>(obj: *mut c_void, i: usize) -> T {
    let vtbl = *(obj as *const *const usize);
    std::mem::transmute_copy(&*vtbl.add(i))
}

/// # Safety
/// `obj` は有効な COM のインタフェース（null なら何もしない）。
unsafe fn release(obj: *mut c_void) {
    if !obj.is_null() {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 = slot(obj, SLOT_RELEASE);
        f(obj);
    }
}

/// システムのイメージ リスト 1 つ。
struct List {
    name: &'static str,
    himl: HIMAGELIST,
    size: i32,
}

/// 32 bpp の DIB セクションを選択したメモリ DC（上から下の行順）。
struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Canvas {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(std::ptr::null_mut(), screen);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dc.is_null() || bmp.is_null() || bits.is_null() {
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp as HGDIOBJ);
        Some(Self {
            dc,
            bmp,
            old,
            bits: bits as *mut u32,
            w,
            h,
        })
    }

    unsafe fn pixels(&mut self) -> &mut [u32] {
        GdiFlush();
        std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
    }

    unsafe fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let cw = self.w;
        let px = self.pixels();
        for yy in y..(y + h) {
            for xx in x..(x + w) {
                px[(yy * cw + xx) as usize] = color;
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: new で作った DC とビットマップ。 解放は 1 回だけ。
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp as HGDIOBJ);
            DeleteDC(self.dc);
        }
    }
}

/// アイコンの画素（事前乗算済み、上から下の行順）と大きさ。 単色のアイコンは `None`。
unsafe fn icon_pixels(icon: HICON) -> Option<(Vec<u32>, usize, usize)> {
    let mut ii: ICONINFO = std::mem::zeroed();
    if GetIconInfo(icon, &mut ii) == 0 {
        return None;
    }
    let result = (|| {
        if ii.hbmColor.is_null() {
            return None;
        }
        let mut bm: BITMAP = std::mem::zeroed();
        if GetObjectW(
            ii.hbmColor as HGDIOBJ,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut c_void,
        ) == 0
        {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let screen = GetDC(std::ptr::null_mut());
        let mut color = vec![0u32; (w * h) as usize];
        let ok = GetDIBits(
            screen,
            ii.hbmColor,
            0,
            h as u32,
            color.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        ) != 0;
        // アルファがすべて 0 のアイコンは、マスク（0 が不透明）から、アルファを作る。
        if ok && color.iter().all(|p| p >> 24 == 0) {
            let mut mask = vec![0u32; (w * h) as usize];
            if GetDIBits(
                screen,
                ii.hbmMask,
                0,
                h as u32,
                mask.as_mut_ptr() as *mut c_void,
                &mut bmi,
                DIB_RGB_COLORS,
            ) != 0
            {
                for (c, m) in color.iter_mut().zip(&mask) {
                    let a = if m & 0x00FF_FFFF == 0 { 0xFF00_0000 } else { 0 };
                    *c = (*c & 0x00FF_FFFF) | a;
                }
            }
        }
        ReleaseDC(std::ptr::null_mut(), screen);
        ok.then(|| {
            (
                color.into_iter().map(premultiply).collect(),
                w as usize,
                h as usize,
            )
        })
    })();
    DeleteObject(ii.hbmColor as HGDIOBJ);
    DeleteObject(ii.hbmMask as HGDIOBJ);
    result
}

/// 事前乗算した画素を、`AlphaBlend` で等倍に描く。
unsafe fn blend_pixels(dst: HDC, x: i32, y: i32, px: &[u32], w: i32, h: i32) {
    let Some(mut src) = Canvas::new(w, h) else {
        return;
    };
    src.pixels().copy_from_slice(px);
    blend_canvas(dst, x, y, &src);
}

unsafe fn blend_canvas(dst: HDC, x: i32, y: i32, src: &Canvas) {
    let bf = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    AlphaBlend(dst, x, y, src.w, src.h, src.dc, 0, 0, src.w, src.h, bf);
}

/// WIC で縮小した、事前乗算の画素。
unsafe fn wic_scaled(factory: *mut c_void, icon: HICON, size: i32, mode: u32) -> Option<Vec<u32>> {
    let from_hicon: unsafe extern "system" fn(*mut c_void, HICON, *mut *mut c_void) -> i32 =
        slot(factory, SLOT_FACTORY_FROM_HICON);
    let new_converter: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        slot(factory, SLOT_FACTORY_CONVERTER);
    let new_scaler: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        slot(factory, SLOT_FACTORY_SCALER);
    let (mut bitmap, mut conv, mut scaler) = (
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    let mut out = None;
    if from_hicon(factory, icon, &mut bitmap) >= 0
        && new_converter(factory, &mut conv) >= 0
        && new_scaler(factory, &mut scaler) >= 0
    {
        let conv_init: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const GUID,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> i32 = slot(conv, SLOT_INITIALIZE);
        let scaler_init: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32) -> i32 =
            slot(scaler, SLOT_INITIALIZE);
        let copy: unsafe extern "system" fn(*mut c_void, *const c_void, u32, u32, *mut u8) -> i32 =
            slot(scaler, SLOT_SOURCE_COPY_PIXELS);
        // 事前乗算の形にそろえてから縮小する（透明な画素の色が、縁ににじまない）。
        if conv_init(conv, bitmap, &WIC_PBGRA, 0, std::ptr::null_mut(), 0.0, 0) >= 0
            && scaler_init(scaler, conv, size as u32, size as u32, mode) >= 0
        {
            let mut px = vec![0u32; (size * size) as usize];
            let stride = (size * 4) as u32;
            if copy(
                scaler,
                std::ptr::null(),
                stride,
                stride * size as u32,
                px.as_mut_ptr() as *mut u8,
            ) >= 0
            {
                out = Some(px);
            }
        }
    }
    release(scaler);
    release(conv);
    release(bitmap);
    out
}

/// 1 つの方式で、1 つのアイコンを、`size` の正方形に描く。
struct Drawer {
    factory: *mut c_void,
}

impl Drawer {
    unsafe fn draw(
        &self,
        method: &str,
        dc: HDC,
        list: &List,
        index: i32,
        x: i32,
        y: i32,
        size: i32,
        cached: Option<&Canvas>,
    ) {
        match method {
            "drawiconex" => {
                let icon = ImageList_GetIcon(list.himl, index, ILD_TRANSPARENT);
                if !icon.is_null() {
                    DrawIconEx(
                        dc,
                        x,
                        y,
                        icon,
                        size,
                        size,
                        0,
                        std::ptr::null_mut(),
                        DI_NORMAL,
                    );
                    DestroyIcon(icon);
                }
            }
            "ild_scale" | "iimagelist" => {
                let mut p: IMAGELISTDRAWPARAMS = std::mem::zeroed();
                p.cbSize = std::mem::size_of::<IMAGELISTDRAWPARAMS>() as u32;
                p.himl = list.himl;
                p.i = index;
                p.hdcDst = dc;
                p.x = x;
                p.y = y;
                p.cx = size;
                p.cy = size;
                p.rgbBk = 0xFFFF_FFFF as COLORREF; // CLR_NONE
                p.rgbFg = 0xFF00_0000 as COLORREF; // CLR_DEFAULT
                p.fStyle = ILD_TRANSPARENT | ILD_SCALE;
                if method == "ild_scale" {
                    ImageList_DrawIndirect(&p);
                } else {
                    let f: unsafe extern "system" fn(
                        *mut c_void,
                        *const IMAGELISTDRAWPARAMS,
                    ) -> i32 = slot(list.himl as *mut c_void, SLOT_IIMAGELIST_DRAW);
                    f(list.himl as *mut c_void, &p);
                }
            }
            "area" => {
                let icon = ImageList_GetIcon(list.himl, index, ILD_TRANSPARENT);
                if icon.is_null() {
                    return;
                }
                if let Some((px, w, h)) = icon_pixels(icon) {
                    let small = downscale_area(&px, w, h, size as usize, size as usize);
                    blend_pixels(dc, x, y, &small, size, size);
                }
                DestroyIcon(icon);
            }
            "area_cached" => {
                if let Some(c) = cached {
                    blend_canvas(dc, x, y, c);
                }
            }
            "wic_fant" | "wic_hqcubic" => {
                let icon = ImageList_GetIcon(list.himl, index, ILD_TRANSPARENT);
                if icon.is_null() {
                    return;
                }
                let mode = if method == "wic_fant" {
                    WIC_FANT
                } else {
                    WIC_HQ_CUBIC
                };
                if let Some(px) = wic_scaled(self.factory, icon, size, mode) {
                    blend_pixels(dc, x, y, &px, size, size);
                }
                DestroyIcon(icon);
            }
            _ => {}
        }
    }
}

/// 案 A の縮小済みの画像（`area_cached` 用）を作る。
unsafe fn build_cached(list: &List, index: i32, size: i32) -> Option<Canvas> {
    let icon = ImageList_GetIcon(list.himl, index, ILD_TRANSPARENT);
    if icon.is_null() {
        return None;
    }
    let px = icon_pixels(icon);
    DestroyIcon(icon);
    let (px, w, h) = px?;
    let small = downscale_area(&px, w, h, size as usize, size as usize);
    let mut c = Canvas::new(size, size)?;
    c.pixels().copy_from_slice(&small);
    Some(c)
}

/// 32 bpp の BMP（上から下）を書く。 `scale` 倍に、最近傍で拡大する。
fn write_bmp(path: &Path, px: &[u32], w: i32, h: i32, scale: i32) -> std::io::Result<()> {
    let (ow, oh) = (w * scale, h * scale);
    let data_len = (ow * oh * 4) as u32;
    let mut buf = Vec::with_capacity(54 + data_len as usize);
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&(54 + data_len).to_le_bytes());
    buf.extend_from_slice(&[0; 4]);
    buf.extend_from_slice(&54u32.to_le_bytes());
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&ow.to_le_bytes());
    buf.extend_from_slice(&(-oh).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&[0; 24]);
    for y in 0..oh {
        for x in 0..ow {
            let p = px[((y / scale) * w + x / scale) as usize] | 0xFF00_0000;
            buf.extend_from_slice(&p.to_le_bytes());
        }
    }
    std::fs::write(path, buf)
}

fn default_files() -> Vec<String> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    vec![
        format!(r"{root}\explorer.exe"),
        format!(r"{root}\regedit.exe"),
        format!(r"{root}\System32\notepad.exe"),
        format!(r"{root}\System32\cmd.exe"),
        format!(r"{root}\System32\Taskmgr.exe"),
        format!(r"{root}\System32\mmc.exe"),
        format!(r"{root}\win.ini"),
        root,
    ]
}

/// 引数: `--out DIR`、`--sizes 20,24,30,36,40,56`、`--iters N`、残りはアイコンを取るファイルのパス。
pub fn main_entry() -> i32 {
    let mut out = PathBuf::from(r"dist\verify\poc\poc13");
    let mut sizes = vec![20, 24, 30, 36, 40, 56];
    let mut iters = 200usize;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = PathBuf::from(args.next().unwrap_or_default()),
            "--sizes" => {
                sizes = args
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .collect()
            }
            "--iters" => iters = args.next().and_then(|s| s.parse().ok()).unwrap_or(iters),
            _ => files.push(a),
        }
    }
    if files.is_empty() {
        files = default_files();
    }
    // SAFETY: PoC。 各呼び出しの前提は、関数ごとのコメントのとおり。
    match unsafe { run(&out, &sizes, iters, &files) } {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("poc-iconscale: {e}");
            1
        }
    }
}

unsafe fn run(out: &Path, sizes: &[i32], iters: usize, files: &[String]) -> Result<(), String> {
    // 製品と同じく Per-Monitor v2 にする（システムのイメージ リストの大きさが、DPI に合う）。
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    std::fs::create_dir_all(out).map_err(|e| format!("出力先を作れない: {e}"))?;
    let mut summary = String::new();
    let _ = writeln!(summary, "system dpi: {}", GetDpiForSystem());

    let mut lists = Vec::new();
    for (kind, name) in [
        (SHIL_SMALL, "small"),
        (SHIL_LARGE, "large"),
        (SHIL_EXTRALARGE, "extralarge"),
        (SHIL_JUMBO, "jumbo"),
    ] {
        let mut ppv: *mut c_void = std::ptr::null_mut();
        if SHGetImageList(kind as i32, &IID_IIMAGELIST, &mut ppv) >= 0 && !ppv.is_null() {
            let (mut cx, mut cy) = (0, 0);
            ImageList_GetIconSize(ppv as HIMAGELIST, &mut cx, &mut cy);
            let _ = writeln!(summary, "list {name}: {cx}x{cy}");
            lists.push(List {
                name,
                himl: ppv as HIMAGELIST,
                size: cx,
            });
        }
    }
    if lists.is_empty() {
        return Err("SHGetImageList に失敗した".into());
    }
    let mut factory: *mut c_void = std::ptr::null_mut();
    let hr = CoCreateInstance(
        &CLSID_WIC_FACTORY,
        std::ptr::null_mut(),
        CLSCTX_INPROC_SERVER,
        &IID_WIC_FACTORY,
        &mut factory,
    );
    let _ = writeln!(summary, "wic factory: hr=0x{:08x}", hr as u32);
    let drawer = Drawer { factory };
    let methods: Vec<&str> = METHODS
        .iter()
        .copied()
        .filter(|m| !m.starts_with("wic") || !factory.is_null())
        .collect();

    let mut icons = Vec::new();
    for f in files {
        let w = wide(f);
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let r = SHGetFileInfoW(
            w.as_ptr(),
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if r == 0 {
            let _ = writeln!(summary, "skip (no icon): {f}");
            continue;
        }
        let _ = writeln!(summary, "icon {}: index {} {f}", icons.len(), info.iIcon);
        icons.push(info.iIcon);
    }
    if icons.is_empty() {
        return Err("アイコンを 1 つも取れない".into());
    }

    let mut csv = String::from("size,method,source,source_size,icons,iterations,us_per_draw\n");
    for &size in sizes {
        // 描く大きさ以上で最も小さいリスト（なければ最も大きいリスト）。
        let src = lists
            .iter()
            .filter(|l| l.size >= size)
            .min_by_key(|l| l.size)
            .or_else(|| lists.iter().max_by_key(|l| l.size))
            .expect("lists is not empty");
        let cached: Vec<Option<Canvas>> =
            icons.iter().map(|&i| build_cached(src, i, size)).collect();
        let cell = size + PAD;
        let rows = (methods.len() * BACKGROUNDS.len()) as i32;
        let (cw, ch) = (LABEL_W + cell * icons.len() as i32 + PAD, cell * rows + PAD);
        let mut canvas = Canvas::new(cw, ch).ok_or("描画先を作れない")?;
        SetBkMode(canvas.dc, TRANSPARENT as i32);
        let mut row = 0;
        for (bg, fg, bg_name) in BACKGROUNDS {
            for m in &methods {
                let y = PAD + row * cell;
                canvas.fill(0, y - PAD / 2, cw, cell, bg);
                SetTextColor(canvas.dc, fg);
                let label = wide(&format!("{m} ({bg_name})"));
                TextOutW(
                    canvas.dc,
                    4,
                    y + size / 2 - 8,
                    label.as_ptr(),
                    (label.len() - 1) as i32,
                );
                for (k, &index) in icons.iter().enumerate() {
                    let x = LABEL_W + k as i32 * cell;
                    drawer.draw(m, canvas.dc, src, index, x, y, size, cached[k].as_ref());
                }
                row += 1;
            }
        }
        let px = canvas.pixels().to_vec();
        write_bmp(&out.join(format!("size_{size}.bmp")), &px, cw, ch, 1)
            .map_err(|e| e.to_string())?;
        // 拡大の倍率は、画像が大きくなりすぎないよう、大きいアイコンでは 3 倍にする。
        let zoom = if size <= 30 { 4 } else { 3 };
        write_bmp(
            &out.join(format!("size_{size}_x{zoom}.bmp")),
            &px,
            cw,
            ch,
            zoom,
        )
        .map_err(|e| e.to_string())?;

        // 時間: 同じ位置へ、すべてのアイコンを iters 回描く。 最初の 1 周は計らない（読み込みと初期化を除く）。
        let mut scratch = Canvas::new(size, size).ok_or("描画先を作れない")?;
        for m in &methods {
            for pass in 0..2 {
                let n = if pass == 0 { 1 } else { iters };
                let t0 = now_ms();
                for _ in 0..n {
                    for (k, &index) in icons.iter().enumerate() {
                        drawer.draw(m, scratch.dc, src, index, 0, 0, size, cached[k].as_ref());
                    }
                }
                GdiFlush();
                let elapsed = now_ms() - t0;
                if pass == 1 {
                    let us = elapsed * 1000.0 / (n * icons.len()) as f64;
                    let _ = writeln!(
                        csv,
                        "{size},{m},{},{},{},{n},{us:.2}",
                        src.name,
                        src.size,
                        icons.len()
                    );
                    println!(
                        "size {size:>3} {m:<12} from {:<10} {us:>9.2} us/draw",
                        src.name
                    );
                }
            }
        }
        let _ = scratch.pixels();
    }
    std::fs::write(out.join("timing.csv"), csv).map_err(|e| e.to_string())?;
    std::fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    println!("output: {}", out.display());
    release(factory);
    Ok(())
}
