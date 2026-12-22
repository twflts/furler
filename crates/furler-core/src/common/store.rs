//! 保存先のフォルダー構成と、保存・読み込みの共通の手順（`nfr/4`、`nfr/7.2`）。
//!
//! ファイルの作成と書き込みは、すべてこの型を経由する（`nfr/4.5`）。 パスの解決は、Win32 層が
//! [`StorageLayout`] にして渡す（コアは、環境変数を読まない）。

use super::config_read::CONFIG_FILE;
use super::diag::{CommonDiag, Detail, Diag, DiagBag};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// 保存先の 2 つのフォルダー。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageLayout {
    /// 設定用（`%APPDATA%\Furler`）。 PC 間で共有してよい小さな内容だけを置く。
    pub config_dir: PathBuf,
    /// `--config` で指定した設定ファイル。 `Some` の間、`config_dir` には、作成も削除もしない。
    pub config_file: Option<PathBuf>,
    /// ローカル用（`%LOCALAPPDATA%\Furler`）。 履歴、スナップショット、ログを置く。
    pub local_dir: PathBuf,
}

/// どちらのフォルダーか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// 設定用。
    Config,
    /// ローカル用。
    Local,
}

/// 保存先の状態。 `ReadOnly` から `Writable` への遷移はない（再起動で、`Writable` になる）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageState {
    /// 書き込める。
    Writable,
    /// 作成または書き込みが、権限の失敗になった。 以後の書き込みは実行しない。
    ReadOnly,
}

/// 保存と読み込みの失敗。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// 保存先が `ReadOnly` で、書き込まなかった。
    ReadOnly,
    /// ファイルが、指定の上限を超えている。
    TooLarge {
        /// ファイルの大きさ（バイト）。
        bytes: u64,
    },
    /// 新規作成の対象が、すでに存在する。
    Exists,
    /// ファイル名が、許可する形式でない。
    BadName,
    /// OS の入出力の失敗（一時的な失敗を含む）。
    Io {
        /// OS のエラー番号（得られない場合は 0）。
        os_error: u32,
    },
}

/// 失敗の分類。 権限の失敗だけが、保存しない状態への遷移になる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FailClass {
    Permission,
    Transient,
}

pub(crate) fn classify(e: &io::Error) -> FailClass {
    match e.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            FailClass::Permission
        }
        _ => FailClass::Transient,
    }
}

/// 置き換え（`rename`）の再試行の回数と間隔。 ウイルス対策や同期のアプリが、対象のファイルを一時的に開いていると、
/// アクセス拒否になるため（全体レビュー A6）。
const RENAME_ATTEMPTS: u32 = 3;
const RENAME_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// `from` を `to` に置き換える。 失敗したときは、短い間隔で再試行する。
fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if attempt >= RENAME_ATTEMPTS => return Err(e),
            Err(_) => {
                attempt += 1;
                std::thread::sleep(RENAME_RETRY_INTERVAL);
            }
        }
    }
}

/// `rename_with_retry`。 ただし、元のファイルがないとき（世代が、まだない）は、再試行せずに、すぐに返す。
fn rename_with_retry_unless_missing(from: &Path, to: &Path) -> io::Result<()> {
    if !from.exists() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    rename_with_retry(from, to)
}

fn os_code(e: &io::Error) -> u32 {
    e.raw_os_error()
        .and_then(|c| u32::try_from(c).ok())
        .unwrap_or(0)
}

/// ファイル名を検査する。 英数字、`.`、`_`、`-` だけを受け、区切り、`..`、先頭の `.` 以外の特殊な形を拒否する。
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn read_path(path: &Path, max_bytes: u64) -> Result<Option<Vec<u8>>, StoreError> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(StoreError::Io {
                os_error: os_code(&e),
            });
        }
    };
    let meta = file.metadata().map_err(|e| StoreError::Io {
        os_error: os_code(&e),
    })?;
    if meta.len() > max_bytes {
        return Err(StoreError::TooLarge { bytes: meta.len() });
    }
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| StoreError::Io {
            os_error: os_code(&e),
        })?;
    if buf.len() as u64 > max_bytes {
        return Err(StoreError::TooLarge {
            bytes: buf.len() as u64,
        });
    }
    Ok(Some(buf))
}

/// 保存先の操作。 複数のスレッドで共有するときは、呼び出し側が `Mutex` で包む。
#[derive(Debug)]
pub struct Storage {
    layout: StorageLayout,
    state: StorageState,
}

impl Storage {
    /// 保存先の構成から作る。 状態は `Writable` である（作成の失敗で `ReadOnly` になる）。
    #[must_use]
    pub fn new(layout: StorageLayout) -> Self {
        Self {
            layout,
            state: StorageState::Writable,
        }
    }

    /// 保存先を解決できなかったときの、何も書かない保存先（状態は `ReadOnly`）。
    #[must_use]
    pub fn unavailable() -> Self {
        Self {
            layout: StorageLayout {
                config_dir: PathBuf::new(),
                config_file: None,
                local_dir: PathBuf::new(),
            },
            state: StorageState::ReadOnly,
        }
    }

    /// 現在の状態。
    #[must_use]
    pub fn state(&self) -> StorageState {
        self.state
    }

    /// 保存先のフォルダー（設定ファイルを開く、データのフォルダーを開く、のために使う）。
    #[must_use]
    pub fn dir_path(&self, d: Dir) -> &Path {
        self.dir(d)
    }

    /// 設定ファイルのパス。
    #[must_use]
    pub fn config_path(&self) -> PathBuf {
        self.layout
            .config_file
            .clone()
            .unwrap_or_else(|| self.layout.config_dir.join(CONFIG_FILE))
    }

    /// `--config` で設定ファイルが指定されているか。
    #[must_use]
    pub fn has_config_file(&self) -> bool {
        self.layout.config_file.is_some()
    }

    /// 設定ファイルを、上限つきで読む。 存在しなければ `Ok(None)`。
    ///
    /// # Errors
    /// `read_limited` と同じ。
    pub fn read_config(&self, max_bytes: u64) -> Result<Option<Vec<u8>>, StoreError> {
        match &self.layout.config_file {
            Some(path) => read_path(path, max_bytes),
            None => self.read_limited(Dir::Config, CONFIG_FILE, max_bytes),
        }
    }

    fn dir(&self, d: Dir) -> &Path {
        match d {
            Dir::Config => &self.layout.config_dir,
            Dir::Local => &self.layout.local_dir,
        }
    }

    fn path(&self, d: Dir, name: &str) -> Result<PathBuf, StoreError> {
        // 保存先がないとき（`unavailable`）は、カレント ディレクトリを読み書きしない。
        if !valid_name(name) || self.dir(d).as_os_str().is_empty() {
            return Err(StoreError::BadName);
        }
        Ok(self.dir(d).join(name))
    }

    /// 権限の失敗なら `ReadOnly` にして、警告を 1 回だけ出す。 それ以外は、一時的な失敗の警告にする。
    fn note_failure(&mut self, e: &io::Error, bag: &mut DiagBag) -> StoreError {
        let code = os_code(e);
        match classify(e) {
            FailClass::Permission => {
                if self.state == StorageState::Writable {
                    self.state = StorageState::ReadOnly;
                    bag.push(Diag::new(
                        CommonDiag::StorageReadOnly,
                        Detail::OsError(code),
                    ));
                }
            }
            FailClass::Transient => {
                bag.push(Diag::new(
                    CommonDiag::StoreWriteFailed,
                    Detail::OsError(code),
                ));
            }
        }
        StoreError::Io { os_error: code }
    }

    /// 置き換えの失敗の警告。 作成と書き込みの失敗と違い、権限の失敗でも `ReadOnly` にしない（相手が一時的に開いている場合があるため）。
    fn note_transient(e: &io::Error, bag: &mut DiagBag) -> StoreError {
        let code = os_code(e);
        bag.push(Diag::new(
            CommonDiag::StoreWriteFailed,
            Detail::OsError(code),
        ));
        StoreError::Io { os_error: code }
    }

    /// 2 つのフォルダーを、存在しなければ作成する（`nfr/4.3`）。 失敗した場合は、`ReadOnly` にして警告する（`nfr/4.4`）。
    pub fn ensure_dirs(&mut self, bag: &mut DiagBag) -> StorageState {
        let config = (!self.has_config_file()).then_some(Dir::Config);
        for d in config.into_iter().chain([Dir::Local]) {
            if let Err(e) = fs::create_dir_all(self.dir(d)) {
                self.state = StorageState::ReadOnly;
                bag.push(Diag::new(
                    CommonDiag::StorageUnavailable,
                    Detail::OsError(os_code(&e)),
                ));
                break;
            }
        }
        self.state
    }

    /// ローカル用フォルダーの、保存の途中の一時ファイル（`*.tmp`）を削除する。 設定用フォルダーは、Furler が作る
    /// `config.toml.tmp`（既定の設定の作成の途中で終了したときの残り）だけを削除し、ほかのファイルは、対象にしない
    /// （全体レビュー CFG-10）。
    pub fn cleanup_stale_tmp(&mut self) {
        if self.state != StorageState::ReadOnly
            && !self.has_config_file()
            // 設定用フォルダーが空（保存先がない）の場合は、`path` が失敗する。
            && let Ok(stale) = self.path(Dir::Config, &format!("{CONFIG_FILE}.tmp"))
            && stale.is_file()
        {
            let _ = fs::remove_file(&stale);
        }
        let Ok(rd) = fs::read_dir(&self.layout.local_dir) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let is_tmp = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tmp"));
            if is_tmp && entry.file_type().is_ok_and(|t| t.is_file()) {
                let _ = fs::remove_file(&p);
            }
        }
    }

    /// 同じフォルダーの一時ファイルへ書き、同期し、置き換える（`nfr/4.6`）。 途中で終了しても、置き換え前の内容が残る。
    ///
    /// # Errors
    /// `ReadOnly`（書かなかった）、`BadName`、`Io`（失敗。 一時ファイルは削除を試みる）。
    pub fn write_atomic(
        &mut self,
        dir: Dir,
        name: &str,
        bytes: &[u8],
        bag: &mut DiagBag,
    ) -> Result<(), StoreError> {
        if self.state == StorageState::ReadOnly {
            return Err(StoreError::ReadOnly);
        }
        let target = self.path(dir, name)?;
        let tmp = self.path(dir, &format!("{name}.tmp"))?;
        let written = (|| -> io::Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(self.note_failure(&e, bag));
        }
        match rename_with_retry(&tmp, &target) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(Self::note_transient(&e, bag))
            }
        }
    }

    /// 上限つきで読む。 存在しなければ `Ok(None)`、上限を超えれば読まずに `TooLarge`（`nfr/7.2`）。
    ///
    /// # Errors
    /// `TooLarge`、`BadName`、`Io`。
    pub fn read_limited(
        &self,
        dir: Dir,
        name: &str,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        read_path(&self.path(dir, name)?, max_bytes)
    }

    /// ファイルを新規に作る。 すでに存在する場合は、書き換えずに `Exists` を返す（`nfr/5.10`）。
    ///
    /// # Errors
    /// `ReadOnly`、`Exists`、`BadName`、`Io`。 書き込みの途中で失敗した場合は、作ったファイルの削除を試みる。
    pub fn create_new(
        &mut self,
        dir: Dir,
        name: &str,
        bytes: &[u8],
        bag: &mut DiagBag,
    ) -> Result<(), StoreError> {
        if self.state == StorageState::ReadOnly {
            return Err(StoreError::ReadOnly);
        }
        let path = self.path(dir, name)?;
        // 存在するなら、一時ファイルを作らずに終える（作って消す往復と、途中終了での残りを避ける。 全体レビュー CFG-10）。
        if path.try_exists().unwrap_or(false) {
            return Err(StoreError::Exists);
        }
        // 一時ファイルに書いてから、置き換えずにリンクで名前を付ける。 途中で異常終了しても、途中まで書いたファイルが
        // 目的の名前で残らない（全体レビュー A18）。 リンクを作れない保存先では、直接作る。
        let tmp = self.path(dir, &format!("{name}.tmp"))?;
        let staged = (|| -> io::Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()
        })();
        if staged.is_ok() {
            let linked = fs::hard_link(&tmp, &path);
            let _ = fs::remove_file(&tmp);
            match linked {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(StoreError::Exists);
                }
                Err(_) => {}
            }
        } else {
            let _ = fs::remove_file(&tmp);
        }
        let mut f = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(StoreError::Exists),
            Err(e) => return Err(self.note_failure(&e, bag)),
        };
        if let Err(e) = f.write_all(bytes).and_then(|()| f.sync_all()) {
            drop(f);
            let _ = fs::remove_file(&path);
            return Err(self.note_failure(&e, bag));
        }
        Ok(())
    }

    /// フォルダー直下のファイル名の一覧（昇順）。 読めなければ空。 パスの形式の検査は、削除のときに行う。
    #[must_use]
    pub fn list_names(&self, dir: Dir) -> Vec<String> {
        let Ok(rd) = fs::read_dir(self.dir(dir)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    /// ファイルを削除する。 存在しなければ成功とする。 保存先が `ReadOnly` のときは、削除しない。
    ///
    /// # Errors
    /// `ReadOnly`（削除しなかった）、`BadName`、`Io`。
    pub fn remove_file(&self, dir: Dir, name: &str) -> Result<(), StoreError> {
        if self.state == StorageState::ReadOnly {
            return Err(StoreError::ReadOnly);
        }
        let path = self.path(dir, name)?;
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(StoreError::Io {
                os_error: os_code(&e),
            }),
        }
    }

    /// ファイルの大きさ（バイト）。 存在しなければ `None`。
    #[must_use]
    pub fn size(&self, dir: Dir, name: &str) -> Option<u64> {
        let path = self.path(dir, name).ok()?;
        fs::metadata(path).ok().map(|m| m.len())
    }

    /// ファイルの末尾に追記する（なければ作る）。 失敗しても、状態を変えない（ログの失敗が、保存を止めないため）。
    ///
    /// # Errors
    /// `ReadOnly`、`BadName`、`Io`。
    pub fn append(&self, dir: Dir, name: &str, bytes: &[u8]) -> Result<(), StoreError> {
        if self.state == StorageState::ReadOnly {
            return Err(StoreError::ReadOnly);
        }
        let path = self.path(dir, name)?;
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| f.write_all(bytes))
            .map_err(|e| StoreError::Io {
                os_error: os_code(&e),
            })
    }

    /// 世代を退避する（`name` → `name.1` → `name.2`）。 最も古い世代は削除する。 失敗しても、続けて試みる。
    ///
    /// # Errors
    /// 最初に起きた失敗（`BadName`、`Io`）。 すべて成功すれば `Ok`。
    pub fn rotate(&self, dir: Dir, name: &str, generations: u8) -> Result<(), StoreError> {
        if self.state == StorageState::ReadOnly {
            return Err(StoreError::ReadOnly);
        }
        let mut first: Option<StoreError> = None;
        let mut note = |r: io::Result<()>| {
            if let Err(e) = r
                && e.kind() != io::ErrorKind::NotFound
                && first.is_none()
            {
                first = Some(StoreError::Io {
                    os_error: os_code(&e),
                });
            }
        };
        let gen_path = |g: u8| self.path(dir, &format!("{name}.{g}"));
        if generations == 0 {
            return self.path(dir, name).map(|_| ());
        }
        let base = self.path(dir, name)?;
        note(fs::remove_file(gen_path(generations)?));
        // 他のプロセスが、一時的にファイルを開いていても、退避が失敗しないよう、再試行する（全体レビュー CFG-10）。
        for g in (1..generations).rev() {
            note(rename_with_retry_unless_missing(
                &gen_path(g)?,
                &gen_path(g + 1)?,
            ));
        }
        note(rename_with_retry_unless_missing(&base, &gen_path(1)?));
        first.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod unavailable_tests {
    use super::*;

    #[test]
    fn nfr_4_4_an_unavailable_storage_neither_reads_nor_writes() {
        let mut s = Storage::unavailable();
        let mut bag = DiagBag::new();
        assert_eq!(s.state(), StorageState::ReadOnly);
        assert!(
            s.write_atomic(Dir::Local, "history.bin", b"x", &mut bag)
                .is_err()
        );
        assert_eq!(
            s.read_limited(Dir::Local, "history.bin", 10),
            Err(StoreError::BadName)
        );
        assert!(s.list_names(Dir::Config).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// 試験用の一時フォルダー（終了時に削除する）。
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let p = std::env::temp_dir().join(format!("furler-store-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            Self(p)
        }
        fn layout(&self) -> StorageLayout {
            StorageLayout {
                config_dir: self.0.join("cfg"),
                config_file: None,
                local_dir: self.0.join("loc"),
            }
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ready(t: &Tmp) -> (Storage, DiagBag) {
        let mut s = Storage::new(t.layout());
        let mut bag = DiagBag::new();
        assert_eq!(s.ensure_dirs(&mut bag), StorageState::Writable);
        (s, bag)
    }

    #[test]
    fn nfr_5_10_create_new_reports_an_existing_file() {
        let root = std::env::temp_dir().join(format!("furler-exists-{}", std::process::id()));
        let mut s = Storage::new(StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        });
        let mut bag = DiagBag::new();
        s.ensure_dirs(&mut bag);
        assert_eq!(s.create_new(Dir::Local, "a", b"1", &mut bag), Ok(()));
        assert_eq!(
            s.create_new(Dir::Local, "a", b"2", &mut bag),
            Err(StoreError::Exists)
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_4_3_ensure_dirs_creates_missing_folders() {
        let t = Tmp::new();
        let (s, bag) = ready(&t);
        assert!(t.layout().config_dir.is_dir() && t.layout().local_dir.is_dir());
        assert_eq!(s.state(), StorageState::Writable);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn nfr_4_4_unavailable_folder_makes_storage_read_only_and_warns() {
        let t = Tmp::new();
        fs::create_dir_all(&t.0).unwrap();
        let blocker = t.0.join("file");
        fs::write(&blocker, b"x").unwrap();
        let mut s = Storage::new(StorageLayout {
            config_dir: blocker.join("cfg"),
            config_file: None,
            local_dir: t.0.join("loc"),
        });
        let mut bag = DiagBag::new();
        assert_eq!(s.ensure_dirs(&mut bag), StorageState::ReadOnly);
        assert_eq!(bag.all().len(), 1);
        assert_eq!(bag.all().first().map(|d| d.id), Some("storage.unavailable"));
        assert_eq!(
            s.write_atomic(Dir::Local, "a.bin", b"1", &mut bag),
            Err(StoreError::ReadOnly)
        );
        assert_eq!(
            s.create_new(Dir::Config, "c.toml", b"1", &mut bag),
            Err(StoreError::ReadOnly)
        );
        assert_eq!(
            s.append(Dir::Local, "l.log", b"1"),
            Err(StoreError::ReadOnly)
        );
    }

    #[test]
    fn nfr_4_4_permission_failure_switches_to_read_only_once_but_transient_does_not() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        let perm = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(
            s.note_failure(&perm, &mut bag),
            StoreError::Io { os_error: 0 }
        );
        assert_eq!(s.state(), StorageState::ReadOnly);
        s.note_failure(&perm, &mut bag);
        assert_eq!(
            bag.all()
                .iter()
                .filter(|d| d.id == "storage.read_only")
                .count(),
            1
        );
        let (mut s2, mut bag2) = ready(&Tmp::new());
        s2.note_failure(&io::Error::from(io::ErrorKind::StorageFull), &mut bag2);
        s2.note_failure(&io::Error::from(io::ErrorKind::ResourceBusy), &mut bag2);
        assert_eq!(s2.state(), StorageState::Writable);
        assert!(bag2.all().iter().all(|d| d.id == "store.write_failed"));
    }

    #[test]
    fn nfr_4_6_write_atomic_replaces_and_leaves_no_tmp() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        s.write_atomic(Dir::Local, "snap.bin", b"first", &mut bag)
            .unwrap();
        s.write_atomic(Dir::Local, "snap.bin", b"second-longer", &mut bag)
            .unwrap();
        assert_eq!(
            s.read_limited(Dir::Local, "snap.bin", 100)
                .unwrap()
                .as_deref(),
            Some(&b"second-longer"[..])
        );
        assert!(!t.layout().local_dir.join("snap.bin.tmp").exists());
    }

    #[test]
    fn nfr_4_6_interrupted_save_keeps_previous_content_and_tmp_is_cleaned() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        s.write_atomic(Dir::Local, "snap.bin", b"complete", &mut bag)
            .unwrap();
        // 保存の途中で終了した状態（一時ファイルだけが書きかけで残る）。
        fs::write(t.layout().local_dir.join("snap.bin.tmp"), b"partial").unwrap();
        assert_eq!(
            s.read_limited(Dir::Local, "snap.bin", 100)
                .unwrap()
                .as_deref(),
            Some(&b"complete"[..])
        );
        s.cleanup_stale_tmp();
        assert!(!t.layout().local_dir.join("snap.bin.tmp").exists());
        assert!(t.layout().local_dir.join("snap.bin").exists());
    }

    /// 設定用フォルダーの、既定の設定の作成の途中の残り（`config.toml.tmp`）は、削除する。 ほかのファイルは、残す
    /// （全体レビュー CFG-10）。
    #[test]
    fn nfr_4_6_cleanup_removes_only_the_stale_config_tmp_in_the_config_dir() {
        let t = Tmp::new();
        let (mut s, _bag) = ready(&t);
        let stale = t.layout().config_dir.join("config.toml.tmp");
        fs::write(&stale, b"partial").unwrap();
        let keep = t.layout().config_dir.join("user.tmp");
        fs::write(&keep, b"user's file").unwrap();
        s.cleanup_stale_tmp();
        assert!(!stale.exists());
        assert!(keep.exists());
    }

    /// 存在するファイルの新規作成は、一時ファイルを作らずに、`Exists` を返す（全体レビュー CFG-10）。
    #[test]
    fn nfr_5_10_create_new_over_an_existing_file_leaves_no_tmp() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        s.create_new(Dir::Config, "config.toml", b"first", &mut bag)
            .unwrap();
        assert_eq!(
            s.create_new(Dir::Config, "config.toml", b"second", &mut bag),
            Err(StoreError::Exists)
        );
        assert!(!t.layout().config_dir.join("config.toml.tmp").exists());
        assert_eq!(
            fs::read(t.layout().config_dir.join("config.toml")).unwrap(),
            b"first"
        );
    }

    #[test]
    fn nfr_4_6_cleanup_does_not_touch_config_dir() {
        let t = Tmp::new();
        let (mut s, _bag) = ready(&t);
        let keep = t.layout().config_dir.join("user.tmp");
        fs::write(&keep, b"user's file").unwrap();
        s.cleanup_stale_tmp();
        assert!(keep.exists());
    }

    #[test]
    fn nfr_7_2_read_limited_rejects_over_limit_missing_is_none_and_exact_limit_ok() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        assert_eq!(s.read_limited(Dir::Local, "none.bin", 10), Ok(None));
        s.write_atomic(Dir::Local, "a.bin", &[7u8; 10], &mut bag)
            .unwrap();
        assert_eq!(
            s.read_limited(Dir::Local, "a.bin", 10)
                .unwrap()
                .map(|v| v.len()),
            Some(10)
        );
        assert_eq!(
            s.read_limited(Dir::Local, "a.bin", 9),
            Err(StoreError::TooLarge { bytes: 10 })
        );
        s.write_atomic(Dir::Local, "e.bin", b"", &mut bag).unwrap();
        assert_eq!(
            s.read_limited(Dir::Local, "e.bin", 0).unwrap(),
            Some(Vec::new())
        );
    }

    #[test]
    fn nfr_7_2_names_with_separators_or_dots_are_rejected() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        for bad in [
            "", "..", "../x", "a/b", "a\\b", ".hidden", "a..b", "a:b", "x y", "あ.bin",
        ] {
            assert_eq!(
                s.write_atomic(Dir::Local, bad, b"1", &mut bag),
                Err(StoreError::BadName),
                "{bad:?}"
            );
            assert_eq!(
                s.read_limited(Dir::Local, bad, 10),
                Err(StoreError::BadName),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn nfr_5_10_create_new_never_overwrites_an_existing_file() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        s.create_new(Dir::Config, "config.toml", b"default", &mut bag)
            .unwrap();
        assert_eq!(
            s.create_new(Dir::Config, "config.toml", b"other", &mut bag),
            Err(StoreError::Exists)
        );
        assert_eq!(
            s.read_limited(Dir::Config, "config.toml", 100)
                .unwrap()
                .as_deref(),
            Some(&b"default"[..])
        );
        assert_eq!(s.state(), StorageState::Writable);
    }

    /// 新規作成は、一時ファイルを残さず、`ReadOnly` の間は世代を退避しない（全体レビュー A17、A18）。
    #[test]
    fn nfr_5_10_create_new_leaves_no_temporary_file_and_rotate_respects_read_only() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        s.create_new(Dir::Config, "config.toml", b"default", &mut bag)
            .unwrap();
        assert_eq!(s.list_names(Dir::Config), vec!["config.toml".to_string()]);
        assert_eq!(
            s.create_new(Dir::Config, "config.toml", b"other", &mut bag),
            Err(StoreError::Exists)
        );
        assert_eq!(s.list_names(Dir::Config), vec!["config.toml".to_string()]);
        s.append(Dir::Local, "log.txt", b"x").unwrap();
        let mut ro = Storage::new(t.layout());
        ro.state = StorageState::ReadOnly;
        assert_eq!(
            ro.rotate(Dir::Local, "log.txt", 2),
            Err(StoreError::ReadOnly)
        );
        assert!(t.layout().local_dir.join("log.txt").exists());
    }

    #[test]
    fn nfr_6_2_append_and_rotate_keep_two_generations() {
        let t = Tmp::new();
        let (s, _bag) = ready(&t);
        for round in 0..4u8 {
            s.append(
                Dir::Local,
                "furler.log",
                format!("round{round}\n").as_bytes(),
            )
            .unwrap();
            s.rotate(Dir::Local, "furler.log", 2).unwrap();
        }
        let dir = t.layout().local_dir;
        let read = |n: &str| fs::read_to_string(dir.join(n)).ok();
        assert_eq!(read("furler.log"), None);
        assert_eq!(read("furler.log.1").as_deref(), Some("round3\n"));
        assert_eq!(read("furler.log.2").as_deref(), Some("round2\n"));
        assert!(!dir.join("furler.log.3").exists());
    }

    #[test]
    fn nfr_6_5_append_failure_does_not_change_state() {
        let t = Tmp::new();
        let (mut s, _bag) = ready(&t);
        fs::remove_dir_all(&t.layout().local_dir).unwrap();
        assert!(matches!(
            s.append(Dir::Local, "furler.log", b"x"),
            Err(StoreError::Io { .. })
        ));
        assert_eq!(s.state(), StorageState::Writable);
        let _ = &mut s;
    }

    #[test]
    fn nfr_6_2_rotate_with_missing_files_is_ok() {
        let t = Tmp::new();
        let (s, _bag) = ready(&t);
        assert_eq!(s.rotate(Dir::Local, "furler.log", 2), Ok(()));
    }

    /// 回数の確認は、同期（`fsync`）の時間を含まないように、置き換えの関数だけを測る。
    #[test]
    fn nfr_4_6_rename_is_tried_the_decided_number_of_times() {
        let t = Tmp::new();
        let started = std::time::Instant::now();
        assert!(rename_with_retry(&t.0.join("missing"), &t.0.join("to")).is_err());
        assert!(started.elapsed() >= RENAME_RETRY_INTERVAL * (RENAME_ATTEMPTS - 1));
    }

    /// 存在の確認の後の、直接の作成でも、既存の名前は `Exists` になる。 実体のないリンクは、確認を通り抜け、
    /// 一時ファイルと同じ名前のフォルダーがあると、直接の作成になる。
    #[cfg(unix)]
    #[test]
    fn nfr_5_10_the_direct_create_reports_an_existing_name() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        let dir = t.layout().local_dir;
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("a")).unwrap();
        fs::create_dir(dir.join("a.tmp")).unwrap();
        assert_eq!(
            s.create_new(Dir::Local, "a", b"1", &mut bag),
            Err(StoreError::Exists)
        );
    }

    /// 置き換えに失敗し続けると、再試行の間隔を置いて、決めた回数だけ試してから、一時的な失敗にする（全体レビュー A6）。
    /// 置き換え先をフォルダーにして、`rename` を必ず失敗させる。 回数は、再試行の待ち時間の合計（下限）で確かめる。
    #[test]
    fn nfr_4_6_a_failing_replace_is_retried_then_reported_as_transient() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        fs::create_dir(t.layout().local_dir.join("snap.bin")).unwrap();
        let started = std::time::Instant::now();
        let r = s.write_atomic(Dir::Local, "snap.bin", b"1", &mut bag);
        let elapsed = started.elapsed();
        assert!(
            matches!(r, Err(StoreError::Io { os_error }) if os_error != 0),
            "{r:?}"
        );
        assert!(
            elapsed >= RENAME_RETRY_INTERVAL * (RENAME_ATTEMPTS - 1),
            "{elapsed:?}"
        );
        assert_eq!(s.state(), StorageState::Writable);
        assert_eq!(bag.all().last().map(|d| d.id), Some("store.write_failed"));
        assert!(!t.layout().local_dir.join("snap.bin.tmp").exists());
    }

    /// 存在しない以外の、開くときの失敗は、`Ok(None)` にしない（フォルダーの位置にファイルがある）。
    #[test]
    fn nfr_7_2_read_limited_reports_an_open_failure_other_than_missing() {
        let t = Tmp::new();
        fs::create_dir_all(&t.0).unwrap();
        let file = t.0.join("file");
        fs::write(&file, b"x").unwrap();
        let s = Storage::new(StorageLayout {
            config_dir: file.clone(),
            config_file: None,
            local_dir: file,
        });
        assert!(matches!(
            s.read_limited(Dir::Local, "a.bin", 10),
            Err(StoreError::Io { .. })
        ));
    }

    /// リンクを作れないとき（一時ファイルを作れないとき）の直接の作成でも、既存のファイルを書き換えず、`Exists` を返す。
    #[test]
    fn nfr_5_10_create_new_without_a_temporary_file_still_never_overwrites() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        let cfg = t.layout().config_dir;
        fs::write(cfg.join("config.toml"), b"user").unwrap();
        // 一時ファイルの名前にフォルダーを置き、一時ファイルを作れなくする。
        fs::create_dir(cfg.join("config.toml.tmp")).unwrap();
        assert_eq!(
            s.create_new(Dir::Config, "config.toml", b"default", &mut bag),
            Err(StoreError::Exists)
        );
        assert_eq!(fs::read(cfg.join("config.toml")).unwrap(), b"user");
        assert!(bag.all().is_empty(), "{:?}", bag.all());
        assert_eq!(s.state(), StorageState::Writable);
    }

    /// 直接の作成の、既存以外の失敗は、`Exists` にせず、失敗として警告する。
    #[test]
    fn nfr_5_10_create_new_reports_a_failure_other_than_exists() {
        let t = Tmp::new();
        fs::create_dir_all(&t.0).unwrap();
        let file = t.0.join("file");
        fs::write(&file, b"x").unwrap();
        let mut s = Storage::new(StorageLayout {
            config_dir: file.clone(),
            config_file: None,
            local_dir: file,
        });
        let mut bag = DiagBag::new();
        assert!(matches!(
            s.create_new(Dir::Config, "config.toml", b"default", &mut bag),
            Err(StoreError::Io { .. })
        ));
        assert_eq!(bag.all().last().map(|d| d.id), Some("store.write_failed"));
    }

    #[test]
    fn nfr_4_5_remove_file_treats_a_missing_file_as_removed_and_reports_other_failures() {
        let t = Tmp::new();
        let (s, _bag) = ready(&t);
        assert_eq!(s.remove_file(Dir::Local, "none.bin"), Ok(()));
        // フォルダーは、ファイルとして削除できない。
        fs::create_dir(t.layout().local_dir.join("d.bin")).unwrap();
        assert!(matches!(
            s.remove_file(Dir::Local, "d.bin"),
            Err(StoreError::Io { .. })
        ));
    }

    #[test]
    fn nfr_4_4_write_to_missing_folder_is_a_transient_failure() {
        let t = Tmp::new();
        let (mut s, mut bag) = ready(&t);
        fs::remove_dir_all(&t.layout().local_dir).unwrap();
        let r = s.write_atomic(Dir::Local, "a.bin", b"1", &mut bag);
        assert!(matches!(r, Err(StoreError::Io { .. })));
        assert_eq!(s.state(), StorageState::Writable);
        assert_eq!(bag.all().last().map(|d| d.id), Some("store.write_failed"));
    }
}
