//! PoC-05: 設定の解析方式とキー表記。

use crate::args::Args;
use crate::new_report;
use poc_core::keys::{key_cases, parse_key, resolve, KeySpec};
use poc_core::toml_lab::{config_cases, parse_basic_toml, parse_hand, parse_toml_crate, Outcome};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// 子プロセス: 1 つの方式で 1 つの事例を解析し、結果を 1 行で出力する。
pub fn run_one(args: &Args) -> Result<(), String> {
    let parser = args.positional.get(1).ok_or("方式が必要")?.clone();
    let id = args.positional.get(2).ok_or("事例が必要")?.clone();
    let case = config_cases().into_iter().find(|c| c.id == id).ok_or("未知の事例")?;
    let start = Instant::now();
    let outcome: Outcome = match parser.as_str() {
        "toml" => parse_toml_crate(&case.bytes),
        "basic" => parse_basic_toml(&case.bytes),
        "hand" => parse_hand(&case.bytes),
        _ => return Err("未知の方式".to_string()),
    };
    let ms = start.elapsed().as_secs_f64() * 1e3;
    let unknown = match &outcome.unknown_keys {
        Some(v) if v.is_empty() => "なし".to_string(),
        Some(v) => v.join(","),
        None => "検出できない".to_string(),
    };
    let status = if outcome.config.is_some() { "OK" } else { "ERR" };
    let message = outcome.error.unwrap_or_default().replace('|', "/").chars().take(70).collect::<String>();
    println!("RESULT|{status}|{ms:.2}|{unknown}|{message}");
    Ok(())
}

pub fn run(out_dir: &Path, tag: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut report = new_report("poc05_config", "PoC-05 設定ファイルの解析方式", tag);
    let mut rows = Vec::new();
    let mut tally: BTreeMap<&str, (usize, usize, usize, usize)> = BTreeMap::new();
    for case in config_cases() {
        let mut row = vec![case.id.to_string(), case.desc.to_string(), if case.should_parse { "成功" } else { "失敗" }.to_string()];
        for parser in ["toml", "basic", "hand"] {
            let out = Command::new(&exe).args(["config-one", parser, case.id]).output().map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&out.stdout);
            let line = text.lines().find(|l| l.starts_with("RESULT|"));
            let entry = tally.entry(parser).or_default();
            match (out.status.success(), line) {
                (true, Some(l)) => {
                    let parts: Vec<&str> = l.splitn(5, '|').collect();
                    let ok = parts[1] == "OK";
                    if ok == case.should_parse { entry.0 += 1 } else { entry.1 += 1 }
                    if parts[1] == "ERR" && parts[4].contains("行") || parts[4].contains("line") || parts[4].contains("at ") { entry.2 += 1 }
                    row.push(format!("{} {} ms 未知キー:{} {}", parts[1], parts[2], parts[3], parts[4]));
                }
                _ => {
                    entry.3 += 1;
                    row.push(format!("異常終了（{:?}）", out.status.code()));
                }
            }
        }
        rows.push(row);
    }
    report.heading("事例ごとの結果");
    report.table(&["ID", "内容", "期待", "toml", "basic-toml", "自作"], &rows);
    report.heading("集計");
    let mut sums = Vec::new();
    for (parser, (agree, differ, located, crashed)) in &tally {
        sums.push(vec![parser.to_string(), agree.to_string(), differ.to_string(), located.to_string(), crashed.to_string()]);
    }
    report.table(&["方式", "期待と一致", "期待と不一致", "位置つきのエラー", "異常終了"], &sums);
    report.line("期待と不一致のうち、未知のキー（C10、C11）や複数行の配列などは、方式の仕様の違いによる。内訳は上の表を見る。");
    report.line("依存の数とビルド時間は、`cargo tree` と `cargo build --timings` で別に測る（Claude が結果をメモに記録する）。");
    report.finish(Some(out_dir));
    Ok(())
}

pub fn run_keys(out_dir: &Path, tag: &str) -> Result<(), String> {
    let mut report = new_report("poc05_keys", "PoC-05 キー表記と割り当ての検証", tag);
    let mut rows = Vec::new();
    let mut failures = 0;
    for c in key_cases() {
        let actual = parse_key(c.input).ok().map(|k| k.canonical());
        let ok = actual.as_deref() == c.expect;
        if !ok {
            failures += 1;
        }
        rows.push(vec![format!("`{}`", c.input), c.expect.unwrap_or("（失敗）").to_string(), actual.unwrap_or_else(|| "（失敗）".to_string()), if ok { "○" } else { "×" }.to_string()]);
    }
    report.heading("キー表記");
    report.item(&format!("事例 {} 件、不一致 {failures} 件", rows.len()));
    report.table(&["入力", "期待", "実測", "判定"], &rows);

    let defaults: BTreeMap<String, Vec<KeySpec>> = [
        ("execute", vec!["Enter"]), ("close", vec!["Esc"]), ("move_up", vec!["Up"]), ("move_down", vec!["Down"]),
        ("page_up", vec!["PageUp"]), ("page_down", vec!["PageDown"]), ("toggle_select", vec!["Ctrl+Space"]),
        ("next_mode", vec!["Ctrl+M"]), ("next_index", vec!["Ctrl+N"]), ("prev_index", vec!["Ctrl+P"]),
        ("run_mode", vec!["Ctrl+R"]), ("rebuild", vec!["Ctrl+Shift+R"]), ("reload", vec!["F5"]), ("quit", vec!["Ctrl+Q"]),
    ]
    .into_iter()
    .map(|(f, ks)| (f.to_string(), ks.iter().map(|k| parse_key(k).expect("既定のキー")).collect()))
    .collect();
    let scenarios: Vec<(&str, Vec<(&str, Vec<&str>)>)> = vec![
        ("S1 正常な変更", vec![("execute", vec!["Enter", "Ctrl+J"]), ("close", vec!["Esc", "Ctrl+G"])]),
        ("S2 不正な表記", vec![("execute", vec!["Entr"])]),
        ("S3 未知の機能名", vec![("teleport", vec!["Ctrl+T"])]),
        ("S4 衝突", vec![("execute", vec!["Ctrl+N"])]),
        ("S5 空の指定（割り当てなし）", vec![("quit", vec![])]),
        ("S6 同じ機能内の重複", vec![("execute", vec!["Enter", "enter"])]),
        ("S7 不正と衝突の併発", vec![("execute", vec!["Ctrl+N", "Bad"]), ("close", vec!["Esc"])]),
    ];
    let mut rows = Vec::new();
    for (name, config) in scenarios {
        let configured: BTreeMap<String, Vec<String>> = config.into_iter().map(|(f, ks)| (f.to_string(), ks.into_iter().map(String::from).collect())).collect();
        let (result, warnings) = resolve(&configured, &defaults);
        let summary = ["execute", "close", "quit"].iter().map(|f| format!("{f}={}", result[*f].iter().map(KeySpec::canonical).collect::<Vec<_>>().join("/"))).collect::<Vec<_>>().join("、");
        rows.push(vec![name.to_string(), summary, if warnings.is_empty() { "（警告なし）".to_string() } else { warnings.join(" ／ ") }]);
    }
    report.heading("割り当ての検証（`keybindings-modes/2.8`、`2.9`）");
    report.table(&["シナリオ", "結果（抜粋）", "警告"], &rows);
    report.line("S6 のように、同じ機能の中で同じキーを重ねても衝突とはしない。S5 は、空の指定でキーを外せる。");
    report.finish(Some(out_dir));
    Ok(())
}
