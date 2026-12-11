//! PoC-01: 変更の適用の費用と、適用中の検索時間。

use crate::args::Args;
use crate::new_report;
use poc_core::index::{ArenaIndex, CaseMode, PathMode, Terms};
use poc_core::stats::{summarize, time_once};
use poc_core::synth::{Corpus, Profile, Rng};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

pub fn run(args: &Args, out_dir: &Path, tag: &str) -> Result<(), String> {
    let count = args.usize("count", 500_000);
    let ops = args.usize("ops", 10_000);
    let path_mode = match args.get("path-mode").unwrap_or("name") {
        "p1" => PathMode::FullPathArena,
        "p2" => PathMode::DirTable,
        _ => PathMode::NameOnly,
    };
    let corpus = Corpus::generate(count, &Profile::default(), 1);
    let mut index = ArenaIndex::build(&corpus, CaseMode::LoweredCopy, path_mode);
    let mut report = new_report("poc01_updates", &format!("PoC-01 変更の適用の費用（{count} 件、{path_mode:?}）"), tag);
    let mut rng = Rng::new(99);
    let dir_span = corpus.dirs.len() as u32;

    report.heading("単発の適用");
    let (ids, add_ms) = time_once(|| (0..ops).map(|i| index.add_file(rng.below(dir_span), &format!("added_{i}.txt"))).collect::<Vec<u32>>());
    report.item(&format!("追加 {ops} 件: {add_ms:.2} ms（{:.2} µs/件）", add_ms * 1e3 / ops as f64));
    let (_, del_ms) = time_once(|| {
        for id in &ids {
            index.delete_file(*id);
        }
    });
    report.item(&format!("削除 {ops} 件: {del_ms:.2} ms"));
    let target = index.largest_subtree_dir();
    let files = index.files_under(target);
    let (affected, rename_ms) = time_once(|| index.rename_dir(target, "RenamedDir"));
    report.item(&format!("配下 {files} 件（ディレクトリ {affected} 個）のフォルダーの名前変更: {rename_ms:.2} ms"));

    report.heading("適用中の検索時間（検索語 re、スレッド 1）");
    let shared = Arc::new(RwLock::new(index));
    let mut rows = Vec::new();
    for batch in [0usize, 1, 100, 10_000] {
        let (summary, applied) = concurrent_run(&shared, batch, Duration::from_secs(3));
        rows.push(vec![
            if batch == 0 { "適用なし".to_string() } else { format!("{batch} 件ずつ適用") },
            applied.to_string(), format!("{:.3}", summary.median_ms), format!("{:.3}", summary.p95_ms),
            format!("{:.3}", summary.p99_ms), format!("{:.3}", summary.max_ms), summary.count.to_string(),
        ]);
    }
    report.table(&["適用", "適用した件数", "中央値 ms", "p95 ms", "p99 ms", "最大 ms", "検索回数"], &rows);
    report.line("書き込みの間は読み取りが待たされる（RwLock）。最大値が、適用の 1 回分の停止時間の目安になる。");
    report.finish(Some(out_dir));
    Ok(())
}

/// 検索を繰り返す読み取りと、`batch` 件ずつ追加する書き込みを、同時に動かす。
fn concurrent_run(shared: &Arc<RwLock<ArenaIndex>>, batch: usize, duration: Duration) -> (poc_core::stats::Summary, usize) {
    let stop = Arc::new(AtomicBool::new(false));
    let applied = Arc::new(AtomicUsize::new(0));
    let writer = (batch > 0).then(|| {
        let (shared, stop, applied) = (Arc::clone(shared), Arc::clone(&stop), Arc::clone(&applied));
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let mut index = shared.write().expect("書き込みのロック");
                for i in 0..batch {
                    index.add_file(0, &format!("concurrent_{i}.txt"));
                }
                applied.fetch_add(batch, Ordering::Relaxed);
                drop(index);
                std::thread::yield_now();
            }
        })
    });
    let terms = Terms::parse("re");
    let mut samples = Vec::new();
    let end = Instant::now() + duration;
    while Instant::now() < end {
        let start = Instant::now();
        let guard = shared.read().expect("読み取りのロック");
        let _ = guard.search_names(&terms, 1).len();
        drop(guard);
        samples.push(start.elapsed());
    }
    stop.store(true, Ordering::Relaxed);
    if let Some(w) = writer {
        let _ = w.join();
    }
    (summarize(&samples), applied.load(Ordering::Relaxed))
}
