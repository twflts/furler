//! PoC-02: スナップショットの圧縮、復元、破損への耐性。

use crate::args::Args;
use crate::new_report;
use poc_core::index::{ArenaIndex, CaseMode, PathMode};
use poc_core::mem;
use poc_core::snapshot::{
    raw_body, read_snapshot, snapshot_from_raw, write_snapshot, Codec, Layout, Limits, SnapshotError,
};
use poc_core::stats::{human_bytes, time_once};
use poc_core::synth::{Corpus, Profile, Rng};
use std::path::Path;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn codec_of(name: &str) -> Option<Codec> {
    Some(match name {
        "raw" => Codec::Raw,
        "ruzstd" => Codec::Ruzstd,
        "lz4" => Codec::Lz4,
        "deflate" => Codec::Deflate,
        "zstd" => Codec::ZstdRef,
        _ => return None,
    })
}

pub fn run(args: &Args, out_dir: &Path, tag: &str) -> Result<(), String> {
    let count = args.usize("count", 500_000);
    let names = args.list("codecs", &["raw", "ruzstd", "lz4", "deflate", "zstd"]);
    let corpus = Corpus::generate(count, &Profile::default(), 1);
    let limits = Limits { max_raw: 8 << 30, max_items: 1 << 28, max_name_len: 65_535 };
    let mut report = new_report("poc02", &format!("PoC-02 スナップショットの圧縮と復元（{count} 件）"), tag);
    let mut rows = Vec::new();
    let mut flat_raw_len = 0usize;
    for layout in [Layout::Flat, Layout::DirTable] {
        let raw = raw_body(&corpus, layout);
        if layout == Layout::Flat {
            flat_raw_len = raw.len();
        }
        for name in &names {
            let Some(codec) = codec_of(name) else { return Err(format!("未知の方式: {name}")) };
            if codec == Codec::ZstdRef && !cfg!(feature = "ref-zstd") {
                report.item("zstd（C）は、feature ref-zstd なしのビルドのため省略");
                continue;
            }
            let comp_times: Vec<f64> = (0..3).map(|_| time_once(|| snapshot_from_raw(&raw, count as u64, layout, codec)).1).collect();
            let bytes = snapshot_from_raw(&raw, count as u64, layout, codec);
            let read_times: Vec<f64> = (0..3)
                .map(|_| time_once(|| read_snapshot(&bytes, &limits).map(|d| d.items)).1)
                .collect();
            let ready = if layout == Layout::DirTable {
                let (_, ms) = time_once(|| {
                    let decoded = read_snapshot(&bytes, &limits).expect("読み込み");
                    let restored = decoded.corpus.expect("集合");
                    ArenaIndex::build(&restored, CaseMode::LoweredCopy, PathMode::NameOnly).len()
                });
                format!("{ms:.0} ms")
            } else {
                "（対象外）".to_string()
            };
            rows.push(vec![
                format!("{layout:?}"), codec.label().to_string(), human_bytes(raw.len() as u64), human_bytes(bytes.len() as u64),
                format!("{:.1}%", bytes.len() as f64 * 100.0 / raw.len() as f64),
                format!("{:.1}%", bytes.len() as f64 * 100.0 / flat_raw_len as f64),
                format!("{:.0} ms", median(comp_times)), format!("{:.0} ms", median(read_times)), ready,
            ]);
        }
    }
    report.heading("結果");
    report.table(
        &["並び", "方式", "圧縮前", "保存", "対 同じ並びの圧縮前", "対 平坦な圧縮前", "圧縮 ms", "読込と展開 ms", "復元の合計"],
        &rows,
    );
    report.line("復元の合計は、読み込み、展開、検証、集合の復元、索引（構成 B）の構築を含む。平坦な並びは、索引の構築を含まない。");
    report.item(&format!("プロセスの常駐のピーク: {}", human_bytes(mem::usage().peak)));
    report.finish(Some(out_dir));
    Ok(())
}

#[derive(Default, Clone, Copy)]
struct Tally {
    ok: usize,
    rejected: usize,
    panicked: usize,
    max_ms: f64,
}

fn classify(bytes: &[u8], limits: &Limits, tally: &mut Tally) {
    let start = std::time::Instant::now();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_snapshot(bytes, limits).map(|d| d.items)));
    tally.max_ms = tally.max_ms.max(start.elapsed().as_secs_f64() * 1e3);
    match result {
        Err(_) => tally.panicked += 1,
        Ok(Ok(_)) => tally.ok += 1,
        Ok(Err(_)) => tally.rejected += 1,
    }
}

pub fn run_corrupt(out_dir: &Path, tag: &str) -> Result<(), String> {
    std::panic::set_hook(Box::new(|_| {}));
    let corpus = Corpus::generate(50_000, &Profile::default(), 3);
    let limits = Limits { max_raw: 64 << 20, max_items: 1 << 24, max_name_len: 4096 };
    let mut report = new_report("poc02_corrupt", "PoC-02 スナップショットの破損への耐性", tag);
    let mut rows = Vec::new();
    let mut rng = Rng::new(5);
    for codec in [Codec::Raw, Codec::Ruzstd, Codec::Lz4, Codec::Deflate] {
        let good = write_snapshot(&corpus, Layout::DirTable, codec);
        let mut cases: Vec<(&str, Vec<Vec<u8>>)> = Vec::new();
        cases.push(("末尾の切り詰め（100 通り）", (0..100).map(|_| good[..rng.below(good.len() as u32) as usize].to_vec()).collect()));
        cases.push(("1 バイトの反転（100 通り）", (0..100).map(|_| {
            let mut b = good.clone();
            let at = rng.below(b.len() as u32) as usize;
            b[at] ^= 1 << rng.below(8);
            b
        }).collect()));
        cases.push(("空のファイル", vec![Vec::new()]));
        cases.push(("版の書き換え", [0u8, 2, 255].iter().map(|v| { let mut b = good.clone(); b[4] = *v; b }).collect()));
        cases.push(("方式番号の不正", vec![{ let mut b = good.clone(); b[7] = 9; b }]));
        cases.push(("宣言した展開後の大きさが 10GiB", vec![{ let mut b = good.clone(); b[16..24].copy_from_slice(&(10u64 << 30).to_le_bytes()); b }]));
        cases.push(("宣言した項目数が巨大", vec![{ let mut b = good.clone(); b[8..16].copy_from_slice(&u64::MAX.to_le_bytes()); b }]));
        cases.push(("本体を乱数に置換（20 通り）", (0..20).map(|_| {
            let mut b = good.clone();
            for x in b.iter_mut().skip(36) { *x = rng.below(256) as u8; }
            b
        }).collect()));
        cases.push(("本体をすべて 0", vec![{ let mut b = good.clone(); for x in b.iter_mut().skip(36) { *x = 0; } b }]));
        for (name, inputs) in &cases {
            let mut tally = Tally::default();
            for input in inputs {
                classify(input, &limits, &mut tally);
            }
            rows.push(vec![codec.label().to_string(), name.to_string(), tally.ok.to_string(), tally.rejected.to_string(), tally.panicked.to_string(), format!("{:.1}", tally.max_ms)]);
        }
        // 展開爆弾: 実際の展開後が 100MB だが、ヘッダーは 1MiB と偽る。
        let zeros = vec![0u8; 100 << 20];
        let bomb = snapshot_from_raw(&zeros, 1, Layout::Flat, codec);
        let mut understated = bomb.clone();
        understated[16..24].copy_from_slice(&(1u64 << 20).to_le_bytes());
        for (name, input) in [("展開爆弾（宣言 1MiB、実際 100MB）", &understated), ("展開爆弾（正直な宣言 100MB、上限 64MiB）", &bomb)] {
            let mut tally = Tally::default();
            let before = mem::usage().peak;
            classify(input, &limits, &mut tally);
            let grown = mem::usage().peak.saturating_sub(before);
            rows.push(vec![codec.label().to_string(), format!("{name}、ピークの増分 {}", human_bytes(grown)), tally.ok.to_string(), tally.rejected.to_string(), tally.panicked.to_string(), format!("{:.1}", tally.max_ms)]);
        }
    }
    report.heading("結果");
    report.table(&["方式", "入力", "正常に読めた", "拒否", "異常終了", "最大 ms"], &rows);
    report.line("正常に読めたのが破損の入力で起きた場合は、検証をすり抜けたことを意味する（反転がデータの意味を変えない位置などで起こりうる。CRC で検出されるはずなので、0 でなければ調査する）。");
    let errors: Vec<SnapshotError> = Vec::new();
    let _ = errors;
    report.finish(Some(out_dir));
    Ok(())
}
