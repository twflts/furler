//! poc-footprint: 最小の Win32 ウィンドウ。大きさ、メモリ、起動時間の測定（PoC-10）。

use crate::win::{from_wide, log, log_init, now_ms, opt, results_dir, wide};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{FILETIME, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{EnumProcessModules, GetModuleBaseNameW};
use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessHandleCount, GetProcessTimes,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SECONDS: AtomicU32 = AtomicU32::new(3);

fn filetime_to_u64(ft: &FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

/// プロセスの開始から現在までの時間（ミリ秒）。
fn since_process_start_ms() -> f64 {
    // SAFETY: 構造体へ書き込ませるだけ。
    unsafe {
        let (mut created, mut exit, mut kernel, mut user): (
            FILETIME,
            FILETIME,
            FILETIME,
            FILETIME,
        ) = std::mem::zeroed();
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        );
        let mut now: FILETIME = std::mem::zeroed();
        GetSystemTimeAsFileTime(&mut now);
        (filetime_to_u64(&now).saturating_sub(filetime_to_u64(&created))) as f64 / 10_000.0
    }
}

/// 依存の機能を実際に呼び、リンクされるようにする。
fn exercise_features() -> String {
    let mut out = String::new();
    #[cfg(feature = "with-regex")]
    {
        let re = regex_lite::Regex::new(r"(?i)re.*port$").expect("正規表現");
        out.push_str(&format!("regex-lite: {}\n", re.is_match("Report")));
    }
    #[cfg(feature = "with-memchr")]
    {
        out.push_str(&format!(
            "memchr: {:?}\n",
            memchr::memmem::find(b"hello world", b"wor")
        ));
    }
    #[cfg(feature = "with-ruzstd")]
    {
        let c = ruzstd::encoding::compress_to_vec(
            &b"aaaaaaaaaaaaaaaaaaaaaaaa"[..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        out.push_str(&format!("ruzstd: {} バイト\n", c.len()));
    }
    #[cfg(feature = "with-toml")]
    {
        let t: toml::Table = toml::from_str("a = 1\n[b]\nc = \"x\"\n").expect("TOML");
        out.push_str(&format!("toml: {} キー\n", t.len()));
    }
    out
}

fn modules() -> Vec<String> {
    // SAFETY: バッファの長さを渡している。
    unsafe {
        let process = GetCurrentProcess();
        let mut handles = vec![std::ptr::null_mut(); 512];
        let mut needed = 0u32;
        if EnumProcessModules(
            process,
            handles.as_mut_ptr(),
            (handles.len() * std::mem::size_of::<*mut core::ffi::c_void>()) as u32,
            &mut needed,
        ) == 0
        {
            return vec!["（取得できない）".into()];
        }
        let count = needed as usize / std::mem::size_of::<*mut core::ffi::c_void>();
        handles[..count.min(512)]
            .iter()
            .map(|&h| {
                let mut buf = [0u16; 260];
                GetModuleBaseNameW(process, h, buf.as_mut_ptr(), 260);
                from_wide(&buf)
            })
            .collect()
    }
}

fn write_report() {
    let usage = poc_core::mem::usage();
    let mut handles = 0u32;
    // SAFETY: 取得のみ。
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut handles) };
    let exe = std::env::current_exe().unwrap_or_default();
    let size = std::fs::metadata(&exe).map(|m| m.len()).unwrap_or(0);
    let features: Vec<&str> = [
        cfg!(feature = "with-regex").then_some("with-regex"),
        cfg!(feature = "with-memchr").then_some("with-memchr"),
        cfg!(feature = "with-ruzstd").then_some("with-ruzstd"),
        cfg!(feature = "with-toml").then_some("with-toml"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let text = format!(
        "# PoC-10 フットプリント\n\n- 実行ファイル: {} ({} バイト)\n- 機能: {:?}\n- 起動からウィンドウ表示まで: {:.1} ms\n- プライベート使用量: {} バイト、常駐の最大: {} バイト\n- ハンドル数: {handles}\n- 読み込まれた DLL: {}\n- 昇格: {}\n{}",
        exe.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size,
        features,
        FIRST_SHOWN_MS.load(Ordering::Relaxed) as f64 / 10.0,
        usage.current,
        usage.peak,
        modules().join(", "),
        crate::win::is_elevated(),
        exercise_features(),
    );
    let name = exe
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "poc-footprint".into());
    let _ = std::fs::write(results_dir().join(format!("poc10_{name}.md")), &text);
    log(&text.replace('\n', " / "));
}

static FIRST_SHOWN_MS: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            write_report();
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn main_entry() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log_init("poc10");
    SECONDS.store(
        opt(&args, "seconds")
            .and_then(|v| v.parse().ok())
            .unwrap_or(3),
        Ordering::Relaxed,
    );
    let _ = now_ms();
    // SAFETY: Win32 のウィンドウの作成とメッセージ ループ。文字列は呼び出しの間、生きている。
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class = wide("PocFootprint");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let title = wide("PoC footprint");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100,
            100,
            480,
            160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        ShowWindow(hwnd, SW_SHOW);
        FIRST_SHOWN_MS.store((since_process_start_ms() * 10.0) as u32, Ordering::Relaxed);
        SetTimer(hwnd, 1, SECONDS.load(Ordering::Relaxed) * 1000, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    0
}
