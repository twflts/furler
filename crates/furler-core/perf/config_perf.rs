//! 設定ファイルの読み込みの性能（全体レビュー CFG-12 の測定。 報告書の予算は 10 ms）。
//!
//! 既定の設定ファイル（`default_config.toml`）を、`parse`（TOML の解析と、書かれた順の記録）に通した時間の中央値を測る。
//!
//! 時間の測定は、最適化したビルドでだけ意味がある。 通常の `cargo test` では実行しない（`#[ignore]`）。
//! 実行: `cargo test -p furler-core --release --test config_perf -- --ignored --nocapture`

// 測定の結果を、`--nocapture` で表示するため、標準出力に書く。
#![allow(clippy::print_stdout)]

use furler_core::common::config_read::{ConfigLoad, parse};
use furler_core::common::default_config::DEFAULT_CONFIG_TEXT;
use furler_core::common::diag::DiagBag;
use std::time::{Duration, Instant};

const RUNS: usize = 201;

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

#[test]
#[ignore = "性能の測定。 --release で、--ignored を付けて実行する"]
fn parse_time_of_the_default_config() {
    let times = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            let mut bag = DiagBag::new();
            let loaded = parse(DEFAULT_CONFIG_TEXT.as_bytes(), &mut bag);
            let elapsed = start.elapsed();
            assert!(matches!(loaded, ConfigLoad::Loaded(_)));
            elapsed
        })
        .collect();
    println!(
        "parse(default_config.toml, {} bytes): {:?}",
        DEFAULT_CONFIG_TEXT.len(),
        median(times)
    );
}
