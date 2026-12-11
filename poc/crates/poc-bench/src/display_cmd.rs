//! PoC-04: 安全な表示。

use crate::new_report;
use poc_core::display::{display_cases, render, run_case, truncate_keep_ext, DisplayOptions, MarkStyle, SegKind, ZwjPolicy};
use std::path::Path;

pub fn run(out_dir: &Path, tag: &str) -> Result<(), String> {
    let mut report = new_report("poc04", "PoC-04 安全な表示", tag);
    let policies = [
        ("a: 常に可視化", ZwjPolicy::AlwaysShow),
        ("b: 可視化しない", ZwjPolicy::NeverShow),
        ("c: 絵文字・ZWNJ 文字の間は可視化しない", ZwjPolicy::EmojiAware),
    ];
    report.heading("事例ごとの結果");
    let cases = display_cases();
    let mut rows = Vec::new();
    for c in &cases {
        let mut row = vec![c.id.to_string(), c.kind.to_string(), format!("`{}`", c.input.escape_default())];
        for (_, policy) in &policies {
            let options = DisplayOptions { zwj: *policy, style: MarkStyle::Code };
            let failures = run_case(c, &options);
            let r = render(&c.input, &options);
            let ext = r.ext().unwrap_or_default();
            row.push(format!("{} `{}` 拡張子=`{}`", if failures.is_empty() { "○" } else { "×" }, r.text(), ext));
        }
        rows.push(row);
    }
    report.table(&["ID", "種別", "入力（エスケープ）", "方式 a", "方式 b", "方式 c"], &rows);

    report.heading("ZWJ と ZWNJ の方式の比較");
    let mut rows = Vec::new();
    for (label, policy) in &policies {
        let options = DisplayOptions { zwj: *policy, style: MarkStyle::Code };
        let attack_fail = cases.iter().filter(|c| c.kind == "攻撃" && !run_case(c, &options).is_empty()).count();
        let legit_marks: usize = cases
            .iter()
            .filter(|c| c.kind == "正当")
            .map(|c| render(&c.input, &options).segments.iter().filter(|s| s.kind == SegKind::Mark).count())
            .sum();
        let legit_fail = cases.iter().filter(|c| c.kind == "正当" && !run_case(c, &options).is_empty()).count();
        rows.push(vec![label.to_string(), attack_fail.to_string(), legit_marks.to_string(), legit_fail.to_string()]);
    }
    report.table(&["方式", "攻撃の事例の見逃し（失敗数）", "正当な事例の記号の数（少ないほど良い）", "正当な事例の失敗数"], &rows);
    report.line("正当な事例の記号には、アラビア語の RLM（L03）の可視化が含まれる。これは意図した結果。");

    report.heading("省略（拡張子の保持と、結合文字の途中で切れないこと）");
    let options = DisplayOptions::default();
    let widths = [8usize, 12, 16, 24, 40];
    let mut inputs: Vec<(String, String)> = cases.iter().map(|c| (c.id.to_string(), c.input.clone())).collect();
    inputs.push(("X1".into(), format!("{}.exe", "長い名前".repeat(30))));
    inputs.push(("X2".into(), format!("{}.exe", "e\u{0301}".repeat(60))));
    inputs.push(("X3".into(), format!("{}.pdf", "👨\u{200D}👩\u{200D}👧".repeat(20))));
    let (mut checked, mut ext_lost, mut cut_mid) = (0usize, 0usize, 0usize);
    let mut samples = Vec::new();
    let mut lost_list: Vec<String> = Vec::new();
    for (id, input) in &inputs {
        let full = render(input, &options);
        for &w in &widths {
            let t = truncate_keep_ext(&full, w);
            checked += 1;
            if full.ext().is_some() && t.ext() != full.ext() && full.ext().map_or(0, |e| e.chars().count()) + 2 <= w {
                ext_lost += 1;
                lost_list.push(format!("{id} 幅 {w}: 元 `{}` → `{}`", full.text(), t.text()));
            }
            let text = t.text();
            if let Some(pos) = text.find('…') {
                if text[pos + '…'.len_utf8()..].chars().next().is_some_and(|c| matches!(c as u32, 0x300..=0x36F | 0x200D)) {
                    cut_mid += 1;
                }
            }
            if id.starts_with('X') && (w == 16 || w == 24) {
                samples.push(vec![id.clone(), w.to_string(), format!("`{text}`")]);
            }
        }
    }
    report.item(&format!("検査: {checked} 通り（事例 × 幅 {widths:?}）"));
    report.item(&format!("拡張子が失われた: {ext_lost} 件（拡張子が幅に収まる場合）"));
    report.item(&format!("結合文字の直前で切れた: {cut_mid} 件"));
    for l in &lost_list {
        report.item(&format!("拡張子の喪失: {l}"));
    }
    report.table(&["事例", "幅", "省略した表示"], &samples);
    report.finish(Some(out_dir));
    Ok(())
}
