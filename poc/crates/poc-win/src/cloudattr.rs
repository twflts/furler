//! PoC-15: クラウド上のファイル（OneDrive などのプレースホルダー）の属性と、アイコンの取得によるダウンロードの有無。
//! 計画は docs/poc/poc15_cloud_attr.md。
//!
//! 1. 指定したフォルダーの下を、`std::fs::read_dir`（`FindFirstFileExW`）で列挙し、列挙の結果の属性
//!    （`dwFileAttributes`）を集計する。 ファイルの内容は読まない
//! 2. `--probe-icon N` を付けた場合だけ、内容がローカルにない（`RECALL_ON_DATA_ACCESS`）実行ファイルなどを N 件まで選び、
//!    パスごとの `SHGetFileInfoW` の前後で、属性（`GetFileAttributesW`）を比べる。 属性が変われば、ダウンロードが起きた
//!    （この操作は、選んだファイルを実際にダウンロードし得る）
//!
//! 出力（`--out` の下）: `summary.txt`、`files.csv`（属性の組ごとの件数と例）、`probe.csv`（`--probe-icon` の結果）。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows_sys::Win32::Storage::FileSystem::GetFileAttributesW;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_SMALLICON, SHGFI_SYSICONINDEX, SHGetFileInfoW,
};

const OFFLINE: u32 = 0x0000_1000;
const REPARSE_POINT: u32 = 0x0000_0400;
const SPARSE: u32 = 0x0000_0200;
const RECALL_ON_OPEN_OR_EA: u32 = 0x0004_0000;
const PINNED: u32 = 0x0008_0000;
const UNPINNED: u32 = 0x0010_0000;
const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
/// 集計に使う属性（そのほかのビットは、組の区別に使わない）。
const WATCHED: u32 = OFFLINE
    | REPARSE_POINT
    | SPARSE
    | RECALL_ON_OPEN_OR_EA
    | PINNED
    | UNPINNED
    | RECALL_ON_DATA_ACCESS;
/// ダウンロードの確認に使う拡張子（ファイルごとのアイコンを持つ種類）。
const PROBE_EXTS: [&str; 4] = ["exe", "dll", "ico", "lnk"];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn names(a: u32) -> String {
    let mut v = Vec::new();
    for (bit, n) in [
        (RECALL_ON_DATA_ACCESS, "RECALL_ON_DATA_ACCESS"),
        (OFFLINE, "OFFLINE"),
        (PINNED, "PINNED"),
        (UNPINNED, "UNPINNED"),
        (REPARSE_POINT, "REPARSE_POINT"),
        (SPARSE, "SPARSE"),
        (RECALL_ON_OPEN_OR_EA, "RECALL_ON_OPEN_OR_EA"),
    ] {
        if a & bit != 0 {
            v.push(n);
        }
    }
    if v.is_empty() {
        "-".to_string()
    } else {
        v.join("|")
    }
}

fn attrs_now(path: &str) -> Option<u32> {
    let w = wide(path);
    // SAFETY: `w` は NUL で終わる。 属性を問い合わせるだけで、内容を読まない。
    let a = unsafe { GetFileAttributesW(w.as_ptr()) };
    (a != u32::MAX).then_some(a)
}

fn walk(root: &Path, max: usize, out: &mut Vec<(PathBuf, u32, bool)>) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            if out.len() >= max {
                return;
            }
            // DirEntry::metadata は、列挙の結果（WIN32_FIND_DATAW）から作られ、ファイルを開かない（std の Windows の実装）。
            let Ok(md) = e.metadata() else { continue };
            let a = md.file_attributes();
            let is_dir = md.is_dir();
            if is_dir && a & REPARSE_POINT == 0 {
                stack.push(e.path());
            }
            out.push((e.path(), a, is_dir));
        }
    }
}

fn default_roots() -> Vec<String> {
    let mut v: Vec<String> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect();
    v.sort();
    v.dedup();
    v.retain(|p| Path::new(p).is_dir());
    v
}

/// PoC の入口。 引数: `--out DIR`、`--max N`（根ごとの件数の上限）、`--probe-icon N`、続けて根のフォルダー。
pub fn main_entry() -> i32 {
    let mut out = PathBuf::from(r"dist\verify\poc\poc15");
    let mut max = 20_000usize;
    let mut probe = 0usize;
    let mut roots = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = PathBuf::from(args.next().unwrap_or_default()),
            "--max" => max = args.next().and_then(|s| s.parse().ok()).unwrap_or(max),
            "--probe-icon" => probe = args.next().and_then(|s| s.parse().ok()).unwrap_or(0),
            _ => roots.push(a),
        }
    }
    if roots.is_empty() {
        roots = default_roots();
    }
    if roots.is_empty() {
        eprintln!(
            "poc-cloudattr: 走査するフォルダーがない（OneDrive の環境変数がない。 引数でフォルダーを指定する）"
        );
        return 1;
    }
    match run(&out, max, probe, &roots) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("poc-cloudattr: {e}");
            1
        }
    }
}

fn run(out: &Path, max: usize, probe: usize, roots: &[String]) -> Result<(), String> {
    // SAFETY: このスレッドで 1 回だけ初期化する（シェルの呼び出しの前提）。
    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    std::fs::create_dir_all(out).map_err(|e| format!("出力先を作れない: {e}"))?;
    let mut items = Vec::new();
    for r in roots {
        let before = items.len();
        walk(Path::new(r), max, &mut items);
        eprintln!("{r}: {} 件", items.len() - before);
    }
    // 属性の組ごとの件数と例（ファイルとフォルダーを分ける）。
    let mut groups: BTreeMap<(bool, u32), (usize, String)> = BTreeMap::new();
    for (p, a, d) in &items {
        let g = groups
            .entry((*d, a & WATCHED))
            .or_insert((0, String::new()));
        g.0 += 1;
        if g.1.is_empty() {
            g.1 = p.to_string_lossy().into_owned();
        }
    }
    let mut files_csv = String::from("kind,attrs_hex,attrs,count,example\n");
    for ((d, a), (n, ex)) in &groups {
        let _ = writeln!(
            files_csv,
            "{},{a:#010x},{},{n},\"{}\"",
            if *d { "dir" } else { "file" },
            names(*a),
            ex.replace('"', "\"\"")
        );
    }

    let mut probe_csv = String::from("path,before,after,changed,ms\n");
    let mut probed = 0usize;
    let mut changed = 0usize;
    if probe > 0 {
        for (p, a, d) in &items {
            if probed >= probe {
                break;
            }
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if *d || a & RECALL_ON_DATA_ACCESS == 0 || !PROBE_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let path = p.to_string_lossy().into_owned();
            let before = attrs_now(&path).unwrap_or(0);
            let w = wide(&path);
            // SAFETY: SHFILEINFOW は、すべて 0 で有効な値。
            let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
            let t = Instant::now();
            // SAFETY: `w` は NUL で終わる。 `info` は、呼び出しの間、有効。 COM は初期化済み。
            unsafe {
                SHGetFileInfoW(
                    w.as_ptr(),
                    0,
                    &mut info,
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_SYSICONINDEX | SHGFI_SMALLICON,
                )
            };
            let ms = t.elapsed().as_millis();
            let after = attrs_now(&path).unwrap_or(0);
            let ch = (before & RECALL_ON_DATA_ACCESS) != (after & RECALL_ON_DATA_ACCESS);
            changed += usize::from(ch);
            probed += 1;
            let _ = writeln!(
                probe_csv,
                "\"{}\",{},{},{ch},{ms}",
                path.replace('"', "\"\""),
                names(before & WATCHED),
                names(after & WATCHED)
            );
        }
    }

    let count = |f: &dyn Fn(u32) -> bool| items.iter().filter(|(_, a, _)| f(*a)).count();
    let mut summary = String::new();
    let _ = writeln!(summary, "roots: {roots:?}");
    let _ = writeln!(
        summary,
        "items: {}（フォルダー {}）",
        items.len(),
        items.iter().filter(|i| i.2).count()
    );
    let _ = writeln!(
        summary,
        "RECALL_ON_DATA_ACCESS: {}",
        count(&|a| a & RECALL_ON_DATA_ACCESS != 0)
    );
    let _ = writeln!(summary, "OFFLINE: {}", count(&|a| a & OFFLINE != 0));
    let _ = writeln!(summary, "PINNED: {}", count(&|a| a & PINNED != 0));
    let _ = writeln!(summary, "UNPINNED: {}", count(&|a| a & UNPINNED != 0));
    let _ = writeln!(
        summary,
        "REPARSE_POINT: {}",
        count(&|a| a & REPARSE_POINT != 0)
    );
    let _ = writeln!(
        summary,
        "RECALL_ON_OPEN_OR_EA: {}",
        count(&|a| a & RECALL_ON_OPEN_OR_EA != 0)
    );
    let _ = writeln!(
        summary,
        "probe-icon: {probed} 件、属性が変わった（ダウンロードされた） {changed} 件"
    );
    for (name, text) in [
        ("summary.txt", &summary),
        ("files.csv", &files_csv),
        ("probe.csv", &probe_csv),
    ] {
        std::fs::write(out.join(name), text).map_err(|e| format!("{name} を書けない: {e}"))?;
    }
    print!("{summary}");
    Ok(())
}
