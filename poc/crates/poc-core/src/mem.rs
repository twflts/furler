//! 自プロセスのメモリ使用量の取得。

/// メモリ使用量（バイト）。取得できない値は 0。
#[derive(Debug, Clone, Copy, Default)]
pub struct MemUsage {
    /// 現在の常駐量。Windows ではプライベート使用量。
    pub current: u64,
    /// 常駐量の最大値。
    pub peak: u64,
}

/// 自プロセスのメモリ使用量を取得する。
#[cfg(target_os = "linux")]
pub fn usage() -> MemUsage {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| -> u64 {
        status
            .lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
            .map_or(0, |kib| kib * 1024)
    };
    MemUsage { current: field("VmRSS:"), peak: field("VmHWM:") }
}

/// 自プロセスのメモリ使用量を取得する。
#[cfg(windows)]
pub fn usage() -> MemUsage {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: 構造体は 0 で初期化し、cb に大きさを設定してから OS に渡す。
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            counters.cb,
        );
        if ok == 0 {
            return MemUsage::default();
        }
        MemUsage {
            current: counters.PrivateUsage as u64,
            peak: counters.PeakWorkingSetSize as u64,
        }
    }
}

/// 自プロセスのメモリ使用量を取得する。
#[cfg(not(any(target_os = "linux", windows)))]
pub fn usage() -> MemUsage {
    MemUsage::default()
}

/// 物理メモリの合計（バイト）。取得できなければ 0。
#[cfg(target_os = "linux")]
pub fn total_physical() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("MemTotal:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .map_or(0, |kib| kib * 1024)
}

/// 物理メモリの合計（バイト）。取得できなければ 0。
#[cfg(windows)]
pub fn total_physical() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{
        GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    // SAFETY: dwLength を設定した MEMORYSTATUSEX を OS に渡す。
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) == 0 {
            return 0;
        }
        status.ullTotalPhys
    }
}

/// 物理メモリの合計（バイト）。取得できなければ 0。
#[cfg(not(any(target_os = "linux", windows)))]
pub fn total_physical() -> u64 {
    0
}
