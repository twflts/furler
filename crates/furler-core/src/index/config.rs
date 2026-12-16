//! インデックスの設定の読み取り（`index/1.1`〜`1.6`、`3.1`）。
//!
//! `[[indexes.index]]` の配列から、名前、検索の対象、定義の配列を読む。 定義の中のキーは、`path-rules` が読む。
//! 誤りは、そのインデックスだけを除外して警告し、他のインデックスの処理を続ける。

use super::diag::IndexDiag;
use crate::common::config_read::{ConfigDoc, Section};
use crate::common::diag::{CommonDiag, Detail, Diag, DiagBag, SafeText, key_detail};
use crate::rules::config::{read_definitions, read_global_exclude, read_paths};
use crate::rules::definition::Definition;
use crate::rules::root::RootProbe;

/// インデックスの名前の最大の文字数。
pub const INDEX_NAME_MAX_CHARS: usize = 128;

/// 検索の対象の文字列。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchTarget {
    /// 拡張子を含むファイル名。 既定。
    #[default]
    Name,
    /// ファイル名を含む絶対パスの全体。
    Path,
}

/// インデックス 1 つの設定。
#[derive(Clone, Debug)]
pub struct IndexConfig {
    /// 名前（利用者が付けたもの）。
    pub name: String,
    /// 検索の対象。
    pub search_target: SearchTarget,
    /// 有効な定義。 すべて無効なら空（空のインデックスになる）。
    pub definitions: Vec<Definition>,
}

/// 有効なインデックスの設定の一覧。
#[derive(Clone, Debug, Default)]
pub struct IndexConfigSet {
    /// 有効なインデックス。 設定の順。
    pub indexes: Vec<IndexConfig>,
    /// 既定のインデックスの添字（`indexes` が空のときは 0）。
    pub default: usize,
}

/// `[indexes]`（既定のインデックスの名前と、全体の除外）と、`[[indexes.index]]` の配列を読む（`config-redesign/4`）。
pub fn read_indexes(
    doc: &ConfigDoc,
    bag: &mut DiagBag,
    lookup: &dyn Fn(&str) -> Option<String>,
    root: &dyn RootProbe,
) -> IndexConfigSet {
    let top = doc.section("indexes", bag);
    let default_name = top.get_opt_str("default", bag);
    // すべてのインデックスの、すべての定義に適用する除外リスト（`path-rules/10`）。
    let global_exclude = read_global_exclude(&top, lookup, bag);
    let mut indexes: Vec<IndexConfig> = Vec::new();
    let entries: Vec<Section<'_>> = top.items("index", bag);
    for (i, sec) in entries.iter().enumerate() {
        let name_text = sec.get_opt_str("name", bag);
        let target = sec.get_enum(
            "search_target",
            &[("name", SearchTarget::Name), ("path", SearchTarget::Path)],
            bag,
        );
        let definition_sections = sec.items("definition", bag);

        let name = match name_text.as_deref().map(str::trim) {
            Some(n) if !n.is_empty() && n.chars().count() <= INDEX_NAME_MAX_CHARS => n.to_string(),
            Some(n) if n.chars().count() > INDEX_NAME_MAX_CHARS => {
                bag.push(Diag::new(
                    CommonDiag::ConfigInvalidValue,
                    key_detail(&format!("indexes.index[{i}].name")),
                ));
                // 読まないインデックスの中身を、未知のキーとして報告しない（CFG-07）。
                sec.skip_all();
                continue;
            }
            _ => {
                bag.push(Diag::new(
                    IndexDiag::NameMissing,
                    key_detail(&format!("indexes.index[{i}].name")),
                ));
                // 読まないインデックスの中身を、未知のキーとして報告しない（CFG-07）。
                sec.skip_all();
                continue;
            }
        };
        if indexes.iter().any(|x| x.name.eq_ignore_ascii_case(&name)) {
            bag.push(Diag::new(
                IndexDiag::NameDuplicate,
                Detail::Name(SafeText::from_config(&name)),
            ));
            sec.skip_all();
            continue;
        }
        // 未知の値は、`get_enum` が警告し、既定（名前）にする。
        let search_target = target.unwrap_or(SearchTarget::Name);
        let label_prefix = name.clone();
        // `[[indexes.index.definition]]` の定義の後ろに、`paths` から作った定義を並べる（`path-rules/11.1`）。
        let mut definitions =
            read_definitions(&definition_sections, &label_prefix, lookup, root, bag);
        definitions.extend(read_paths(sec, &label_prefix, lookup, root, bag));
        let definitions = definitions
            .into_iter()
            .map(|d| d.with_global_exclude(global_exclude.clone()))
            .collect();
        indexes.push(IndexConfig {
            name,
            search_target,
            definitions,
        });
    }

    if indexes.is_empty() {
        bag.push(Diag::new(IndexDiag::NoneValid, Detail::None));
        return IndexConfigSet::default();
    }
    let default = match default_name.as_deref() {
        None => 0,
        Some(want) => match indexes
            .iter()
            .position(|x| x.name.eq_ignore_ascii_case(want.trim()))
        {
            Some(p) => p,
            None => {
                bag.push(Diag::new(
                    IndexDiag::DefaultMissing,
                    Detail::Name(SafeText::from_config(want)),
                ));
                0
            }
        },
    };
    IndexConfigSet { indexes, default }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};
    use crate::rules::root::RootStatus;

    struct AlwaysThere;

    impl RootProbe for AlwaysThere {
        fn probe(&self, canonical: &str) -> RootStatus {
            RootStatus::Ok {
                long_path: canonical.to_string(),
            }
        }
    }

    fn env(name: &str) -> Option<String> {
        match name {
            "ProgramData" => Some("C:\\ProgramData".to_string()),
            "APPDATA" => Some("C:\\Users\\u\\AppData\\Roaming".to_string()),
            _ => None,
        }
    }

    fn read(text: &str) -> (IndexConfigSet, DiagBag, ConfigDoc) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse");
        };
        let set = read_indexes(&doc, &mut bag, &env, &AlwaysThere);
        (set, bag, doc)
    }

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    /// 名前の誤りで読まないインデックスの中身は、未知のキーとして報告しない（CFG-07）。
    #[test]
    fn cfg_07_a_skipped_index_does_not_report_its_keys_as_unknown() {
        let (set, mut bag, doc) = read(
            "[[indexes.index]]\nname = \"A\"\n[[indexes.index]]\nname = \"a\"\npaths = ['C:\\x']\n[[indexes.index.definition]]\ndir = 'C:\\y'\n[[indexes.index]]\npaths = ['C:\\z']\n",
        );
        doc.report_unknown(&mut bag);
        assert_eq!(set.indexes.len(), 1);
        assert_eq!(
            ids(&bag),
            vec!["index.name_duplicate", "index.name_missing"]
        );
    }

    #[test]
    fn index_1_1_multiple_indexes_keep_their_order_and_definitions() {
        let (set, bag, _) = read(
            "[[indexes.index]]\nname = \"A\"\n[[indexes.index.definition]]\ndir = 'C:\\a'\n[[indexes.index]]\nname = \"B\"\nsearch_target = \"path\"\n[[indexes.index.definition]]\ndir = 'C:\\b'\n[[indexes.index.definition]]\ndir = 'C:\\c'\n",
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(set.indexes.len(), 2);
        assert_eq!(set.indexes[0].name, "A");
        assert_eq!(set.indexes[0].search_target, SearchTarget::Name);
        assert_eq!(set.indexes[1].search_target, SearchTarget::Path);
        assert_eq!(set.indexes[1].definitions.len(), 2);
        assert_eq!(set.indexes[1].definitions[0].label(), "B definition 1");
        assert_eq!(set.default, 0);
    }

    #[test]
    fn index_1_3_missing_empty_long_and_duplicate_names_are_excluded_with_a_warning() {
        let long = "n".repeat(129);
        let text = format!(
            "[[indexes.index]]\n[[indexes.index.definition]]\ndir = 'C:\\x'\n[[indexes.index]]\nname = \"  \"\n[[indexes.index]]\nname = \"{long}\"\n[[indexes.index]]\nname = \"Docs\"\n[[indexes.index]]\nname = \"docs\"\n[[indexes.index]]\nname = 3\n"
        );
        let (set, bag, _) = read(&text);
        assert_eq!(set.indexes.len(), 1);
        assert_eq!(set.indexes[0].name, "Docs");
        let got = ids(&bag);
        assert_eq!(
            got.iter().filter(|i| **i == "index.name_missing").count(),
            3
        );
        assert!(got.contains(&"index.name_duplicate"));
        assert!(got.contains(&"config.invalid_value"));
    }

    #[test]
    fn index_1_3_an_overlong_name_is_an_invalid_value_and_an_empty_name_is_a_missing_name() {
        let long = "n".repeat(INDEX_NAME_MAX_CHARS + 1);
        let (set, bag, _) = read(&format!(
            "[[indexes.index]]\nname = \"{long}\"\n[[indexes.index]]\nname = \"A\"\n"
        ));
        assert_eq!(set.indexes.len(), 1);
        assert_eq!(ids(&bag), vec!["config.invalid_value"]);
        let (set, bag, _) =
            read("[[indexes.index]]\nname = \" \"\n[[indexes.index]]\nname = \"A\"\n");
        assert_eq!(set.indexes.len(), 1);
        assert_eq!(ids(&bag), vec!["index.name_missing"]);
    }

    #[test]
    fn index_1_4_and_1_5_default_index_resolution() {
        let two = "[[indexes.index]]\nname = \"A\"\n[[indexes.index]]\nname = \"B\"\n";
        let (set, bag, _) = read(&format!("[indexes]\ndefault = \"b\"\n{two}"));
        assert_eq!((set.default, bag.all().len()), (1, 0));
        let (set, bag, _) = read(two);
        assert_eq!((set.default, bag.all().len()), (0, 0));
        let (set, bag, _) = read(&format!("[indexes]\ndefault = \"Nope\"\n{two}"));
        assert_eq!(set.default, 0);
        assert_eq!(ids(&bag), vec!["index.default_missing"]);
        let (set, bag, _) = read(&format!("[indexes]\ndefault = 5\n{two}"));
        assert_eq!(set.default, 0);
        assert_eq!(ids(&bag), vec!["config.invalid_value"]);
    }

    #[test]
    fn index_1_6_no_valid_index_gives_an_empty_set_with_a_warning() {
        let (set, bag, _) = read("");
        assert!(set.indexes.is_empty());
        assert_eq!(ids(&bag), vec!["index.none_valid"]);
        let (set, bag, _) = read("[[indexes.index]]\nname = \"\"\n");
        assert!(set.indexes.is_empty());
        assert!(ids(&bag).contains(&"index.none_valid"));
    }

    #[test]
    fn index_3_1_search_target_defaults_to_name_and_rejects_unknown_values() {
        let (set, bag, _) = read("[[indexes.index]]\nname = \"A\"\nsearch_target = \"fullpath\"\n");
        assert_eq!(set.indexes[0].search_target, SearchTarget::Name);
        assert_eq!(ids(&bag), vec!["config.invalid_value"]);
        let (set, _, _) = read("[[indexes.index]]\nname = \"A\"\nsearch_target = \"PATH\"\n");
        assert_eq!(set.indexes[0].search_target, SearchTarget::Path);
    }

    #[test]
    fn index_1_2_indexes_without_valid_definitions_stay_as_empty_indexes() {
        let (set, bag, _) = read(
            "[[indexes.index]]\nname = \"A\"\n[[indexes.index.definition]]\ndir = 'relative'\n",
        );
        assert_eq!(set.indexes.len(), 1);
        assert!(set.indexes[0].definitions.is_empty());
        assert_eq!(ids(&bag), vec!["rules.dir_invalid"]);
        let (set, bag, _) = read("[[indexes.index]]\nname = \"A\"\n");
        assert!(set.indexes[0].definitions.is_empty());
        assert!(bag.all().is_empty());
    }

    #[test]
    fn index_1_7_default_config_has_the_start_menu_index_and_reads_cleanly() {
        use crate::common::default_config::DEFAULT_CONFIG_TEXT;
        let (set, mut bag, doc) = read(DEFAULT_CONFIG_TEXT);
        doc.report_unknown(&mut bag);
        assert!(bag.all().is_empty(), "{:?}", bag.all());
        assert_eq!(set.indexes.len(), 1);
        assert_eq!(set.indexes[0].name, "Start Menu");
        assert_eq!(set.indexes[0].definitions.len(), 2);
        let roots: Vec<&str> = set.indexes[0]
            .definitions
            .iter()
            .map(Definition::root)
            .collect();
        assert_eq!(
            roots[0],
            "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs"
        );
        assert_eq!(
            roots[1],
            "C:\\Users\\u\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs"
        );
    }

    #[test]
    fn index_1_7_an_undefined_environment_variable_disables_only_that_definition() {
        use crate::common::default_config::DEFAULT_CONFIG_TEXT;
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(DEFAULT_CONFIG_TEXT.as_bytes(), &mut bag) else {
            panic!()
        };
        let only_programdata =
            |n: &str| (n == "ProgramData").then(|| "C:\\ProgramData".to_string());
        let set = read_indexes(&doc, &mut bag, &only_programdata, &AlwaysThere);
        assert_eq!(set.indexes[0].definitions.len(), 1);
        assert_eq!(ids(&bag), vec!["config.env_undefined"]);
    }

    #[test]
    fn path_rules_10_1_the_global_exclude_reaches_every_definition_of_every_index_and_is_not_unknown()
     {
        let (set, bag, doc) = read(
            "[indexes]\nexclude = ['C:\\Skip', { type = \"regex\", pattern = '(?i)\\\\tmp$' }]\n\
             [[indexes.index]]\nname = \"A\"\n[[indexes.index.definition]]\ndir = 'C:\\a'\n[[indexes.index.definition]]\ndir = 'C:\\b'\n\
             [[indexes.index]]\nname = \"B\"\nsearch_target = \"path\"\n[[indexes.index.definition]]\ndir = 'C:\\c'\n",
        );
        let mut bag = bag;
        doc.report_unknown(&mut bag);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        let defs: Vec<_> = set.indexes.iter().flat_map(|i| &i.definitions).collect();
        assert_eq!(defs.len(), 3);
        for d in defs {
            assert_eq!(d.global_exclude_patterns().len(), 2, "{}", d.label());
        }
    }

    #[test]
    fn path_rules_10_9_a_changed_global_exclude_changes_the_fingerprint_of_every_index() {
        use crate::index::snapshot_mgr::fingerprint;
        let text = |ex: &str| {
            format!(
                "[indexes]\n{ex}[[indexes.index]]\nname = \"A\"\n[[indexes.index.definition]]\ndir = 'C:\\a'\n\
                 [[indexes.index]]\nname = \"B\"\n[[indexes.index.definition]]\ndir = 'C:\\b'\n"
            )
        };
        let fps = |t: &str| -> Vec<u64> {
            let (set, _, _) = read(t);
            set.indexes
                .iter()
                .map(|i| fingerprint(i.search_target, &i.definitions))
                .collect()
        };
        let none = fps(&text(""));
        let one = fps(&text("exclude = ['C:\\x']\n"));
        let two = fps(&text("exclude = ['C:\\x', 'C:\\y']\n"));
        let swapped = fps(&text("exclude = ['C:\\y', 'C:\\x']\n"));
        for (a, b) in none.iter().zip(&one) {
            assert_ne!(a, b, "追加で、すべてのインデックスの指紋が変わる");
        }
        for (a, b) in one.iter().zip(&two) {
            assert_ne!(a, b);
        }
        assert_eq!(two, swapped, "要素の順序は影響しない");
        assert_ne!(none[0], none[1]);
    }

    // ---- インデックスの名前と順序（`index/1`）----

    fn names(set: &IndexConfigSet) -> Vec<String> {
        set.indexes.iter().map(|i| i.name.clone()).collect()
    }

    fn def_table(name: &str, dir: &str) -> String {
        format!(
            "[[indexes.index]]\nname = \"{name}\"\n[[indexes.index.definition]]\ndir = '{dir}'\n"
        )
    }

    #[test]
    fn index_1_the_written_order_is_kept_not_the_alphabetical_order() {
        let text = format!(
            "{}{}{}",
            def_table("Zeta", "C:\\z"),
            def_table("Alpha", "C:\\a"),
            def_table("Mid", "C:\\m")
        );
        let (set, bag, doc) = read(&text);
        let mut bag = bag;
        doc.report_unknown(&mut bag);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(names(&set), ["Zeta", "Alpha", "Mid"]);
        // 既定のインデックスの指定がなければ、書かれた最初
        assert_eq!(set.default, 0);
        assert_eq!(set.indexes[1].definitions[0].root(), "C:\\a");
    }

    #[test]
    fn index_1_8_quoted_names_may_contain_spaces_and_japanese_and_default_index_resolves_by_name() {
        let text = "[indexes]\ndefault = \"日本語 の インデックス\"\n[[indexes.index]]\nname = \"Start Menu\"\n[[indexes.index]]\nname = \"日本語 の インデックス\"\n";
        let (set, bag, _) = read(text);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(names(&set), ["Start Menu", "日本語 の インデックス"]);
        assert_eq!(set.default, 1);
    }

    #[test]
    fn index_1_8_empty_duplicate_and_overlong_names_are_dropped_with_the_same_warnings() {
        let long = "x".repeat(INDEX_NAME_MAX_CHARS + 1);
        let text = format!(
            "[[indexes.index]]\nname = \"\"\n[[indexes.index]]\nname = \"Work\"\n[[indexes.index]]\nname = \"work\"\n[[indexes.index]]\nname = \"{long}\"\n[[indexes.index]]\nname = \"Other\"\n"
        );
        let (set, bag, _) = read(&text);
        assert_eq!(names(&set), ["Work", "Other"]);
        let mut got = ids(&bag);
        got.sort_unstable();
        assert_eq!(
            got,
            [
                "config.invalid_value",
                "index.name_duplicate",
                "index.name_missing"
            ]
        );
    }

    // ---- `paths`（`path-rules/11`）の結線 ----

    #[test]
    fn path_rules_11_1_paths_follow_the_explicit_definitions() {
        let (set, bag, doc) = read(
            "[[indexes.index]]\nname = \"Work\"\npaths = ['C:\\Tools\\*.exe', 'D:\\Projects']\n[[indexes.index.definition]]\ndir = 'C:\\d'\n",
        );
        let mut bag = bag;
        doc.report_unknown(&mut bag);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        let roots: Vec<&str> = set.indexes[0]
            .definitions
            .iter()
            .map(|d| d.root())
            .collect();
        assert_eq!(
            roots,
            ["C:\\d", "C:\\Tools", "D:\\Projects"],
            "明示した定義が先"
        );
        let labels: Vec<&str> = set.indexes[0]
            .definitions
            .iter()
            .map(|d| d.label())
            .collect();
        assert_eq!(labels[1], "Work paths 1");
        // `[[indexes.index]]` の形式
        let (set, bag, doc) = read("[[indexes.index]]\nname = \"A\"\npaths = ['C:\\Tools']\n");
        let mut bag = bag;
        doc.report_unknown(&mut bag);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(set.indexes[0].definitions.len(), 1);
    }

    #[test]
    fn path_rules_11_9_the_global_exclude_list_applies_to_definitions_made_from_paths() {
        let (set, _, _) = read(
            "[indexes]\nexclude = ['C:\\Tools\\sub', 'D:\\Projects']\n[[indexes.index]]\nname = \"A\"\npaths = ['C:\\Tools', 'D:\\Projects']\n",
        );
        let defs = &set.indexes[0].definitions;
        assert_eq!(defs.len(), 2);
        assert!(!defs[0].is_root_excluded());
        assert_eq!(defs[0].global_exclude_patterns().len(), 2);
        assert!(
            defs[1].is_root_excluded(),
            "根が除外された定義は、何も登録しない"
        );
    }

    #[test]
    fn path_rules_11_11_changing_paths_changes_only_that_index_fingerprint() {
        use crate::index::snapshot_mgr::fingerprint;
        let text = |paths: &str| {
            format!(
                "[[indexes.index]]\nname = \"A\"\npaths = [{paths}]\n[[indexes.index]]\nname = \"B\"\npaths = ['C:\\b']\n"
            )
        };
        let fps = |t: &str| -> Vec<u64> {
            let (set, _, _) = read(t);
            set.indexes
                .iter()
                .map(|i| fingerprint(i.search_target, &i.definitions))
                .collect()
        };
        let one = fps(&text("'C:\\a'"));
        let two = fps(&text("'C:\\a', 'C:\\Tools\\*.exe'"));
        let same = fps(&text("'C:\\a'"));
        assert_ne!(one[0], two[0], "A の `paths` の変更で、A の指紋が変わる");
        assert_eq!(one[1], two[1], "B の指紋は、変わらない");
        assert_eq!(one, same);
    }

    #[test]
    fn path_rules_11_8_a_bad_paths_entry_does_not_stop_the_index_or_the_other_entries() {
        let (set, bag, _) = read("[[indexes.index]]\nname = \"A\"\npaths = ['rel', 'C:\\ok']\n");
        assert_eq!(set.indexes.len(), 1);
        assert_eq!(set.indexes[0].definitions.len(), 1);
        assert_eq!(ids(&bag), vec!["rules.paths_invalid"]);
    }

    // ---- `[indexes]` と `[[indexes.index]]`（`config-redesign/4`）----

    /// config-redesign/4.4: `[indexes]` は、`[[indexes.index]]` の前にも後にも書ける。 後に書いたときも、`[indexes]` のキーになる。
    #[test]
    fn config_redesign_4_4_the_indexes_table_may_come_before_or_after_the_entries() {
        let entries = "[[indexes.index]]\nname = \"A\"\n[[indexes.index]]\nname = \"B\"\n";
        for text in [
            format!("[indexes]\ndefault = \"B\"\n{entries}"),
            format!("{entries}[indexes]\ndefault = \"B\"\n"),
        ] {
            let (set, mut bag, doc) = read(&text);
            doc.report_unknown(&mut bag);
            assert!(bag.all().is_empty(), "{:?}\n{text}", ids(&bag));
            assert_eq!(set.default, 1, "{text}");
        }
    }

    /// config-redesign/4.6: 要素の `exclude` は、インデックス単位の除外ではなく、未知のキーである。
    #[test]
    fn config_redesign_4_6_an_exclude_key_in_an_entry_is_an_unknown_key() {
        let (set, mut bag, doc) = read("[[indexes.index]]\nname = \"A\"\nexclude = ['C:\\x']\n");
        doc.report_unknown(&mut bag);
        assert_eq!(names(&set), ["A"]);
        assert_eq!(ids(&bag), vec!["config.unknown_key"]);
        assert!(bag.all()[0].render().contains("indexes.index[0].exclude"));
    }

    /// config-redesign/4.7: 全体の除外の型が誤りなら、警告して空にする。 ほかの設定は読む。
    #[test]
    fn config_redesign_4_7_a_wrongly_typed_global_exclude_is_empty_and_the_rest_is_read() {
        let (set, bag, _) = read(
            "[indexes]\nexclude = 5\n[[indexes.index]]\nname = \"A\"\n[[indexes.index.definition]]\ndir = 'C:\\a'\n",
        );
        assert_eq!(ids(&bag), vec!["config.invalid_value"]);
        assert_eq!(set.indexes[0].definitions.len(), 1);
        assert!(
            set.indexes[0].definitions[0]
                .global_exclude_patterns()
                .is_empty()
        );
    }

    /// config-redesign/4.5、11.1: 検索の対象は、前後の空白と大文字小文字を区別せずに読む。 未知の値は、名前にして警告する。
    #[test]
    fn config_redesign_11_1_search_target_is_trimmed_and_case_insensitive() {
        let (set, bag, _) = read("[[indexes.index]]\nname = \"A\"\nsearch_target = \" Path \"\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(set.indexes[0].search_target, SearchTarget::Path);
        let (set, bag, _) = read("[[indexes.index]]\nname = \"A\"\nsearch_target = \"full\"\n");
        assert_eq!(set.indexes[0].search_target, SearchTarget::Name);
        assert_eq!(ids(&bag), vec!["config.invalid_value"]);
        assert!(
            bag.all()[0]
                .render()
                .contains("indexes.index[0].search_target")
        );
    }

    /// config-redesign/4.11: `[[indexes.index]]` と `[indexes.index]`（表）の混在は、構文の誤りである。
    #[test]
    fn config_redesign_4_11_mixing_the_array_and_the_table_form_is_a_syntax_error() {
        let mut bag = DiagBag::new();
        let load = parse(
            b"[[indexes.index]]\nname = \"A\"\n[indexes.index]\nname = \"B\"\n",
            &mut bag,
        );
        assert!(matches!(load, ConfigLoad::Defaulted(_)));
        assert_eq!(ids(&bag), vec!["config.syntax"]);
    }

    /// config-redesign/2.6: 旧い構文だけの設定は、インデックス 0 件と、旧キーの診断になる。 内蔵の既定のインデックスで置き換えない。
    #[test]
    fn config_redesign_2_6_a_legacy_only_config_has_no_index_and_names_the_new_keys() {
        use crate::common::config_legacy::report_legacy;
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(
            b"default_index = \"A\"\nindex_exclude = ['C:\\x']\n[index.A]\npaths = ['C:\\a']\n",
            &mut bag,
        ) else {
            panic!("parse");
        };
        report_legacy(&doc, &mut bag);
        let set = read_indexes(&doc, &mut bag, &env, &AlwaysThere);
        doc.report_unknown(&mut bag);
        assert!(set.indexes.is_empty());
        let got = ids(&bag);
        assert_eq!(
            got.iter().filter(|i| **i == "config.migrated_key").count(),
            3,
            "{got:?}"
        );
        assert!(got.contains(&"index.none_valid"));
        assert!(!got.contains(&"config.unknown_key"), "{got:?}");
    }
}
