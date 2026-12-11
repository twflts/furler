//! poc-watch: 監視と列挙（PoC-07）。管理者権限は使わない。

use crate::win::{
    describe_error, from_wide, last_error, log, log_init, now_ms, opt, results_dir, wide, wide_os,
};
use poc_core::stats::{human_bytes, summarize};
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FindClose,
    FindFirstFileExW, FindNextFileW, GetFileAttributesExW, OPEN_EXISTING, ReadDirectoryChangesW,
    WIN32_FILE_ATTRIBUTE_DATA, WIN32_FIND_DATAW,
};
use windows_sys::Win32::System::IO::{CancelIoEx, OVERLAPPED};

/// 読み取りを意図的に遅らせる時間（ミリ秒）。溢れの検出の経路を試験するための値（stress の --stall-ms）。
static STALL_MS: AtomicU64 = AtomicU64::new(0);

const ERROR_OPERATION_ABORTED: u32 = 995;
const ERROR_NOTIFY_ENUM_DIR: u32 = 1022;
const ATTR_DIRECTORY: u32 = 0x10;
const ATTR_REPARSE: u32 = 0x400;

const HELP: &str = "\
poc-watch: 監視と列挙の確認（PoC-07。管理者権限なしで実行する）
  watch DIR... [--buffer KB] [--seconds N]        変更の通知を記録する
  selftest DIR [--ops N] [--buffer KB]            操作から通知までの遅延を測る
  stress DIR [--files N] [--stall-ms MS]          大量の作成で、通知の欠落と溢れを数える（--stall-ms: 読み取りを遅らせて溢れを起こす）
  enum DIR [--method fast|default|std] [--save FILE]   列挙の時間を測る
  diff DIR --snapshot FILE [--prune]              スナップショットとの差分の時間と、枝刈りの見逃し
  access PATH...                                  監視と列挙の可否を調べる
  deep DIR                                        260 文字を超えるパスの列挙と監視
結果は poc-results に書かれる。";

/// 変更の通知。
#[derive(Clone, Debug)]
struct Event {
    t_ms: f64,
    action: u32,
    name: String,
}

#[derive(Default)]
struct Counters {
    overflow: AtomicUsize,
    errors: AtomicUsize,
    events: AtomicUsize,
}

fn action_name(a: u32) -> &'static str {
    match a {
        1 => "追加",
        2 => "削除",
        3 => "変更",
        4 => "名前変更(旧)",
        5 => "名前変更(新)",
        _ => "?",
    }
}

fn open_dir(path: &OsStr, overlapped: bool) -> Result<HANDLE, u32> {
    let w = wide_os(path);
    let flags = FILE_FLAG_BACKUP_SEMANTICS | if overlapped { FILE_FLAG_OVERLAPPED } else { 0 };
    // SAFETY: 文字列は NUL 終端で、呼び出しの間、生きている。
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            FILE_LIST_DIRECTORY,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            flags,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        Err(last_error())
    } else {
        Ok(h)
    }
}

const FILTER: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
    | FILE_NOTIFY_CHANGE_DIR_NAME
    | FILE_NOTIFY_CHANGE_SIZE
    | FILE_NOTIFY_CHANGE_LAST_WRITE
    | FILE_NOTIFY_CHANGE_CREATION
    | FILE_NOTIFY_CHANGE_ATTRIBUTES;

/// 同期の ReadDirectoryChangesW を繰り返す。CancelIoEx で中断される。
fn watch_loop(
    handle_value: usize,
    buffer_kb: usize,
    sink: Arc<Mutex<Vec<Event>>>,
    counters: Arc<Counters>,
    echo: bool,
) {
    let handle = handle_value as HANDLE;
    let mut buf: Vec<u32> = vec![0; buffer_kb * 1024 / 4];
    loop {
        let mut bytes = 0u32;
        // SAFETY: バッファは DWORD に整列され、長さを渡している。
        let ok = unsafe {
            ReadDirectoryChangesW(
                handle,
                buf.as_mut_ptr().cast(),
                (buf.len() * 4) as u32,
                1,
                FILTER,
                &mut bytes,
                std::ptr::null_mut(),
                None,
            )
        };
        let t = now_ms();
        if ok == 0 {
            // SAFETY: 取得のみ。
            let code = unsafe { GetLastError() };
            if code == ERROR_OPERATION_ABORTED {
                return;
            }
            if code == ERROR_NOTIFY_ENUM_DIR {
                counters.overflow.fetch_add(1, Ordering::Relaxed);
                log(&format!("溢れ（エラー {ERROR_NOTIFY_ENUM_DIR}）"));
                continue;
            }
            counters.errors.fetch_add(1, Ordering::Relaxed);
            log(&format!(
                "ReadDirectoryChangesW 失敗: {}",
                describe_error(code)
            ));
            return;
        }
        if bytes == 0 {
            counters.overflow.fetch_add(1, Ordering::Relaxed);
            log("溢れ（0 バイトの成功）");
            continue;
        }
        let base = buf.as_ptr().cast::<u8>();
        let mut offset = 0usize;
        let mut batch = Vec::new();
        loop {
            // SAFETY: カーネルが書いた FILE_NOTIFY_INFORMATION の連鎖を、bytes の範囲で読む。
            let info = unsafe { &*(base.add(offset) as *const FILE_NOTIFY_INFORMATION) };
            let units = unsafe {
                std::slice::from_raw_parts(info.FileName.as_ptr(), info.FileNameLength as usize / 2)
            };
            let name = OsString::from_wide(units).to_string_lossy().into_owned();
            if echo {
                println!("{:10.1} ms  {}  {}", t, action_name(info.Action), name);
            }
            batch.push(Event {
                t_ms: t,
                action: info.Action,
                name,
            });
            if info.NextEntryOffset == 0 || offset + info.NextEntryOffset as usize >= bytes as usize
            {
                break;
            }
            offset += info.NextEntryOffset as usize;
        }
        counters.events.fetch_add(batch.len(), Ordering::Relaxed);
        sink.lock().expect("ロック").extend(batch);
        let stall = STALL_MS.load(Ordering::Relaxed);
        if stall > 0 {
            std::thread::sleep(Duration::from_millis(stall));
        }
    }
}

struct Watcher {
    handle: usize,
    thread: Option<std::thread::JoinHandle<()>>,
    sink: Arc<Mutex<Vec<Event>>>,
    counters: Arc<Counters>,
}

impl Watcher {
    fn start(dir: &Path, buffer_kb: usize, echo: bool) -> Result<Self, u32> {
        let h = open_dir(dir.as_os_str(), false)?;
        let sink = Arc::new(Mutex::new(Vec::new()));
        let counters = Arc::new(Counters::default());
        let (s, c) = (Arc::clone(&sink), Arc::clone(&counters));
        let hv = h as usize;
        let thread = std::thread::spawn(move || watch_loop(hv, buffer_kb, s, c, echo));
        Ok(Self {
            handle: h as usize,
            thread: Some(thread),
            sink,
            counters,
        })
    }

    fn stop(mut self) -> (Vec<Event>, Arc<Counters>) {
        // SAFETY: 監視のスレッドが待機している I/O を中断し、その後でハンドルを閉じる。
        unsafe { CancelIoEx(self.handle as HANDLE, std::ptr::null()) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe { CloseHandle(self.handle as HANDLE) };
        let events = self.sink.lock().expect("ロック").clone();
        (events, self.counters)
    }
}

pub fn main_entry() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log_init("poc07");
    let mut report = String::new();
    let result = match args.first().map(String::as_str) {
        Some("watch") => watch(&args, &mut report),
        Some("selftest") => selftest(&args, &mut report),
        Some("stress") => stress(&args, &mut report),
        Some("enum") => enumerate_cmd(&args, &mut report),
        Some("diff") => diff(&args, &mut report),
        Some("access") => access(&args, &mut report),
        Some("deep") => deep(&args, &mut report),
        _ => {
            println!("{HELP}");
            return 0;
        }
    };
    print!("{report}");
    let _ = std::fs::write(
        results_dir().join(format!(
            "poc07_{}.md",
            args.first().map_or("help", String::as_str)
        )),
        &report,
    );
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("エラー: {e}");
            1
        }
    }
}

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args.iter().skip(1) {
        if skip {
            skip = false;
            continue;
        }
        if a.starts_with("--") {
            skip = !matches!(a.as_str(), "--prune");
            continue;
        }
        out.push(a.clone());
    }
    out
}

fn header(report: &mut String, title: &str) {
    report.push_str(&format!(
        "# {title}\n\n- 昇格: {}\n- 日時（UTC）: {}\n\n",
        if crate::win::is_elevated() {
            "はい（管理者権限なしで実行すること）"
        } else {
            "いいえ"
        },
        poc_core::report::utc_stamp(true)
    ));
}

fn watch(args: &[String], report: &mut String) -> Result<(), String> {
    let dirs = positional(args);
    let seconds: u64 = opt(args, "seconds")
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let buffer: usize = opt(args, "buffer")
        .and_then(|v| v.parse().ok())
        .unwrap_or(64);
    header(report, "watch");
    let mut watchers = Vec::new();
    for d in &dirs {
        match Watcher::start(Path::new(d), buffer, true) {
            Ok(w) => watchers.push((d.clone(), w)),
            Err(code) => report.push_str(&format!(
                "- `{d}`: 監視を開始できない: {}\n",
                describe_error(code)
            )),
        }
    }
    println!("{seconds} 秒間、変更を記録する（バッファ {buffer}KB）…");
    std::thread::sleep(Duration::from_secs(seconds));
    for (d, w) in watchers {
        let (events, counters) = w.stop();
        report.push_str(&format!(
            "- `{d}`: 通知 {} 件、溢れ {}、エラー {}\n",
            events.len(),
            counters.overflow.load(Ordering::Relaxed),
            counters.errors.load(Ordering::Relaxed)
        ));
    }
    Ok(())
}

fn selftest(args: &[String], report: &mut String) -> Result<(), String> {
    let root = PathBuf::from(positional(args).first().ok_or("フォルダーを指定する")?);
    let ops: usize = opt(args, "ops").and_then(|v| v.parse().ok()).unwrap_or(200);
    let buffer: usize = opt(args, "buffer")
        .and_then(|v| v.parse().ok())
        .unwrap_or(64);
    let base = root.join(format!("poc_watch_{}", std::process::id()));
    std::fs::create_dir_all(base.join("sub")).map_err(|e| e.to_string())?;
    let watcher = Watcher::start(&base, buffer, false).map_err(describe_error)?;
    std::thread::sleep(Duration::from_millis(200));
    let mut times: HashMap<(&str, usize), f64> = HashMap::new();
    for i in 0..ops {
        let c = base.join(format!("c_{i}.txt"));
        let r = base.join(format!("r_{i}.txt"));
        let m = base.join("sub").join(format!("m_{i}.txt"));
        times.insert(("create", i), now_ms());
        std::fs::write(&c, b"x").map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(5));
        times.insert(("modify", i), now_ms());
        std::fs::write(&c, b"xyz").map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(5));
        times.insert(("rename", i), now_ms());
        std::fs::rename(&c, &r).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(5));
        times.insert(("move", i), now_ms());
        std::fs::rename(&r, &m).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(5));
        times.insert(("delete", i), now_ms());
        std::fs::remove_file(&m).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(1000));
    let (events, counters) = watcher.stop();
    header(
        report,
        &format!("selftest（操作 {ops} 回 × 5 種、バッファ {buffer}KB）"),
    );
    let find = |action: u32, name: &str, after: f64| {
        events
            .iter()
            .position(|e| e.action == action && e.name == name && e.t_ms >= after - 0.5)
    };
    let mut rows = String::from(
        "| 操作 | 期待 | 受信 | 遅延の中央値 ms | p95 ms | 最大 ms |\n| --- | --- | --- | --- | --- | --- |\n",
    );
    let mut pairs_adjacent = 0usize;
    for (label, kind) in [
        ("作成", "create"),
        ("内容の変更", "modify"),
        ("名前変更", "rename"),
        ("別フォルダーへの移動（削除として通知）", "move"),
        ("削除", "delete"),
    ] {
        let mut lat = Vec::new();
        for i in 0..ops {
            let t0 = times[&(kind, i)];
            let (action, name) = match kind {
                "create" => (1, format!("c_{i}.txt")),
                "modify" => (3, format!("c_{i}.txt")),
                "rename" => (4, format!("c_{i}.txt")),
                "move" => (2, format!("r_{i}.txt")), // 削除として通知される（実測）
                _ => (2, format!("sub\\m_{i}.txt")),
            };
            if let Some(idx) = find(action, &name, t0) {
                lat.push(Duration::from_secs_f64(
                    (events[idx].t_ms - t0).max(0.0) / 1000.0,
                ));
                if kind == "rename" && events.get(idx + 1).is_some_and(|e| e.action == 5) {
                    pairs_adjacent += 1;
                }
            }
        }
        let s = summarize(&lat);
        rows.push_str(&format!(
            "| {label} | {ops} | {} | {:.2} | {:.2} | {:.2} |\n",
            lat.len(),
            s.median_ms,
            s.p95_ms,
            s.max_ms
        ));
    }
    report.push_str(&rows);
    // フォルダーをまたぐ移動が、名前変更の組ではなく「削除 + 追加」として通知される場合を数える。
    let moves_as_remove_add = (0..ops)
        .filter(|i| {
            let removed = format!("r_{i}.txt");
            let added = format!("sub\\m_{i}.txt");
            events.iter().any(|e| e.action == 2 && e.name == removed)
                && events.iter().any(|e| e.action == 1 && e.name == added)
        })
        .count();
    report.push_str(&format!("\n- フォルダーをまたぐ移動のうち、削除 + 追加として通知された回数: {moves_as_remove_add} / {ops}\n"));
    report.push_str(&format!("\n- 名前変更の旧名の直後に新名が連続した回数: {pairs_adjacent} / {}\n- 溢れ: {}、エラー: {}、通知の合計: {}\n", ops, counters.overflow.load(Ordering::Relaxed), counters.errors.load(Ordering::Relaxed), events.len()));
    report.push_str("- 遅延は、操作を呼ぶ直前から通知を受けるまでの時間（5 ms 間隔の操作）。\n");
    let _ = std::fs::remove_dir_all(&base);
    Ok(())
}

fn stress(args: &[String], report: &mut String) -> Result<(), String> {
    let root = PathBuf::from(positional(args).first().ok_or("フォルダーを指定する")?);
    let files: usize = opt(args, "files")
        .and_then(|v| v.parse().ok())
        .unwrap_or(50_000);
    let stall: u64 = opt(args, "stall-ms")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    STALL_MS.store(stall, Ordering::Relaxed);
    header(
        report,
        &format!("stress（{files} ファイル、読み取りの遅延 {stall} ms）"),
    );
    report.push_str("| バッファ | 作成した数 | 受信した追加通知 | 欠落 | 溢れの検出 | 作成の時間 ms |\n| --- | --- | --- | --- | --- | --- |\n");
    for buffer in [4usize, 64, 256, 1024] {
        let base = root.join(format!("poc_stress_{}_{buffer}", std::process::id()));
        std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
        let watcher = Watcher::start(&base, buffer, false).map_err(describe_error)?;
        std::thread::sleep(Duration::from_millis(200));
        let t0 = now_ms();
        for i in 0..files {
            std::fs::write(base.join(format!("s_{i}.txt")), b"").map_err(|e| e.to_string())?;
        }
        let create_ms = now_ms() - t0;
        std::thread::sleep(Duration::from_millis(2500));
        let (events, counters) = watcher.stop();
        let added: HashSet<&str> = events
            .iter()
            .filter(|e| e.action == 1 && e.name.starts_with("s_"))
            .map(|e| e.name.as_str())
            .collect();
        let missing = files.saturating_sub(added.len());
        let overflow = counters.overflow.load(Ordering::Relaxed);
        report.push_str(&format!(
            "| {buffer}KB | {files} | {} | {missing} | {overflow} | {create_ms:.0} |\n",
            added.len()
        ));
        if missing > 0 && overflow == 0 {
            report.push_str("\n**検出されない欠落**: 欠落があるのに溢れが検出されていない。\n\n");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    report.push_str("\n欠落があり、溢れが検出されている行は、要再走査で回復できる想定どおり。欠落があるのに溢れが 0 の行は、設計の前提を見直す必要がある。\n");
    Ok(())
}

/// 列挙の 1 項目。
struct Entry {
    path: String,
    is_dir: bool,
    mtime: u64,
}

fn enumerate(root: &str, method: &str, mut visit: impl FnMut(Entry)) -> Result<(), String> {
    if method == "std" {
        let mut stack = vec![PathBuf::from(root)];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                let path = e.path();
                if ft.is_dir() {
                    stack.push(path.clone());
                }
                visit(Entry {
                    path: path.to_string_lossy().into_owned(),
                    is_dir: ft.is_dir(),
                    mtime: 0,
                });
            }
        }
        return Ok(());
    }
    let (info_level, flags) = if method == "fast" {
        (1, 2u32)
    } else {
        (0, 0u32)
    };
    let mut stack: Vec<Vec<u16>> = vec![root.trim_end_matches('\\').encode_utf16().collect()];
    while let Some(dir) = stack.pop() {
        let mut pattern = dir.clone();
        pattern.extend("\\*".encode_utf16());
        pattern.push(0);
        // SAFETY: 構造体は 0 で初期化し、パターンは NUL 終端。
        unsafe {
            let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
            let h = FindFirstFileExW(
                pattern.as_ptr(),
                info_level,
                (&mut data as *mut WIN32_FIND_DATAW).cast(),
                0,
                std::ptr::null(),
                flags,
            );
            if h == INVALID_HANDLE_VALUE {
                continue;
            }
            loop {
                let name = from_wide(&data.cFileName);
                if name != "." && name != ".." {
                    let is_dir = data.dwFileAttributes & ATTR_DIRECTORY != 0;
                    let mut full = dir.clone();
                    full.push(b'\\' as u16);
                    full.extend(data.cFileName.iter().take_while(|&&u| u != 0));
                    let mtime = (u64::from(data.ftLastWriteTime.dwHighDateTime) << 32)
                        | u64::from(data.ftLastWriteTime.dwLowDateTime);
                    if is_dir && data.dwFileAttributes & ATTR_REPARSE == 0 {
                        stack.push(full.clone());
                    }
                    visit(Entry {
                        path: String::from_utf16_lossy(&full),
                        is_dir,
                        mtime,
                    });
                }
                if FindNextFileW(h, &mut data) == 0 {
                    break;
                }
            }
            FindClose(h);
        }
    }
    Ok(())
}

fn enumerate_cmd(args: &[String], report: &mut String) -> Result<(), String> {
    let root = positional(args)
        .first()
        .cloned()
        .ok_or("フォルダーを指定する")?;
    let methods: Vec<String> = opt(args, "method")
        .map(|m| vec![m])
        .unwrap_or_else(|| vec!["fast".into(), "default".into(), "std".into()]);
    header(report, &format!("enum: {root}"));
    report.push_str(
        "| 方式 | ファイル | フォルダー | 時間 ms | 件/秒 |\n| --- | --- | --- | --- | --- |\n",
    );
    for m in &methods {
        let (mut files, mut dirs) = (0u64, 0u64);
        let t0 = now_ms();
        enumerate(&root, m, |e| if e.is_dir { dirs += 1 } else { files += 1 })?;
        let ms = now_ms() - t0;
        report.push_str(&format!(
            "| {m} | {files} | {dirs} | {ms:.0} | {:.0} |\n",
            (files + dirs) as f64 * 1000.0 / ms.max(0.001)
        ));
    }
    report.push_str(
        "\n同じ方式を 2 回実行すると、2 回目はキャッシュが効く（初回とキャッシュ後の差を見る）。\n",
    );
    if let Some(save) = opt(args, "save") {
        let mut text = String::new();
        enumerate(&root, "fast", |e| {
            text.push_str(&format!(
                "{}\t{}\t{}\n",
                if e.is_dir { "D" } else { "F" },
                e.path,
                e.mtime
            ))
        })?;
        std::fs::write(&save, text).map_err(|e| e.to_string())?;
        report.push_str(&format!(
            "スナップショットを保存した: `{save}`（パスを含む。外部に共有しないこと）\n"
        ));
    }
    Ok(())
}

fn diff(args: &[String], report: &mut String) -> Result<(), String> {
    let root = positional(args)
        .first()
        .cloned()
        .ok_or("フォルダーを指定する")?;
    let snap = opt(args, "snapshot").ok_or("--snapshot が必要")?;
    let prune = args.iter().any(|a| a == "--prune");
    header(report, &format!("diff: {root}"));
    let text = std::fs::read_to_string(&snap).map_err(|e| e.to_string())?;
    let mut old: HashSet<String> = HashSet::new();
    let mut old_dirs: HashMap<String, u64> = HashMap::new();
    for l in text.lines() {
        let p: Vec<&str> = l.split('\t').collect();
        if p.len() == 3 {
            old.insert(p[1].to_string());
            if p[0] == "D" {
                old_dirs.insert(p[1].to_string(), p[2].parse().unwrap_or(0));
            }
        }
    }
    let t0 = now_ms();
    let mut now_set: HashSet<String> = HashSet::new();
    enumerate(&root, "fast", |e| {
        now_set.insert(e.path);
    })?;
    let full_ms = now_ms() - t0;
    let added = now_set.difference(&old).count();
    let removed = old.difference(&now_set).count();
    report.push_str(&format!("- 全体の列挙と突き合わせ: {full_ms:.0} ms、追加 {added}、削除 {removed}（スナップショット {} 件、現在 {} 件）\n", old.len(), now_set.len()));
    if prune {
        // 更新時刻が変わっていないディレクトリは、直下を列挙せず、スナップショットの内容を使う。
        let t1 = now_ms();
        let mut children: HashMap<String, Vec<String>> = HashMap::new();
        for p in &old {
            if let Some((parent, _)) = p.rsplit_once('\\') {
                children
                    .entry(parent.to_string())
                    .or_default()
                    .push(p.clone());
            }
        }
        let mut result: HashSet<String> = HashSet::new();
        let mut stack = vec![root.trim_end_matches('\\').to_string()];
        let (mut skipped, mut listed) = (0usize, 0usize);
        while let Some(dir) = stack.pop() {
            let current = dir_mtime(&dir);
            if old_dirs.get(&dir).is_some_and(|m| Some(*m) == current) {
                skipped += 1;
                for c in children.get(&dir).into_iter().flatten() {
                    result.insert(c.clone());
                    if old_dirs.contains_key(c) {
                        stack.push(c.clone());
                    }
                }
            } else {
                listed += 1;
                let mut local = Vec::new();
                list_one(&dir, |e| local.push(e));
                for e in local {
                    result.insert(e.path.clone());
                    if e.is_dir {
                        stack.push(e.path);
                    }
                }
            }
        }
        let prune_ms = now_ms() - t1;
        let missed_add = now_set.difference(&result).count();
        let missed_del = result.difference(&now_set).count();
        report.push_str(&format!("- 枝刈りあり: {prune_ms:.0} ms、直下を列挙したディレクトリ {listed}、省略 {skipped}\n- 枝刈りの見逃し: 追加の見逃し {missed_add} 件、削除の見逃し {missed_del} 件\n"));
    }
    report.push_str("\nスナップショットの作成後に、ファイルの追加・削除・名前変更・深い階層の変更を行ってから実行すると、枝刈りの見逃しを確かめられる。\n");
    Ok(())
}

fn dir_mtime(dir: &str) -> Option<u64> {
    let w = wide(dir);
    // SAFETY: 構造体は 0 で初期化し、パスは NUL 終端。
    unsafe {
        let mut data: WIN32_FILE_ATTRIBUTE_DATA = std::mem::zeroed();
        if GetFileAttributesExW(
            w.as_ptr(),
            0,
            (&mut data as *mut WIN32_FILE_ATTRIBUTE_DATA).cast(),
        ) == 0
        {
            return None;
        }
        Some(
            (u64::from(data.ftLastWriteTime.dwHighDateTime) << 32)
                | u64::from(data.ftLastWriteTime.dwLowDateTime),
        )
    }
}

fn list_one(dir: &str, mut visit: impl FnMut(Entry)) {
    let mut pattern: Vec<u16> = dir.encode_utf16().collect();
    pattern.extend("\\*".encode_utf16());
    pattern.push(0);
    // SAFETY: 構造体は 0 で初期化し、パターンは NUL 終端。
    unsafe {
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(
            pattern.as_ptr(),
            1,
            (&mut data as *mut WIN32_FIND_DATAW).cast(),
            0,
            std::ptr::null(),
            2,
        );
        if h == INVALID_HANDLE_VALUE {
            return;
        }
        loop {
            let name = from_wide(&data.cFileName);
            if name != "." && name != ".." {
                let is_dir = data.dwFileAttributes & ATTR_DIRECTORY != 0;
                visit(Entry {
                    path: format!("{dir}\\{name}"),
                    is_dir: is_dir && data.dwFileAttributes & ATTR_REPARSE == 0,
                    mtime: 0,
                });
            }
            if FindNextFileW(h, &mut data) == 0 {
                break;
            }
        }
        FindClose(h);
    }
}

fn access(args: &[String], report: &mut String) -> Result<(), String> {
    header(report, "access（監視と列挙の可否）");
    report
        .push_str("| パス | ディレクトリを開く | 監視の発行 | 列挙 |\n| --- | --- | --- | --- |\n");
    let mut targets = positional(args);
    if targets.is_empty() {
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        targets = vec![
            r"C:\Windows".into(),
            r"C:\Program Files".into(),
            r"C:\ProgramData".into(),
            env("APPDATA"),
            env("USERPROFILE"),
            r"C:\$Recycle.Bin".into(),
            r"C:\System Volume Information".into(),
        ];
        if let Ok(od) = std::env::var("OneDrive") {
            targets.push(od);
        }
    }
    for t in targets.iter().filter(|t| !t.is_empty()) {
        let open = open_dir(OsStr::new(t), true);
        let (open_s, watch_s) = match open {
            Err(code) => (describe_error(code), "（開けない）".to_string()),
            Ok(h) => {
                let mut buf = vec![0u32; 1024];
                // SAFETY: OVERLAPPED は 0 で初期化し、発行直後に取り消す。
                let watch = unsafe {
                    let mut ov: OVERLAPPED = std::mem::zeroed();
                    let ok = ReadDirectoryChangesW(
                        h,
                        buf.as_mut_ptr().cast(),
                        4096,
                        1,
                        FILTER,
                        std::ptr::null_mut(),
                        &mut ov,
                        None,
                    );
                    let r = if ok != 0 {
                        "発行できた".to_string()
                    } else {
                        describe_error(GetLastError())
                    };
                    CancelIoEx(h, std::ptr::null());
                    r
                };
                unsafe { CloseHandle(h) };
                ("開けた".to_string(), watch)
            }
        };
        let mut n = 0usize;
        let mut first_error = String::new();
        list_one_checked(t, &mut n, &mut first_error);
        let list_s = if first_error.is_empty() {
            format!("{n} 件")
        } else {
            first_error
        };
        report.push_str(&format!("| `{t}` | {open_s} | {watch_s} | {list_s} |\n"));
    }
    Ok(())
}

fn list_one_checked(dir: &str, count: &mut usize, error: &mut String) {
    let mut pattern: Vec<u16> = dir.encode_utf16().collect();
    pattern.extend("\\*".encode_utf16());
    pattern.push(0);
    // SAFETY: 構造体は 0 で初期化し、パターンは NUL 終端。
    unsafe {
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(
            pattern.as_ptr(),
            1,
            (&mut data as *mut WIN32_FIND_DATAW).cast(),
            0,
            std::ptr::null(),
            2,
        );
        if h == INVALID_HANDLE_VALUE {
            *error = describe_error(GetLastError());
            return;
        }
        loop {
            *count += 1;
            if FindNextFileW(h, &mut data) == 0 {
                break;
            }
        }
        FindClose(h);
    }
}

fn deep(args: &[String], report: &mut String) -> Result<(), String> {
    let root = PathBuf::from(positional(args).first().ok_or("フォルダーを指定する")?);
    header(report, "deep（260 文字を超えるパス）");
    let base = std::fs::canonicalize(&root).map_err(|e| e.to_string())?;
    let mut deep_dir = base.join(format!("poc_deep_{}", std::process::id()));
    let mut parts = 0;
    while deep_dir.to_string_lossy().chars().count() < 320 {
        deep_dir = deep_dir.join("abcdefghijklmnopqrstuvwxyz0123456789");
        parts += 1;
    }
    std::fs::create_dir_all(&deep_dir).map_err(|e| format!("拡張パスでの作成に失敗: {e}"))?;
    std::fs::write(deep_dir.join("deep.txt"), b"x").map_err(|e| e.to_string())?;
    let verbatim = deep_dir.to_string_lossy().into_owned();
    let plain = verbatim.trim_start_matches(r"\\?\").to_string();
    report.push_str(&format!(
        "- 作成したパスの長さ: {} 文字（{parts} 階層）\n",
        plain.chars().count()
    ));
    for (label, p) in [
        ("通常の表記", plain.clone()),
        ("`\\\\?\\` つき", verbatim.clone()),
    ] {
        let mut n = 0usize;
        let mut err = String::new();
        list_one_checked(&p, &mut n, &mut err);
        let open = open_dir(OsStr::new(&p), false)
            .map(|h| unsafe { CloseHandle(h) })
            .map(|_| "開けた".to_string())
            .unwrap_or_else(describe_error);
        report.push_str(&format!(
            "- {label}: 列挙 {}、ディレクトリを開く {open}\n",
            if err.is_empty() {
                format!("{n} 件")
            } else {
                err
            }
        ));
    }
    report.push_str("\nマニフェストの longPathAware の有無と、レジストリの LongPathsEnabled の状態で結果が変わる。状態を記録して比べる。\n");
    let first = base.join(format!("poc_deep_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(first);
    let _ = human_bytes(0);
    Ok(())
}
