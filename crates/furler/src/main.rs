//! Furler のバイナリ。 単一インスタンスの判定、起動処理、メッセージ ループ（`furler-win` の `ui::run`）。

// Windows では、コンソール ウィンドウを出さない。
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
use furler_core::common::cli::{Command, HELP_TEXT, parse_args};
use furler_core::common::startup;
#[cfg(windows)]
use std::time::SystemTime;

/// 指定の誤りの終了コード（`command-line/4.1`）。
#[cfg(windows)]
const EXIT_USAGE: i32 = 2;

#[cfg(windows)]
fn main() {
    // DLL の探索先を、他の処理より先に、System32 に限る（`nfr/1.7`）。 失敗しても続行する。
    let _ = furler_win::dll_search::restrict_to_system32();
    // 正常終了は、`run` から戻る（ミューテックスを閉じる）。 異常終了だけ、終了コードを返す。
    let code = run();
    if code != 0 {
        std::process::exit(code);
    }
}

#[cfg(windows)]
fn usage_error(error: &furler_core::common::cli::UsageError) -> i32 {
    let text = format!("{}\n\n{HELP_TEXT}", error.message());
    furler_win::cli::message_box(&text, true);
    EXIT_USAGE
}

#[cfg(windows)]
fn run() -> i32 {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let options = match parse_args(&args) {
        Ok(o) => o,
        Err(e) => return usage_error(&e),
    };
    match options.command {
        Command::Help => {
            furler_win::cli::message_box(HELP_TEXT, false);
            return 0;
        }
        Command::Version => {
            let text = concat!("Furler ", env!("CARGO_PKG_VERSION"));
            furler_win::cli::message_box(text, false);
            return 0;
        }
        Command::Run | Command::Quit => {}
    }
    // 指定の検査は、フォルダーとファイルを作る前に、終える（`command-line/4.3`）。
    let prepared = match furler_win::cli::prepare(&options) {
        Ok(p) => p,
        Err(e) => return usage_error(&e),
    };
    if options.command == Command::Quit {
        return furler_win::cli::quit(prepared.suffix.as_deref());
    }
    // 多重起動の判定は、保存先の初期化より前に行う（後から起動したプロセスが、一時ファイルを削除しないため）。
    let _instance = match furler_win::ui::instance::acquire(prepared.suffix.as_deref()) {
        furler_win::ui::instance::Acquire::AlreadyRunning => return 0,
        furler_win::ui::instance::Acquire::First(guard) => guard,
    };
    #[cfg(feature = "hook-trace")]
    if let Ok(layout) = &prepared.layout {
        furler_win::hooktrace::set_dir(layout.local_dir.clone());
    }
    let started = startup::run(prepared.layout, SystemTime::now(), options.log_level);
    if let Some(storage) = &started.storage {
        furler_core::common::trace::init(storage);
    }
    if let Some(log) = &started.log {
        startup::install_panic_hook(std::sync::Arc::clone(log));
    }
    let launch = furler_win::ui::Launch {
        overrides: options.overrides(),
        suffix: prepared.suffix,
        name: prepared.name,
    };
    furler_win::ui::run(started, &launch)
}

/// Windows 以外では、何もしない（ワークスペースの型検査と試験のため）。
#[cfg(not(windows))]
fn main() {
    let _ = startup::run;
}
