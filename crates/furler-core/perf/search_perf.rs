//! 検索の性能（`nfr/3.5`。 全体レビュー SRCH-11〜14 の測定）。
//!
//! 合成した 50 万件（5 万ディレクトリ × 10 ファイル）の索引で、`Searcher::run` の時間（中央値）を、場面ごとに測る。
//! 場面: 空の検索語、1 文字、まれな語、パスを対象にした部分一致、ワイルドカード、絞り込み、履歴 1 万件。
//!
//! 時間の測定は、最適化したビルドでだけ意味がある。 通常の `cargo test` では実行しない（`#[ignore]`）。
//! 実行: `cargo test -p furler-core --release --test search_perf -- --ignored --nocapture`

// 測定の結果を、`--nocapture` で表示するため、標準出力に書く。
#![allow(clippy::print_stdout)]

use furler_core::common::diag::DiagBag;
use furler_core::index::config::{IndexConfig, IndexConfigSet, SearchTarget};
use furler_core::index::event::{
    Attrs, ChangeEvent, EntryKind, EventPath, ListError, Lister, Probe, RawEntry,
};
use furler_core::index::set::IndexSet;
use furler_core::rules::definition::{Definition, MatchTarget, Options};
use furler_core::search::config::SearchConfig;
use furler_core::search::engine::{SearchOutcome, SearchRequest, Searcher};
use furler_core::search::mode::{KindFilter, Mode};
use furler_core::search::rank::{HistoryRanks, NoHistory};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const DIRS: usize = 50_000;
const FILES_PER_DIR: usize = 10;
const HISTORY_ENTRIES: usize = 10_000;
/// 1 つの場面で、測る回数（中央値を取る）。
const RUNS: usize = 9;

/// `C:\r` の直下に `d00000`〜、各ディレクトリに `item_00_<番号>_data.txt` を並べる、合成の列挙。
struct Synthetic;

impl Lister for Synthetic {
    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
        let entry = |name: String, kind| RawEntry {
            name,
            exact: None,
            kind,
            attrs: Attrs::default(),
        };
        if dir == "C:\\r" {
            for d in 0..DIRS {
                out.push(entry(format!("d{d:05}"), EntryKind::Dir));
            }
        } else if let Some(d) = dir.strip_prefix("C:\\r\\d") {
            for f in 0..FILES_PER_DIR {
                out.push(entry(format!("item_{f:02}_{d}_data.txt"), EntryKind::File));
            }
        }
        Ok(())
    }
}

fn build(target: SearchTarget) -> IndexSet {
    let def = Definition::new(
        "C:\\r".to_string(),
        MatchTarget::Name,
        vec![],
        vec![],
        Options::default(),
        "perf".to_string(),
    );
    let set = IndexSet::new(&IndexConfigSet {
        indexes: vec![IndexConfig {
            name: "P".into(),
            search_target: target,
            definitions: vec![def],
        }],
        default: 0,
    });
    let _ = set.populate(0, &mut Synthetic, &mut DiagBag::new());
    set
}

/// 合成の履歴。 実在するパスを、`HISTORY_ENTRIES` 件。
struct SyntheticHistory;

impl HistoryRanks for SyntheticHistory {
    fn generation(&self) -> u64 {
        1
    }

    fn entries(&self) -> Vec<(String, u64)> {
        (0..HISTORY_ENTRIES)
            .map(|i| {
                let d = i * 5 % DIRS;
                (
                    format!(
                        "C:\\r\\d{d:05}\\item_{:02}_{d:05}_data.txt",
                        i % FILES_PER_DIR
                    ),
                    (HISTORY_ENTRIES - i) as u64,
                )
            })
            .collect()
    }
}

fn request(seq: u64, raw: &str, mode: Mode) -> SearchRequest {
    SearchRequest {
        seq,
        index: 0,
        mode,
        raw: raw.to_string(),
        kind: KindFilter::All,
    }
}

fn total_of(outcome: Option<SearchOutcome>) -> u64 {
    match outcome {
        Some(SearchOutcome::Done(rs)) => rs.total,
        other => panic!("完了しなかった: {other:?}"),
    }
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

/// 1 回の検索（絞り込みの状態なし）を測る。 履歴の解決は、最初の 1 回（測らない）で済ませ、解決済みの状態で測る
/// （実際の使い方。 履歴の解決は、履歴か索引が変わったときだけ起きる）。
fn measure(set: &IndexSet, history: &dyn HistoryRanks, raw: &str, mode: Mode) -> (Duration, u64) {
    let cancel = AtomicBool::new(false);
    let mut searcher = Searcher::new(SearchConfig::default());
    let _ = searcher.run(set, history, &request(0, raw, mode), &cancel);
    let mut total = 0;
    let times = (0..RUNS)
        .map(|i| {
            // 設定の差し替えは、絞り込みの状態だけを捨てる（履歴の解決は残る）。 毎回、全体を走査する。
            searcher.set_config(SearchConfig::default());
            let start = Instant::now();
            total = total_of(searcher.run(set, history, &request(i as u64, raw, mode), &cancel));
            start.elapsed()
        })
        .collect();
    (median(times), total)
}

/// 絞り込みの 2 回目（`first` の後に `second`）の時間。 `first` は、毎回、新しい `Searcher` で行う。
fn measure_refine(set: &IndexSet, first: &str, second: &str) -> (Duration, u64) {
    let cancel = AtomicBool::new(false);
    let mut total = 0;
    let times = (0..RUNS)
        .map(|i| {
            let mut s = Searcher::new(SearchConfig::default());
            let _ = s.run(
                set,
                &NoHistory,
                &request(0, first, Mode::Substring),
                &cancel,
            );
            let start = Instant::now();
            total = total_of(s.run(
                set,
                &NoHistory,
                &request(1, second, Mode::Substring),
                &cancel,
            ));
            assert!(
                s.refined_runs() > 0,
                "絞り込みの経路を通っていない（{i} 回目）"
            );
            start.elapsed()
        })
        .collect();
    (median(times), total)
}

/// 1 件の追加の直後の検索の時間（履歴 1 万件の再解決を含む。 全体レビュー SRCH-13）。 追加のたびに、版の `len` が増える。
fn measure_after_one_addition(
    set: &IndexSet,
    history: &dyn HistoryRanks,
    raw: &str,
) -> (Duration, u64) {
    struct FileProbe;
    impl Probe for FileProbe {
        fn probe(&mut self, _path: &str) -> Option<(EntryKind, Attrs)> {
            Some((EntryKind::File, Attrs::default()))
        }
    }
    let cancel = AtomicBool::new(false);
    let mut searcher = Searcher::new(SearchConfig::default());
    let _ = searcher.run(set, history, &request(0, raw, Mode::Substring), &cancel);
    let mut total = 0;
    let times = (0..RUNS)
        .map(|i| {
            let added = ChangeEvent::Added {
                path: EventPath::new(format!("C:\\r\\d00000\\new_{i}_data.txt")),
                kind: Some(EntryKind::File),
                attrs: Attrs::default(),
            };
            let _ = set.apply(&[added], &mut FileProbe, &mut DiagBag::new());
            searcher.set_config(SearchConfig::default());
            let start = Instant::now();
            total =
                total_of(searcher.run(set, history, &request(1, raw, Mode::Substring), &cancel));
            start.elapsed()
        })
        .collect();
    (median(times), total)
}

fn report(label: &str, (time, total): (Duration, u64)) {
    println!(
        "{label:<44} {:>8.2} ms  hits={total}",
        time.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "性能の測定。 --release で、--ignored を付けて実行する"]
fn search_time_of_500k_items() {
    let name_set = build(SearchTarget::Name);
    let path_set = build(SearchTarget::Path);
    println!("items = {}", DIRS * FILES_PER_DIR + DIRS);
    println!("-- 名前を対象（履歴なし）");
    report(
        "empty query",
        measure(&name_set, &NoHistory, "", Mode::Substring),
    );
    report(
        "1 char 'a'",
        measure(&name_set, &NoHistory, "a", Mode::Substring),
    );
    report(
        "rare '_04999_'",
        measure(&name_set, &NoHistory, "_04999_", Mode::Substring),
    );
    report(
        "2 terms 'item_03 _0123'",
        measure(&name_set, &NoHistory, "item_03 _0123", Mode::Substring),
    );
    println!("-- 名前を対象（履歴 {HISTORY_ENTRIES} 件）");
    report(
        "empty query",
        measure(&name_set, &SyntheticHistory, "", Mode::Substring),
    );
    report(
        "1 char 'a'",
        measure(&name_set, &SyntheticHistory, "a", Mode::Substring),
    );
    report(
        "rare '_04999_'",
        measure(&name_set, &SyntheticHistory, "_04999_", Mode::Substring),
    );
    report(
        "rare '_04999_' right after 1 addition",
        measure_after_one_addition(&name_set, &SyntheticHistory, "_04999_"),
    );
    println!("-- パスを対象");
    report(
        "substring 'd0123'",
        measure(&path_set, &NoHistory, "d0123", Mode::Substring),
    );
    report(
        "substring 'r\\d0123'",
        measure(&path_set, &NoHistory, "r\\d0123", Mode::Substring),
    );
    report(
        "wildcard '*\\d0123*'",
        measure(&path_set, &NoHistory, "*\\d0123*", Mode::Wildcard),
    );
    println!("-- 絞り込み（2 回目の時間）");
    report(
        "name: '_049' -> '_0499'",
        measure_refine(&name_set, "_049", "_0499"),
    );
    report(
        "path: '_049' -> '_0499'",
        measure_refine(&path_set, "_049", "_0499"),
    );
}
