//! 装飾の規則の評価の性能（`ui/14`、設計の「異常系」の正規表現の評価の時間。 PoC-18 の基準）。
//!
//! 描画のたびに、一覧の全行で、名前と親ディレクトリに、正規表現の規則を評価する。 `find_iter` の最悪の計算量
//! （`O(m * n^2)`）を、規則の数、文字列の長さ、一致の個数の上限で抑えているため、最悪を狙う式でも、基準に収まることを確かめる。
//!
//! 時間の測定は、最適化したビルドでだけ意味がある。 通常の `cargo test` では実行しない（`#[ignore]`）。
//! 実行: `cargo test -p furler-core --release --test decor_perf -- --ignored --nocapture（`Cargo.toml` の `[[test]]`）`

// 測定の結果を、`--nocapture` で表示するため、標準出力に書く（設計の上限の根拠として残す）。
#![allow(clippy::print_stdout)]

use furler_core::index::flags::ItemFlags;
use furler_core::ui::decor::{
    DecorEnv, RegexRule, Role, RowContext, RowOptions, Select, StyleRule, When, decorate,
};
use furler_core::ui::textstyle::{Decor, Patch};
use furler_core::ui::theme::{Palette, Rgb};
use std::time::{Duration, Instant};

/// 一覧の行数（既定）。
const ROWS: usize = 50;
/// 1 回の描画の時間の基準（代表的な式の組）。
const TYPICAL_LIMIT: Duration = Duration::from_millis(1);
/// 1 回の描画の時間の基準（最悪を狙う式の組）。
const WORST_LIMIT: Duration = Duration::from_millis(10);
/// 1 つの測定で、描画を繰り返す回数。 中央値を取る。
const FRAMES: usize = 41;

const TYPICAL: [&str; 4] = [r"^\d{8}_", "draft|memo|todo", r"\.(bak|tmp|old)$", "[0-9]+"];
const WORST: [&str; 4] = ["x[^y]*y|z", "(x+x+)+y", ".*.*.*x", "(?:a|b)*c|a"];

fn env() -> DecorEnv {
    let c = Rgb(0, 0, 0);
    DecorEnv {
        opts: RowOptions::default(),
        palette: Palette {
            bg: c,
            fg: c,
            sel_bg: c,
            sel_fg: c,
            dim: c,
            accent: c,
            mark: c,
        },
        high_contrast: false,
    }
}

fn rules(sources: &[&str]) -> Vec<StyleRule> {
    sources
        .iter()
        .map(|source| StyleRule {
            select: Select::Regex(RegexRule::new(source).expect("rule compiles")),
            when: When::default(),
            patch: Patch {
                bold: Some(true),
                ..Patch::default()
            },
        })
        .collect()
}

/// `kind` の文字を `chars` 文字並べ、`.txt` で終える名前。 `name` は日付の名前に近い形、ほかは 1 種類の文字の繰り返し。
fn text_of(kind: &str, chars: usize) -> String {
    let unit = if kind == "name" {
        "20261202_report_draft_v2_"
    } else {
        kind
    };
    let stem: String = unit.chars().cycle().take(chars.saturating_sub(4)).collect();
    format!("{stem}.txt")
}

/// 1 回の描画（全行の名前と親ディレクトリ）の時間の中央値。
fn frame_median(rules: &[StyleRule], kind: &str, name_chars: usize, dir_chars: usize) -> Duration {
    let (name, dir) = (text_of(kind, name_chars), text_of(kind, dir_chars));
    let env = env();
    let ctx = RowContext {
        flags: ItemFlags::EMPTY,
        index: "",
        current: false,
        hits: &[],
    };
    let mut times: Vec<Duration> = (0..FRAMES)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..ROWS {
                let n = decorate(&name, Role::Name, Decor::default(), rules, &ctx, &env);
                let d = decorate(&dir, Role::Dir, Decor::default(), rules, &ctx, &env);
                std::hint::black_box((n, d));
            }
            start.elapsed()
        })
        .collect();
    times.sort();
    times[times.len() / 2]
}

/// 実際に近い長さ（名前 40 文字、親ディレクトリ 100 文字）で、基準に収まる。
#[test]
#[ignore = "timing; run with --release (see the module comment)"]
fn ui_14_1_realistic_lengths_meet_the_limits() {
    for (label, sources, limit) in [
        ("typical", &TYPICAL, TYPICAL_LIMIT),
        ("worst", &WORST, WORST_LIMIT),
    ] {
        let set = rules(sources);
        for kind in ["name", "a"] {
            let median = frame_median(&set, kind, 40, 100);
            println!("{label} {kind} 40/100: {median:?} (limit {limit:?})");
            assert!(median <= limit, "{label} {kind}: {median:?} > {limit:?}");
        }
    }
}

/// 規則を書かない既定の設定の、1 回の描画の時間（全体レビュー UIC-07 の測定）。 値を残すだけで、判定しない。
#[test]
#[ignore = "timing; run with --release (see the module comment)"]
fn ui_14_1_default_without_rules_reports_its_cost() {
    for kind in ["name", "a"] {
        let median = frame_median(&[], kind, 40, 100);
        println!("default (no rules) {kind} 40/100: {median:?} for {ROWS} rows");
        assert!(median <= TYPICAL_LIMIT, "{kind}: {median:?}");
    }
}

/// 上限の長さ（256 文字）では、基準を超え得る。 値を残すだけで、判定しない（設計の上限の根拠）。 ただし、上限の評価が止まることは確かめる。
#[test]
#[ignore = "timing; run with --release (see the module comment)"]
fn ui_14_1_limit_lengths_report_their_cost_and_terminate() {
    for (label, sources) in [("typical", &TYPICAL), ("worst", &WORST)] {
        let set = rules(sources);
        for kind in ["name", "a"] {
            let median = frame_median(&set, kind, 256, 256);
            println!("{label} {kind} 256/256: {median:?}");
            // 一致の個数と文字列の長さを抑えているため、最悪でも、1 回の描画が 1 秒に収まる（止まらない式がない）。
            assert!(
                median < Duration::from_secs(1),
                "{label} {kind}: {median:?}"
            );
        }
    }
}

/// 上限を超える長さ（257 文字）は評価しない。 長さが 2 倍でも、時間が増えない（規則を評価しないため）。
#[test]
#[ignore = "timing; run with --release (see the module comment)"]
fn ui_14_14_overlong_text_skips_regex_rules() {
    let set = rules(&WORST);
    let at_limit = frame_median(&set, "a", 256, 256);
    let beyond = frame_median(&set, "a", 4_000, 4_000);
    println!("worst a 256/256: {at_limit:?}, 4000/4000: {beyond:?}");
    // 評価しない文字列は、可視化と結合の処理だけ。 規則の評価の時間（256 文字の最悪）より、小さい。
    assert!(beyond < at_limit * 4, "{beyond:?} vs {at_limit:?}");
}
