//! 旧い設定（0.1.x）の資産の整合性（config-redesign のタスク 1.1）。
//!
//! `tests/data/legacy/` には、旧い構文の設定（GUI 確認用 136 件、既定の設定、README 2 件）、旧い読み取りの
//! 結果の期待値（`expected.txt`）、旧キーの一覧（`legacy_keys.txt`）がある。 `expected.txt` は、旧い読み取りで
//! 生成した固定の資産である（インデックスの名前と指紋、変わらない設定の値、旧い不透明度の解決値）。
//! 旧い読み取りは、領域のタスクで消えるため、再生成しない。 変換の試験（タスク 8）が、変換後の設定の
//! 読み取り結果を、この期待値と比べる。

use std::path::{Path, PathBuf};

fn legacy_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/legacy")
}

#[test]
fn the_legacy_configs_are_copies_of_the_gui_configs() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/gui/configs");
    let copied = legacy_dir().join("configs");
    let mut count = 0;
    for entry in std::fs::read_dir(&copied).expect("the copied directory") {
        let name = entry.expect("an entry").file_name();
        count += 1;
        // 領域のタスクが更新した fixture は、元と異なってよい。 元のファイルが残っていることだけを確かめる。
        assert!(source.join(&name).exists(), "{name:?} exists in the source");
    }
    assert_eq!(count, 136, "136 copies of tests/gui/configs");
    for name in ["default_config.toml", "README.md", "README_ja.md"] {
        assert!(legacy_dir().join(name).is_file(), "{name}");
    }
}

#[test]
fn the_legacy_key_list_has_149_unique_keys() {
    let text = std::fs::read_to_string(legacy_dir().join("legacy_keys.txt")).expect("the key list");
    let keys: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .collect();
    assert_eq!(keys.len(), 149, "44 non-UI keys and 105 UI keys");
    let unique: std::collections::BTreeSet<&&str> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len(), "no duplicates");
}

/// 期待値は、代表の設定 12 件と、不透明度の設定 6 件の、計 18 件の節を持つ。
#[test]
fn the_expected_results_have_a_block_per_representative_config() {
    let text = std::fs::read_to_string(legacy_dir().join("expected.txt")).expect("expected.txt");
    let headers: Vec<&str> = text.lines().filter(|l| l.starts_with('[')).collect();
    assert_eq!(headers.len(), 18, "{headers:?}");
    let opacity = headers.iter().filter(|h| h.ends_with(" opacity]")).count();
    assert_eq!(opacity, 6);
    assert_eq!(
        text.lines().filter(|l| l.starts_with("opacity ")).count(),
        6 * 4,
        "light and dark for two materials, for each of the 6 configs"
    );
    assert!(text.contains("index name=\"Start Menu\" target=Name fingerprint=11e0773042caef56"));
}
