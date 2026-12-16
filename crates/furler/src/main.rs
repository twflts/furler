//! Furler のバイナリ。 単一インスタンスの判定、起動処理、メッセージ ループ（`furler-win` の `ui::run`）。

// Windows では、コンソール ウィンドウを出さない。
#![cfg_attr(windows, windows_subsystem = "windows")]

use furler_core::common::startup;
use std::time::SystemTime;

fn main() {
    // DLL の探索先を、他の処理より先に、System32 に限る（`nfr/1.7`）。 失敗しても続行する。
    #[cfg(windows)]
    let _ = furler_win::dll_search::restrict_to_system32();
    // 多重起動の判定は、保存先の初期化より前に行う（後から起動したプロセスが、一時ファイルを削除しないため）。
    #[cfg(windows)]
    let _instance = match furler_win::ui::instance::acquire() {
        furler_win::ui::instance::Acquire::AlreadyRunning => return,
        furler_win::ui::instance::Acquire::First(guard) => guard,
    };
    #[cfg(windows)]
    let layout = furler_win::known_folders::resolve_storage();
    #[cfg(not(windows))]
    let layout = Err(0);
    let started = startup::run(layout, SystemTime::now());
    if let Some(storage) = &started.storage {
        furler_core::common::trace::init(storage);
    }
    if let Some(log) = &started.log {
        startup::install_panic_hook(std::sync::Arc::clone(log));
    }
    #[cfg(windows)]
    {
        let code = furler_win::ui::run(started);
        // 正常終了は、`main` から戻る（`_instance` を破棄して、ミューテックスを閉じる）。 異常終了だけ、終了コードを返す。
        if code != 0 {
            std::process::exit(code);
        }
    }
    #[cfg(not(windows))]
    let _ = started;
}
