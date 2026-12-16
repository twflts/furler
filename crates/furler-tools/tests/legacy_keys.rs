//! 旧キーの表の完全性（config-redesign のタスク 7.1。 要件 2.2、9.10、9.11）。
//!
//! 旧い版（0.1.x）の 149 キー（`tests/data/legacy/legacy_keys.txt`）のすべてが、「旧キーとして診断を 1 件出す」か
//! 「変更なし（診断を出さず、未知のキーにもならない）」のどちらか 1 つに分類されることを確かめる。 分類の正本は、
//! この試験の `MOVED_UI` と、`MOVED_OTHER_PREFIXES` である（旧キーの表から導かないため、表の欠落を検出できる）。

use furler_core::actions::Fs;
use furler_core::appconfig::{ReadEnv, settings_from_load};
use furler_core::common::config_legacy::LEGACY_KEYS;
use furler_core::common::config_read::{ConfigLoad, parse};
use furler_core::common::diag::DiagBag;
use furler_core::rules::root::{RootProbe, RootStatus};

const KEYS: &str = include_str!("data/legacy/legacy_keys.txt");

/// UI 以外で、移るキーの接頭辞（キーの全体、または `.`、`[` で続くもの）。
const MOVED_OTHER_PREFIXES: [&str; 13] = [
    "default_index",
    "index_exclude",
    "[[index]]",
    "[index.<名前>]",
    "index.",
    "definition.",
    "search.regex_and",
    "search.regex_and_bracket",
    "keys.",
    "[[external]]",
    "external.",
    "[[args_ext]]",
    "args_ext.",
];
/// 接頭辞の例外: `keys.defaults` は、移らない。 `search.regex_and_max_terms` は、移らない。
const UNMOVED_EXCEPTIONS: [&str; 2] = ["keys.defaults", "search.regex_and_max_terms"];

/// UI で移るキー（26 個）。
const MOVED_UI: [&str; 26] = [
    "ui.rows",
    "ui.icons",
    "ui.icon_size",
    "ui.icon_min_size",
    "ui.icon_scaling",
    "ui.icon_cache_entries",
    "ui.icon_cache_dir",
    "ui.unreadable_warning",
    "ui.unreadable_warning_seconds",
    "ui.window.backdrop",
    "ui.window.background_opacity",
    "ui.window.margin_opacity",
    "ui.window.window_opacity",
    "ui.row.defaults",
    "ui.row.allow_plain_extension",
    "ui.row.line[].elements",
    "ui.colors.selected_background",
    "ui.colors.selected_foreground",
    "ui.list.colors.selected_background",
    "ui.list.colors.selected_foreground",
    "ui.list.colors.indicator",
    "ui.list.colors.hover",
    "ui.list.selected_background_opacity",
    "ui.list.selected_background_strength",
    "ui.list.selection_indicator",
    "ui.list.selection_indicator_width",
];

struct AllFiles;

impl Fs for AllFiles {
    fn exists(&self, _: &str) -> bool {
        true
    }
    fn is_dir(&self, _: &str) -> bool {
        false
    }
    fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
        true
    }
}

struct AlwaysOk;

impl RootProbe for AlwaysOk {
    fn probe(&self, canonical: &str) -> RootStatus {
        RootStatus::Ok {
            long_path: canonical.to_string(),
        }
    }
}

fn keys() -> Vec<&'static str> {
    KEYS.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .collect()
}

fn is_moved(key: &str) -> bool {
    if UNMOVED_EXCEPTIONS.contains(&key) {
        return false;
    }
    if key.starts_with("ui.") {
        return MOVED_UI.contains(&key);
    }
    MOVED_OTHER_PREFIXES.iter().any(|p| key.starts_with(p))
}

/// 旧キーを 1 つだけ含む設定（TOML）を作る。 値は、型の誤りでもよい（読み取りの診断を見ないため）。
fn probe(key: &str) -> String {
    match key {
        "[[index]]" => "[[index]]\n".into(),
        "[index.<名前>]" => "[index.A]\n".into(),
        "index_exclude[].type" | "index_exclude[].pattern" => {
            let k = key.rsplit('.').next().unwrap_or("type");
            format!("index_exclude = [{{ {k} = \"x\" }}]\n")
        }
        "[[external]]" => "[[external]]\n".into(),
        "[[args_ext]]" => "[[args_ext]]\n".into(),
        "keys.\"<キー>\"" => "[keys]\n\"C-a\" = \"quit\"\n".into(),
        "keys.external.\"<キー>\"" => "[keys.external]\n\"C-a\" = \"x\"\n".into(),
        "index.definition" => "[[index]]\n[[index.definition]]\n".into(),
        _ => {
            if let Some(rest) = key.strip_prefix("definition.") {
                return format!("[[index]]\n[[index.definition]]\n{rest} = 1\n");
            }
            if let Some(rest) = key.strip_prefix("index.") {
                return format!("[[index]]\n{rest} = 1\n");
            }
            if let Some(rest) = key.strip_prefix("external.") {
                return format!("[[external]]\n{rest} = 1\n");
            }
            if let Some(rest) = key.strip_prefix("args_ext.") {
                return format!("[[args_ext]]\n{rest} = 1\n");
            }
            if let Some(path) = key.strip_suffix("[].elements") {
                return format!("[[{path}]]\nelements = 1\n");
            }
            nested(key, "true")
        }
    }
}

/// `a.b.c` を、`[a.b]` と `c = value` にする。 1 段だけのキーは、最上位のキーにする。
fn nested(path: &str, value: &str) -> String {
    match path.rsplit_once('.') {
        Some((table, leaf)) => format!("[{table}]\n{leaf} = {value}\n"),
        None => format!("{path} = {value}\n"),
    }
}

/// 設定を読み、診断の識別子を返す（旧キーの検出は、`settings_from_load` の中で行う）。
fn read(text: &str) -> Vec<String> {
    let mut bag = DiagBag::new();
    let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
        panic!("the probe must be valid TOML: {text:?}");
    };
    let env = ReadEnv {
        lookup: &|_| Some("C:\\x".to_string()),
        fs: &AllFiles,
        root: &AlwaysOk,
    };
    // 1 つのキーだけを試すため、`settings_from_load` の全体の読み取り（内部で `read_all`）を使う。
    let load = ConfigLoad::Loaded(doc);
    let _ = settings_from_load(&load, &env, &mut bag);
    bag.all().iter().map(|d| d.id.to_string()).collect()
}

/// 旧キーの一覧は、149 個で、重複がなく、移るキーは 26（UI）と、UI 以外の分類に一致する数である。
#[test]
fn the_legacy_key_list_is_classified_exhaustively() {
    let keys = keys();
    assert_eq!(keys.len(), 149);
    let moved_ui = keys
        .iter()
        .filter(|k| k.starts_with("ui.") && is_moved(k))
        .count();
    assert_eq!(
        moved_ui,
        MOVED_UI.len(),
        "every moved UI key is in the list"
    );
    // UI 以外: 移らないのは、検索（4）、履歴（1）、呼び出しキー（4）と、`keys.defaults` の 10 個である。
    let unmoved_other: Vec<&&str> = keys
        .iter()
        .filter(|k| !k.starts_with("ui.") && !is_moved(k))
        .collect();
    assert_eq!(unmoved_other.len(), 10, "{unmoved_other:?}");
}

/// 移るキーは、旧キーの診断を、ちょうど 1 件出す。 型の誤りや未知のキーの警告を、重ねない。
#[test]
fn every_moved_key_gets_exactly_one_migration_diagnostic() {
    for key in keys().into_iter().filter(|k| is_moved(k)) {
        let text = probe(key);
        let ids = read(&text);
        let migrated = ids.iter().filter(|i| *i == "config.migrated_key").count();
        assert_eq!(migrated, 1, "{key}: {ids:?}\n{text}");
        assert!(
            !ids.iter().any(|i| i == "config.unknown_key"),
            "{key}: {ids:?}\n{text}"
        );
    }
}

/// 移らないキーは、旧キーの診断を出さず、未知のキーにもならない（新しい版でも、同じ名前で読める）。
#[test]
fn every_unmoved_key_is_read_without_a_migration_diagnostic_or_an_unknown_key() {
    for key in keys().into_iter().filter(|k| !is_moved(k)) {
        let text = probe(key);
        let ids = read(&text);
        assert!(
            !ids.iter()
                .any(|i| i == "config.migrated_key" || i == "config.unknown_key"),
            "{key}: {ids:?}\n{text}"
        );
    }
}

/// 旧キーの表の項目は、すべて、旧い名前を検出し、移行先が、新しい構文で読めるキーである。
#[test]
fn every_table_entry_detects_its_old_key_and_points_to_a_readable_new_key() {
    for entry in LEGACY_KEYS {
        // 旧キー: 診断を 1 件出す（型の条件つきの項目は、真偽値で試す）。
        let text = probe_for_entry(entry.old);
        let ids = read(&text);
        assert_eq!(
            ids.iter().filter(|i| *i == "config.migrated_key").count(),
            1,
            "{}: {ids:?}\n{text}",
            entry.old
        );
        // 移行先: 先頭の語（`ui.list.default_decoration and ...` の説明を除く）が、未知のキーにならない。
        let target = entry.new.split_whitespace().next().unwrap_or(entry.new);
        let text = new_probe(target);
        let ids = read(&text);
        assert!(
            !ids.iter().any(|i| i == "config.unknown_key"),
            "{} -> {target}: {ids:?}\n{text}",
            entry.old
        );
    }
}

fn probe_for_entry(old: &str) -> String {
    match old {
        "index" | "external" | "args_ext" => format!("[[{old}]]\n"),
        "ui.row.line" => "[[ui.row.line]]\n".into(),
        "keys.external" => "[keys.external]\n\"C-a\" = \"x\"\n".into(),
        _ => nested(old, "true"),
    }
}

fn new_probe(target: &str) -> String {
    match target {
        "indexes.index" | "launch.apps" | "launch.extensions" | "ui.list.line" => {
            format!("[[{target}]]\n")
        }
        _ => nested(target, "1"),
    }
}

/// 旧キーの表の全項目に、変換の規則がある。 旧キーを 1 つだけ含む設定を変換した結果に、旧キーの診断が出ない
/// （値は検証しない。 移すだけで、旧キーが残らないことを確かめる）。
#[test]
fn every_table_entry_has_a_conversion_rule() {
    for entry in LEGACY_KEYS {
        let text = probe_for_entry(entry.old);
        let converted = furler_tools::migrate::convert(&text)
            .unwrap_or_else(|e| panic!("{}: {e:?}\n{text}", entry.old));
        let ids = read(&converted.text);
        assert!(
            !ids.iter().any(|i| i == "config.migrated_key"),
            "{}: {ids:?}\n{}",
            entry.old,
            converted.text
        );
    }
    for key in keys().into_iter().filter(|k| is_moved(k)) {
        let text = probe(key);
        let converted = furler_tools::migrate::convert(&text)
            .unwrap_or_else(|e| panic!("{key}: {e:?}\n{text}"));
        let ids = read(&converted.text);
        assert!(
            !ids.iter().any(|i| i == "config.migrated_key"),
            "{key}: {ids:?}\n{}",
            converted.text
        );
    }
}
