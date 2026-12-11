//! PoC-14: アイコンの種類の判定（拡張子ごとか、パスごとか）の検証。 計画は docs/poc/poc14_icon_kind.md。
//!
//! 製品の規則（`furler_core::ui::iconkind` の `icon_key`、`classify_type`、`lookup_status`）と、製品の設計の
//! レジストリの判定（`AssocQueryStringW`、`RegOpenKeyExW`）で、拡張子ごとの種類を決める。 拡張子ごとに 1 回だけ
//! 問い合わせてよい（`PerType`）と判定した種類のファイルについて、拡張子での添字と、パスごとの `SHGetFileInfoW` の
//! 添字を比べ、食い違いを判定の誤りとして出力する。
//!
//! 出力（`--out` の下）: `summary.txt`（件数と時間）、`exts.csv`（拡張子ごとの判定と根拠）、`mismatches.csv`（食い違い。
//! 拡張子ごとに 20 件まで）。

use furler_core::ui::iconkind::{
    IconKey, RegLookup, TypeDecision, classify_type, icon_key, lookup_status,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, KEY_READ, RegCloseKey, RegOpenKeyExW,
};
use windows_sys::Win32::UI::Shell::{
    ASSOCF_NOTRUNCATE, ASSOCSTR, ASSOCSTR_DEFAULTICON, ASSOCSTR_PROGID, AssocQueryStringW,
    SHFILEINFOW, SHGFI_SMALLICON, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
};

/// 食い違いを記録する、拡張子ごとの件数の上限。
const MISMATCH_SAMPLES: usize = 20;
/// `E_POINTER`（バッファーが足りない）。
const E_POINTER: i32 = 0x8000_4003_u32 as i32;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `AssocQueryStringW` の値と HRESULT。 失敗の場合は、値が空。
fn assoc_string(kind: ASSOCSTR, ext: &str) -> (i32, String) {
    let assoc = wide(&format!(".{ext}"));
    let mut buf = vec![0u16; 1024];
    for _ in 0..2 {
        let mut len = buf.len() as u32;
        // SAFETY: `assoc` は NUL で終わる。 `buf` と `len` は、呼び出しの間、有効。
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NOTRUNCATE,
                kind,
                assoc.as_ptr(),
                std::ptr::null(),
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        if hr == E_POINTER && (len as usize) > buf.len() && len <= 32_767 {
            buf = vec![0u16; len as usize];
            continue;
        }
        if hr != 0 {
            return (hr, String::new());
        }
        let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
        return (0, String::from_utf16_lossy(&buf[..end]));
    }
    (E_POINTER, String::new())
}

/// キーを開けるか。 戻り値は Win32 のエラー番号（0 は開けた）。
fn key_exists(sub: &str) -> i32 {
    let name = wide(sub);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `name` は NUL で終わる。 開けたキーは、すぐに閉じる。
    let err = unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, name.as_ptr(), 0, KEY_READ, &mut key) };
    if err == 0 {
        // SAFETY: 開けたキー。
        unsafe { RegCloseKey(key) };
    }
    err as i32
}

/// 複数の問い合わせの結果を 1 つにまとめる（どれかがあれば `Found`、判定できない失敗があれば `Failed`）。
fn combine(parts: &[RegLookup<()>]) -> RegLookup<()> {
    if parts.contains(&RegLookup::Found(())) {
        RegLookup::Found(())
    } else if parts.contains(&RegLookup::Failed) {
        RegLookup::Failed
    } else {
        RegLookup::Missing
    }
}

/// 拡張子ごとの判定と根拠。
struct ExtInfo {
    decision: TypeDecision,
    default_icon_hr: i32,
    default_icon: String,
    progid_hr: i32,
    progid: String,
    handler: RegLookup<()>,
    type_index: Option<i32>,
    classify_time: Duration,
    files: usize,
    mismatches: usize,
    /// パスごとの種類で、拡張子での添字と同じだった件数（保守的な判定で、失った分の目安）。
    per_path_same: usize,
    samples: Vec<(String, i32)>,
}

fn sys_index(path: &str, attrs: u32, flags: u32) -> Option<i32> {
    let w = wide(path);
    // SAFETY: SHFILEINFOW は、すべて 0 で有効な値。
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    // SAFETY: `w` は NUL で終わる。 `info` は、呼び出しの間、有効。 COM は、このスレッドで初期化済み。
    let r = unsafe {
        SHGetFileInfoW(
            w.as_ptr(),
            attrs,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_SMALLICON | flags,
        )
    };
    (r != 0).then_some(info.iIcon)
}

fn classify(ext: &str) -> ExtInfo {
    let started = Instant::now();
    let mut info = ExtInfo {
        decision: TypeDecision::PerType,
        default_icon_hr: 0,
        default_icon: String::new(),
        progid_hr: 0,
        progid: String::new(),
        handler: RegLookup::Missing,
        type_index: None,
        classify_time: Duration::ZERO,
        files: 0,
        mismatches: 0,
        per_path_same: 0,
        samples: Vec::new(),
    };
    if ext.is_empty() {
        // 拡張子のない名前は、関連付けがないため、汎用のファイルのアイコン（製品の設計）。
        info.type_index = sys_index("file", FILE_ATTRIBUTE_NORMAL, SHGFI_USEFILEATTRIBUTES);
    } else {
        let (hr, value) = assoc_string(ASSOCSTR_DEFAULTICON, ext);
        info.default_icon_hr = hr;
        info.default_icon = value;
        let default_icon = match lookup_status(hr) {
            RegLookup::Found(()) => RegLookup::Found(info.default_icon.as_str()),
            RegLookup::Missing => RegLookup::Missing,
            RegLookup::Failed => RegLookup::Failed,
        };
        let (phr, progid) = assoc_string(ASSOCSTR_PROGID, ext);
        info.progid_hr = phr;
        info.progid = progid;
        let mut parts = vec![
            lookup_status(key_exists(&format!(".{ext}\\ShellEx\\IconHandler"))),
            lookup_status(key_exists(&format!(
                "SystemFileAssociations\\.{ext}\\ShellEx\\IconHandler"
            ))),
        ];
        match lookup_status(phr) {
            RegLookup::Found(()) if !info.progid.is_empty() => parts.push(lookup_status(
                key_exists(&format!("{}\\ShellEx\\IconHandler", info.progid)),
            )),
            RegLookup::Failed => parts.push(RegLookup::Failed),
            _ => {}
        }
        info.handler = combine(&parts);
        info.decision = classify_type(default_icon, info.handler);
        info.type_index = sys_index(
            &format!(".{ext}"),
            FILE_ATTRIBUTE_NORMAL,
            SHGFI_USEFILEATTRIBUTES,
        );
    }
    info.classify_time = started.elapsed();
    info
}

fn walk(root: &Path, max: usize, out: &mut Vec<PathBuf>) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            if out.len() >= max {
                return;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else {
                out.push(e.path());
            }
        }
    }
}

fn default_roots() -> Vec<String> {
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let mut v = vec![
        env("ProgramFiles"),
        env("ProgramFiles(x86)"),
        format!(r"{}\Microsoft\Windows\Start Menu", env("ProgramData")),
        format!(r"{}\Microsoft\Windows\Start Menu", env("APPDATA")),
        format!(r"{}\Desktop", env("USERPROFILE")),
        format!(r"{}\Documents", env("USERPROFILE")),
        format!(r"{}\Downloads", env("USERPROFILE")),
    ];
    v.retain(|p| !p.is_empty() && Path::new(p).is_dir());
    v
}

fn csv(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// PoC の入口。 引数: `--out DIR`、`--max N`（走査するファイルの上限。 根ごと）、続けて根のフォルダー。
pub fn main_entry() -> i32 {
    let mut out = PathBuf::from(r"dist\verify\poc\poc14");
    let mut max = 5000usize;
    let mut roots = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = PathBuf::from(args.next().unwrap_or_default()),
            "--max" => max = args.next().and_then(|s| s.parse().ok()).unwrap_or(max),
            _ => roots.push(a),
        }
    }
    if roots.is_empty() {
        roots = default_roots();
    }
    match run(&out, max, &roots) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("poc-iconkind: {e}");
            1
        }
    }
}

fn run(out: &Path, max: usize, roots: &[String]) -> Result<(), String> {
    // SAFETY: このスレッドで 1 回だけ初期化する（シェルの呼び出しの前提）。 解放は、プロセスの終了に任せる。
    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    std::fs::create_dir_all(out).map_err(|e| format!("出力先を作れない: {e}"))?;
    let mut files = Vec::new();
    for r in roots {
        let mut part = Vec::new();
        walk(Path::new(r), max, &mut part);
        eprintln!("{r}: {} 件", part.len());
        files.extend(part);
    }
    let mut exts: BTreeMap<String, ExtInfo> = BTreeMap::new();
    let mut per_path_files = 0usize;
    let mut per_path_time = Duration::ZERO;
    let mut failed_path_queries = 0usize;
    for (n, path) in files.iter().enumerate() {
        if n % 500 == 0 {
            eprintln!("{n} / {}", files.len());
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path_text = path.to_string_lossy().into_owned();
        let t = Instant::now();
        let by_path = sys_index(&path_text, 0, 0);
        per_path_time += t.elapsed();
        let Some(by_path) = by_path else {
            failed_path_queries += 1;
            continue;
        };
        let ext = match icon_key(&name, furler_core::index::flags::ItemFlags::EMPTY) {
            IconKey::PerPath => {
                per_path_files += 1;
                continue;
            }
            IconKey::Type(e) => e,
        };
        let info = exts.entry(ext.clone()).or_insert_with(|| classify(&ext));
        info.files += 1;
        let same = info.type_index == Some(by_path);
        match info.decision {
            TypeDecision::PerType if !same => {
                info.mismatches += 1;
                if info.samples.len() < MISMATCH_SAMPLES {
                    info.samples.push((path_text, by_path));
                }
            }
            TypeDecision::PerPath if same => info.per_path_same += 1,
            _ => {}
        }
    }

    let mut ext_csv = String::from(
        "ext,decision,files,mismatches,per_path_same,type_index,default_icon_hr,default_icon,progid_hr,progid,handler,classify_us\n",
    );
    let mut mm_csv = String::from("ext,type_index,path_index,path\n");
    let (mut per_type_exts, mut per_path_exts, mut mismatch_total, mut classify_total) =
        (0, 0, 0, Duration::ZERO);
    let mut failure_codes: BTreeMap<i32, usize> = BTreeMap::new();
    for (ext, i) in &exts {
        match i.decision {
            TypeDecision::PerType => per_type_exts += 1,
            TypeDecision::PerPath => per_path_exts += 1,
        }
        mismatch_total += i.mismatches;
        classify_total += i.classify_time;
        for hr in [i.default_icon_hr, i.progid_hr] {
            if hr != 0 {
                *failure_codes.entry(hr).or_default() += 1;
            }
        }
        let _ = writeln!(
            ext_csv,
            "{},{:?},{},{},{},{},{:#010x},{},{:#010x},{},{:?},{}",
            csv(ext),
            i.decision,
            i.files,
            i.mismatches,
            i.per_path_same,
            i.type_index.map_or(String::new(), |v| v.to_string()),
            i.default_icon_hr,
            csv(&i.default_icon),
            i.progid_hr,
            csv(&i.progid),
            i.handler,
            i.classify_time.as_micros()
        );
        for (p, idx) in &i.samples {
            let _ = writeln!(
                mm_csv,
                "{},{},{idx},{}",
                csv(ext),
                i.type_index.map_or(String::new(), |v| v.to_string()),
                csv(p)
            );
        }
    }
    let mut summary = String::new();
    let _ = writeln!(summary, "roots: {roots:?}");
    let _ = writeln!(
        summary,
        "files: {}（パスの問い合わせの失敗 {failed_path_queries}）",
        files.len()
    );
    let _ = writeln!(summary, "per-path files (icon_key): {per_path_files}");
    let _ = writeln!(
        summary,
        "extensions: {}（PerType {per_type_exts}、PerPath {per_path_exts}）",
        exts.len()
    );
    let _ = writeln!(summary, "mismatches (PerType): {mismatch_total}");
    let _ = writeln!(
        summary,
        "per-path query: total {} ms、{:.1} us/file",
        per_path_time.as_millis(),
        per_path_time.as_secs_f64() * 1e6 / files.len().max(1) as f64
    );
    let _ = writeln!(
        summary,
        "classify + type query: total {} ms、{:.1} us/ext",
        classify_total.as_millis(),
        classify_total.as_secs_f64() * 1e6 / exts.len().max(1) as f64
    );
    let _ = writeln!(summary, "assoc failure hresults: {failure_codes:x?}");
    for (name, text) in [
        ("summary.txt", &summary),
        ("exts.csv", &ext_csv),
        ("mismatches.csv", &mm_csv),
    ] {
        std::fs::write(out.join(name), text).map_err(|e| format!("{name} を書けない: {e}"))?;
    }
    print!("{summary}");
    Ok(())
}
