//! 設定ファイル全体の読み取り（起動と再読み込みで共通。 `keybindings-modes/4.1`）。
//!
//! 各仕様の読み取り関数を、決まった順序で呼び、最後に、読まれなかったキーを未知のキーとして警告する。
//! 順序: インデックス、検索、履歴、外部アプリケーション、キー割り当て、呼び出しキー、画面、行と状態の書式。
//! どの段階も、失敗しても、他の段階を止めない（誤りは、その項目を既定にして警告する）。

use crate::actions::Fs;
use crate::actions::args_policy::{ArgsPolicy, read_args_policy};
use crate::actions::external::{ExternalApp, read_externals};
use crate::common::cli::Overrides;
use crate::common::config_legacy::report_legacy;
use crate::common::config_read::{ConfigDoc, ConfigLoad, parse};
use crate::common::default_config::DEFAULT_CONFIG_TEXT;
use crate::common::diag::{DiagBag, Severity};
use crate::common::log::read_level;
use crate::history::config::{HistoryConfig, read_history};
use crate::index::config::{IndexConfigSet, read_indexes};
use crate::keys::chord::KeyChord;
use crate::keys::config::{HotkeySettings, read_hotkey_settings, read_keys};
use crate::keys::keymap::KeyMap;
use crate::keys::wintap::WinTapMode;
use crate::rules::root::RootProbe;
use crate::search::config::{SearchConfig, read_search};
use crate::ui::rowfmt::{Format, read_row_format, read_status_format};
use crate::ui::settings::{UiSettings, read_ui};

/// OS に依存する読み取りの手段。
#[allow(
    missing_debug_implementations,
    reason = "関数への参照を持つ。 表示する値がない"
)]
pub struct ReadEnv<'a> {
    /// 環境変数の取得。
    pub lookup: &'a dyn Fn(&str) -> Option<String>,
    /// ファイル システムの確認（外部アプリケーションの実行ファイルの存在）。
    pub fs: &'a dyn Fs,
    /// 対象ディレクトリの検証。
    pub root: &'a dyn RootProbe,
}

/// すべての設定。
#[derive(Clone, Debug)]
pub struct AppSettings {
    /// インデックス。
    pub indexes: IndexConfigSet,
    /// 検索。
    pub search: SearchConfig,
    /// 履歴。
    pub history: HistoryConfig,
    /// 外部アプリケーション。
    pub externals: Vec<ExternalApp>,
    /// 拡張子ごとの、引数つきの起動の方法（`[[launch.extensions]]`）。
    pub args_policy: ArgsPolicy,
    /// キー割り当て。
    pub keys: KeyMap,
    /// 呼び出しキー（`RegisterHotKey` で登録するキー）。
    pub hotkeys: Vec<KeyChord>,
    /// フックで受け取る呼び出しキー（既定は空）。
    pub hook_hotkeys: Vec<KeyChord>,
    /// Win の単独押しの再送への対処（既定は `Off`）。
    pub win_tap_mode: WinTapMode,
    /// 再送とみなす時間（ミリ秒。 既定は 200）。
    pub win_tap_window_ms: u32,
    /// 画面。
    pub ui: UiSettings,
    /// 候補の行の書式。
    pub row_format: Format,
    /// 状態の行の書式。
    pub status_format: Format,
    /// ログに追記する重大度の下限（`[log] level`。 `nfr/6.6`）。
    pub log_level: Severity,
}

/// 読み込み済みの設定ファイルから、すべての設定を読む。
pub fn read_all(doc: &ConfigDoc, env: &ReadEnv<'_>, bag: &mut DiagBag) -> AppSettings {
    // 旧い版のキーを、読む前に検出する。 新しいキーの読み取りは、旧キーを読まない（`config-redesign/2`）。
    report_legacy(doc, bag);
    let indexes = read_indexes(doc, bag, env.lookup, env.root);
    let search = read_search(doc, bag);
    let history = read_history(doc, bag);
    let externals = read_externals(doc, env.lookup, env.fs, bag);
    let args_policy = read_args_policy(doc, &externals, bag);
    let names: Vec<String> = externals.iter().map(|e| e.name.clone()).collect();
    let keys = read_keys(doc, &names, bag);
    let HotkeySettings {
        hotkeys,
        hook_hotkeys,
        win_tap_mode,
        win_tap_window_ms,
    } = read_hotkey_settings(doc, bag);
    let ui = read_ui(doc, env.lookup, bag);
    let row_format = read_row_format(doc, bag);
    let status_format = read_status_format(doc, bag);
    let log_level = read_level(doc, bag);
    doc.report_unknown(bag);
    AppSettings {
        indexes,
        search,
        history,
        externals,
        args_policy,
        keys,
        hotkeys,
        hook_hotkeys,
        win_tap_mode,
        win_tap_window_ms,
        ui,
        row_format,
        status_format,
        log_level,
    }
}

/// 読み取った設定に、起動のオプションの指定を適用する（`command-line/1.10`、`2.1`）。 起動と再読み込みの両方で呼ぶ。
pub fn apply_overrides(settings: &mut AppSettings, overrides: Overrides) {
    if let Some(level) = overrides.log_level {
        settings.log_level = level;
    }
    if overrides.own_icon_cache {
        // 指定がなければ、データ フォルダーの下に置く。
        settings.ui.icon_cache_dir = None;
    }
}

/// 設定ファイルの読み込みの結果から、すべての設定を読む。 読めなかった場合（`Defaulted`）は、内蔵の既定値を使う。
/// 内蔵の既定値は、既定の設定ファイルの内容から作る（診断は出さない）。
pub fn settings_from_load(load: &ConfigLoad, env: &ReadEnv<'_>, bag: &mut DiagBag) -> AppSettings {
    match load {
        ConfigLoad::Loaded(doc) => read_all(doc, env, bag),
        ConfigLoad::Defaulted(_) => builtin_settings(env),
    }
}

/// 内蔵の既定値（既定の設定ファイルの内容を読んだ結果）。
#[must_use]
pub fn builtin_settings(env: &ReadEnv<'_>) -> AppSettings {
    let mut scratch = DiagBag::new();
    match parse(DEFAULT_CONFIG_TEXT.as_bytes(), &mut scratch) {
        ConfigLoad::Loaded(doc) => read_all(&doc, env, &mut scratch),
        // 内蔵の文字列は、試験で構文の正しさを確認している。 到達しないが、異常終了させない。
        ConfigLoad::Defaulted(_) => AppSettings {
            indexes: IndexConfigSet::default(),
            search: SearchConfig::default(),
            history: HistoryConfig::default(),
            externals: Vec::new(),
            args_policy: ArgsPolicy::builtin(),
            keys: crate::keys::keymap::default_keymap(),
            hotkeys: crate::keys::config::default_hotkeys(),
            hook_hotkeys: Vec::new(),
            win_tap_mode: WinTapMode::Off,
            win_tap_window_ms: crate::keys::wintap::WIN_TAP_WINDOW_MS,
            ui: UiSettings::default(),
            row_format: crate::ui::rowfmt::default_row_format(),
            status_format: crate::ui::rowfmt::default_status_format(),
            log_level: Severity::Info,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::ConfigError;
    use crate::rules::root::RootStatus;

    struct Always;

    impl RootProbe for Always {
        fn probe(&self, canonical: &str) -> RootStatus {
            RootStatus::Ok {
                long_path: canonical.to_string(),
            }
        }
    }

    struct NoFiles;

    impl Fs for NoFiles {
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

    fn env_lookup(n: &str) -> Option<String> {
        match n {
            "ProgramData" => Some("C:\\ProgramData".into()),
            "APPDATA" => Some("C:\\Users\\u\\AppData\\Roaming".into()),
            "USERPROFILE" => Some("C:\\Users\\u".into()),
            "LOCALAPPDATA" => Some("C:\\Users\\u\\AppData\\Local".into()),
            "ProgramFiles" => Some("C:\\Program Files".into()),
            _ => None,
        }
    }

    fn read(text: &str) -> (AppSettings, Vec<&'static str>) {
        let mut bag = DiagBag::new();
        let load = parse(text.as_bytes(), &mut bag);
        let env = ReadEnv {
            lookup: &env_lookup,
            fs: &NoFiles,
            root: &Always,
        };
        let s = settings_from_load(&load, &env, &mut bag);
        (s, bag.all().iter().map(|d| d.id).collect())
    }

    #[test]
    fn command_line_1_10_the_options_replace_the_settings() {
        let text = "[log]\nlevel = \"warn\"\n[ui.icons]\ncache_dir = 'D:\\ic'\n";
        let (base, _) = read(text);
        assert_eq!(base.ui.icon_cache_dir.as_deref(), Some("D:\\ic"));
        let mut s = base.clone();
        apply_overrides(&mut s, Overrides::default());
        assert_eq!(s.log_level, Severity::Warn);
        assert_eq!(s.ui.icon_cache_dir, base.ui.icon_cache_dir);
        apply_overrides(
            &mut s,
            Overrides {
                log_level: Some(Severity::Error),
                own_icon_cache: true,
            },
        );
        assert_eq!(s.log_level, Severity::Error);
        assert_eq!(s.ui.icon_cache_dir, None);
    }

    #[test]
    fn nfr_6_6_the_log_level_is_read_with_the_other_settings() {
        let (s, ids) = read("[log]\nlevel = \"warn\"\n");
        assert_eq!(s.log_level, Severity::Warn);
        assert!(!ids.contains(&"config.unknown_key"), "{ids:?}");
        assert!(!ids.contains(&"config.invalid_value"), "{ids:?}");
        let (s, ids) = read("[log]\nlevel = \"all\"\n");
        assert_eq!(s.log_level, Severity::Info);
        assert_eq!(
            ids.iter().filter(|i| **i == "config.invalid_value").count(),
            1,
            "{ids:?}"
        );
    }

    #[test]
    fn keybindings_modes_4_1_the_default_config_file_reads_as_the_builtin_defaults_without_warnings()
     {
        let (s, ids) = read(DEFAULT_CONFIG_TEXT);
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(s.search, SearchConfig::default());
        assert_eq!(s.history, HistoryConfig::default());
        assert_eq!(s.keys, crate::keys::keymap::default_keymap());
        assert_eq!(s.hotkeys, crate::keys::config::default_hotkeys());
        assert_eq!(s.ui, UiSettings::default());
        assert_eq!(s.row_format, crate::ui::rowfmt::default_row_format());
        assert_eq!(s.status_format, crate::ui::rowfmt::default_status_format());
        assert!(s.externals.is_empty());
        assert_eq!(s.args_policy, ArgsPolicy::builtin());
        assert_eq!(s.indexes.indexes.len(), 1);
    }

    /// ui/9.1: 既定の設定の「Window」と「Appearance」の例は、コメントを外すと、警告なしで読める。
    #[test]
    fn path_rules_10_1_the_index_exclude_example_in_the_default_config_is_accepted_when_uncommented()
     {
        let start = DEFAULT_CONFIG_TEXT
            .find("# exclude = [")
            .expect("the exclude example exists");
        let (head, rest) = DEFAULT_CONFIG_TEXT.split_at(start);
        let end = rest.find("# ]").expect("the example ends") + "# ]".len();
        let (block, tail) = rest.split_at(end);
        let uncommented: Vec<&str> = block
            .lines()
            .map(|l| {
                l.strip_prefix("# ")
                    .unwrap_or_else(|| l.strip_prefix('#').unwrap_or(l))
            })
            .collect();
        let text = format!("{head}{}{tail}", uncommented.join("\n"));
        let (s, ids) = read(&text);
        assert!(ids.is_empty(), "{ids:?}");
        let defs = &s.indexes.indexes[0].definitions;
        assert!(!defs.is_empty());
        assert_eq!(defs[0].global_exclude_patterns().len(), 3);
    }

    /// keybindings-modes/2.5: 既定の設定の「Hotkey」と「Key bindings」の例は、コメントを外すと、警告なしで読める。
    #[test]
    fn keybindings_modes_2_5_the_key_examples_in_the_default_config_are_accepted_when_uncommented()
    {
        let start = DEFAULT_CONFIG_TEXT
            .find("# ---- Hotkey")
            .expect("the Hotkey section exists");
        let end = DEFAULT_CONFIG_TEXT
            .find("# ---- Search")
            .expect("the Search section exists");
        let ext = DEFAULT_CONFIG_TEXT
            .find("# ---- External")
            .expect("the External section exists");
        // 例の行（`[表]` と、`key = value` と、`"キー" = "値"`）だけ、コメントを外す。
        let uncomment = |line: &str| match line.strip_prefix("# ") {
            Some(body)
                if body.starts_with('[')
                    || is_key_assignment(body)
                    || (body.starts_with('"') && body.contains("\" = \"")) =>
            {
                body.to_string()
            }
            _ => line.to_string(),
        };
        let block = |range: &str| range.lines().map(uncomment).collect::<Vec<_>>().join("\n");
        let text = format!(
            "{}\n{}\n{}\n{}",
            &DEFAULT_CONFIG_TEXT[..start],
            block(&DEFAULT_CONFIG_TEXT[start..end]),
            &DEFAULT_CONFIG_TEXT[end..ext],
            block(&DEFAULT_CONFIG_TEXT[ext..]),
        )
        // 外部アプリケーションの例の環境変数は、試験の環境にないため、置き換える。
        .replace("%ProgramFiles%", "C:\\Program Files");
        let (s, ids) = read(&text);
        assert!(ids.is_empty(), "{ids:?}");
        let c = |t: &str| crate::keys::chord::parse_chord(t).unwrap();
        assert_eq!(s.hotkeys, vec![c("W-C-i")]);
        assert_eq!(
            s.keys.lookup(&c("C-j")),
            Some(&crate::keys::action::Action::MoveDown)
        );
        assert_eq!(
            s.keys.lookup(&c("C-z")),
            Some(&crate::keys::action::Action::Block)
        );
        assert_eq!(
            s.keys.lookup(&c("C-A-e")),
            Some(&crate::keys::action::Action::External("Editor".into()))
        );
        // 例の行が、コメントを外されている。
        assert!(
            [
                "[keys]",
                "defaults = \"all\"",
                "[keys.bindings]",
                "\"C-z\" = \"block\"",
                "[keys.apps]"
            ]
            .iter()
            .all(|k| text.contains(&format!("\n{k}"))),
            "the examples are uncommented"
        );
    }

    /// 配布する README（英語と日本語）と、試験で使う節の見出し（呼び出しキーの節、検索の節、引数入力の対象の節、次の節）。
    /// 2 つの README の例は、同じ設定を指すため、同じ試験を両方に行う。
    fn readmes() -> [(&'static str, [&'static str; 4]); 2] {
        [
            (
                include_str!("../../../README.md"),
                [
                    "### Hotkey",
                    "### Search\n",
                    "### Argument input targets",
                    "## Registering at startup",
                ],
            ),
            (
                include_str!("../../../README_ja.md"),
                [
                    "### 呼び出しキー",
                    "### 検索\n",
                    "### 引数入力の対象",
                    "## スタートアップへの登録",
                ],
            ),
        ]
    }

    /// config-redesign/12.3: README（英語と日本語）の、すべての TOML の例は、構文の誤り、旧キー、未知のキー、不正な値の
    /// 診断なしで読める。 断片の例は、ほかの断片の定義（インデックス、外部アプリケーション）を参照できないため、
    /// 参照の解決の診断は、数えない。
    #[test]
    fn config_redesign_12_3_every_toml_example_in_the_readmes_reads_without_old_or_unknown_keys() {
        const FORBIDDEN: [&str; 4] = [
            "config.syntax",
            "config.migrated_key",
            "config.unknown_key",
            "config.invalid_value",
        ];
        for (text, _) in readmes() {
            let mut count = 0;
            for block in text.split("```toml\n").skip(1) {
                let body = block.split("```").next().unwrap_or("");
                // 同じ表を、別の値で何度も書いた例（候補を並べた例）は、全体では構文の誤りになる。 空行ごとに分けて読む。
                let (_, ids) = read(body);
                let parts: Vec<&str> = if ids.contains(&"config.syntax") {
                    body.split("\n\n").collect()
                } else {
                    vec![body]
                };
                for part in parts {
                    let (_, ids) = read(part);
                    let bad: Vec<_> = ids.iter().filter(|i| FORBIDDEN.contains(i)).collect();
                    assert!(bad.is_empty(), "{bad:?}\n{part}");
                }
                count += 1;
            }
            assert_eq!(count, 26, "the number of TOML examples");
        }
    }

    /// keybindings-modes/2.3: README の「呼び出しキー」と「キー割り当て」の節の TOML の例は、警告なしで読める（英語と日本語）。
    #[test]
    fn keybindings_modes_2_3_the_toml_examples_in_the_readme_key_sections_are_accepted() {
        for (readme, [hotkey, search, _, _]) in readmes() {
            let start = readme.find(hotkey).expect("the hotkey section exists");
            let end = readme.find(search).expect("the search section exists");
            let mut blocks = 0;
            let mut rest = &readme[start..end];
            while let Some(open) = rest.find("```toml\n") {
                let body = &rest[open + "```toml\n".len()..];
                let close = body.find("```").expect("the block closes");
                // 例の `[keys.apps]` が指す外部アプリケーションの定義を足す。
                // 既定の設定（インデックスの定義を持つ）の後ろに、例を置く。
                let text = format!(
                    "{DEFAULT_CONFIG_TEXT}\n{}\n[[launch.apps]]\nname = \"Editor\"\nexe = 'C:\\Tools\\editor.exe'\n",
                    &body[..close]
                );
                let (s, ids) = read(&text);
                assert!(ids.is_empty(), "{ids:?}\n{text}");
                assert!(
                    !s.keys
                        .chords_of(&crate::keys::action::Action::Execute)
                        .is_empty()
                );
                blocks += 1;
                rest = &body[close + 3..];
            }
            assert!(
                blocks >= 5,
                "the key sections have several examples: {blocks}"
            );
        }
    }

    /// actions/6.9、6.13: 既定の設定の「引数」の例は、コメントを外しても、警告なしで読め、内蔵の既定を、例のとおりに変える。
    #[test]
    fn actions_6_9_the_args_examples_in_the_default_config_are_accepted_when_uncommented() {
        // 「External applications」の節（例の `external_name` が指す定義）から、「Arguments」の節の終わりまで。
        let start = DEFAULT_CONFIG_TEXT
            .find("# ---- External applications")
            .expect("the External applications section exists");
        let args_start = DEFAULT_CONFIG_TEXT
            .find("# ---- Arguments")
            .expect("the Arguments section exists");
        let block = &DEFAULT_CONFIG_TEXT[start..];
        let block_end = args_start - start
            + block[args_start - start..]
                .find("\n# ---- ")
                .unwrap_or(block.len() - (args_start - start));
        let block = &block[..block_end];
        let uncommented: Vec<String> = block
            .lines()
            .map(|line| match line.strip_prefix("# ") {
                Some(body) if body.starts_with('[') || is_key_assignment(body) => body.to_string(),
                _ => line.to_string(),
            })
            .collect();
        let text = format!("{DEFAULT_CONFIG_TEXT}\n{}\n", uncommented.join("\n"));
        let (s, ids) = read(&text);
        assert!(ids.is_empty(), "{ids:?}\n{text}");
        let methods = |p: &str| {
            s.args_policy
                .methods_of(&crate::actions::target::Target::new(p).unwrap())
                .to_vec()
        };
        let txt: Vec<String> = methods("C:\\d\\a.txt")
            .iter()
            .map(|m| m.name().to_string())
            .collect();
        assert_eq!(txt, ["Editor", "Vim"], "external_name の順が、方法の順");
        assert!(
            methods("C:\\d\\a.lnk").is_empty(),
            "lnk is disabled by the example"
        );
        assert_eq!(
            methods("C:\\d\\a.exe"),
            [crate::actions::args_policy::ArgsMethod::Open]
        );
        assert_eq!(
            methods("C:\\d\\a.bat"),
            [crate::actions::args_policy::ArgsMethod::Cmd]
        );
    }

    /// actions/6.9〜6.16: README の「引数入力の対象」の節の TOML の例は、警告なしで読める。
    #[test]
    fn actions_6_9_the_toml_examples_in_the_readme_args_section_are_accepted() {
        use crate::actions::args_policy::{ArgsMethod, ArgsPolicy};
        for (readme, [_, _, args, next]) in readmes() {
            let start = readme.find(args).expect("the args section exists");
            let end = readme.find(next).expect("the next section exists");
            let mut blocks: Vec<AppSettings> = Vec::new();
            let mut rest = &readme[start..end];
            while let Some(open) = rest.find("```toml\n") {
                let body = &rest[open + "```toml\n".len()..];
                let close = body.find("```").expect("the block closes");
                let text = format!("{DEFAULT_CONFIG_TEXT}\n{}\n", &body[..close]);
                let (s, ids) = read(&text);
                assert!(ids.is_empty(), "{ids:?}\n{text}");
                blocks.push(s);
                rest = &body[close + 3..];
            }
            assert_eq!(blocks.len(), 4, "the section has four examples");
            let methods = |s: &AppSettings, p: &str| {
                s.args_policy
                    .methods_of(&crate::actions::target::Target::new(p).unwrap())
                    .to_vec()
            };
            // 1 つ目: 既定と同じ。
            assert_eq!(blocks[0].args_policy, ArgsPolicy::builtin());
            // 2 つ目: `ps1` は 1 つの方法、`txt` と `log` は同じ 2 つの方法、`lnk` は無効。
            let names = |s: &AppSettings, p: &str| -> Vec<String> {
                methods(s, p)
                    .iter()
                    .map(|m| match m {
                        ArgsMethod::External(e) => e.name.clone(),
                        other => format!("{other:?}"),
                    })
                    .collect()
            };
            assert_eq!(names(&blocks[1], "C:\\d\\a.ps1"), ["PowerShell"]);
            assert_eq!(names(&blocks[1], "C:\\d\\a.txt"), ["Notepad", "Vim"]);
            assert_eq!(names(&blocks[1], "C:\\d\\a.log"), ["Notepad", "Vim"]);
            assert!(methods(&blocks[1], "C:\\d\\a.lnk").is_empty());
            assert_eq!(names(&blocks[1], "C:\\d\\a.exe"), ["Open"]);
            // 3 つ目（方法の選択）: `exe` の方法は、内蔵の `open` と 2 つの外部アプリケーション（`external_name` の順）。
            assert_eq!(names(&blocks[2], "C:\\d\\a.exe"), ["Open", "Bz", "Vim"]);
            // 4 つ目: 入力の埋め込みを持つ外部アプリケーションが、`txt` の方法になる。
            assert_eq!(names(&blocks[3], "C:\\d\\a.txt"), ["Vim"]);
            let vim = &blocks[3].externals[0];
            assert_eq!(vim.args, ["{1:raw}", "{path}", "{2}"]);
        }
    }

    /// actions/6.9、6.14: 実機の確認（tests/gui/verify_actions_args.ps1）の設定は、警告なしで読め、意図した方針になる。
    #[test]
    fn actions_6_9_the_gui_args_fixtures_are_accepted_and_shape_the_policy() {
        use crate::actions::args_policy::ArgsMethod;
        let lookup = |n: &str| match n {
            "TEMP" => Some("C:\\Temp".to_string()),
            "FURLER_TEST_BIN" => Some("C:\\Furler\\dist\\bin\\test".to_string()),
            other => env_lookup(other),
        };
        let read_with = |text: &str| {
            let mut bag = DiagBag::new();
            let load = parse(text.as_bytes(), &mut bag);
            let env = ReadEnv {
                lookup: &lookup,
                fs: &NoFiles,
                root: &Always,
            };
            let s = settings_from_load(&load, &env, &mut bag);
            let ids: Vec<&'static str> = bag.all().iter().map(|d| d.id).collect();
            (s, ids)
        };
        let kinds_of = |s: &AppSettings, name: &str| -> Vec<String> {
            s.args_policy
                .methods_of(
                    &crate::actions::target::Target::new(&format!("C:\\d\\furler_arg_x.{name}"))
                        .unwrap(),
                )
                .iter()
                .map(|m| match m {
                    ArgsMethod::Open => "open".to_string(),
                    ArgsMethod::Cmd => "cmd".to_string(),
                    ArgsMethod::External(e) => format!("ext:{}", e.name),
                })
                .collect()
        };
        let a = include_str!("../../../tests/gui/configs/config_args_a.toml");
        let b = include_str!("../../../tests/gui/configs/config_args_b.toml");
        let c = include_str!("../../../tests/gui/configs/config_args_c.toml");
        let (sa, ids) = read_with(a);
        assert!(ids.is_empty(), "{ids:?}");
        for (ext, want) in [
            ("exe", "open"),
            ("com", "open"),
            ("lnk", "open"),
            ("bat", "cmd"),
            ("cmd", "cmd"),
        ] {
            assert_eq!(kinds_of(&sa, ext), [want], "a: {ext}");
        }
        assert!(kinds_of(&sa, "txt").is_empty() && kinds_of(&sa, "md").is_empty());
        let (sb, ids) = read_with(b);
        assert!(ids.is_empty(), "{ids:?}");
        assert!(kinds_of(&sb, "exe").is_empty() && kinds_of(&sb, "lnk").is_empty());
        assert_eq!(kinds_of(&sb, "md"), ["open"]);
        assert_eq!(kinds_of(&sb, "txt"), ["ext:EchoArgs"]);
        assert_eq!(kinds_of(&sb, "bat"), ["cmd"]);
        let (sc, ids) = read_with(c);
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(kinds_of(&sc, "txt"), ["ext:EchoArgs"]);
        assert_eq!(sc.externals[0].args, ["{1:raw}", "{path}", "{2}"]);
        // d: 方法の選択と、内蔵の方法の混在。 e: d に予約名の外部アプリケーションを足したもの（警告 1 件。 方法は d と同じ）。
        let d = include_str!("../../../tests/gui/configs/config_args_d.toml");
        let e = include_str!("../../../tests/gui/configs/config_args_e.toml");
        let (sd, ids) = read_with(d);
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(kinds_of(&sd, "txt"), ["ext:EchoArgs", "ext:EchoArgsTwo"]);
        assert_eq!(kinds_of(&sd, "md"), ["open"]);
        assert_eq!(kinds_of(&sd, "log"), ["open", "ext:EchoArgs"]);
        let (se, ids) = read_with(e);
        assert_eq!(ids, ["launch.name_reserved"]);
        for ext in ["txt", "md", "log"] {
            assert_eq!(kinds_of(&se, ext), kinds_of(&sd, ext), "e: {ext}");
        }
        assert_eq!(
            se.externals.len(),
            sd.externals.len(),
            "予約名の定義は、読み込まれない"
        );
    }

    #[test]
    fn path_rules_11_1_the_paths_index_example_in_the_default_config_is_accepted_when_uncommented()
    {
        let start = DEFAULT_CONFIG_TEXT
            .find("# [[indexes.index]]")
            .expect("the paths index example exists");
        let rest = &DEFAULT_CONFIG_TEXT[start..];
        let end = rest.find("# paths = [").expect("the example ends");
        let end = end + rest[end..].find('\n').expect("line end");
        let uncommented: Vec<&str> = rest[..end]
            .lines()
            .map(|l| l.strip_prefix("# ").unwrap_or(l))
            .collect();
        // 内蔵の既定の後ろに、例のインデックスを足して読む
        let text = format!("{DEFAULT_CONFIG_TEXT}\n{}\n", uncommented.join("\n"));
        let (s, ids) = read(&text);
        assert!(ids.is_empty(), "{ids:?}");
        let names: Vec<_> = s.indexes.indexes.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Start Menu", "Work"]);
        assert_eq!(s.indexes.indexes[1].definitions.len(), 2);
    }

    #[test]
    fn ui_9_1_the_appearance_examples_in_the_default_config_are_accepted_when_uncommented() {
        let start = DEFAULT_CONFIG_TEXT
            .find("# ---- Window")
            .expect("the Window section exists");
        let end = DEFAULT_CONFIG_TEXT
            .find("# ---- External")
            .expect("the External section exists");
        let (head, rest) = DEFAULT_CONFIG_TEXT.split_at(start);
        let (block, tail) = rest.split_at(end - start);
        let uncommented: Vec<String> = block
            .lines()
            .map(|line| match line.strip_prefix("# ") {
                Some(body) if body.starts_with('[') || is_key_assignment(body) => body.to_string(),
                _ => line.to_string(),
            })
            .collect();
        let text = format!("{head}{}\n{tail}", uncommented.join("\n"));

        let (s, ids) = read(&text);
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(s.ui.font.faces, ["Consolas", "Yu Gothic UI"]);
        assert_eq!(s.ui.font.cjk_faces, ["BIZ UDGothic", "Meiryo UI"]);
        assert_eq!(s.ui.input.font.size_tenths, Some(120));
        assert_eq!(s.ui.status.font.size_tenths, Some(90));
        assert!(s.ui.colors.border.is_some());
        assert!(s.ui.input.colors.background.is_some());
        assert!(!s.ui.list.same_as_input);
        // 選択した行の割合と指標の例は、現在の見た目と同じ（`ui/15.12`）。
        assert_eq!(s.ui.list.selected_background_strength, Some(100));
        assert_eq!(s.ui.list.selection_indicator_width, Some(3));
        assert_eq!(
            s.ui.list.selection_indicator,
            Some(crate::ui::settings::SelectionIndicator::Bar),
            "例の指標は `bar`（`modern` の既定と同じ）"
        );
        assert_eq!(s.ui.indicator_width(), Some(3));
        // 一覧の塗りと、入力ボックスの線の例は、`modern` の既定と同じ（`ui/16.4`、`16.6`）。
        assert_eq!(s.ui.list.hover, Some(true));
        assert_eq!(s.ui.input.focus_line, Some(true));
        assert!(s.ui.hover_enabled() && s.ui.focus_line_enabled());
        assert!(
            s.ui.input.colors.refs.focus.is_some(),
            "例の `focus` は Windows の色の名前"
        );
        // 余白、角、背景の素材の例は、既定（modern）と同じ（コメントを外しても、見た目は変わらない）
        let d = UiSettings::default();
        assert_eq!(s.ui.spacing(), d.spacing());
        assert_eq!(s.ui.corner(), d.corner());
        assert_eq!(s.ui.backdrop(false), d.backdrop(false));
        assert_eq!(s.ui.style, d.style);
        assert_eq!(s.ui.window.padding, Some(12), "例のコメントが外れた");
        // 不透明度の例は、スタイルの既定と同じ値（`ui/13.14`、`13.17`）。 カーソルの色は、入力ボックスの表にある（`ui/13.18`）。
        assert_eq!(
            s.ui.user_opacity(),
            crate::ui::style::UserOpacity {
                window: Some(0),
                window_margin: Some(0),
                input: Some(100),
                input_margin: Some(0),
                list: Some(0),
                list_margin: Some(0),
                selected: Some(100),
                status: Some(0),
                status_margin: Some(0),
            }
        );
        assert!(s.ui.input.colors.caret.is_some());
        // 行の書式の例は、既定の行に、名前の後の種類の要素を足したもの（`ui/8.10`）。
        let kinds: Vec<_> = s.row_format.lines[0]
            .elements
            .iter()
            .map(|e| e.kind)
            .collect();
        let mut with_kind: Vec<_> = crate::ui::rowfmt::default_row_format().lines[0]
            .elements
            .iter()
            .map(|e| e.kind)
            .collect();
        with_kind.insert(3, crate::ui::rowfmt::ElemKind::Kind);
        assert_eq!(kinds, with_kind);
        // 文字の装飾の例（`ui/14`）: 2 行目の書式に、名前の規則が 3 つ。 既定の装飾と、補いを許さない設定のまま。
        assert_eq!(s.row_format.lines.len(), 2);
        let name = &s.row_format.lines[1].elements[2];
        assert_eq!(name.kind, crate::ui::rowfmt::ElemKind::Name);
        assert_eq!(name.styles.len(), 3);
        assert_eq!(s.ui.row, crate::ui::decor::RowOptions::default());
        assert_eq!(
            s.ui.input.label.common.italic,
            Some(true),
            "the label example is uncommented"
        );
        assert_eq!(
            s.ui.input.label.run.color,
            Some(crate::ui::textstyle::ColorSpec::Accent)
        );
        // アイコンの大きさ、行と入力欄の高さの例も、既定値と同じ（`ui/11.1`）。
        let d = UiSettings::default();
        assert_eq!(
            (s.ui.icon_size, s.ui.icon_min_size),
            (d.icon_size, d.icon_min_size)
        );
        assert_eq!(
            (s.ui.list.row_height, s.ui.input.height),
            (d.list.row_height, d.input.height)
        );
        // 縮小の方式と保持の例も、既定値と同じ（保存先の例は、既定の保存先を書いたもの。 `ui/12.1`）。
        assert_eq!(
            (s.ui.icon_scaling, s.ui.icon_cache_entries),
            (d.icon_scaling, d.icon_cache_entries)
        );
        assert_eq!(
            s.ui.icon_cache_dir.as_deref(),
            Some(r"C:\Users\u\AppData\Local\Furler\icon_cache")
        );
        assert!(
            [
                "size =",
                "min_size =",
                "scaling =",
                "cache_entries =",
                "cache_dir =",
                "row_height =",
                "height = \"auto\""
            ]
            .iter()
            .all(|k| text.contains(&format!("\n{k}"))),
            "the examples are uncommented"
        );
        assert_eq!(s.status_format, crate::ui::rowfmt::default_status_format());
    }

    /// config-redesign/11.1、11.3: 固定の語彙の列挙値は、前後の空白を除き、ASCII の大文字と小文字を区別せずに読む。
    /// 全体の既定の設定の後ろに書いて、警告が出ないことと、値が反映されることを確かめる。
    #[test]
    fn config_redesign_11_1_enum_values_are_trimmed_and_case_insensitive_in_every_area() {
        let cases: [&str; 11] = [
            "[ui]\nstyle = \" CLASSIC \"\ntheme = \" Dark \"\n",
            "[ui.window]\ncorner = \" Small \"\n",
            "[ui.backdrop]\ntype = \" MICA_ALT \"\n",
            "[ui.icons]\nscaling = \" FAST \"\nsize = \" Auto \"\n",
            "[ui.list.selection]\nindicator = \" BAR \"\nforeground = \" AUTO \"\nbackground = \" Windows_Accent \"\n",
            "[[ui.list.line]]\nelements = [{ type = \" NAME \", truncate = \" END \", styles = [{ match = \" EXT \", color = \" DIM \" }] }]\n",
            "[search]\nmodes = [\" Regex \"]\nkind_order = \" FOLDERS_FIRST \"\nregex_and = \" Space \"\n",
            "[keys]\ndefaults = \" BASIC \"\n",
            "[hotkey]\nwin_tap_guard = \" MASK \"\n",
            "[[indexes.index]]\nname = \"B\"\nsearch_target = \" PATH \"\n[[indexes.index.definition]]\ndir = 'C:\\b'\nmatch_target = \" PATH \"\n",
            "[[launch.apps]]\nname = \"E\"\nexe = 'C:\\e.exe'\nargs = [\"{path}\"]\nkinds = \" FILES \"\n",
        ];
        for text in cases {
            let (_, ids) = read(&format!("{DEFAULT_CONFIG_TEXT}\n{text}"));
            // `[[indexes.index]]` が増えても、警告はない（既定の索引の後ろに足す）。
            assert!(ids.is_empty(), "{text}: {ids:?}");
        }
        // 反映の確認（警告がないだけでは、既定のまま読まれた場合と区別できない）。
        let (s, _) = read(&format!(
            "{DEFAULT_CONFIG_TEXT}\n[ui]\nstyle = \" CLASSIC \"\ntheme = \" Dark \"\n[ui.backdrop]\ntype = \" MICA_ALT \"\n[search]\nregex_and = \" Bracket_Aware \"\n[keys]\ndefaults = \" NONE \"\n"
        ));
        assert_eq!(s.ui.style, crate::ui::style::UiStyle::Classic);
        assert_eq!(s.ui.theme, crate::ui::theme::ThemeSetting::Dark);
        assert_eq!(
            s.ui.window.backdrop,
            Some(crate::ui::style::Backdrop::MicaAlt)
        );
        assert_eq!(
            s.search.regex_and,
            crate::search::config::RegexAnd::BracketAware
        );
        assert!(
            s.keys
                .lookup(&crate::keys::chord::parse_chord("Enter").unwrap())
                .is_none()
        );
        // 未知の値は、その項目だけを既定にして、警告する（`11.5`）。
        let (s, ids) = read(&format!(
            "{DEFAULT_CONFIG_TEXT}\n[ui]\nstyle = \"fluent\"\ntheme = \"dark\"\n"
        ));
        assert_eq!(s.ui.style, crate::ui::style::UiStyle::Modern);
        assert_eq!(s.ui.theme, crate::ui::theme::ThemeSetting::Dark);
        assert_eq!(ids.len(), 1, "{ids:?}");
    }

    /// `key = value` の形の行か（コメントを外す対象の判定）。
    fn is_key_assignment(body: &str) -> bool {
        match body.split_once('=') {
            Some((key, _)) => {
                let key = key.trim();
                !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            }
            None => false,
        }
    }

    #[test]
    fn keybindings_modes_4_1_every_section_is_read_and_unknown_keys_are_reported_once() {
        let text = format!(
            "{DEFAULT_CONFIG_TEXT}\n[history]\nenabled = false\n[hotkey]\nkeys = [\"C-A-k\"]\n[keys.bindings]\n\"C-w\" = \"quit\"\n[ui]\nbogus = 1\n[ui.list]\nrows = 5\n[search]\nmax_query_chars = 50\n"
        );
        let (s, ids) = read(&text);
        assert!(!s.history.enabled);
        assert_eq!(s.hotkeys.len(), 1);
        assert_eq!(s.ui.rows, 5);
        assert_eq!(s.search.max_query_chars, 50);
        assert_eq!(ids, vec!["config.unknown_key"]);
    }

    #[test]
    fn keybindings_modes_4_2_a_defaulted_load_gives_the_builtin_settings_without_extra_diagnostics()
    {
        let env = ReadEnv {
            lookup: &env_lookup,
            fs: &NoFiles,
            root: &Always,
        };
        let mut bag = DiagBag::new();
        let s = settings_from_load(
            &ConfigLoad::Defaulted(ConfigError::Syntax { line: 1 }),
            &env,
            &mut bag,
        );
        assert!(bag.all().is_empty());
        assert_eq!(s.indexes.indexes[0].name, "Start Menu");
        assert_eq!(s.ui, UiSettings::default());
    }
}
