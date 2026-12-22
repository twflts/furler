//! `furler-inspect`: 保存ファイル（スナップショット、履歴）の内容を表示する（`nfr/10.5`）。 読み取りだけを行う。
//!
//! 使い方は `--help`。 ファイルを指定しないとき、保存先（`%LOCALAPPDATA%\Furler`）の保存ファイルを一覧にする。

#![allow(clippy::print_stdout, clippy::print_stderr)]

use furler_core::common::cli::Options;
use furler_tools::inspect::{
    MAX_INPUT_BYTES, USAGE, data_label, inspect_bytes, parse_args, render_summaries,
    summarize_storage,
};
use std::process::ExitCode;

/// 保存先のフォルダー（ローカル用）。
#[cfg(windows)]
fn local_dir(locations: &Options) -> Result<std::path::PathBuf, String> {
    furler_win::cli::prepare(locations)
        .map_err(|e| e.message())?
        .layout
        .map(|l| l.local_dir)
        .map_err(|code| format!("保存先を解決できない（OS エラー {code}）"))
}

#[cfg(not(windows))]
fn local_dir(_: &Options) -> Result<std::path::PathBuf, String> {
    Err("保存先の自動検出は、Windows だけで使える。 ファイルを指定する".to_string())
}

/// 終了コード: 引数の誤りは 2、実行時の失敗は 1（`furler-report` と同じ）。
enum Failure {
    Usage(String),
    Runtime(String),
}

fn run(args: &[String]) -> Result<(), Failure> {
    let o = parse_args(args).map_err(Failure::Usage)?;
    if o.help {
        print!("{USAGE}");
        return Ok(());
    }
    run_options(&o).map_err(Failure::Runtime)
}

fn run_migrate_config(input: &str, out: Option<&str>) -> Result<(), String> {
    let run = furler_tools::migrate::run_migrate(
        std::path::Path::new(input),
        out.map(std::path::Path::new),
    )?;
    if let Some(text) = run.stdout {
        print!("{text}");
    }
    if run.todo_count > 0 {
        eprintln!(
            "確認が要る箇所が {} 件ある。 出力の `# TODO:` を探して、確認する",
            run.todo_count
        );
    }
    Ok(())
}

/// 接続しているモニターの一覧。 モニターごとの DPI に対応させてから列挙する（画素の値と DPI を、仮想化なしで得るため）。
#[cfg(windows)]
fn monitors_text() -> Result<String, String> {
    furler_win::monitors::enable_per_monitor_dpi_awareness();
    let infos: Option<Vec<_>> = furler_win::monitors::enumerate()
        .map(|entries| entries.into_iter().map(|e| e.info).collect());
    furler_tools::inspect::render_monitors(infos.as_deref())
}

#[cfg(not(windows))]
fn monitors_text() -> Result<String, String> {
    Err("--monitors は、Windows だけで使える".to_string())
}

fn run_options(o: &furler_tools::inspect::Options) -> Result<(), String> {
    if let Some(input) = &o.migrate_config {
        return run_migrate_config(input, o.out.as_deref());
    }
    let text = if o.monitors {
        monitors_text()?
    } else if o.path.is_empty() {
        let dir = local_dir(&o.locations)?;
        render_summaries(data_label(&o.locations), &summarize_storage(&dir))
    } else {
        // 入力を書き換えない（`--out` に入力と同じパスを指定すると、入力を上書きするため、拒否する。 全体レビュー U31）。
        if let Some(out) = &o.out
            && let (Ok(a), Ok(b)) = (std::fs::canonicalize(&o.path), std::fs::canonicalize(out))
            && a == b
        {
            return Err("--out に、入力と同じファイルは指定できない".to_string());
        }
        // 保存ファイルは、上限（スナップショットの宣言の上限）を超えない。 超えるファイルは、読まない。
        let size = std::fs::metadata(&o.path)
            .map_err(|e| format!("読めない: {e}"))?
            .len();
        if size > MAX_INPUT_BYTES {
            return Err(format!(
                "大きすぎる（{size} バイト。 上限 {MAX_INPUT_BYTES} バイト）"
            ));
        }
        let bytes = std::fs::read(&o.path).map_err(|e| format!("読めない: {e}"))?;
        inspect_bytes(&o.path, &bytes, o)?
    };
    match &o.out {
        Some(path) => std::fs::write(path, text.as_bytes()).map_err(|e| format!("書けない: {e}")),
        None => {
            print!("{text}");
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    // DLL の探索先を、他の処理より先に、System32 に限る（`nfr/1.7`。 本体 `furler.exe` と同じ。 全体レビュー ACT-09）。 失敗しても続行する。
    #[cfg(windows)]
    let _ = furler_win::dll_search::restrict_to_system32();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        // 引数の誤りだけ、使い方を添える（実行時の失敗に、使い方の全文を出さない）。
        Err(Failure::Usage(e)) => {
            eprintln!("エラー: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Runtime(e)) => {
            eprintln!("エラー: {e}");
            ExitCode::from(1)
        }
    }
}
