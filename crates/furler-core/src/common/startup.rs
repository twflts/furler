//! 起動の共通の手順（`nfr` の設計の「main（起動）」）。
//!
//! 順序: 保存先の確認 → フォルダーの作成 → 一時ファイルの掃除 → 設定の読み込み → 既定の設定ファイルの作成 →
//! 診断のログへの追記。 保存先が書き込めなくても、設定の読み込みと警告までを実行する（`nfr/4.4`）。
//! 多重起動の判定は、この手順より前に、`ui` が行う（後から起動したプロセスが、一時ファイルを削除しないため）。
//! OS に依存しない。 保存先の解決の結果と、現在の時刻を、引数で受ける。

use super::config_read::{ConfigError, ConfigLoad, load};
use super::default_config::create_if_missing;
use super::diag::{CommonDiag, Detail, Diag, DiagBag, SafeText, Severity};
use super::log::{LogWriter, read_level};
use super::store::{Dir, Storage, StorageLayout, StorageState};
use std::panic::Location;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// 起動の結果。
#[derive(Debug)]
pub struct Startup {
    /// 保存先。 保存先を解決できなかった場合は `None`（保存、履歴、ログを行わない）。
    pub storage: Option<Arc<Mutex<Storage>>>,
    /// 設定の読み込みの結果。 `Defaulted` のとき、各仕様は、内蔵の既定値を使う。
    pub config: ConfigLoad,
    /// ログの書き手。 保存先がなければ `None`。
    pub log: Option<Arc<LogWriter>>,
    /// 起動中に出た診断（画面に出すため。 ログには、追記済み）。
    pub diags: Vec<Diag>,
    /// 保存先の状態。
    pub storage_state: StorageState,
}

/// 起動の手順を実行する。
///
/// `layout` は、Win32 層が解決した保存先（失敗は、OS のエラー番号）。 `now` は、ログの時刻。
#[must_use]
pub fn run(
    layout: Result<StorageLayout, u32>,
    now: SystemTime,
    level: Option<Severity>,
) -> Startup {
    let mut bag = DiagBag::new();
    let layout = match layout {
        Ok(l) => l,
        Err(code) => {
            bag.push(Diag::new(
                CommonDiag::StorageUnavailable,
                Detail::OsError(code),
            ));
            return Startup {
                storage: None,
                config: ConfigLoad::Defaulted(ConfigError::Missing),
                log: None,
                diags: bag.take(),
                storage_state: StorageState::ReadOnly,
            };
        }
    };
    let mut storage = Storage::new(layout);
    let state = storage.ensure_dirs(&mut bag);
    if state == StorageState::Writable {
        storage.cleanup_stale_tmp();
    }
    // 設定用フォルダーがなければ、設定ファイルは存在し得ない。 読まずに、既定値にする（重複した警告を出さない）。
    // 設定用フォルダーが存在すれば、ローカル用フォルダーを作れなくても、設定ファイルを読む（`nfr/4.4`）。
    let config = if storage.has_config_file() || storage.dir_path(Dir::Config).is_dir() {
        load(&storage, &mut bag)
    } else {
        ConfigLoad::Defaulted(ConfigError::Missing)
    };
    create_if_missing(&mut storage, &config, &mut bag);
    let state = storage.state();
    let storage = Arc::new(Mutex::new(storage));
    let log = Arc::new(LogWriter::new(Arc::clone(&storage)));
    // 最初の追記から下限を効かせるため、全体の設定の読み取りの前に、下限だけを読む（警告は、そちらで出る）。
    let from_config = || match &config {
        ConfigLoad::Loaded(doc) => Some(read_level(doc, &mut DiagBag::new())),
        ConfigLoad::Defaulted(_) => None,
    };
    if let Some(level) = level.or_else(from_config) {
        log.set_level(level);
    }
    log.append_all(now, bag.all());
    Startup {
        storage: Some(storage),
        config,
        log: Some(log),
        diags: bag.take(),
        storage_state: state,
    }
}

/// パニックの診断を作る（ソースの位置だけ。 パニックのメッセージは含めない。 `nfr/6.4`）。
#[must_use]
pub fn panic_diag(loc: Option<&Location<'_>>) -> Diag {
    let detail = loc.map_or(Detail::None, |l| {
        let name = l.file().rsplit(['/', '\\']).next().unwrap_or("");
        Detail::Source {
            file: SafeText::from_config(name),
            line: l.line(),
        }
    });
    Diag::new(CommonDiag::InternalPanic, detail)
}

/// パニックのフックを設定する。 位置だけをログに追記する。 リリースは、`panic = "abort"` で、その後に終了する。
pub fn install_panic_hook(log: Arc<LogWriter>) {
    std::panic::set_hook(Box::new(move |info| {
        log.append_without_blocking(SystemTime::now(), &panic_diag(info.location()));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::CONFIG_FILE;
    use crate::common::log::LOG_FILE;
    use std::fs;
    use std::path::PathBuf;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("furler-start-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    fn layout(root: &std::path::Path) -> StorageLayout {
        StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        }
    }

    #[test]
    fn nfr_4_3_first_run_creates_folders_and_the_default_config_without_warnings() {
        let root = tmp("first");
        let s = run(Ok(layout(&root)), SystemTime::UNIX_EPOCH, None);
        assert_eq!(s.storage_state, StorageState::Writable);
        assert!(s.diags.is_empty(), "{:?}", s.diags);
        assert!(matches!(
            s.config,
            ConfigLoad::Defaulted(ConfigError::Missing)
        ));
        assert!(root.join("c").join(CONFIG_FILE).exists());
        let second = run(Ok(layout(&root)), SystemTime::UNIX_EPOCH, None);
        assert!(matches!(second.config, ConfigLoad::Loaded(_)));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_4_4_read_only_storage_still_loads_config_and_warns() {
        let root = tmp("ro");
        fs::create_dir_all(&root).unwrap();
        let blocker = root.join("file");
        fs::write(&blocker, b"x").unwrap();
        let s = run(
            Ok(StorageLayout {
                config_dir: blocker.join("c"),
                config_file: None,
                local_dir: blocker.join("l"),
            }),
            SystemTime::UNIX_EPOCH,
            None,
        );
        assert_eq!(s.storage_state, StorageState::ReadOnly);
        assert_eq!(
            s.diags.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["storage.unavailable"]
        );
        assert!(matches!(
            s.config,
            ConfigLoad::Defaulted(ConfigError::Missing)
        ));
        assert!(s.log.is_some());
        let _ = fs::remove_dir_all(root);
    }

    /// 全体レビュー CFG-01: ローカル用フォルダーだけを作れなくても、存在する設定ファイルは読む。
    #[test]
    fn nfr_4_4_an_existing_config_is_read_even_when_the_local_folder_cannot_be_made() {
        let root = tmp("localfail");
        fs::create_dir_all(root.join("c")).unwrap();
        fs::write(root.join("c").join(CONFIG_FILE), b"\n").unwrap();
        let blocker = root.join("file");
        fs::write(&blocker, b"x").unwrap();
        let s = run(
            Ok(StorageLayout {
                config_dir: root.join("c"),
                config_file: None,
                local_dir: blocker.join("l"),
            }),
            SystemTime::UNIX_EPOCH,
            None,
        );
        assert_eq!(s.storage_state, StorageState::ReadOnly);
        assert_eq!(
            s.diags.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["storage.unavailable"]
        );
        assert!(
            matches!(s.config, ConfigLoad::Loaded(_)),
            "読める設定ファイルを、読み飛ばさない: {:?}",
            s.config
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_4_1_unresolved_storage_runs_without_saving_and_warns() {
        let s = run(Err(0x8007_0057), SystemTime::UNIX_EPOCH, None);
        assert!(s.storage.is_none() && s.log.is_none());
        assert_eq!(s.diags.first().map(|d| d.id), Some("storage.unavailable"));
        assert!(matches!(s.config, ConfigLoad::Defaulted(_)));
    }

    #[test]
    fn nfr_6_1_config_warnings_are_logged_and_returned_for_display() {
        let root = tmp("warn");
        fs::create_dir_all(root.join("c")).unwrap();
        fs::write(root.join("c").join(CONFIG_FILE), "a = = 1\n").unwrap();
        let s = run(Ok(layout(&root)), SystemTime::UNIX_EPOCH, None);
        assert_eq!(
            s.diags.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["config.syntax"]
        );
        let log = fs::read_to_string(root.join("l").join(LOG_FILE)).unwrap();
        assert!(
            log.contains("config.syntax") && log.starts_with("1970-01-01T00:00:00Z WARN"),
            "{log}"
        );
        // 構文の誤りの設定ファイルは、書き換えない。
        assert_eq!(
            fs::read_to_string(root.join("c").join(CONFIG_FILE)).unwrap(),
            "a = = 1\n"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_6_6_the_level_of_the_config_file_applies_from_the_first_record() {
        let root = tmp("level");
        fs::create_dir_all(root.join("c")).unwrap();
        fs::write(
            root.join("c").join(CONFIG_FILE),
            "[log]\nlevel = \"error\"\n",
        )
        .unwrap();
        let s = run(Ok(layout(&root)), SystemTime::UNIX_EPOCH, None);
        let log = s.log.expect("log");
        log.append(
            SystemTime::UNIX_EPOCH,
            &Diag::new(CommonDiag::ConfigUnknownKey, Detail::None),
        );
        assert!(!root.join("l").join("furler.log").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn command_line_2_1_the_level_option_wins_over_the_config_file() {
        let root = tmp("level-opt");
        fs::create_dir_all(root.join("c")).unwrap();
        fs::write(
            root.join("c").join(CONFIG_FILE),
            "[log]\nlevel = \"info\"\n",
        )
        .unwrap();
        let s = run(
            Ok(layout(&root)),
            SystemTime::UNIX_EPOCH,
            Some(Severity::Error),
        );
        let warn = Diag::new(CommonDiag::ConfigUnknownKey, Detail::None);
        s.log.expect("log").append(SystemTime::UNIX_EPOCH, &warn);
        assert!(!root.join("l").join("furler.log").exists());
        // 設定ファイルが読めなくても、指定の下限を使う。
        fs::write(root.join("c").join(CONFIG_FILE), "a = = 1\n").unwrap();
        let s = run(
            Ok(layout(&root)),
            SystemTime::UNIX_EPOCH,
            Some(Severity::Error),
        );
        assert_eq!(
            s.diags.iter().map(|d| d.id).collect::<Vec<_>>(),
            ["config.syntax"]
        );
        assert!(!root.join("l").join("furler.log").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn command_line_1_1_a_given_config_file_is_read_and_its_folder_is_left_alone() {
        let root = tmp("cfgfile");
        let own = root.join("own");
        fs::create_dir_all(&own).unwrap();
        let file = own.join("my settings.toml");
        fs::write(&file, "[log]\nlevel = \"warn\"\n").unwrap();
        fs::write(own.join("config.toml.tmp"), b"keep").unwrap();
        // 設定用のフォルダーにある一時ファイルも、指定がある間は掃除しない。
        let layout = StorageLayout {
            config_dir: own.clone(),
            config_file: Some(file.clone()),
            local_dir: root.join("l"),
        };
        let s = run(Ok(layout.clone()), SystemTime::UNIX_EPOCH, None);
        assert!(matches!(s.config, ConfigLoad::Loaded(_)), "{:?}", s.config);
        assert!(s.diags.is_empty(), "{:?}", s.diags);
        assert!(
            own.join("config.toml.tmp").exists(),
            "指定のフォルダーは掃除しない"
        );
        assert_eq!(
            s.storage.expect("storage").lock().unwrap().config_path(),
            file
        );
        // 指定のファイルがなくても、既定の設定ファイルは作らない（再読み込みの前に消えた場合）。
        fs::remove_file(&file).unwrap();
        let s = run(Ok(layout), SystemTime::UNIX_EPOCH, None);
        assert!(matches!(
            s.config,
            ConfigLoad::Defaulted(ConfigError::Missing)
        ));
        assert!(!file.exists() && !own.join("config.toml").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn command_line_4_3_the_default_config_folder_is_not_created_with_a_config_file() {
        let root = tmp("cfgfile-nodir");
        fs::create_dir_all(&root).unwrap();
        let s = run(
            Ok(StorageLayout {
                config_dir: root.join("c"),
                config_file: Some(root.join("missing.toml")),
                local_dir: root.join("l"),
            }),
            SystemTime::UNIX_EPOCH,
            None,
        );
        assert!(matches!(
            s.config,
            ConfigLoad::Defaulted(ConfigError::Missing)
        ));
        assert!(!root.join("c").exists() && !root.join("missing.toml").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_4_6_stale_tmp_files_are_removed_at_startup() {
        let root = tmp("tmp");
        fs::create_dir_all(root.join("l")).unwrap();
        fs::write(root.join("l").join("snap.bin.tmp"), b"partial").unwrap();
        let _ = run(Ok(layout(&root)), SystemTime::UNIX_EPOCH, None);
        assert!(!root.join("l").join("snap.bin.tmp").exists());
        let _ = fs::remove_dir_all(root);
    }

    /// パニックのフックは、位置だけをログに追記する。 フックは、プロセスに 1 つの共有の状態のため、試験の後に元へ戻す
    /// （並列に動く他の試験のパニックが、この間だけ、このログに入りうる。 確かめるのは、追記されたことだけ）。
    #[test]
    fn nfr_6_4_the_panic_hook_logs_the_location_without_the_message() {
        let root = tmp("hook");
        let s = run(Ok(layout(&root)), SystemTime::UNIX_EPOCH, None);
        let log = s.log.expect("log");
        let previous = std::panic::take_hook();
        install_panic_hook(log);
        let caught = std::panic::catch_unwind(|| panic!("secret-message"));
        std::panic::set_hook(previous);
        assert!(caught.is_err());
        let text = fs::read_to_string(root.join("l").join(LOG_FILE)).unwrap();
        assert!(text.contains("ERROR internal.panic"), "{text}");
        assert!(!text.contains("secret-message"), "{text}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_6_4_panic_diag_has_location_only() {
        let d = panic_diag(Some(Location::caller()));
        assert_eq!(d.id, "internal.panic");
        assert!(matches!(d.detail, Detail::Source { .. }));
        assert!(!d.render().contains("panicked"));
        assert_eq!(panic_diag(None).detail, Detail::None);
    }
}
