//! 順位の値（`history-ranking/2.2`〜`2.4`、`3.4`）。
//!
//! 値は、`(1 + ln(1 + count)) / (1 + age / H) × SCALE` を整数にしたものである。 `age` は `max(0, now - last)` の秒数、
//! `H` は 30 日。 実行回数が多いほど、最終実行が新しいほど、値が大きい（減衰が、べき乗の形で、0 に飽和しない）。
//! 値は、履歴にある項目の間の順序だけに使う。 絶対値に、意味はない。

/// 減衰の半減に近い時間 `H`（秒）。 30 日。
pub const HALF_LIFE_SECS: f64 = 2_592_000.0;
/// 整数にするときの倍率。 100 年の範囲で、1 秒の差と、実行回数 1 の差が、整数の値の違いとして残る大きさ。
pub const SCALE: f64 = 1e15;

/// 順位の値。 `now < last`（未来の日時、時計の戻り）は、経過時間 0 にする。
#[must_use]
pub fn score(count: u32, last: i64, now: i64) -> u64 {
    let age = now.saturating_sub(last).max(0) as f64;
    let raw = (1.0 + (1.0 + f64::from(count)).ln()) / (1.0 + age / HALF_LIFE_SECS);
    (raw * SCALE) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    const YEAR: i64 = 365 * 24 * 3600;
    const NOW: i64 = 1_800_000_000;

    #[test]
    fn history_ranking_2_3_more_executions_strictly_raise_the_score_for_any_age() {
        for age in [
            0,
            1,
            60,
            3600,
            86_400,
            30 * 86_400,
            YEAR,
            10 * YEAR,
            100 * YEAR,
        ] {
            let last = NOW - age;
            let mut prev = score(1, last, NOW);
            for c in [2u32, 3, 5, 10, 100, 1_000, 100_000, 10_000_000] {
                let s = score(c, last, NOW);
                assert!(s > prev, "count {c} age {age}: {s} <= {prev}");
                prev = s;
            }
            // 隣り合う回数の差も、保たれる。
            for c in [1u32, 2, 9, 99, 999, 12_345] {
                assert!(
                    score(c + 1, last, NOW) > score(c, last, NOW),
                    "count {c} age {age}"
                );
            }
        }
    }

    #[test]
    fn history_ranking_2_4_more_recent_execution_strictly_raises_the_score_within_100_years() {
        for count in [1u32, 2, 10, 1_000, 1_000_000] {
            let mut ages: Vec<i64> = (0..200).collect();
            ages.extend([
                300,
                1000,
                3600,
                86_400,
                7 * 86_400,
                30 * 86_400,
                YEAR,
                5 * YEAR,
                50 * YEAR,
                100 * YEAR - 2,
                100 * YEAR - 1,
                100 * YEAR,
            ]);
            let mut prev = u64::MAX;
            for age in ages {
                let s = score(count, NOW - age, NOW);
                assert!(s < prev, "count {count} age {age}: {s} !< {prev}");
                prev = s;
            }
        }
    }

    #[test]
    fn history_ranking_2_4_adjacent_seconds_are_distinguished_at_every_scale() {
        for count in [1u32, 50] {
            for age in [
                0i64,
                1,
                100,
                86_400,
                30 * 86_400,
                YEAR,
                20 * YEAR,
                100 * YEAR - 1,
            ] {
                assert!(
                    score(count, NOW - age, NOW) > score(count, NOW - age - 1, NOW),
                    "count {count} age {age}"
                );
            }
        }
    }

    #[test]
    fn history_ranking_3_4_future_and_equal_times_count_as_age_zero_and_extremes_do_not_panic() {
        let base = score(3, NOW, NOW);
        assert_eq!(score(3, NOW + 1, NOW), base);
        assert_eq!(score(3, NOW + 10 * YEAR, NOW), base);
        assert_eq!(score(3, i64::MAX, NOW), base);
        // 端の値: 異常終了せず、順序が保たれる。
        let oldest = score(1, i64::MIN, i64::MAX);
        assert!(oldest < base);
        let _ = score(0, 0, 0);
        assert!(
            score(u32::MAX, NOW, NOW) > score(u32::MAX - 1, NOW, NOW)
                || score(u32::MAX, NOW, NOW) == score(u32::MAX - 1, NOW, NOW)
        );
        assert!(score(0, NOW, NOW) > 0);
    }

    #[test]
    fn history_ranking_2_2_decay_halves_roughly_after_30_days() {
        let fresh = score(5, NOW, NOW) as f64;
        let month = score(5, NOW - 30 * 86_400, NOW) as f64;
        assert!((month / fresh - 0.5).abs() < 0.01);
        let year = score(5, NOW - YEAR, NOW) as f64;
        assert!((fresh / year - 13.1).abs() < 0.5);
    }
}
