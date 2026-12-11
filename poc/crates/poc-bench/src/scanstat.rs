//! 実際のファイル名の分布の集計。個人を特定する情報（名前、パス）は出力しない。

use crate::args::Args;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Default)]
struct Stats {
    files: u64,
    dirs: u64,
    name_len: Vec<u32>,
    japanese: u64,
    depth_max: u32,
    depth_hist: HashMap<u32, u64>,
    ext: HashMap<String, u64>,
    unreadable: u64,
}

fn walk(dir: &Path, depth: u32, stats: &mut Stats) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        stats.unreadable += 1;
        return;
    };
    stats.dirs += 1;
    stats.depth_max = stats.depth_max.max(depth);
    *stats.depth_hist.entry(depth).or_default() += 1;
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            subdirs.push(entry.path());
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        stats.files += 1;
        stats.name_len.push(name.len() as u32);
        if name.chars().any(|c| c as u32 >= 0x3000) {
            stats.japanese += 1;
        }
        if let Some((_, ext)) = name.rsplit_once('.') {
            if !ext.is_empty() && ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
                *stats.ext.entry(ext.to_ascii_lowercase()).or_default() += 1;
            }
        }
    }
    for sub in subdirs {
        walk(&sub, depth + 1, stats);
    }
}

pub fn run(args: &Args) -> Result<(), String> {
    let roots: Vec<&String> = args.positional.iter().skip(1).collect();
    if roots.is_empty() {
        return Err("集計するフォルダーを指定する".to_string());
    }
    let mut stats = Stats::default();
    let start = Instant::now();
    for root in &roots {
        walk(Path::new(root), 0, &mut stats);
    }
    let secs = start.elapsed().as_secs_f64();
    stats.name_len.sort_unstable();
    let pct = |q: f64| stats.name_len.get(((stats.name_len.len().max(1) - 1) as f64 * q) as usize).copied().unwrap_or(0);
    println!("# scanstat の結果（名前とパスは含まない）");
    println!("ファイル数: {}、フォルダー数: {}、読めなかったフォルダー: {}", stats.files, stats.dirs, stats.unreadable);
    println!("走査の時間: {secs:.2} 秒（{:.0} 件/秒）", stats.files as f64 / secs.max(1e-9));
    println!("名前の長さ（UTF-8 バイト）: 中央値 {}、p95 {}、最大 {}", pct(0.5), pct(0.95), pct(1.0));
    println!("日本語を含む名前の比率: {:.1}%", stats.japanese as f64 * 100.0 / stats.files.max(1) as f64);
    println!("フォルダーあたりのファイル数: {:.1}、最大の深さ: {}", stats.files as f64 / stats.dirs.max(1) as f64, stats.depth_max);
    let mut exts: Vec<(&String, &u64)> = stats.ext.iter().collect();
    exts.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    println!("拡張子の上位:");
    for (e, n) in exts.iter().take(15) {
        println!("  {e}: {n}");
    }
    if let Some(path) = args.get("profile-out") {
        let mut text = String::new();
        text.push_str(&format!("japanese_per_mille={}\n", stats.japanese * 1000 / stats.files.max(1)));
        text.push_str(&format!("avg_files_per_dir={}\n", (stats.files / stats.dirs.max(1)).max(1)));
        text.push_str(&format!("max_depth={}\n", stats.depth_max.clamp(2, 20)));
        for (e, n) in exts.iter().take(20) {
            text.push_str(&format!("ext.{e}={}\n", (**n * 1000 / stats.files.max(1)).max(1)));
        }
        std::fs::write(path, text).map_err(|e| e.to_string())?;
        println!("プロファイルを保存した: {path}（`poc-bench index --profile` で使う）");
    }
    Ok(())
}
