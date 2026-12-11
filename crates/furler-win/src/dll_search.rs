//! DLL の探索先を、System32 に限る（`nfr/1.7`）。
//!
//! `SetDefaultDllDirectories` の設定は、プロセスの終了まで戻せず、他のプロセスに引き継がれない。
//! 実行ファイルの静的インポートは、`main` の前に解決されるため、対象外である。 このため、KnownDLLs でない DLL は、
//! 静的インポートにせず、`sysdll` で読み込む。
//! 設定に失敗しても、動作を続ける（この時点では、ログが未初期化のため、書かない）。

use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};

/// DLL の既定の探索先を、`%windir%\system32` だけにする。 成功したときは `true`。
///
/// `main` の先頭で、他の DLL を読み込む処理より前に呼ぶ。
#[must_use]
pub fn restrict_to_system32() -> bool {
    // SAFETY: 引数は定数のフラグだけで、ポインターを渡さない。 設定はプロセス全体に及ぶが、
    // 他のスレッドのメモリの安全性には影響しない。
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) != 0 }
}
