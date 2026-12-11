//! PoC の測定ツール。Linux と Windows の両方で動く。
//!
//! 使い方: poc-bench <サブコマンド> [オプション]。`poc-bench help` を参照。

mod args;
mod atomic;
mod config_cmd;
mod decor_cmd;
mod display_cmd;
mod iconscale_cmd;
mod index_cmd;
mod pattern_cmd;
mod scanstat;
mod snapshot_cmd;
mod updates_cmd;

use args::Args;
use poc_core::report::Report;
use std::path::PathBuf;

const HELP: &str = "\
poc-bench: PoC の測定ツール

  index     --count N [--variants a,b,c,p1,p2] [--threads 1,2,4,8] [--iterations 200]
            [--indexes K] [--profile FILE] [--seed S]            PoC-01 索引と検索の性能
  updates   --count N [--ops M] [--path-mode name|p1|p2]          PoC-01 変更の適用の費用
  snapshot  --count N [--codecs raw,ruzstd,lz4,deflate,zstd]      PoC-02 圧縮と復元の時間
  snapshot-corrupt                                                PoC-02 破損への耐性
  atomic    [--iterations 200] [--dir DIR] [--count 50000]        PoC-02 原子的な保存
  pattern   semantics|redos|perf|utf16 [--count N]                PoC-03 パターンと正規表現
  display                                                         PoC-04 安全な表示
  config                                                          PoC-05 設定の解析方式
  keys                                                            PoC-05 キー表記
  scanstat  DIR... [--profile-out FILE]                           実際の名前の分布の集計
  iconscale [--iterations 2000]                                   PoC-13 アイコンの縮小の計算の時間
  decor     [--iterations 2000] [--rows 50]                       PoC-18 装飾の規則の評価の時間

共通: --out DIR（レポートの保存先。省略時は ./poc-results）、--tag 名前（機器の識別）
";

fn main() {
    let args = Args::parse(std::env::args().skip(1).collect());
    let command = args.positional.first().cloned().unwrap_or_default();
    let out_dir = args.get("out").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("poc-results"));
    let tag = args.get("tag").unwrap_or("host").to_string();
    let result = match command.as_str() {
        "index" => index_cmd::run(&args, &out_dir, &tag),
        "updates" => updates_cmd::run(&args, &out_dir, &tag),
        "snapshot" => snapshot_cmd::run(&args, &out_dir, &tag),
        "snapshot-corrupt" => snapshot_cmd::run_corrupt(&out_dir, &tag),
        "atomic" => atomic::run(&args, &out_dir, &tag),
        "atomic-child" => atomic::run_child(&args),
        "pattern" => pattern_cmd::run(&args, &out_dir, &tag),
        "display" => display_cmd::run(&out_dir, &tag),
        "config" => config_cmd::run(&out_dir, &tag),
        "config-one" => config_cmd::run_one(&args),
        "keys" => config_cmd::run_keys(&out_dir, &tag),
        "scanstat" => scanstat::run(&args),
        "decor" => decor_cmd::run(&args, &out_dir, &tag),
        "iconscale" => iconscale_cmd::run(args.get("iterations").and_then(|s| s.parse().ok()).unwrap_or(2000)),
        _ => {
            print!("{HELP}");
            Ok(())
        }
    };
    if let Err(message) = result {
        eprintln!("エラー: {message}");
        std::process::exit(1);
    }
}

/// レポートを作る。
pub fn new_report(id: &str, title: &str, tag: &str) -> Report {
    Report::new(id, title, tag)
}
