//! 旧設定の変換の全件の試験（config-redesign のタスク 8.8）。 `tests/data/legacy/` の全ファイルを変換し、
//! 新しい構文で、期待する診断だけで読めることを確かめる。

use furler_core::actions::Fs;
use furler_core::appconfig::{AppSettings, ReadEnv, settings_from_load};
use furler_core::common::config_read::parse;
use furler_core::common::diag::DiagBag;
use furler_core::index::snapshot_mgr::fingerprint;
use furler_core::rules::root::{RootProbe, RootStatus};
use furler_core::ui::style::{Backdrop, resolve_opacity};
use furler_tools::migrate::{ConvertError, convert};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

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

fn legacy_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy")
}

/// 旧い読み取りの期待値（`expected.txt`）を作ったときと同じ環境変数。 指紋が、展開したパスで決まるため、そろえる。
fn env_lookup(name: &str) -> Option<String> {
    match name {
        "ProgramData" => Some("C:\\ProgramData".into()),
        "APPDATA" => Some("C:\\Users\\u\\AppData\\Roaming".into()),
        "USERPROFILE" => Some("C:\\Users\\u".into()),
        "LOCALAPPDATA" => Some("C:\\Users\\u\\AppData\\Local".into()),
        "ProgramFiles" => Some("C:\\Program Files".into()),
        _ => Some(format!("C:\\env\\{name}")),
    }
}

fn read(text: &str) -> (AppSettings, Vec<&'static str>) {
    let mut bag = DiagBag::new();
    let load = parse(text.as_bytes(), &mut bag);
    let env = ReadEnv {
        lookup: &env_lookup,
        fs: &AllFiles,
        root: &AlwaysOk,
    };
    let settings = settings_from_load(&load, &env, &mut bag);
    (settings, bag.all().iter().map(|d| d.id).collect())
}

/// 設定を読み、診断の識別子を返す。
fn diagnostics(text: &str) -> Vec<&'static str> {
    read(text).1
}

fn all_inputs() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut names: Vec<PathBuf> = std::fs::read_dir(legacy_dir().join("configs"))
        .expect("configs")
        .map(|e| e.expect("entry").path())
        .collect();
    names.sort();
    for p in names {
        let name = format!("configs/{}", p.file_name().unwrap().to_string_lossy());
        out.push((name, std::fs::read_to_string(&p).expect("read")));
    }
    out.push((
        "default_config.toml".into(),
        std::fs::read_to_string(legacy_dir().join("default_config.toml")).expect("default"),
    ));
    out
}

/// 変換の後に残る診断の例外。 いずれも、旧い設定に、意図して書かれた誤り（その診断を確かめる fixture）である。
const EXPECTED_DIAGNOSTICS: [(&str, &[&str]); 9] = [
    (
        "configs/config_status_log_error.toml",
        &["config.unknown_key"],
    ),
    (
        "configs/config_status_log_info.toml",
        &["config.unknown_key"],
    ),
    ("configs/config_args_e.toml", &["launch.name_reserved"]),
    ("configs/config_excl_c.toml", &["rules.exclude_invalid"]),
    ("configs/config_hook_c.toml", &["hotkey.hook_duplicate"]),
    ("configs/config_keys_c.toml", &["keys.no_execute"]),
    (
        "configs/config_keys_d.toml",
        &[
            "keys.action_unknown",
            "keys.chord_invalid",
            "keys.printable_only",
            "keys.duplicate",
        ],
    ),
    (
        "configs/config_paths_c.toml",
        &[
            "rules.paths_invalid",
            "rules.paths_invalid",
            "rules.paths_invalid",
        ],
    ),
    ("configs/config_style_i.toml", &["config.invalid_value"; 4]),
];

/// 構文の誤りで変換できない入力。
const SYNTAX_ERRORS: [&str; 1] = ["configs/invalid_config.toml"];

/// 全件が、変換でき、新しい構文で、期待する診断だけで読める（診断なしを既定とする）。
#[test]
fn every_legacy_config_converts_and_reads_with_only_the_expected_diagnostics() {
    let mut converted = 0;
    for (name, text) in all_inputs() {
        if SYNTAX_ERRORS.contains(&name.as_str()) {
            assert!(
                matches!(convert(&text), Err(ConvertError::Syntax { line }) if line > 0),
                "{name}"
            );
            continue;
        }
        let c = convert(&text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let want: &[&str] = EXPECTED_DIAGNOSTICS
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(&[], |(_, ids)| *ids);
        assert_eq!(diagnostics(&c.text), want, "{name}\n{}", c.text);
        converted += 1;
    }
    assert_eq!(converted, 136 + 1 - SYNTAX_ERRORS.len());
}

/// 変換の結果は、もう一度変換しても、変わらない（新しい構文は、旧キーを持たない）。
#[test]
fn converting_the_result_again_changes_nothing_but_the_header() {
    for (name, text) in all_inputs() {
        let Ok(first) = convert(&text) else { continue };
        let second = convert(&first.text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        // `# TODO:` は、変換のたびに付ける注釈で、設定の値ではない。
        let without_todos = |t: &str| {
            t.lines()
                .filter(|l| !l.starts_with("# TODO:"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(
            without_todos(&second.text),
            without_todos(&first.text),
            "{name}"
        );
    }
}

/// 変換前の読み取り結果の期待値（`expected.txt`）の節を、名前で引く。
fn expected_block(name: &str) -> Vec<String> {
    let text = std::fs::read_to_string(legacy_dir().join("expected.txt")).expect("expected.txt");
    let header = format!("[{name}]");
    let mut lines = text.lines().skip_while(|l| *l != header);
    assert!(lines.next().is_some(), "{name} in expected.txt");
    lines
        .take_while(|l| !l.starts_with('['))
        .map(str::to_string)
        .collect()
}

/// 変換後の設定から、期待値と同じ形の行（インデックス、既定、呼び出しキー、履歴、不透明度）を作る。
fn rendered_lines(s: &AppSettings, with_opacity: bool) -> Vec<String> {
    let mut out = String::new();
    for index in &s.indexes.indexes {
        let target = format!("{:?}", index.search_target);
        let fp = fingerprint(index.search_target, &index.definitions);
        writeln!(
            out,
            "index name={:?} target={target} fingerprint={fp:016x} definitions={}",
            index.name,
            index.definitions.len()
        )
        .unwrap();
    }
    writeln!(out, "default_index={}", s.indexes.default).unwrap();
    writeln!(out, "hotkeys={:?}", s.hotkeys).unwrap();
    writeln!(out, "history={:?}", s.history).unwrap();
    if with_opacity {
        for backdrop in [Backdrop::Mica, Backdrop::Transparent] {
            for dark in [false, true] {
                let o = resolve_opacity(
                    backdrop,
                    &s.ui.user_opacity(),
                    s.ui.layer_dark(dark),
                    s.ui.selected_follows_list(backdrop),
                );
                let label = if dark { "dark" } else { "light" };
                writeln!(out, "opacity {backdrop:?} {label}={o:?}").unwrap();
            }
        }
    }
    out.lines().map(str::to_string).collect()
}

/// 代表の設定の、変換後の読み取り結果が、旧い読み取りの結果（インデックスの名前と指紋、呼び出しキー、履歴、
/// 解決された不透明度）と同じである。
#[test]
fn converted_settings_read_like_the_old_reader_for_the_representative_configs() {
    let kept = |l: &String| {
        l.starts_with("index ")
            || l.starts_with("default_index=")
            || l.starts_with("hotkeys=")
            || l.starts_with("history=")
            || l.starts_with("opacity ")
    };
    let inputs = all_inputs();
    let text_of = |name: &str| {
        inputs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t.as_str())
            .unwrap_or_else(|| panic!("{name}"))
    };
    let text = std::fs::read_to_string(legacy_dir().join("expected.txt")).expect("expected.txt");
    let mut checked = 0;
    for header in text.lines().filter(|l| l.starts_with('[')) {
        let inner = header.trim_start_matches('[').trim_end_matches(']');
        let (name, with_opacity) = match inner.strip_suffix(" opacity") {
            Some(n) => (n, true),
            None => (inner, false),
        };
        // README の節は、README の設定の例である（旧い README の設定の例を、そのまま読む）。
        let source = if name == "README.md" {
            // README は、設定の例の断片を含むため、既定の設定の後ろに、最初の例を足して読む（期待値を作ったときと同じ）。
            let readme = std::fs::read_to_string(legacy_dir().join("README.md")).expect("README");
            format!(
                "{}\n{}\n",
                text_of("default_config.toml"),
                example_of(&readme)
            )
        } else {
            text_of(name).to_string()
        };
        let c = convert(&source).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let (s, _) = read(&c.text);
        let got: Vec<String> = rendered_lines(&s, with_opacity)
            .into_iter()
            .filter(kept)
            .collect();
        let want: Vec<String> = expected_block(inner).into_iter().filter(kept).collect();
        assert_eq!(got, want, "{inner}\n{}", c.text);
        checked += 1;
    }
    assert_eq!(checked, 18);
}

/// README の最初の設定の例（```toml のブロック）。
fn example_of(readme: &str) -> String {
    let start = readme.find("```toml").expect("a toml block") + "```toml".len();
    let rest = &readme[start..];
    let end = rest.find("```").expect("the end of the block");
    rest[..end].to_string()
}

/// 実機の確認の設定（`tests/gui/configs/`）の全件が、新しい構文で、期待する診断だけで読める（旧キーの診断が出ない）。
/// 旧い構文のコピー（`tests/data/legacy/configs/`）を変換した結果と、同じ診断になる。
#[test]
fn the_gui_configs_read_with_only_the_expected_diagnostics() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/gui/configs");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("tests/gui/configs")
        .filter(|e| e.as_ref().expect("entry").path().is_file())
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    // 136 件（旧い構文のコピーの元）と、`verify_config_redesign.ps1` の 4 件と、`verify_window_placement.ps1` の 1 件と、`verify_status_message.ps1` の 6 件と、`verify_ui_transparency.ps1` の `classic` の 5 件。
    // 旧い構文の設定は `legacy/` に置く。
    assert_eq!(names.len(), 152);
    for name in names {
        let key = format!("configs/{name}");
        let text = std::fs::read_to_string(dir.join(&name)).expect("read");
        let ids = diagnostics(&text);
        if SYNTAX_ERRORS.contains(&key.as_str()) {
            assert!(ids.contains(&"config.syntax"), "{name}: {ids:?}");
            continue;
        }
        let want: &[&str] = EXPECTED_DIAGNOSTICS
            .iter()
            .find(|(n, _)| *n == key)
            .map_or(&[], |(_, ids)| *ids);
        assert_eq!(ids, want, "{name}");
    }
}

/// 旧設定での起動の確認用の設定（`tests/gui/configs/legacy/`）を変換した結果は、変換後の設定の確認用
/// （`config_redesign_new.toml`）と、同じ設定値である。
#[test]
fn the_legacy_gui_fixture_converts_to_the_new_gui_fixture() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/gui/configs");
    let old = std::fs::read_to_string(dir.join("legacy/config_redesign_old.toml")).expect("old");
    let new = std::fs::read_to_string(dir.join("config_redesign_new.toml")).expect("new");
    assert_eq!(diagnostics(&new), Vec::<&str>::new());
    let converted = convert(&old).expect("converts");
    assert!(converted.todos.is_empty(), "{:?}", converted.todos);
    let a: toml::Table = toml::from_str(&converted.text).expect("converted");
    let b: toml::Table = toml::from_str(&new).expect("new");
    assert_eq!(a, b);
    // 旧い構文のまま、旧キーが診断される。
    let ids = diagnostics(&old);
    assert!(
        ids.contains(&"config.migrated_key") && ids.contains(&"index.none_valid"),
        "{ids:?}"
    );
}
