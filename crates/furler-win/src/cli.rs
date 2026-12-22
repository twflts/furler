//! 起動のオプションの、Win32 の部分（仕様 `command-line`）。 保存先の決定、ダイアログ、`--quit`。

use crate::env_lookup::get_env;
use crate::fs_path::wide;
use crate::known_folders::resolve_storage;
use crate::sysinfo::furler_running;
use crate::ui::app::CLASS_NAME;
use crate::ui::instance::QUIT_MESSAGE;
use furler_core::common::cli::{
    Env, Options, UsageError, canonical_path, instance_suffix, object_name, plain_path,
    resolve_locations,
};
use furler_core::common::store::StorageLayout;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, SYNCHRONIZE};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
    MB_SETFOREGROUND, MessageBoxW, PostMessageW, RegisterWindowMessageW,
};

/// `--quit` が、対象の終了を待つ時間（ミリ秒。 `command-line/5.5`）。
const QUIT_WAIT_MS: u32 = 10_000;

/// 起動のオプションから決めた、保存先とインスタンス。
#[derive(Debug)]
pub struct Prepared {
    /// 保存先。 指定がなく、既定のフォルダーを得られない場合は、OS のエラー番号。
    pub layout: Result<StorageLayout, u32>,
    /// ミューテックスとウィンドウのクラスの名前の接尾辞。 データ フォルダーが既定なら `None`。
    pub suffix: Option<String>,
    /// 通知領域で区別する名前。 データ フォルダーが既定なら `None`。
    pub name: Option<String>,
    /// `--profile-dir` のフォルダー。
    pub profile_dir: Option<PathBuf>,
}

fn is_remote_drive(root: &str) -> bool {
    let root = wide(root);
    // SAFETY: `root` は NUL で終わる UTF-16 の列で、呼び出しの間、有効である。
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
}

fn absolute(path: &str) -> Option<String> {
    std::path::absolute(path)
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
}

fn canonical(path: &Path) -> PathBuf {
    canonical_path(path, &|p| std::fs::canonicalize(p).ok())
}

/// 保存先とインスタンスを決める。 フォルダーとファイルは、作らない（`command-line/4.3`）。
///
/// # Errors
/// パスの指定の誤り、`--config` のファイルがない。
pub fn prepare(options: &Options) -> Result<Prepared, UsageError> {
    let default = resolve_storage();
    if options.config.is_none() && options.profile_dir.is_none() && options.data_dir.is_none() {
        return Ok(Prepared {
            layout: default,
            suffix: None,
            name: None,
            profile_dir: None,
        });
    }
    let env = Env {
        lookup: &get_env,
        absolute: &absolute,
        is_remote_drive: &is_remote_drive,
    };
    let locations = resolve_locations(options, default.as_ref().ok(), &env)?;
    if let Some(file) = &locations.layout.config_file
        && !file.is_file()
    {
        return Err(UsageError::NoConfigFile(file.display().to_string()));
    }
    // データ フォルダーの指定がなければ、既定のインスタンスである。
    let suffix = if options.data_dir.is_some() || options.profile_dir.is_some() {
        let option = if options.data_dir.is_some() {
            "--data-dir"
        } else {
            "--profile-dir"
        };
        let data = canonical(&locations.layout.local_dir);
        let data = data.to_string_lossy();
        // ジャンクションの先がネットワーク上の場合も、指定の誤りにする。
        let Some(data) = plain_path(&data) else {
            return Err(UsageError::NotLocal(option, data.into_owned()));
        };
        let default_data = default.ok().map(|d| canonical(&d.local_dir));
        let default_data = default_data.and_then(|p| plain_path(&p.to_string_lossy()));
        instance_suffix(&data, default_data.as_deref())
    } else {
        None
    };
    let name = suffix.as_ref().and(locations.custom_name);
    Ok(Prepared {
        layout: Ok(locations.layout),
        suffix,
        name,
        profile_dir: locations.profile_dir,
    })
}

/// 情報、または指定の誤りのダイアログを表示する。
pub fn message_box(text: &str, error: bool) {
    let text = wide(text);
    let title = wide("Furler");
    let icon = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    // SAFETY: 文字列は NUL で終わる UTF-16 の列で、呼び出しの間、有効である。 親のウィンドウはない。
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_SETFOREGROUND | icon,
        );
    }
}

/// 同じデータ フォルダーの Furler に終了を指示し、終了を待つ（`command-line/5.3`〜`5.5`）。 戻り値は終了コード。
#[must_use]
pub fn quit(suffix: Option<&str>) -> i32 {
    let class = wide(&object_name(CLASS_NAME, suffix));
    // SAFETY: クラス名は NUL で終わる。 ハンドルは、この中で閉じる。 `pid` は、書き込み先である。
    unsafe {
        let window = FindWindowW(class.as_ptr(), std::ptr::null());
        if window.is_null() {
            // ウィンドウがなく、ミューテックスだけがある場合（起動の途中、権限の高いプロセス）は、終了させられない。
            return i32::from(furler_running(suffix) != Some(false));
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, &raw mut pid);
        let process = OpenProcess(SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return 1;
        }
        let message = RegisterWindowMessageW(wide(QUIT_MESSAGE).as_ptr());
        let ended = message != 0
            && PostMessageW(window, message, 0, 0) != 0
            && WaitForSingleObject(process, QUIT_WAIT_MS) == WAIT_OBJECT_0;
        CloseHandle(process);
        i32::from(!ended)
    }
}
