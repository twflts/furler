//! PoC-01: 索引と検索の性能。

use crate::args::Args;
use crate::new_report;
use poc_core::index::{rank_top, ArenaIndex, CaseMode, Hist, PathMode, Terms, Utf16Index};
use poc_core::mem;
use poc_core::stats::{human_bytes, summarize, time_once};
use poc_core::synth::{Corpus, Profile};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

const QUERIES: &[(&str, &str)] = &[
    ("1 文字 ASCII", "a"),
    ("1 文字 日本語", "あ"),
    ("2 文字", "re"),
    ("3 文字", "rep"),
    ("6 文字", "report"),
    ("2 語 AND", "re po"),
    ("3 語 AND", "re po 20"),
    ("一致なし", "zzqxj"),
    ("半数が一致", "e"),
    ("全角の英字", "ＡＢＣ"),
    ("大文字混在", "REPORT"),
];

/// 1 つの検索を繰り返して測る。1 回が長いときは回数を減らす。
fn measure<F: FnMut() -> usize>(max_iterations: usize, budget_ms: f64, mut run: F) -> (poc_core::stats::Summary, usize) {
    let start = Instant::now();
    let hits = run();
    let first = start.elapsed();
    let n = if first.as_secs_f64() * 1e3 <= 0.0 {
        max_iterations
    } else {
        ((budget_ms / (first.as_secs_f64() * 1e3)) as usize).clamp(5, max_iterations)
    };
    let mut samples: Vec<Duration> = vec![first];
    for _ in 1..n {
        let s = Instant::now();
        run();
        samples.push(s.elapsed());
    }
    (summarize(&samples), hits)
}

pub fn run(args: &Args, out_dir: &Path, tag: &str) -> Result<(), String> {
    let count = args.usize("count", 500_000);
    let iterations = args.usize("iterations", 200);
    let seed = args.usize("seed", 1) as u64;
    let threads: Vec<usize> = args.list("threads", &["1", "2", "4", "8"]).iter().filter_map(|t| t.parse().ok()).collect();
    let variants = args.list("variants", &["a", "b", "c", "p1", "p2"]);
    let indexes = args.usize("indexes", 1);
    let profile = match args.get("profile") {
        Some(path) => Profile::load(Path::new(path)).map_err(|e| format!("プロファイルを読めない: {e}"))?,
        None => Profile::default(),
    };
    let mut report = new_report("poc01", &format!("PoC-01 索引と検索の性能（{count} 件）"), tag);
    report.heading("データ");
    let (corpus, gen_ms) = time_once(|| Corpus::generate(count, &profile, seed));
    report.item(&format!("件数: {count}、ディレクトリ: {}、名前の合計: {}", corpus.dirs.len(), human_bytes(corpus.name_bytes() as u64)));
    report.item(&format!("合成の時間: {gen_ms:.0} ms、乱数の種: {seed}"));
    report.item(&format!("日本語の名前の比率（設定）: {}‰", profile.japanese_per_mille));

    let mut build_rows: Vec<Vec<String>> = Vec::new();
    let mut search_rows: Vec<Vec<String>> = Vec::new();
    for variant in &variants {
        let before = mem::usage().current;
        let t = Instant::now();
        // 構築した索引を使う検索を、構成ごとにまとめて実行する。
        match variant.as_str() {
            "a" | "b" | "p1" | "p2" => {
                let (case_mode, path_mode) = match variant.as_str() {
                    "a" => (CaseMode::FoldOnTheFly, PathMode::NameOnly),
                    "b" => (CaseMode::LoweredCopy, PathMode::NameOnly),
                    "p1" => (CaseMode::LoweredCopy, PathMode::FullPathArena),
                    _ => (CaseMode::LoweredCopy, PathMode::DirTable),
                };
                let index = ArenaIndex::build(&corpus, case_mode, path_mode);
                let build_ms = t.elapsed().as_secs_f64() * 1e3;
                let delta = mem::usage().current.saturating_sub(before);
                build_rows.push(vec![
                    label(variant), format!("{build_ms:.0} ms"), human_bytes(index.memory_bytes() as u64),
                    human_bytes(delta), format!("{:.1} B", index.memory_bytes() as f64 / count as f64),
                ]);
                let by_path = path_mode != PathMode::NameOnly;
                for (name, q) in QUERIES {
                    let terms = Terms::parse(q);
                    let (s, hits) = measure(iterations, 1500.0, || {
                        if by_path { index.search_paths(&terms, 1).len() } else { index.search_names(&terms, 1).len() }
                    });
                    search_rows.push(vec![label(variant), format!("{name}（{q}）"), hits.to_string(), format!("{:.3}", s.median_ms), format!("{:.3}", s.p95_ms), format!("{:.3}", s.p99_ms), format!("{:.3}", s.max_ms)]);
                }
                if variant == "b" || (variants.len() == 1 && variant == "a") {
                    extra_for_arena(&mut report, &index, &threads, iterations);
                }
            }
            "c" => {
                let index = Utf16Index::build(&corpus);
                let build_ms = t.elapsed().as_secs_f64() * 1e3;
                let delta = mem::usage().current.saturating_sub(before);
                build_rows.push(vec![
                    label(variant), format!("{build_ms:.0} ms"), human_bytes(index.memory_bytes() as u64),
                    human_bytes(delta), format!("{:.1} B", index.memory_bytes() as f64 / count as f64),
                ]);
                for (name, q) in QUERIES {
                    let terms = Terms::parse(q);
                    let (s, hits) = measure(iterations, 1500.0, || index.search_names(&terms, 1).len());
                    search_rows.push(vec![label(variant), format!("{name}（{q}）"), hits.to_string(), format!("{:.3}", s.median_ms), format!("{:.3}", s.p95_ms), format!("{:.3}", s.p99_ms), format!("{:.3}", s.max_ms)]);
                }
            }
            other => return Err(format!("未知の構成: {other}")),
        }
    }
    report.heading("構築");
    report.table(&["構成", "構築時間", "索引の概算", "常駐の増分", "1 件あたり"], &build_rows);
    report.line("常駐の増分は、割り当て済みの領域が戻らないため、後の構成ほど過小になりうる。索引の概算を主に見る。");
    report.heading("検索時間（スレッド 1、名前または P1/P2 はパス）");
    report.table(&["構成", "検索語", "一致数", "中央値 ms", "p95 ms", "p99 ms", "最大 ms"], &search_rows);
    if indexes > 1 {
        multi_index(&mut report, &profile, count, indexes, seed);
    }
    let usage = mem::usage();
    report.heading("プロセス全体");
    report.item(&format!("常駐のピーク: {}（合成データ自体を含む）", human_bytes(usage.peak)));
    report.finish(Some(out_dir));
    Ok(())
}

fn label(v: &str) -> String {
    match v {
        "a" => "A: UTF-8 畳み込み",
        "b" => "B: UTF-8 小文字の複製",
        "c" => "C: UTF-16 畳み込み",
        "p1" => "P1: パス連結（B 基盤）",
        "p2" => "P2: ディレクトリ表（B 基盤）",
        other => other,
    }
    .to_string()
}

/// 絞り込み、スレッド、上位の整列を測る。
fn extra_for_arena(report: &mut poc_core::report::Report, index: &ArenaIndex, threads: &[usize], iterations: usize) {
    report.heading("スレッド数による検索時間（構成 B、中央値 ms）");
    let mut rows = Vec::new();
    for q in ["a", "re", "report", "re po"] {
        let terms = Terms::parse(q);
        let mut row = vec![format!("{q}")];
        for &t in threads {
            let (s, _) = measure(iterations, 1000.0, || index.search_names(&terms, t).len());
            row.push(format!("{:.3}", s.median_ms));
        }
        rows.push(row);
    }
    let heads: Vec<String> = std::iter::once("検索語".to_string()).chain(threads.iter().map(|t| format!("{t} スレッド"))).collect();
    let heads_ref: Vec<&str> = heads.iter().map(String::as_str).collect();
    report.table(&heads_ref, &rows);

    report.heading("前回の結果からの絞り込み（構成 B、スレッド 1、中央値 ms）");
    let steps = ["f", "fi", "fir", "fire"];
    let mut rows = Vec::new();
    let mut previous = index.search_names(&Terms::parse(steps[0]), 1);
    for step in &steps[1..] {
        let terms = Terms::parse(step);
        let (full, hits) = measure(iterations, 1000.0, || index.search_names(&terms, 1).len());
        let prev = previous.clone();
        let (refined, _) = measure(iterations, 1000.0, || index.refine_names(&prev, &terms).len());
        rows.push(vec![step.to_string(), prev.len().to_string(), hits.to_string(), format!("{:.3}", full.median_ms), format!("{:.3}", refined.median_ms), format!("{:.1}x", full.median_ms / refined.median_ms.max(1e-6))]);
        previous = index.search_names(&terms, 1);
    }
    report.table(&["検索語", "前回の件数", "一致数", "全体 ms", "絞り込み ms", "比"], &rows);

    report.heading("上位 1,000 件の選択と整列（中央値 ms）");
    let mut history: HashMap<u32, Hist> = HashMap::new();
    for i in 0..10_000u32 {
        history.insert((i * 37) % index.len() as u32, Hist { count: i % 50 + 1, last: u64::from(i) });
    }
    let empty: HashMap<u32, Hist> = HashMap::new();
    let mut rows = Vec::new();
    for q in ["a", "re", "report"] {
        let hits = index.search_names(&Terms::parse(q), 1);
        let (without, _) = measure(iterations.min(50), 1000.0, || rank_top(index, &hits, &empty, 1000).len());
        let (with, _) = measure(iterations.min(50), 1000.0, || rank_top(index, &hits, &history, 1000).len());
        rows.push(vec![q.to_string(), hits.len().to_string(), format!("{:.3}", without.median_ms), format!("{:.3}", with.median_ms)]);
    }
    report.table(&["検索語", "一致数", "履歴なし ms", "履歴 1 万件 ms"], &rows);
}

/// 複数のインデックスの同時保持。
fn multi_index(report: &mut poc_core::report::Report, profile: &Profile, count: usize, k: usize, seed: u64) {
    report.heading(&format!("複数のインデックスの同時保持（{k} 個、構成 B）"));
    let before = mem::usage().current;
    let mut set = Vec::new();
    for i in 0..k {
        let corpus = Corpus::generate(count, profile, seed + 100 + i as u64);
        set.push(ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::NameOnly));
    }
    let total: usize = set.iter().map(ArenaIndex::memory_bytes).sum();
    let terms = Terms::parse("re");
    let (s, hits) = measure(50, 2000.0, || set.iter().map(|ix| ix.search_names(&terms, 1).len()).sum());
    report.item(&format!("索引の概算の合計: {}、常駐の増分（合成データを含む）: {}", human_bytes(total as u64), human_bytes(mem::usage().current.saturating_sub(before))));
    report.item(&format!("全インデックスを順に検索（re）: 一致 {hits} 件、{}", s.short()));
}
