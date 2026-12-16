//! 差分走査の性能（`watcher-scanner/3.4`。 全体レビュー IDX-03 / WATCH-07 の測定）。
//!
//! 差分走査の途中で、索引の圧縮（`compact_if_needed`）が起きると、以降の `children_of` が、ディレクトリごとに、
//! 全項目の一覧を作り直す（`O(N)`）。 全体で `O(D * N)` に退化するかを、ディレクトリ数（D）を 4 倍にして、時間の比で確かめる
//! （線形なら約 4 倍、二乗なら約 16 倍）。
//!
//! 時間の測定は、最適化したビルドでだけ意味がある。 通常の `cargo test` では実行しない（`#[ignore]`）。
//! 実行: `cargo test -p furler-core --release --test index_perf -- --ignored --nocapture`

// 測定の結果を、`--nocapture` で表示するため、標準出力に書く。
#![allow(clippy::print_stdout)]

use furler_core::common::diag::DiagBag;
use furler_core::index::config::{IndexConfig, IndexConfigSet, SearchTarget};
use furler_core::index::event::{Attrs, EntryKind};
use furler_core::index::memtree::MemTree;
use furler_core::index::set::IndexSet;
use furler_core::rules::definition::{Definition, MatchTarget, Options};
use furler_core::watch::runner::run_request;
use furler_core::watch::scan::ScanRequest;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// 1 ディレクトリの、ファイルの数。
const FILES_PER_DIR: usize = 10;

fn path(dir: usize, file: usize) -> String {
    format!("C:\\r\\d{dir:06}\\f{file:03}.txt")
}

fn tree_of(dirs: usize) -> MemTree {
    let mut tree = MemTree::new();
    for d in 0..dirs {
        for f in 0..FILES_PER_DIR {
            tree.add(&path(d, f), EntryKind::File, Attrs::default());
        }
    }
    tree
}

fn set_for_root() -> IndexSet {
    let def = Definition::new(
        "C:\\r".to_string(),
        MatchTarget::Name,
        vec![],
        vec![],
        Options::default(),
        "perf".to_string(),
    );
    IndexSet::new(&IndexConfigSet {
        indexes: vec![IndexConfig {
            name: "P".into(),
            search_target: SearchTarget::Name,
            definitions: vec![def],
        }],
        default: 0,
    })
}

fn run(set: &IndexSet, tree: &MemTree, req: &ScanRequest) -> Duration {
    let (mut lister, mut probe) = (tree.clone(), tree.clone());
    let cancel = AtomicBool::new(false);
    let mut bag = DiagBag::new();
    let start = Instant::now();
    let _ = run_request(set, req, &mut lister, &mut probe, &cancel, &mut bag);
    start.elapsed()
}

/// ディレクトリ数 `dirs` の木で、先頭の半分のディレクトリのファイルを消してから、差分走査の時間を測る。
/// 消した数が、圧縮の条件（1 万件以上、4 分の 1 以上）を満たし、走査の途中で、圧縮が起きる。
fn diff_scan_after_deleting_half(dirs: usize) -> Duration {
    let mut tree = tree_of(dirs);
    let set = set_for_root();
    let _ = run(&set, &tree, &ScanRequest::FullBuild { index: 0 });
    for d in 0..dirs / 2 {
        for f in 0..FILES_PER_DIR {
            tree.remove(&path(d, f));
        }
    }
    run(&set, &tree, &ScanRequest::DiffScan { index: 0 })
}

#[test]
#[ignore = "性能の測定。 --release で、--ignored を付けて実行する"]
fn diff_scan_time_grows_linearly_with_the_directory_count() {
    let sizes = [4_000usize, 8_000, 16_000];
    let mut times = Vec::new();
    for dirs in sizes {
        let t = diff_scan_after_deleting_half(dirs);
        println!(
            "diff_scan dirs={dirs} files={} time={:.0} ms",
            dirs * FILES_PER_DIR,
            t.as_secs_f64() * 1000.0
        );
        times.push(t.as_secs_f64());
    }
    // 最小と最大（4 倍の大きさ）の時間の比。 線形なら約 4、二乗なら約 16。 9 を超えたら、退化とみなす。
    // 修正の前の実測（2026-12-16）: 87、284、1,073 ms（比 12.3）。 修正の後: 24、43、117 ms（比 4.9）。
    let ratio = times[times.len() - 1] / times[0];
    println!("ratio (size x4) = {ratio:.1}");
    assert!(
        ratio < 9.0,
        "差分走査の時間が、二乗に近く増える: 比 {ratio:.1}"
    );
}

/// 変更が 0 件の差分走査の時間（50 万ファイル、5 万ディレクトリ）。 全体レビュー WATCH-15 の測定。
/// 列挙は、メモリ上の木（`MemTree`）のため、実際のファイル システムの I/O は含まない。 CPU の時間だけを測る。
#[test]
#[ignore = "性能の測定。 --release で、--ignored を付けて実行する"]
fn diff_scan_of_500k_items_without_changes() {
    let dirs = 50_000;
    let tree = tree_of(dirs);
    let set = set_for_root();
    let build = run(&set, &tree, &ScanRequest::FullBuild { index: 0 });
    let times: Vec<Duration> = (0..3)
        .map(|_| run(&set, &tree, &ScanRequest::DiffScan { index: 0 }))
        .collect();
    println!(
        "full_build files={} time={:.0} ms",
        dirs * FILES_PER_DIR,
        build.as_secs_f64() * 1000.0
    );
    for t in &times {
        println!(
            "diff_scan (no change) time={:.0} ms",
            t.as_secs_f64() * 1000.0
        );
    }
}
