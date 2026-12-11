//! PoC-18: 文字の装飾の規則（正規表現）の評価の時間（`ui` の要件 14）。

use crate::args::Args;
use crate::new_report;
use poc_core::stats::summarize;
use regex_lite::{Regex, RegexBuilder};
use std::path::Path;
use std::time::{Duration, Instant};

/// 1 つの規則で、見つける一致の上限（設計の値）。
const MAX_MATCHES: usize = 16;

fn build(source: &str) -> Result<Regex, String> {
    RegexBuilder::new(source)
        .case_insensitive(true)
        .size_limit(16 * 1024)
        .nest_limit(20)
        .build()
        .map_err(|e| e.to_string())
}

/// `find_iter` で、空でない一致を、すべて数える。
fn all_matches(re: &Regex, text: &str) -> usize {
    re.find_iter(text).filter(|m| !m.is_empty()).count()
}

/// `find_at` を繰り返し、空でない一致を、`MAX_MATCHES` 個まで数える。
fn capped_matches(re: &Regex, text: &str) -> usize {
    let mut pos = 0usize;
    let mut found = 0usize;
    while found < MAX_MATCHES && pos <= text.len() {
        match re.find_at(text, pos) {
            Some(m) if m.is_empty() => {
                // 空の一致は、次の文字の境界へ進む。
                let rest = &text[m.end()..];
                pos = m.end() + rest.chars().next().map_or(1, char::len_utf8);
            }
            Some(m) => {
                found += 1;
                pos = m.end();
            }
            None => break,
        }
    }
    found
}

/// 長さ `n` 文字の、合成した文字列。
fn make_text(kind: &str, n: usize) -> String {
    let unit = match kind {
        "name" => "20261202_report_draft_v2_",
        "xz" => "xz",
        "a" => "a",
        _ => "1234567890",
    };
    let mut s: String = unit.chars().cycle().take(n.saturating_sub(4)).collect();
    s.push_str(".txt");
    s
}

fn measure<F: Fn() -> usize>(iterations: usize, f: F) -> (f64, f64, usize) {
    let mut samples = Vec::with_capacity(iterations);
    let mut last = 0;
    for _ in 0..iterations {
        let t = Instant::now();
        last = std::hint::black_box(f());
        samples.push(t.elapsed());
    }
    let s = summarize(&samples);
    (s.median_ms * 1e3, s.max_ms * 1e3, last)
}

pub fn run(args: &Args, out_dir: &Path, tag: &str) -> Result<(), String> {
    let iterations = args.usize("iterations", 2000);
    let rows = args.usize("rows", 50);
    let mut report = new_report("poc18_decor", "PoC-18 装飾の規則の評価の時間", tag);

    let typical: [(&str, &str); 4] = [
        ("日付の先頭", r"^\d{8}_"),
        ("語", "draft|memo|todo"),
        ("末尾の拡張子", r"\.(bak|tmp|old)$"),
        ("数字の連続", "[0-9]+"),
    ];
    let worst: [(&str, &str); 4] = [
        ("先の分岐が全体を走査", "x[^y]*y|z"),
        ("入れ子の量指定", "(x+x+)+y"),
        (".* の連続", ".*.*.*x"),
        ("選択の繰り返し", "(?:a|b)*c|a"),
    ];
    let lengths = [64usize, 128, 256];
    let kinds = ["name", "xz", "a", "digits"];

    report.heading("1 回の評価の時間（マイクロ秒）");
    report.line(&format!("反復 {iterations} 回。 一致の上限 {MAX_MATCHES}。 `find_iter` は、上限なし。"));
    let mut table = Vec::new();
    // 1 つの規則の、最悪の中央値（描画の見積もりに使う）。
    let mut worst_capped_us = [0.0f64; 2];
    for (group, set) in [("代表的", &typical[..]), ("最悪を狙う", &worst[..])] {
        for (label, source) in set {
            let re = match build(source) {
                Ok(re) => re,
                Err(e) => {
                    table.push(vec![group.to_string(), label.to_string(), (*source).to_string(), format!("拒否: {e}"), String::new(), String::new(), String::new(), String::new(), String::new()]);
                    continue;
                }
            };
            for kind in kinds {
                for n in lengths {
                    let text = make_text(kind, n);
                    let (iter_med, iter_max, iter_n) = measure(iterations, || all_matches(&re, &text));
                    let (cap_med, cap_max, cap_n) = measure(iterations, || capped_matches(&re, &text));
                    if n == 256 {
                        let slot = usize::from(group == "最悪を狙う");
                        worst_capped_us[slot] = worst_capped_us[slot].max(cap_med);
                    }
                    table.push(vec![
                        group.to_string(),
                        label.to_string(),
                        format!("`{source}`"),
                        format!("{kind} {n}"),
                        format!("{iter_med:.1}"),
                        format!("{iter_max:.1}"),
                        format!("{cap_med:.1}"),
                        format!("{cap_max:.1}"),
                        format!("{iter_n} / {cap_n}"),
                    ]);
                }
            }
        }
    }
    report.table(
        &["組", "規則", "式", "文字列", "iter 中央値", "iter 最大", "cap 中央値", "cap 最大", "一致数 iter / cap"],
        &table,
    );

    report.heading("1 回の描画の見積もり");
    // 1 回の描画: 行数 × 2 要素（名前と親ディレクトリ。 どちらも 256 文字）× 規則 4 個。
    let frame = |per_rule_us: f64| per_rule_us * 4.0 * 2.0 * rows as f64 / 1e3;
    let typical_ms = frame(worst_capped_us[0]);
    let worst_ms = frame(worst_capped_us[1]);
    report.item(&format!("行数 {rows}、2 要素、規則 4 個、文字列 256 文字、一致の上限あり"));
    report.item(&format!("代表的な式の組: {typical_ms:.3} ミリ秒（組の中で最も遅い規則 {:.1} マイクロ秒で見積もる）。 基準 1 ミリ秒以下: {}", worst_capped_us[0], if typical_ms <= 1.0 { "満たす" } else { "超える" }));
    report.item(&format!("最悪を狙う式の組: {worst_ms:.3} ミリ秒（最も遅い規則 {:.1} マイクロ秒で見積もる）。 基準 10 ミリ秒以下: {}", worst_capped_us[1], if worst_ms <= 10.0 { "満たす" } else { "超える" }));

    report.heading("実際に近い長さの描画の見積もり");
    report.line("名前 40 文字、親ディレクトリ 100 文字。 規則は、組の中で最も遅い 4 個（同じ式を 4 回評価する見積もり）。 文字列は、実際の名前に近いもの（`name`）と、最悪を狙うもの（`a` の繰り返し）。");
    let realistic = |set: &[(&str, &str)], kind: &str| -> f64 {
        let mut per_rule: Vec<f64> = set
            .iter()
            .filter_map(|(_, source)| build(source).ok())
            .map(|re| {
                let name = make_text(kind, 40);
                let dir = make_text(kind, 100);
                let (n_us, _, _) = measure(iterations, || capped_matches(&re, &name));
                let (d_us, _, _) = measure(iterations, || capped_matches(&re, &dir));
                n_us + d_us
            })
            .collect();
        per_rule.sort_by(|a, b| b.total_cmp(a));
        per_rule.iter().take(4).sum::<f64>() * rows as f64 / 1e3
    };
    let mut est = Vec::new();
    for (group, set) in [("代表的", &typical[..]), ("最悪を狙う", &worst[..])] {
        for kind in ["name", "a"] {
            let ms = realistic(set, kind);
            let limit = if group == "代表的" { 1.0 } else { 10.0 };
            est.push(vec![group.to_string(), kind.to_string(), format!("{ms:.3}"), format!("{limit}"), if ms <= limit { "満たす" } else { "超える" }.to_string()]);
        }
    }
    report.table(&["組", "文字列", "1 回の描画（ミリ秒）", "基準（ミリ秒）", "判定"], &est);

    report.heading("打ち切りが結果を変える割合");
    let mut cut = Vec::new();
    for (label, source) in typical.iter().chain(worst.iter()) {
        if let Ok(re) = build(source) {
            let mut changed = 0usize;
            let mut total = 0usize;
            for kind in kinds {
                for n in lengths {
                    let text = make_text(kind, n);
                    total += 1;
                    if all_matches(&re, &text) > MAX_MATCHES {
                        changed += 1;
                    }
                }
            }
            cut.push(vec![label.to_string(), format!("{changed} / {total}")]);
        }
    }
    report.table(&["規則", "一致が上限を超える文字列（合成した 12 通りのうち）"], &cut);
    let _ = Duration::ZERO;
    report.finish(Some(out_dir));
    Ok(())
}
