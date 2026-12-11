//! PoC-02: 保存の途中の強制終了に対する、原子的な保存の確認。

use crate::args::Args;
use crate::new_report;
use poc_core::snapshot::{read_snapshot, write_atomic, write_snapshot, Codec, Layout, Limits};
use poc_core::synth::{Corpus, Profile, Rng};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

fn limits() -> Limits {
    Limits { max_raw: 1 << 30, max_items: 1 << 26, max_name_len: 4096 }
}

/// 子プロセス: スナップショットを保存し続ける。親が強制終了する。
pub fn run_child(args: &Args) -> Result<(), String> {
    let dir = PathBuf::from(args.get("dir").ok_or("--dir が必要")?);
    let count = args.usize("count", 50_000);
    let mut corpus = Corpus::generate(count, &Profile::default(), 11);
    let target = dir.join("snapshot.bin");
    let mut sequence = 0u64;
    loop {
        sequence += 1;
        corpus.files[0].name = format!("sequence_{sequence}.txt");
        let bytes = write_snapshot(&corpus, Layout::DirTable, Codec::Ruzstd);
        write_atomic(&target, &bytes).map_err(|e| e.to_string())?;
    }
}

pub fn run(args: &Args, out_dir: &Path, tag: &str) -> Result<(), String> {
    let iterations = args.usize("iterations", 200);
    let count = args.usize("count", 50_000);
    let dir = args.get("dir").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("poc_atomic"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut rng = Rng::new(21);
    let (mut valid, mut missing, mut broken, mut leftover_tmp) = (0usize, 0usize, 0usize, 0usize);
    let mut broken_reasons: Vec<String> = Vec::new();
    for round in 0..iterations {
        let mut child = Command::new(&exe)
            .args(["atomic-child", "--dir", &dir.to_string_lossy(), "--count", &count.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(u64::from(150 + rng.below(450))));
        let _ = child.kill();
        let _ = child.wait();
        let target = dir.join("snapshot.bin");
        match std::fs::read(&target) {
            Err(_) => missing += 1,
            Ok(bytes) => match read_snapshot(&bytes, &limits()) {
                Ok(_) => valid += 1,
                Err(e) => {
                    broken += 1;
                    broken_reasons.push(format!("回 {round}: {e:?}"));
                }
            },
        }
        if dir.join("snapshot.tmp").exists() {
            leftover_tmp += 1;
        }
    }
    let mut report = new_report("poc02_atomic", "PoC-02 原子的な保存（強制終了）", tag);
    report.heading("結果");
    report.item(&format!("試行: {iterations} 回（保存を繰り返す子プロセスを、150〜600 ms の乱数の時点で強制終了）"));
    report.item(&format!("検証に成功: {valid} 回"));
    report.item(&format!("snapshot.bin がなかった: {missing} 回（最初の保存の完了前の強制終了。初回のみ許容）"));
    report.item(&format!("壊れたスナップショットが残った: {broken} 回"));
    report.item(&format!("一時ファイル（snapshot.tmp）が残った: {leftover_tmp} 回（次回の保存で上書きされる。起動時に削除してよい）"));
    for reason in broken_reasons.iter().take(10) {
        report.item(reason);
    }
    report.finish(Some(out_dir));
    let _ = std::fs::remove_dir_all(&dir);
    if broken > 0 { Err(format!("壊れたスナップショットが {broken} 回残った")) } else { Ok(()) }
}
