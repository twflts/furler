//! 測定値の統計。

use std::time::{Duration, Instant};

/// 測定値（ミリ秒）の要約。
#[derive(Debug, Clone, Copy, Default)]
pub struct Summary {
    pub count: usize,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub mean_ms: f64,
}

impl Summary {
    /// 1 行の表示にする。
    pub fn short(&self) -> String {
        format!(
            "中央値 {:.3} / p95 {:.3} / p99 {:.3} / 最大 {:.3} ms (n={})",
            self.median_ms, self.p95_ms, self.p99_ms, self.max_ms, self.count
        )
    }
}

/// 所要時間の列から、中央値と百分位数を求める。
///
/// Args:
///     samples: 測定した所要時間。空でもよい。
///
/// Returns:
///     ミリ秒の要約。空のときはすべて 0。
pub fn summarize(samples: &[Duration]) -> Summary {
    if samples.is_empty() {
        return Summary::default();
    }
    let mut ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1e3).collect();
    ms.sort_by(|a, b| a.total_cmp(b));
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
    Summary {
        count: ms.len(),
        median_ms: at(0.5),
        p95_ms: at(0.95),
        p99_ms: at(0.99),
        max_ms: *ms.last().unwrap(),
        mean_ms: ms.iter().sum::<f64>() / ms.len() as f64,
    }
}

/// 処理を繰り返し、各回の所要時間を返す。
///
/// Args:
///     iterations: 繰り返す回数。
///     work: 測定する処理。
pub fn time_each<F: FnMut()>(iterations: usize, mut work: F) -> Vec<Duration> {
    (0..iterations)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .collect()
}

/// 1 回の処理の所要時間（ミリ秒）を測る。
pub fn time_once<T>(work: impl FnOnce() -> T) -> (T, f64) {
    let start = Instant::now();
    let value = work();
    (value, start.elapsed().as_secs_f64() * 1e3)
}

/// バイト数を、人が読める形にする。
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}
