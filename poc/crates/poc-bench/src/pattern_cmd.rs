//! PoC-03: パターンと正規表現。

use crate::args::Args;
use crate::new_report;
use poc_core::index::{ArenaIndex, CaseMode, PathMode, Terms};
use poc_core::pattern::{evaluate, semantic_cases, Expect, Mode, Options, Query};
use poc_core::stats::{human_bytes, summarize};
use poc_core::synth::{Corpus, Profile};
use poc_core::wildcard::Wildcard;
use std::path::Path;
use std::time::Instant;

pub fn run(args: &Args, out_dir: &Path, tag: &str) -> Result<(), String> {
    let sub = args.positional.get(1).map(String::as_str).unwrap_or("semantics");
    let mut report = new_report(&format!("poc03_{sub}"), &format!("PoC-03 パターンと正規表現（{sub}）"), tag);
    match sub {
        "semantics" => semantics(&mut report),
        "redos" => redos(&mut report),
        "perf" => perf(&mut report, args.usize("count", 1_000_000)),
        "utf16" => utf16(&mut report),
        other => return Err(format!("未知の確認: {other}")),
    }
    report.finish(Some(out_dir));
    Ok(())
}

fn semantics(report: &mut poc_core::report::Report) {
    let cases = semantic_cases();
    let mut rows = Vec::new();
    let mut mismatches = 0;
    for c in &cases {
        let actual = evaluate(c);
        let ok = actual == c.expect;
        if !ok {
            mismatches += 1;
        }
        let show = |e: Expect| match e { Expect::Match => "一致", Expect::NoMatch => "不一致", Expect::Invalid => "不正" };
        let mode = match c.mode { Mode::Partial => "部分一致", Mode::Wildcard => "ワイルドカード", Mode::Regex => if c.regex_and { "正規表現+AND" } else { "正規表現" } };
        let query = if c.query.chars().count() > 30 { format!("（{} 文字）", c.query.chars().count()) } else { c.query.replace('|', "\\|") };
        rows.push(vec![c.id.to_string(), mode.to_string(), format!("`{query}`"), format!("`{}`", c.name.replace('\\', "\\\\")), show(c.expect).to_string(), show(actual).to_string(), if ok { "○" } else { "×" }.to_string(), c.note.to_string()]);
    }
    report.heading("意味の確認");
    report.item(&format!("事例: {} 件、不一致: {mismatches} 件", cases.len()));
    report.table(&["ID", "モード", "検索語", "名前", "期待", "実測", "判定", "備考"], &rows);
    let o = Options::default();
    report.heading("`regex-lite` の上限の既定");
    report.item(&format!("本ツールの設定: size_limit = {}、nest_limit = {}、長さの上限 = {}、AND の語数の上限 = {}", human_bytes(o.size_limit as u64), o.nest_limit, o.max_len, o.max_terms));
}

fn redos(report: &mut poc_core::report::Report) {
    let nested = format!("{}a{}", "(".repeat(100), ")".repeat(100));
    let wide = (0..1024 / 2).map(|i| if i % 2 == 0 { "a" } else { "b" }).collect::<Vec<_>>().join("|");
    let patterns: Vec<(&str, String)> = vec![
        ("(a*)*b", "(a*)*b".into()),
        ("(a|aa)+$", "(a|aa)+$".into()),
        ("(x+x+)+y", "(x+x+)+y".into()),
        ("(a+)+$", "(a+)+$".into()),
        ("1,024 文字の選択肢", wide),
        ("100 段の入れ子", nested),
        ("a{1000}{1000}", "a{1000}{1000}".into()),
        ("(a{100}){100}", "(a{100}){100}".into()),
        ("[a-z]{500}", "[a-z]{500}".into()),
        (".*.*.*.*x", ".*.*.*.*x".into()),
    ];
    let sizes = [1_000usize, 10_000, 100_000, 1_000_000];
    let mut rows = Vec::new();
    for (label, pattern) in &patterns {
        let t = Instant::now();
        let built = regex_lite::RegexBuilder::new(pattern).case_insensitive(true).size_limit(1 << 20).nest_limit(50).build();
        let compile_ms = t.elapsed().as_secs_f64() * 1e3;
        match built {
            Err(e) => rows.push(vec![label.to_string(), format!("{compile_ms:.2}"), format!("拒否: {}", e.to_string().chars().take(40).collect::<String>()), String::new(), String::new(), String::new(), String::new()]),
            Ok(re) => {
                let mut row = vec![label.to_string(), format!("{compile_ms:.2}"), "受理".to_string()];
                let mut times = Vec::new();
                for &n in &sizes {
                    let input = format!("{}!", "a".repeat(n));
                    let input = if label.contains("x") { format!("{}!", "x".repeat(n)) } else { input };
                    let t = Instant::now();
                    let _ = re.is_match(&input);
                    let ms = t.elapsed().as_secs_f64() * 1e3;
                    times.push(ms);
                    row.push(format!("{ms:.2}"));
                }
                // 入力が 10 倍になったときの時間の比（約 10 なら線形）。
                let ratio = if times[1] > 0.05 { format!("{:.1}", times[3] / times[2].max(1e-6)) } else { "（短すぎて不定）".to_string() };
                row.push(ratio);
                rows.push(row);
            }
        }
    }
    report.heading("病的なパターンの計算量");
    report.line("入力は `aaaa…!`（`x` を含むパターンは `xxxx…!`）。時間の比は、入力 10 万から 100 万への増加で、約 10 なら線形。");
    report.table(&["パターン", "コンパイル ms", "結果", "1,000 文字 ms", "1 万 ms", "10 万 ms", "100 万 ms", "10 万→100 万の比"], &rows);
    heavy_patterns(report);
}

/// 受理されるが、1 件あたりの照合が重いパターンを調べる。size_limit の値を決める根拠にする。
fn heavy_patterns(report: &mut poc_core::report::Report) {
    report.heading("重いパターン: size_limit ごとの受理と、名前 1 件あたりの照合時間");
    let corpus = Corpus::generate(100_000, &Profile::default(), 1);
    let names: Vec<&str> = corpus.files.iter().map(|f| f.name.as_str()).collect();
    let patterns = ["(a{100}){100}", "[a-z]{500}", "(\\w+\\s*){20}x", "(a|b|c|d|e|f|g){50}", "\\w{200}\\.exe", "report"];
    let limits: [(&str, usize); 4] = [("16 KiB", 16 << 10), ("64 KiB", 64 << 10), ("256 KiB", 256 << 10), ("1 MiB", 1 << 20)];
    let mut rows = Vec::new();
    for pattern in patterns {
        let mut row = vec![format!("`{pattern}`")];
        for (_, limit) in limits {
            match regex_lite::RegexBuilder::new(pattern).case_insensitive(true).size_limit(limit).nest_limit(50).build() {
                Err(_) => row.push("拒否".to_string()),
                Ok(re) => {
                    let t = Instant::now();
                    let hits = names.iter().filter(|n| re.is_match(n)).count();
                    let per_name_us = t.elapsed().as_secs_f64() * 1e6 / names.len() as f64;
                    row.push(format!("受理 {per_name_us:.2} µs/件（500 万件で {:.1} 秒、一致 {hits}）", per_name_us * 5e6 / 1e6));
                }
            }
        }
        rows.push(row);
    }
    report.table(&["パターン", "16 KiB", "64 KiB", "256 KiB", "1 MiB"], &rows);
    report.line("500 万件の全体の走査が 1 スレッドで何秒かかるかの外挿を括弧内に示した。一致数は参考。");
}

fn perf(report: &mut poc_core::report::Report, count: usize) {
    let corpus = Corpus::generate(count, &Profile::default(), 1);
    let names: Vec<&str> = corpus.files.iter().map(|f| f.name.as_str()).collect();
    report.heading(&format!("全体の走査時間（{count} 件、名前のみ）"));
    let options = Options::default();
    let cases: Vec<(&str, Mode, &str)> = vec![
        ("部分一致 report（Query）", Mode::Partial, "report"),
        ("ワイルドカード *report*", Mode::Wildcard, "*report*"),
        ("ワイルドカード report*", Mode::Wildcard, "report*"),
        ("正規表現 report（リテラル）", Mode::Regex, "report"),
        ("正規表現 re.*port", Mode::Regex, "re.*port"),
        ("正規表現 ^rep", Mode::Regex, "^rep"),
        ("正規表現 \\.(exe|lnk)$", Mode::Regex, "\\.(exe|lnk)$"),
        ("正規表現 [0-9]{4}\\.pdf$", Mode::Regex, "[0-9]{4}\\.pdf$"),
        ("正規表現 (?:a|b)c", Mode::Regex, "(?:a|b)c"),
    ];
    let mut rows = Vec::new();
    for (label, mode, input) in &cases {
        let mut row = vec![label.to_string()];
        let mut hits_seen = 0usize;
        for threads in [1usize, 4, 8] {
            let mut samples = Vec::new();
            for _ in 0..5 {
                let t = Instant::now();
                hits_seen = scan_parallel(&names, *mode, input, &options, threads, false);
                samples.push(t.elapsed());
            }
            row.push(format!("{:.1}", summarize(&samples).median_ms));
        }
        // スレッドごとにコンパイルし直した場合（作業領域を共有しない）。
        let mut samples = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            scan_parallel(&names, *mode, input, &options, 8, true);
            samples.push(t.elapsed());
        }
        row.push(format!("{:.1}", summarize(&samples).median_ms));
        row.push(hits_seen.to_string());
        rows.push(row);
    }
    // 基準: 専用の部分文字列検索（PoC-01 の構成 B）。
    let index = ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::NameOnly);
    let terms = Terms::parse("report");
    let mut row = vec!["（基準）memchr 系の部分文字列検索 report".to_string()];
    let mut hits = 0;
    for threads in [1usize, 4, 8] {
        let mut samples = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            hits = index.search_names(&terms, threads).len();
            samples.push(t.elapsed());
        }
        row.push(format!("{:.1}", summarize(&samples).median_ms));
    }
    row.push("（同じ）".to_string());
    row.push(hits.to_string());
    rows.push(row);
    report.table(&["方式", "1 スレッド ms", "4 スレッド ms", "8 スレッド ms", "8 スレッド（スレッドごとにコンパイル）ms", "一致数"], &rows);
}

fn scan_parallel(names: &[&str], mode: Mode, input: &str, options: &Options, threads: usize, per_thread: bool) -> usize {
    let shared = Query::compile(mode, input, options).expect("コンパイル");
    if threads <= 1 {
        return names.iter().filter(|n| shared.is_match(n)).count();
    }
    let chunk = names.len().div_ceil(threads);
    let shared = &shared;
    std::thread::scope(|scope| {
        let handles: Vec<_> = names
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    if per_thread {
                        let own = Query::compile(mode, input, options).expect("コンパイル");
                        part.iter().filter(|n| own.is_match(n)).count()
                    } else {
                        part.iter().filter(|n| shared.is_match(n)).count()
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("スレッド")).sum()
    })
}

fn utf16(report: &mut poc_core::report::Report) {
    report.heading("孤立したサロゲートを含む名前の扱い（UTF-8 への変換の戦略）");
    let cases: Vec<(&str, Vec<u16>)> = vec![
        ("上位サロゲートのみ", "ab\u{0}cd.txt".encode_utf16().map(|u| if u == 0 { 0xD800 } else { u }).collect()),
        ("下位サロゲートのみ", "x\u{0}y.exe".encode_utf16().map(|u| if u == 0 { 0xDC00 } else { u }).collect()),
        ("逆順の対", vec![0xDC00, 0xD800, b'.' as u16, b't' as u16]),
        ("正常な対（比較用）", "𠮷野家.lnk".encode_utf16().collect()),
    ];
    let mut rows = Vec::new();
    for (label, units) in &cases {
        let lossy = String::from_utf16_lossy(units);
        let recovered: Vec<u16> = lossy.encode_utf16().collect();
        let wtf8 = wtf8_encode(units);
        rows.push(vec![
            label.to_string(),
            format!("{:?}", lossy),
            if &recovered == units { "復元できる" } else { "復元できない（実行できない）" }.to_string(),
            format!("{} バイト、str として{}", wtf8.len(), if std::str::from_utf8(&wtf8).is_ok() { "有効" } else { "無効（正規表現に渡せない）" }),
            "置換した文字列で検索し、元の UTF-16 は例外の表で保持: 検索も実行も可".to_string(),
        ]);
    }
    report.table(&["名前", "U+FFFD への置換", "元の名前への復元", "WTF-8", "置換と例外の表"], &rows);
    report.line("結論の案: 索引の文字列は U+FFFD に置換した UTF-8 にし、孤立したサロゲートを含む項目だけ、元の UTF-16 を別の表に持つ。実行には元の UTF-16 を使う。");
}

/// UTF-16 を、孤立したサロゲートも含めて 3 バイトで符号化する（WTF-8）。
fn wtf8_encode(units: &[u16]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let u = units[i] as u32;
        let cp = if (0xD800..0xDC00).contains(&u) && i + 1 < units.len() && (0xDC00..0xE000).contains(&(units[i + 1] as u32)) {
            i += 1;
            0x10000 + ((u - 0xD800) << 10) + (units[i] as u32 - 0xDC00)
        } else {
            u
        };
        i += 1;
        if cp < 0x80 {
            out.push(cp as u8);
        } else if cp < 0x800 {
            out.extend([0xC0 | (cp >> 6) as u8, 0x80 | (cp & 0x3F) as u8]);
        } else if cp < 0x10000 {
            out.extend([0xE0 | (cp >> 12) as u8, 0x80 | ((cp >> 6) & 0x3F) as u8, 0x80 | (cp & 0x3F) as u8]);
        } else {
            out.extend([0xF0 | (cp >> 18) as u8, 0x80 | ((cp >> 12) & 0x3F) as u8, 0x80 | ((cp >> 6) & 0x3F) as u8, 0x80 | (cp & 0x3F) as u8]);
        }
    }
    out
}

#[allow(dead_code)]
fn unused(_: &Wildcard) {}
