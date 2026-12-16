//! 旧い版（0.1.x）の設定のキーの検出（`config-redesign` の要件 2）。
//!
//! 旧キーは読まない。 見つけたとき、移行先を示す診断（`config.migrated_key`）を出し、そのキーの配下を、
//! 未知のキーとして探さない。 旧キーの表（[`LEGACY_KEYS`]）は、領域ごとのタスクが項目を足す。
//! この検出は、設定の値を読むだけで、設定ファイルを書き換えない（要件 2.8）。

use super::config_read::ConfigDoc;
use super::diag::{CommonDiag, Detail, Diag, DiagBag, SafeText};
use crate::keys::chord::parse_chord;
use toml::Value;

/// 旧キーとみなす値の型。 新しいスキーマが、同じパスを別の型で使う場合だけ、限る。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyWhen {
    /// 値の型によらず、旧キーである。
    Always,
    /// 値が真偽値のときだけ、旧キーである（`search.regex_and`、`ui.icons`）。
    Bool,
}

/// 旧キー、または旧い表。
#[derive(Clone, Copy, Debug)]
pub struct LegacyKey {
    /// 旧いキーまたは表のパス（`.` 区切り。 例: `ui.window.backdrop`）。 最上位から、表だけをたどる。
    pub old: &'static str,
    /// 移行先の案内（例: `ui.backdrop.type`）。 診断の詳細に出す。
    pub new: &'static str,
    /// 旧キーとみなす値の型。
    pub when: LegacyWhen,
}

/// 旧キーの表。 表（子を持つ旧い表）は、子のキーより先に置く。 表で 1 件の診断にし、子を個別に報告しない。
pub static LEGACY_KEYS: &[LegacyKey] = &[
    // インデックスと除外（`[index.<名前>]` と `[[index]]` の 2 形式を、表 `index` の 1 件で案内する）
    legacy("default_index", "indexes.default"),
    legacy("index_exclude", "indexes.exclude"),
    legacy("index", "indexes.index"),
    // 外部起動
    legacy("external", "launch.apps"),
    legacy("args_ext", "launch.extensions"),
    // キー割り当て（`[keys]` 直下の旧い割り当ては、`report_legacy_chords` が扱う）
    legacy("keys.external", "keys.apps"),
    // UI（アイコン、警告、候補の行数、背景の素材と透過）
    LegacyKey {
        old: "ui.icons",
        new: "ui.icons.enabled",
        when: LegacyWhen::Bool,
    },
    legacy("ui.icon_size", "ui.icons.size"),
    legacy("ui.icon_min_size", "ui.icons.min_size"),
    legacy("ui.icon_scaling", "ui.icons.scaling"),
    legacy("ui.icon_cache_entries", "ui.icons.cache_entries"),
    legacy("ui.icon_cache_dir", "ui.icons.cache_dir"),
    legacy("ui.unreadable_warning", "ui.warnings.unreadable"),
    legacy(
        "ui.unreadable_warning_seconds",
        "ui.warnings.unreadable_seconds",
    ),
    legacy("ui.rows", "ui.list.rows"),
    legacy("ui.window.backdrop", "ui.backdrop.type"),
    legacy(
        "ui.window.background_opacity",
        "ui.backdrop.background_opacity",
    ),
    legacy("ui.window.margin_opacity", "ui.backdrop.margin_opacity"),
    legacy("ui.window.window_opacity", "ui.backdrop.window_opacity"),
    // 選択行（`[ui.list.selection]`）
    legacy(
        "ui.colors.selected_background",
        "ui.list.selection.background",
    ),
    legacy(
        "ui.colors.selected_foreground",
        "ui.list.selection.foreground",
    ),
    legacy(
        "ui.list.colors.selected_background",
        "ui.list.selection.background",
    ),
    legacy(
        "ui.list.colors.selected_foreground",
        "ui.list.selection.foreground",
    ),
    legacy(
        "ui.list.colors.indicator",
        "ui.list.selection.indicator_color",
    ),
    legacy(
        "ui.list.selected_background_opacity",
        "ui.list.selection.background_opacity",
    ),
    legacy(
        "ui.list.selected_background_strength",
        "ui.list.selection.background_strength",
    ),
    legacy("ui.list.selection_indicator", "ui.list.selection.indicator"),
    legacy(
        "ui.list.selection_indicator_width",
        "ui.list.selection.indicator_width",
    ),
    legacy("ui.list.colors.hover", "ui.list.colors.hover_background"),
    // 行の書式と装飾（`[ui.row]` は、`[ui.list]` と `[ui.status]` に分かれた）
    legacy(
        "ui.row.defaults",
        "ui.list.default_decoration and ui.status.default_decoration",
    ),
    legacy(
        "ui.row.allow_plain_extension",
        "ui.list.allow_plain_extension",
    ),
    legacy("ui.row.line", "ui.list.line"),
    // 検索（`regex_and` は、旧は真偽値、新は文字列。 真偽値のときだけ旧キー）
    LegacyKey {
        old: "search.regex_and",
        new: "search.regex_and = \"space\" or \"bracket_aware\"",
        when: LegacyWhen::Bool,
    },
    legacy(
        "search.regex_and_bracket",
        "search.regex_and = \"bracket_aware\"",
    ),
];

/// 型によらず旧キーである項目。
const fn legacy(old: &'static str, new: &'static str) -> LegacyKey {
    LegacyKey {
        old,
        new,
        when: LegacyWhen::Always,
    }
}

/// [`LEGACY_KEYS`] の旧キーを検出して、診断を出し、読み済みにする。 設定の読み取りの先頭で、1 回だけ呼ぶ。
pub fn report_legacy(doc: &ConfigDoc, bag: &mut DiagBag) {
    report_legacy_in(doc, LEGACY_KEYS, bag);
    report_legacy_chords(doc, bag);
}

/// `[keys]` 直下の旧い割り当て（キーの表記を左辺にしたキー）を、キーごとに案内する。 キーの表記として読めないキーは、
/// 旧キーでなく、通常の未知のキー（誤記）として、`report_unknown` が扱う（`config-redesign/6.4`）。
fn report_legacy_chords(doc: &ConfigDoc, bag: &mut DiagBag) {
    for key in doc.table_keys(&["keys"]) {
        if matches!(key.as_str(), "defaults" | "bindings" | "apps") || parse_chord(&key).is_err() {
            continue;
        }
        doc.mark_handled(&["keys", &key]);
        bag.push(Diag::new(
            CommonDiag::ConfigMigratedKey,
            Detail::Moved {
                old: SafeText::from_config(&format!("keys.{key}")),
                new: "keys.bindings",
            },
        ));
    }
}

/// 表を指定して検出する（試験で、任意の表を使うため）。
fn report_legacy_in(doc: &ConfigDoc, table: &[LegacyKey], bag: &mut DiagBag) {
    let mut handled: Vec<&str> = Vec::new();
    for entry in table {
        // 旧い表の配下の項目は、表の診断に含める。
        if handled
            .iter()
            .any(|h| entry.old.starts_with(&format!("{h}.")))
        {
            continue;
        }
        let path: Vec<&str> = entry.old.split('.').collect();
        let Some(value) = doc.lookup_path(&path) else {
            continue;
        };
        if entry.when == LegacyWhen::Bool && !matches!(value, Value::Boolean(_)) {
            continue;
        }
        doc.mark_handled(&path);
        handled.push(entry.old);
        bag.push(Diag::new(
            CommonDiag::ConfigMigratedKey,
            Detail::Moved {
                old: SafeText::from_config(entry.old),
                new: entry.new,
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};

    fn doc(text: &str, bag: &mut DiagBag) -> ConfigDoc {
        match parse(text.as_bytes(), bag) {
            ConfigLoad::Loaded(doc) => doc,
            ConfigLoad::Defaulted(e) => panic!("the test config must parse: {e:?}"),
        }
    }

    const TABLE: &[LegacyKey] = &[
        LegacyKey {
            old: "old_table",
            new: "new_table",
            when: LegacyWhen::Always,
        },
        LegacyKey {
            old: "old_table.child",
            new: "new_table.child",
            when: LegacyWhen::Always,
        },
        LegacyKey {
            old: "section.old_key",
            new: "section.new_key",
            when: LegacyWhen::Always,
        },
        LegacyKey {
            old: "section.flag",
            new: "section.mode",
            when: LegacyWhen::Bool,
        },
    ];

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    /// config-redesign/2.1、2.3: 旧キーごとに、診断が 1 件出る。 詳細は、旧キーと移行先。
    #[test]
    fn config_redesign_2_1_each_legacy_key_gets_one_diagnostic_naming_the_new_key() {
        let mut bag = DiagBag::new();
        let d = doc("[section]\nold_key = 1\n", &mut bag);
        report_legacy_in(&d, TABLE, &mut bag);
        d.report_unknown(&mut bag);
        let all = bag.all();
        assert_eq!(all.len(), 1, "{:?}", ids(&bag));
        assert_eq!(all[0].id, "config.migrated_key");
        assert!(
            all[0]
                .render()
                .ends_with("[old: section.old_key, new: section.new_key]")
        );
    }

    /// config-redesign/2.5: 旧い表を見つけたら、その表の配下に、未知のキーの警告を出さない。 表の診断は 1 件だけ。
    #[test]
    fn config_redesign_2_5_children_of_a_legacy_table_are_not_reported_as_unknown() {
        let mut bag = DiagBag::new();
        let d = doc(
            "[old_table]\nchild = 1\nother = 2\n[old_table.deep]\nx = 3\n",
            &mut bag,
        );
        report_legacy_in(&d, TABLE, &mut bag);
        d.report_unknown(&mut bag);
        assert_eq!(ids(&bag), ["config.migrated_key"]);
    }

    /// 旧い表の配下の項目が表にあっても、診断は表の 1 件だけである（重複しない）。
    #[test]
    fn config_redesign_2_3_a_child_listed_under_a_legacy_table_is_not_reported_twice() {
        let mut bag = DiagBag::new();
        let d = doc("[old_table]\nchild = 1\n", &mut bag);
        report_legacy_in(&d, TABLE, &mut bag);
        assert_eq!(bag.all().len(), 1);
    }

    /// 値の型の指定: 真偽値のときだけ旧キー。 同じパスの新しい値（文字列）は、旧キーでなく、通常の読み取りに任せる。
    #[test]
    fn config_redesign_2_1_a_bool_only_legacy_key_ignores_other_value_types() {
        let mut bag = DiagBag::new();
        let d = doc("[section]\nflag = \"off\"\n", &mut bag);
        report_legacy_in(&d, TABLE, &mut bag);
        assert!(
            bag.all().is_empty(),
            "a string is the new form: {:?}",
            ids(&bag)
        );
        let mut bag = DiagBag::new();
        let d = doc("[section]\nflag = true\n", &mut bag);
        report_legacy_in(&d, TABLE, &mut bag);
        assert_eq!(ids(&bag), ["config.migrated_key"]);
    }

    /// config-redesign/2.7: 新旧の混在。 新しいキーは読まれ（未知のキーにならず）、旧キーだけが診断になる。
    #[test]
    fn config_redesign_2_7_new_and_old_keys_in_one_file() {
        let mut bag = DiagBag::new();
        let d = doc("[section]\nold_key = 1\nnew_key = 2\n", &mut bag);
        report_legacy_in(&d, TABLE, &mut bag);
        let section = d.section("section", &mut bag);
        let _ = section.get_int("new_key", 0..=10, 0, &mut bag);
        d.report_unknown(&mut bag);
        assert_eq!(
            ids(&bag),
            ["config.migrated_key"],
            "the new key is read, the old key is migrated"
        );
    }

    /// 旧キーがなければ、何も出さない。 空の表でも、設定の読み取りは、変わらない。
    #[test]
    fn config_redesign_2_1_without_legacy_keys_nothing_is_reported() {
        let mut bag = DiagBag::new();
        let d = doc("[section]\nnew_key = 2\n", &mut bag);
        report_legacy_in(&d, TABLE, &mut bag);
        report_legacy(&d, &mut bag);
        assert!(bag.all().is_empty());
    }

    /// config-redesign/1.3: 最上位の外に書いたキー（どのセクションにも属さないキー）は、未知のキーの警告になる。
    #[test]
    fn config_redesign_1_3_a_key_outside_every_section_is_unknown() {
        let mut bag = DiagBag::new();
        let d = doc("stray = 1\n[section]\nnew_key = 2\n", &mut bag);
        let section = d.section("section", &mut bag);
        let _ = section.get_int("new_key", 0..=10, 0, &mut bag);
        d.report_unknown(&mut bag);
        assert_eq!(ids(&bag), ["config.unknown_key"]);
    }
}
