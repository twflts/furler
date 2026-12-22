//! 縮小した画像の保存のファイル（`icons.bin`）の読み書き（`ui/12.8`、`12.11`、`12.14`）。
//!
//! 保存先は、本体とは別の `Storage` で扱う（キャッシュに書けなくても、本体の保存先の状態を変えない）。 読み込みと、
//! 5 分ごとの保存は、別のスレッドで行い、終わったらメイン ウィンドウに `WM_APP_ICON` を送る。 終了のときの保存は、
//! 呼び出したスレッドで行う。 形式の解読と作成は、core の `iconcache` が行う。

use super::icons::WM_APP_ICON;
use furler_core::common::diag::DiagBag;
use furler_core::common::store::{Dir, Storage, StorageLayout, StorageState};
use furler_core::ui::iconcache::{LoadedEntry, MAX_FILE_BYTES, decode};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

/// 保存のファイルの名前（設計の「保存のファイル」）。
const FILE_NAME: &str = "icons.bin";

/// 読み込みの結果。
#[derive(Debug)]
pub enum LoadOutcome {
    /// 読めた（ファイルがない場合は、空）。
    Loaded(Vec<LoadedEntry>),
    /// 読めない、上限を超える、壊れている、形式が異なる（`ui/12.11`）。
    Unreadable,
}

/// 別のスレッドの結果を、UI のスレッドに渡す欄。
#[derive(Debug, Default)]
struct Results {
    /// 読み込みの結果と、読んだ保存先。
    loaded: Option<(PathBuf, LoadOutcome)>,
    /// 書き込みに失敗したか。
    write_failed: bool,
}

/// 1 つの保存先。
#[derive(Debug)]
pub struct IconDisk {
    dir: PathBuf,
    storage: Arc<Mutex<Storage>>,
    results: Arc<Mutex<Results>>,
    /// 書き込みに失敗した後は、保存をやめる（`ui/12.8` の設計の「異常系」）。
    stopped: bool,
    hwnd: isize,
    /// 直近の、背景の書き込みのスレッド（終了のとき、書き終わるまで待つ。 全体レビュー WIN-12）。
    writer: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl IconDisk {
    /// 保存先 `dir` を扱う。 フォルダーは、最初の保存のときに作る。
    #[must_use]
    pub fn new(dir: PathBuf, hwnd: HWND) -> Self {
        let mut storage = Storage::new(StorageLayout {
            config_dir: dir.clone(),
            config_file: None,
            local_dir: dir.clone(),
        });
        // 書き込みの途中で終了して残った、一時ファイル（`icons.bin.tmp`）を消す（全体レビュー WIN-12）。
        storage.cleanup_stale_tmp();
        Self {
            dir,
            storage: Arc::new(Mutex::new(storage)),
            results: Arc::new(Mutex::new(Results::default())),
            stopped: false,
            hwnd: hwnd as isize,
            writer: Mutex::new(None),
        }
    }

    /// 背景の書き込みが続いていれば、終わるまで待つ（終了のとき。 途中で終了すると、一時ファイルが残る）。
    pub fn wait_for_writer(&self) {
        let handle = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }

    /// 保存先のフォルダー。
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 別のスレッドで読み込む。 結果は [`Self::take_loaded`] で受け取る。
    pub fn spawn_load(&self) {
        let storage = Arc::clone(&self.storage);
        let results = Arc::clone(&self.results);
        let dir = self.dir.clone();
        let hwnd = self.hwnd;
        let _ = std::thread::Builder::new()
            .name("furler-icon-load".to_string())
            .spawn(move || {
                let read = storage
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .read_limited(Dir::Local, FILE_NAME, MAX_FILE_BYTES as u64);
                let outcome = match read {
                    Ok(None) => LoadOutcome::Loaded(Vec::new()),
                    Ok(Some(bytes)) => {
                        decode(&bytes).map_or(LoadOutcome::Unreadable, LoadOutcome::Loaded)
                    }
                    Err(_) => LoadOutcome::Unreadable,
                };
                results
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .loaded = Some((dir, outcome));
                // SAFETY: ウィンドウが破棄済みなら、失敗するだけ。
                unsafe { PostMessageW(hwnd as HWND, WM_APP_ICON, 0, 0) };
            });
    }

    /// 読み込みの結果（この保存先のものだけ）。 まだなら `None`。
    pub fn take_loaded(&self) -> Option<LoadOutcome> {
        let mut r = self.results.lock().unwrap_or_else(PoisonError::into_inner);
        match r.loaded.take() {
            Some((dir, outcome)) if dir == self.dir => Some(outcome),
            _ => None,
        }
    }

    /// 書き込みの失敗を、1 回だけ返す（以後は保存しない）。
    pub fn take_write_failure(&mut self) -> bool {
        let failed = std::mem::take(
            &mut self
                .results
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .write_failed,
        );
        if failed {
            self.stopped = true;
        }
        failed
    }

    /// 保存をやめたか。
    #[must_use]
    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// 書く。 `background` なら別のスレッドで書き、そうでなければ（終了のとき）このスレッドで書く。
    pub fn save(&self, bytes: Vec<u8>, background: bool) {
        if self.stopped {
            return;
        }
        let storage = Arc::clone(&self.storage);
        let results = Arc::clone(&self.results);
        let hwnd = self.hwnd;
        let write = move || {
            let ok = write_file(&storage, &bytes);
            if !ok {
                results
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .write_failed = true;
            }
            if background {
                // SAFETY: ウィンドウが破棄済みなら、失敗するだけ。
                unsafe { PostMessageW(hwnd as HWND, WM_APP_ICON, 0, 0) };
            }
        };
        if background {
            // 前の書き込みが続いていれば、終わるまで待ってから、次を始める（同じ一時ファイルを、同時に書かない）。
            self.wait_for_writer();
            if let Ok(h) = std::thread::Builder::new()
                .name("furler-icon-save".to_string())
                .spawn(write)
            {
                *self.writer.lock().unwrap_or_else(PoisonError::into_inner) = Some(h);
            }
        } else {
            self.wait_for_writer();
            write();
        }
    }
}

impl Drop for IconDisk {
    fn drop(&mut self) {
        self.wait_for_writer();
    }
}

/// フォルダーを作り、一時ファイルを経て書く。 失敗の診断は、呼び出し側が 1 つの警告にまとめるため、捨てる。
fn write_file(storage: &Mutex<Storage>, bytes: &[u8]) -> bool {
    let mut s = storage.lock().unwrap_or_else(PoisonError::into_inner);
    let mut bag = DiagBag::new();
    if s.ensure_dirs(&mut bag) != StorageState::Writable {
        return false;
    }
    s.write_atomic(Dir::Local, FILE_NAME, bytes, &mut bag)
        .is_ok()
}
