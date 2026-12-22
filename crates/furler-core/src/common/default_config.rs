//! 既定の設定ファイルの作成（`nfr/5.3`、`nfr/5.10`）。
//!
//! 設定ファイルが存在せず、保存先に書き込めるときだけ、説明つきの既定の設定ファイルを新規に作る。
//! 既存のファイルは、書き換えない。 設定ファイルへの書き込みは、この 1 か所だけである。
//! 内容（`res/default_config.toml`）は、各仕様が、自分のセクションを足す。 各仕様の試験が、
//! 「既定のファイルを読んだ結果が、内蔵の既定値と一致し、診断が 0 件」であることを確認する。

use super::config_read::{CONFIG_FILE, ConfigError, ConfigLoad};
use super::diag::DiagBag;
use super::store::{Dir, Storage, StorageState, StoreError};

/// 既定の設定ファイルの内容。
pub const DEFAULT_CONFIG_TEXT: &str = include_str!("../../res/default_config.toml");

/// 設定ファイルがないとき（`Missing`）に限り、既定の設定ファイルを作る。 作ったときは `true`。
///
/// 読めない、構文の誤り、大きすぎる、などで既定値になった場合は、作らない（既存のファイルを上書きしないため）。
pub fn create_if_missing(storage: &mut Storage, load: &ConfigLoad, bag: &mut DiagBag) -> bool {
    if storage.has_config_file() || !matches!(load, ConfigLoad::Defaulted(ConfigError::Missing)) {
        return false;
    }
    if storage.state() != StorageState::Writable {
        return false;
    }
    match storage.create_new(
        Dir::Config,
        CONFIG_FILE,
        DEFAULT_CONFIG_TEXT.as_bytes(),
        bag,
    ) {
        Ok(()) => true,
        Err(
            StoreError::Exists
            | StoreError::ReadOnly
            | StoreError::BadName
            | StoreError::Io { .. }
            | StoreError::TooLarge { .. },
        ) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::config_read::{load, parse};
    use super::super::store::StorageLayout;
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn setup(tag: &str) -> (Storage, PathBuf) {
        let root = std::env::temp_dir().join(format!("furler-def-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut s = Storage::new(StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        });
        s.ensure_dirs(&mut DiagBag::new());
        (s, root)
    }

    #[test]
    fn nfr_5_3_creates_the_default_file_when_missing_and_it_loads_cleanly() {
        let (mut s, root) = setup("create");
        let mut bag = DiagBag::new();
        let first = load(&s, &mut bag);
        assert!(create_if_missing(&mut s, &first, &mut bag));
        let text = fs::read_to_string(root.join("c").join(CONFIG_FILE)).unwrap();
        assert_eq!(text, DEFAULT_CONFIG_TEXT);
        // 作成した内容は、診断 0 件で読め、未知のキーがない（各仕様のセクションが、内蔵の既定値と一致する前提）。
        let mut bag2 = DiagBag::new();
        let ConfigLoad::Loaded(doc) = load(&s, &mut bag2) else {
            panic!("default file must load")
        };
        // 各仕様の読み取りが、自分のセクションを読んだ後に、未知のキーがないことを確認する（読み取りは、仕様が増えるたびに足す）。
        struct Present;
        impl crate::rules::root::RootProbe for Present {
            fn probe(&self, c: &str) -> crate::rules::root::RootStatus {
                crate::rules::root::RootStatus::Ok {
                    long_path: c.to_string(),
                }
            }
        }
        let env = |n: &str| Some(format!("C:\\{n}"));
        let _ = crate::index::config::read_indexes(&doc, &mut bag2, &env, &Present);
        doc.report_unknown(&mut bag2);
        assert!(bag2.all().is_empty(), "{:?}", bag2.all());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_5_10_default_text_is_valid_utf8_toml_with_english_comments() {
        let mut bag = DiagBag::new();
        assert!(matches!(
            parse(DEFAULT_CONFIG_TEXT.as_bytes(), &mut bag),
            ConfigLoad::Loaded(_)
        ));
        assert!(bag.all().is_empty());
        assert!(
            DEFAULT_CONFIG_TEXT.lines().all(|l| l.is_empty()
                || l.starts_with('#')
                || l.starts_with('[')
                || l.contains('='))
        );
    }

    #[test]
    fn nfr_5_10_never_overwrites_an_existing_file() {
        let (mut s, root) = setup("exists");
        let path = root.join("c").join(CONFIG_FILE);
        fs::write(&path, "user = true\n").unwrap();
        let mut bag = DiagBag::new();
        let l = load(&s, &mut bag);
        assert!(!create_if_missing(&mut s, &l, &mut bag));
        assert_eq!(fs::read_to_string(&path).unwrap(), "user = true\n");
        // 構文の誤りのファイルも、作り直さない。
        fs::write(&path, "= broken\n").unwrap();
        let l = load(&s, &mut bag);
        assert!(!create_if_missing(&mut s, &l, &mut bag));
        assert_eq!(fs::read_to_string(&path).unwrap(), "= broken\n");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_5_3_does_not_create_when_storage_is_read_only() {
        let (mut s, root) = setup("ro");
        let mut bag = DiagBag::new();
        let l = load(&s, &mut bag);
        s = Storage::new(StorageLayout {
            config_dir: root.join("file").join("c"),
            config_file: None,
            local_dir: root.join("file").join("l"),
        });
        fs::write(root.join("file"), b"x").unwrap();
        assert_eq!(s.ensure_dirs(&mut bag), StorageState::ReadOnly);
        assert!(!create_if_missing(&mut s, &l, &mut bag));
        let _ = fs::remove_dir_all(root);
    }
}
