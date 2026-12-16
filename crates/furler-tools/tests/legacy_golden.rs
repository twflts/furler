//! 旧い設定（0.1.x）の読み取り結果の期待値（config-redesign のタスク 1.1）。
//!
//! 旧い読み取りで、代表の設定を読んだ結果のうち、構文に依存しない項目（インデックスの名前と指紋、
//! 変わらない設定の値、旧い不透明度の解決値）を、`tests/data/legacy/expected.txt` に保存する。
//! 旧い読み取りは、タスク 2.1 で消える。 そのとき、`golden_matches_the_old_reader` を削除し、
//! `expected.txt` は、固定の資産として残す。 以降の試験（変換の試験）は、`expected.txt` と比べる。
//!
//! 再生成: `FURLER_REGENERATE_LEGACY_GOLDEN=1 cargo test -p furler-tools --test legacy_golden`

use furler_core::actions::Fs;
use furler_core::appconfig::{ReadEnv, settings_from_load};
use furler_core::common::config_read::parse;
use furler_core::common::diag::DiagBag;
use furler_core::index::snapshot_mgr::fingerprint;
use furler_core::rules::root::{RootProbe, RootStatus};
use furler_core::ui::style::{Backdrop, resolve_opacity};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// 期待値を保存する代表の設定。 先頭 2 つは、`configs/` の外にある。
const REPRESENTATIVES: [&str; 12] = [
    "default_config.toml",
    "README.md",
    "configs/config_args_a.toml",
    "configs/config_args_e.toml",
    "configs/config_keys_a.toml",
    "configs/config_hook_a.toml",
    "configs/config_excl_a.toml",
    "configs/config_paths_a.toml",
    "configs/config_opacity_g.toml",
    "configs/config_decor_a.toml",
    "configs/config_style_g.toml",
    "configs/config_icon_a.toml",
];

/// 旧い不透明度の解決値を保存する設定（素材を使う設定）。
const OPACITY_FILES: [&str; 6] = [
    "configs/config_opacity_a.toml",
    "configs/config_opacity_g.toml",
    "configs/config_opacity_j.toml",
    "configs/config_style_a.toml",
    "configs/config_style_g.toml",
    "configs/config_style_h.toml",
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

fn env_lookup(name: &str) -> Option<String> {
    match name {
        "ProgramData" => Some("C:\\ProgramData".into()),
        "APPDATA" => Some("C:\\Users\\u\\AppData\\Roaming".into()),
        "USERPROFILE" => Some("C:\\Users\\u".into()),
        "LOCALAPPDATA" => Some("C:\\Users\\u\\AppData\\Local".into()),
        "ProgramFiles" => Some("C:\\Program Files".into()),
        // 試験用の設定が使う環境変数（`%TEMP%`、`%FURLER_TEST_BIN%` など）は、名前から決めた値にする。
        // 未定義のままだと、定義が捨てられ、指紋が、空のインデックスのものになる。
        _ => Some(format!("C:\\env\\{name}")),
    }
}

fn legacy_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy")
}

/// README は、設定の例の断片を含むため、既定の設定の後ろに、最初の `[keys]` の例を足して読む。
fn legacy_text(relative: &str) -> String {
    let text = std::fs::read_to_string(legacy_dir().join(relative)).expect("the legacy file");
    if relative == "README.md" {
        let default = std::fs::read_to_string(legacy_dir().join("default_config.toml"))
            .expect("the legacy default config");
        let start = text.find("```toml\n").expect("a toml example") + "```toml\n".len();
        let end = start + text[start..].find("```").expect("the block closes");
        format!("{default}\n{}\n", &text[start..end])
    } else {
        text
    }
}

fn render_one(relative: &str, with_opacity: bool) -> String {
    let text = legacy_text(relative);
    let mut bag = DiagBag::new();
    let load = parse(text.as_bytes(), &mut bag);
    let env = ReadEnv {
        lookup: &env_lookup,
        fs: &AllFiles,
        root: &AlwaysOk,
    };
    let s = settings_from_load(&load, &env, &mut bag);
    let mut out = String::new();
    writeln!(out, "[{relative}]").unwrap();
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
    writeln!(out, "window={:?}", s.ui.window).unwrap();
    writeln!(out, "input={:?}", s.ui.input).unwrap();
    writeln!(out, "status={:?}", s.ui.status).unwrap();
    if with_opacity {
        for backdrop in [Backdrop::Mica, Backdrop::Transparent] {
            let layer = s.ui.layer_dark(false, backdrop);
            let layer_dark = s.ui.layer_dark(true, backdrop);
            let light = resolve_opacity(backdrop, &s.ui.user_opacity(), &s.ui.user_style(), layer);
            let dark = resolve_opacity(
                backdrop,
                &s.ui.user_opacity(),
                &s.ui.user_style(),
                layer_dark,
            );
            writeln!(out, "opacity {backdrop:?} light={light:?}").unwrap();
            writeln!(out, "opacity {backdrop:?} dark={dark:?}").unwrap();
        }
    }
    out
}

fn render_all() -> String {
    let mut out = String::from(
        "# 旧い読み取り（0.1.x）の結果の期待値。 再生成: FURLER_REGENERATE_LEGACY_GOLDEN=1 cargo test -p furler-tools --test legacy_golden\n",
    );
    for relative in REPRESENTATIVES {
        out.push_str(&render_one(relative, false));
    }
    for relative in OPACITY_FILES {
        let mut block = render_one(relative, true);
        block = block.replacen(
            &format!("[{relative}]"),
            &format!("[{relative} opacity]"),
            1,
        );
        out.push_str(&block);
    }
    out
}

#[test]
fn the_legacy_files_are_copies_of_the_gui_configs() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/gui/configs");
    let copied = legacy_dir().join("configs");
    let mut count = 0;
    for entry in std::fs::read_dir(&copied).expect("the copied directory") {
        let entry = entry.expect("an entry");
        let name = entry.file_name();
        count += 1;
        // 領域のタスクが更新したファイルは、元と異なってよい。 ファイルの存在だけを確かめる。
        assert!(source.join(&name).exists(), "{name:?} exists in the source");
    }
    assert_eq!(count, 136, "136 copies of tests/gui/configs");
}

#[test]
fn the_legacy_key_list_has_149_unique_keys() {
    // 旧キーの一覧（149 行）は、`legacy_keys.txt` にある（タスク 7.1 が読む）。
    let text = std::fs::read_to_string(legacy_dir().join("legacy_keys.txt")).expect("the key list");
    let keys: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .collect();
    assert_eq!(keys.len(), 149, "44 non-UI keys and 105 UI keys");
    let unique: std::collections::BTreeSet<&&str> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len(), "no duplicates");
}

/// 旧い読み取りが残る間だけ有効。 タスク 2.1 が、旧い読み取りを消すときに削除する。
#[test]
fn golden_matches_the_old_reader() {
    let rendered = render_all();
    let path = legacy_dir().join("expected.txt");
    if std::env::var_os("FURLER_REGENERATE_LEGACY_GOLDEN").is_some() {
        std::fs::write(&path, &rendered).expect("write the golden");
    }
    let saved = std::fs::read_to_string(&path).expect("the golden exists");
    assert_eq!(
        saved, rendered,
        "the saved expectation matches the old reader"
    );
}
