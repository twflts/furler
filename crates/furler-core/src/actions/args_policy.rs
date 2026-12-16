//! 引数つきの起動の方法（`actions/6.1`、`6.4`、`6.9`、`6.12`〜`6.14`）。
//!
//! 拡張子ごとに、引数入力モードで使う起動の方法を持つ。 内蔵の既定の後に、設定（`[[launch.extensions]]`）を記述の順に適用し、
//! 同じ拡張子は、後の定義が、その拡張子の定義の全体を置き換える。

use super::external::{AcceptedKinds, Accepts, ExternalApp};
use super::target::{Target, TargetKind};
use crate::common::config_read::ConfigDoc;
use crate::common::diag::{Detail, Diag, DiagBag, DiagKind, SafeText, Severity, key_detail};
use std::collections::HashMap;

/// 拡張子の最大の長さ（文字数）。
const MAX_EXT_CHARS: usize = 16;

/// 引数つきの起動の方法。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgsMethod {
    /// 関連付けで、引数つきで実行する（`methods` の `open`）。
    Open,
    /// 関連付けで実行する。 `cmd.exe` の特殊文字を含む引数と対象のパスは、拒否する（`methods` の `cmd`）。
    Cmd,
    /// `[[launch.apps]]` の定義で起動する。
    External(ExternalApp),
}

impl ArgsMethod {
    /// 方法の名前（`open`、`cmd`、外部アプリケーションの `name`）。 方法の選択（`keybindings-modes/3.10`）が、方法を識別する。
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Open => "open",
            Self::Cmd => "cmd",
            Self::External(app) => &app.name,
        }
    }

    /// 方法の一覧の行（名前、実行ファイルのパス）。 `open` と `cmd` は実行ファイルを持たないため、パスは空。
    #[must_use]
    pub fn list_row(&self) -> (String, String) {
        let path = match self {
            Self::External(app) => app.exe.clone(),
            Self::Open | Self::Cmd => String::new(),
        };
        (self.name().to_string(), path)
    }
}

/// 拡張子と、引数つきの起動の方法の対応。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgsPolicy {
    /// 小文字の拡張子 → 方法（空でない。 書いた順。 既定の方法は `default_method`）。
    methods: HashMap<String, Vec<ArgsMethod>>,
}

impl Default for ArgsPolicy {
    fn default() -> Self {
        Self::builtin()
    }
}

impl ArgsPolicy {
    /// 内蔵の既定: `exe`、`com`、`lnk` は関連付けで、`bat`、`cmd` は特殊文字を拒否して実行する。
    #[must_use]
    pub fn builtin() -> Self {
        let mut methods = HashMap::new();
        for ext in ["exe", "com", "lnk"] {
            methods.insert(ext.to_string(), vec![ArgsMethod::Open]);
        }
        for ext in ["bat", "cmd"] {
            methods.insert(ext.to_string(), vec![ArgsMethod::Cmd]);
        }
        Self { methods }
    }

    /// 対象で使える方法（書いた順）。 該当する拡張子がない、フォルダー、引数入力を無効にした拡張子は、空。
    #[must_use]
    pub fn methods_of(&self, target: &Target) -> &[ArgsMethod] {
        if target.kind == TargetKind::Folder {
            return &[];
        }
        let Some(ext) = target.path.extension() else {
            return &[];
        };
        self.methods
            .get(&ext.to_ascii_lowercase())
            .map_or(&[], Vec::as_slice)
    }
}

impl ArgsPolicy {
    /// 対象で使う方法。 `name` に一致する方法（大文字と小文字を区別しない）、なければ既定の方法。 方法がなければ `None`（`actions/6.20`）。
    #[must_use]
    pub fn pick(&self, target: &Target, name: Option<&str>) -> Option<&ArgsMethod> {
        let methods = self.methods_of(target);
        name.and_then(|n| {
            methods
                .iter()
                .find(|m| m.name().eq_ignore_ascii_case(n.trim()))
        })
        .or_else(|| Self::default_method(methods))
    }

    /// 方法を選んでいないときの既定の方法。 一覧の最初の内蔵の方法（`open`、`cmd`）、なければ先頭（`actions/6.12`）。
    /// Tab で入る引数入力モードを、外部アプリケーションの並び順に左右されない動作にするため、内蔵の方法を優先する。
    fn default_method(methods: &[ArgsMethod]) -> Option<&ArgsMethod> {
        methods
            .iter()
            .find(|m| !matches!(m, ArgsMethod::External(_)))
            .or_else(|| methods.first())
    }
}

/// `launch.extensions` の診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchExtDiag {
    /// 定義が不正（`ext` や `methods` がない）。 その定義を無効にする。
    EntryInvalid,
    /// 拡張子が不正。 その拡張子を無視する。
    ExtInvalid,
    /// `methods` の要素が、`open`、`cmd`、`[[launch.apps]]` の `name` のいずれでもない。 その要素を無視する。
    MethodUnknown,
    /// `methods` の要素の外部アプリケーションが、対象 1 件の `{path}` を受け取らない、またはフォルダー専用。 その要素を無視する。
    MethodUnusable,
}

impl DiagKind for LaunchExtDiag {
    fn id(self) -> &'static str {
        match self {
            Self::EntryInvalid => "launch.ext_entry_invalid",
            Self::ExtInvalid => "launch.ext_invalid",
            Self::MethodUnknown => "launch.ext_method_unknown",
            Self::MethodUnusable => "launch.ext_method_unusable",
        }
    }

    fn severity(self) -> Severity {
        Severity::Warn
    }

    fn message(self) -> &'static str {
        match self {
            Self::EntryInvalid => {
                "A [[launch.extensions]] entry needs ext and methods. The entry is ignored."
            }
            Self::ExtInvalid => "An extension in [[launch.extensions]] is invalid. It is ignored.",
            Self::MethodUnknown => {
                "A method in [[launch.extensions]] is neither open, cmd nor the name of a [[launch.apps]] entry. It is ignored."
            }
            Self::MethodUnusable => {
                "A method in [[launch.extensions]] is an application that does not take one file as {path} (or accepts only folders). It is ignored."
            }
        }
    }
}

/// 設定の拡張子を、照合用（小文字）にする。 空、長すぎる、ドット、ファイル名に使えない文字、空白、制御文字を含むものは `None`。
fn normalize_ext(ext: &str) -> Option<String> {
    let valid = !ext.is_empty()
        && ext.chars().count() <= MAX_EXT_CHARS
        && !ext.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(
                    c,
                    '.' | '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
        });
    valid.then(|| ext.to_ascii_lowercase())
}

/// `methods` の要素を、方法にする。 大文字と小文字、前後の空白を区別しない。 重複は、後の要素を無視する。
/// `open`、`cmd` は、内蔵の方法（`[[launch.apps]]` ではない。 `actions/6.25`）。 それ以外は、`[[launch.apps]]` の定義にする。
/// 見つからない名前と、対象 1 件を受け取らない定義は、警告して除く。
fn resolve_methods(
    names: &[String],
    externals: &[ExternalApp],
    bag: &mut DiagBag,
) -> Vec<ArgsMethod> {
    let mut out: Vec<ArgsMethod> = Vec::new();
    for name in names {
        let builtin = if name.trim().eq_ignore_ascii_case("open") {
            Some(ArgsMethod::Open)
        } else if name.trim().eq_ignore_ascii_case("cmd") {
            Some(ArgsMethod::Cmd)
        } else {
            None
        };
        if let Some(method) = builtin {
            if !out.contains(&method) {
                out.push(method);
            }
            continue;
        }
        let Some(app) = externals
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name.trim()))
        else {
            bag.push(Diag::new(
                LaunchExtDiag::MethodUnknown,
                Detail::Name(SafeText::from_config(name)),
            ));
            continue;
        };
        // フォルダー専用の定義は、引数入力モードの対象（フォルダーでない 1 件）を受け付けない。
        if app.accepts != Accepts::One || app.kinds == AcceptedKinds::Folders {
            bag.push(Diag::new(
                LaunchExtDiag::MethodUnusable,
                Detail::Name(SafeText::from_config(name)),
            ));
            continue;
        }
        if out
            .iter()
            .any(|m| matches!(m, ArgsMethod::External(e) if e.name == app.name))
        {
            continue;
        }
        out.push(ArgsMethod::External(app.clone()));
    }
    out
}

/// `[[launch.extensions]]` を読み、内蔵の既定に重ねる。 `externals` は、同じ設定ファイルの `[[launch.apps]]` から読んだ定義。
/// `methods` を書いた拡張子は、書いた方法だけを使い、内蔵の既定を残さない。 空の配列は、その拡張子の引数入力を無効にする。
#[must_use]
pub fn read_args_policy(
    doc: &ConfigDoc,
    externals: &[ExternalApp],
    bag: &mut DiagBag,
) -> ArgsPolicy {
    let mut policy = ArgsPolicy::builtin();
    let launch = doc.section("launch", bag);
    for (i, sec) in launch.items("extensions", bag).iter().enumerate() {
        let label = format!("launch.extensions[{i}]");
        let exts = sec.get_str_or_array("ext", bag);
        let names = sec.get_str_array("methods", bag);
        // 型の誤りは、取得の時点で警告済み。 書かれていないときだけ、ここで警告する。
        for (key, present) in [("ext", exts.is_some()), ("methods", names.is_some())] {
            if !present && !sec.contains(key) {
                bag.push(Diag::new(
                    LaunchExtDiag::EntryInvalid,
                    key_detail(&format!("{label}.{key}")),
                ));
            }
        }
        let (Some(exts), Some(names)) = (exts, names) else {
            continue;
        };
        let methods = resolve_methods(&names, externals, bag);
        let mut valid: Vec<String> = Vec::new();
        for ext in &exts {
            match normalize_ext(ext) {
                Some(e) => {
                    if !valid.contains(&e) {
                        valid.push(e);
                    }
                }
                None => {
                    bag.push(Diag::new(
                        LaunchExtDiag::ExtInvalid,
                        Detail::Name(SafeText::from_config(ext)),
                    ));
                }
            }
        }
        for ext in valid {
            if methods.is_empty() {
                policy.methods.remove(&ext);
            } else {
                policy.methods.insert(ext, methods.clone());
            }
        }
    }
    policy
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::external::{AcceptedKinds, accepts_of};
    use crate::common::config_read::{ConfigLoad, parse};

    fn app(name: &str, args: &[&str]) -> ExternalApp {
        let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        ExternalApp {
            name: name.into(),
            exe: format!("C:\\Prog\\{name}.exe"),
            accepts: accepts_of(&args),
            args,
            dir: None,
            kinds: AcceptedKinds::Any,
        }
    }

    fn externals() -> Vec<ExternalApp> {
        vec![
            app("Notepad", &["{path}"]),
            app("Vim", &["{path}"]),
            app("Emacs", &["{path}"]),
            app("Many", &["{paths}"]),
            app("NoPath", &["-v"]),
        ]
    }

    /// 設定を読み、方針と、診断の識別子（未知のキーの診断を含む）を返す。
    fn read(text: &str) -> (ArgsPolicy, Vec<&'static str>) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("the test config must parse");
        };
        let policy = read_args_policy(&doc, &externals(), &mut bag);
        doc.report_unknown(&mut bag);
        (policy, bag.all().iter().map(|d| d.id).collect())
    }

    fn target(path: &str) -> Target {
        Target::new(path).unwrap()
    }

    /// 対象の方法の一覧を、`open`、`cmd`、`ext:<名前>` の列にする。
    fn labels(policy: &ArgsPolicy, path: &str) -> Vec<String> {
        label_list(policy.methods_of(&target(path)))
    }

    fn label_list(methods: &[ArgsMethod]) -> Vec<String> {
        methods
            .iter()
            .map(|m| match m {
                ArgsMethod::Open => "open".to_string(),
                ArgsMethod::Cmd => "cmd".to_string(),
                ArgsMethod::External(e) => format!("ext:{}", e.name),
            })
            .collect()
    }

    fn l(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    /// 内蔵の既定（actions/6.4）。
    #[test]
    fn actions_6_4_the_builtin_policy_covers_exe_com_lnk_bat_and_cmd() {
        let p = ArgsPolicy::builtin();
        for (path, want) in [
            ("C:\\d\\a.exe", "open"),
            ("C:\\d\\a.com", "open"),
            ("C:\\d\\a.lnk", "open"),
            ("C:\\d\\a.bat", "cmd"),
            ("C:\\d\\a.cmd", "cmd"),
            // 大文字と小文字を区別しない。 最後の拡張子で照合する。
            ("C:\\d\\A.EXE", "open"),
            ("C:\\d\\a.tar.bat", "cmd"),
        ] {
            assert_eq!(labels(&p, path), l(&[want]), "{path}");
        }
        for path in [
            "C:\\d\\a.txt",
            "C:\\d\\a.ps1",
            "C:\\d\\noext",
            "C:\\d\\a.exe.txt",
            "C:\\d\\a.",
        ] {
            assert!(labels(&p, path).is_empty(), "{path}");
        }
        assert_eq!(ArgsPolicy::default(), p);
    }

    /// 種類がフォルダーの対象は、拡張子があっても、入れない。 種類が不明な対象は、拡張子で決める。
    #[test]
    fn actions_6_4_a_folder_never_takes_arguments() {
        let p = ArgsPolicy::builtin();
        let folder = Target {
            kind: TargetKind::Folder,
            ..target("C:\\d\\tool.exe")
        };
        assert!(p.methods_of(&folder).is_empty());
        let unknown = Target {
            kind: TargetKind::Unknown,
            ..target("C:\\d\\tool.exe")
        };
        assert_eq!(label_list(p.methods_of(&unknown)), l(&["open"]));
    }

    /// `[[launch.extensions]]` がなければ、内蔵の既定のまま、診断もない（actions/6.4）。
    #[test]
    fn actions_6_4_without_extensions_the_builtin_policy_is_used() {
        let (p, ids) = read("");
        assert_eq!(p, ArgsPolicy::builtin());
        assert!(ids.is_empty());
    }

    /// 既定の上書きと無効化（空の配列）。 書かない拡張子は、残る（config-redesign/7.3、7.9）。
    #[test]
    fn config_redesign_7_3_a_definition_overrides_the_builtin_and_an_empty_array_disables() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"lnk\"\nmethods = []\n[[launch.extensions]]\next = [\"bat\"]\nmethods = [\"Notepad\"]\n[[launch.extensions]]\next = \"exe\"\nmethods = [\"cmd\"]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert!(labels(&p, "C:\\d\\a.lnk").is_empty());
        assert_eq!(labels(&p, "C:\\d\\a.bat"), l(&["ext:Notepad"]));
        assert_eq!(labels(&p, "C:\\d\\a.exe"), l(&["cmd"]));
        assert_eq!(labels(&p, "C:\\d\\a.com"), l(&["open"]));
        assert_eq!(labels(&p, "C:\\d\\a.cmd"), l(&["cmd"]));
    }

    /// 拡張子ごとに別の一覧、文字列と配列、`ext` の複数（config-redesign/7.2）。
    #[test]
    fn config_redesign_7_2_each_extension_can_have_its_own_list_of_methods() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = [\"txt\", \"log\"]\nmethods = [\"Notepad\", \"Vim\"]\n[[launch.extensions]]\next = \"md\"\nmethods = [\"Notepad\", \"Vim\", \"Emacs\"]\n[[launch.extensions]]\next = \"ps1\"\nmethods = [\"Vim\"]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        for path in ["C:\\d\\a.txt", "C:\\d\\a.LOG"] {
            assert_eq!(labels(&p, path), l(&["ext:Notepad", "ext:Vim"]), "{path}");
        }
        assert_eq!(
            labels(&p, "C:\\d\\a.md"),
            l(&["ext:Notepad", "ext:Vim", "ext:Emacs"])
        );
        assert_eq!(labels(&p, "C:\\d\\a.ps1"), l(&["ext:Vim"]));
        // 要素の順序が、方法の順序になる（先頭が既定）。
        let (q, _) =
            read("[[launch.extensions]]\next = \"txt\"\nmethods = [\"Vim\", \"Notepad\"]\n");
        assert_eq!(labels(&q, "C:\\d\\a.txt"), l(&["ext:Vim", "ext:Notepad"]));
    }

    /// 同じ拡張子は、後の定義が、全体を置き換える。 拡張子の大文字と小文字は区別しない（config-redesign/7.5）。
    #[test]
    fn config_redesign_7_5_a_later_definition_replaces_the_whole_definition() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"txt\"\nmethods = [\"Notepad\", \"Vim\"]\n[[launch.extensions]]\next = [\"TXT\", \"md\"]\nmethods = [\"open\"]\n",
        );
        assert!(ids.is_empty());
        assert_eq!(labels(&p, "C:\\d\\a.txt"), l(&["open"]));
        assert_eq!(labels(&p, "C:\\d\\a.md"), l(&["open"]));
    }

    /// 無効にした拡張子を、後の定義で、有効に戻せる（config-redesign/7.5）。
    #[test]
    fn config_redesign_7_5_a_disabled_extension_can_be_enabled_by_a_later_definition() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"exe\"\nmethods = []\n[[launch.extensions]]\next = \"exe\"\nmethods = [\"cmd\"]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(labels(&p, "C:\\d\\a.exe"), l(&["cmd"]));
    }

    /// `methods` の `open`、`cmd` は、内蔵の方法を指す。 名前の照合は、大文字と小文字、前後の空白を区別しない（actions/6.25）。
    #[test]
    fn actions_6_25_open_and_cmd_in_methods_are_the_builtin_methods() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"a1\"\nmethods = [\"OPEN\"]\n[[launch.extensions]]\next = \"a3\"\nmethods = [\" Cmd \"]\n[[launch.extensions]]\next = \"a4\"\nmethods = [\"nOtEpAd\"]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(labels(&p, "C:\\d\\x.a1"), l(&["open"]));
        assert_eq!(labels(&p, "C:\\d\\x.a3"), l(&["cmd"]));
        assert_eq!(labels(&p, "C:\\d\\x.a4"), l(&["ext:Notepad"]));
    }

    /// 内蔵の方法と外部アプリケーションを、1 つの一覧に混ぜられる。 順序は、書いた順（先頭が既定）。 重複は、後を無視する（actions/6.25）。
    #[test]
    fn actions_6_25_builtin_and_external_methods_mix_in_the_written_order() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"m1\"\nmethods = [\"open\", \"Notepad\", \"CMD\", \"Vim\", \"Open\", \"notepad\"]\n[[launch.extensions]]\next = \"m2\"\nmethods = [\"Vim\", \"open\"]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(
            labels(&p, "C:\\d\\x.m1"),
            l(&["open", "ext:Notepad", "cmd", "ext:Vim"])
        );
        assert_eq!(labels(&p, "C:\\d\\x.m2"), l(&["ext:Vim", "open"]));
        // 内蔵の方法が外部アプリケーションより後でも、既定は内蔵の方法（config-redesign/7.7）。
        let t = target("C:\\d\\x.m2");
        assert_eq!(p.pick(&t, Some("open")).map(ArgsMethod::name), Some("open"));
        assert_eq!(p.pick(&t, None).map(ArgsMethod::name), Some("open"));
    }

    /// 既定の方法（config-redesign/7.7）: 最初の内蔵の方法。 内蔵がなければ先頭。 選んだ名前は、既定に優先する。
    #[test]
    fn config_redesign_7_7_default_method_is_the_first_builtin_otherwise_the_first() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"b1\"\nmethods = [\"Vim\", \"cmd\", \"Notepad\", \"open\"]\n\
             [[launch.extensions]]\next = \"b2\"\nmethods = [\"Vim\", \"Notepad\"]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        let name =
            |path: &str, n: Option<&str>| p.pick(&target(path), n).map(|m| m.name().to_string());
        // 外部アプリケーションが先頭でも、最初の内蔵の方法（`cmd`。 `open` ではない）。
        assert_eq!(name("C:\\d\\a.b1", None).as_deref(), Some("cmd"));
        // 選んだ名前（外部アプリケーション、2 つ目の内蔵）は、既定に優先する。 一致しない名前は、既定に戻る。
        assert_eq!(name("C:\\d\\a.b1", Some("vim")).as_deref(), Some("Vim"));
        assert_eq!(name("C:\\d\\a.b1", Some("open")).as_deref(), Some("open"));
        assert_eq!(name("C:\\d\\a.b1", Some("Gone")).as_deref(), Some("cmd"));
        // 内蔵の方法がない一覧は、先頭の外部アプリケーション。
        assert_eq!(name("C:\\d\\a.b2", None).as_deref(), Some("Vim"));
        assert_eq!(name("C:\\d\\a.b2", Some("Gone")).as_deref(), Some("Vim"));
        // 内蔵の既定（`exe`）は、1 つだけの内蔵の方法。
        assert_eq!(name("C:\\d\\a.exe", None).as_deref(), Some("open"));
    }

    /// 混ぜた一覧の、診断。 解決できない要素だけを除き、内蔵の方法は残す（config-redesign/7.11）。
    #[test]
    fn config_redesign_7_11_a_mixed_list_drops_only_the_bad_elements() {
        let (p, ids) =
            read("[[launch.extensions]]\next = \"m1\"\nmethods = [\"open\", \"Nope\", \"Many\"]\n");
        assert_eq!(
            ids,
            vec!["launch.ext_method_unknown", "launch.ext_method_unusable"]
        );
        assert_eq!(labels(&p, "C:\\d\\x.m1"), l(&["open"]));
    }

    /// 名前の重複は、後の名前を無視する。 診断はない（actions/6.12）。
    #[test]
    fn actions_6_12_duplicate_names_are_ignored_silently() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"txt\"\nmethods = [\"Vim\", \"vim\", \"Notepad\", \"Vim\"]\n",
        );
        assert!(ids.is_empty());
        assert_eq!(labels(&p, "C:\\d\\a.txt"), l(&["ext:Vim", "ext:Notepad"]));
    }

    /// 不明な名前と、`{path}` を 1 件受け取らない定義は、その要素だけを無視する（config-redesign/7.11、actions/6.13）。
    #[test]
    fn config_redesign_7_11_unknown_and_unusable_names_are_dropped_with_a_warning() {
        let (p, ids) = read(
            "[[launch.extensions]]\next = \"txt\"\nmethods = [\"Nope\", \"Notepad\", \"Many\", \"NoPath\"]\n",
        );
        assert_eq!(
            ids,
            vec![
                "launch.ext_method_unknown",
                "launch.ext_method_unusable",
                "launch.ext_method_unusable"
            ]
        );
        assert_eq!(labels(&p, "C:\\d\\a.txt"), l(&["ext:Notepad"]));
    }

    /// 有効な要素が 0 件の定義は、その拡張子を入れない。 既定の方法には戻さない（actions/6.13）。
    #[test]
    fn actions_6_13_a_definition_without_a_usable_name_disables_the_extension() {
        let (p, ids) = read("[[launch.extensions]]\next = \"bat\"\nmethods = [\"Nope\"]\n");
        assert_eq!(ids, vec!["launch.ext_method_unknown"]);
        assert!(labels(&p, "C:\\d\\a.bat").is_empty());
        assert_eq!(labels(&p, "C:\\d\\a.exe"), l(&["open"]));
    }

    /// 定義が不正なとき（`ext` か `methods` がない）は、その定義だけを無効にし、既定はそのまま残る。 設定の全体は読む。
    #[test]
    fn config_redesign_7_2_an_invalid_definition_is_ignored_and_the_builtin_stays() {
        for text in [
            // ext がない。
            "[[launch.extensions]]\nmethods = [\"open\"]\n",
            // methods がない。
            "[[launch.extensions]]\next = \"bat\"\n",
            // どちらもない。
            "[[launch.extensions]]\n",
        ] {
            let (p, ids) = read(text);
            assert!(
                ids.iter().all(|i| *i == "launch.ext_entry_invalid") && !ids.is_empty(),
                "{text}: {ids:?}"
            );
            assert_eq!(labels(&p, "C:\\d\\a.bat"), l(&["cmd"]), "{text}");
        }
    }

    /// 型の誤りは、取得の警告だけ（定義の警告を重ねない）。 キーは、すべて読んだ扱い（未知のキーの警告がない）。
    #[test]
    fn actions_6_13_type_errors_warn_once_and_keys_are_marked_as_read() {
        let (p, ids) = read("[[launch.extensions]]\next = 3\nmethods = [\"open\"]\n");
        assert_eq!(ids, vec!["config.invalid_value"]);
        assert_eq!(p, ArgsPolicy::builtin());
        let (p, ids) = read("[[launch.extensions]]\next = \"bat\"\nmethods = \"open\"\n");
        assert_eq!(ids, vec!["config.invalid_value"]);
        assert_eq!(labels(&p, "C:\\d\\a.bat"), l(&["cmd"]));
        // `use`、`external_name`、`args_input` は、読まない。 未知のキーとして警告する。
        let (_, ids) = read(
            "[[launch.extensions]]\next = \"bat\"\nmethods = [\"open\"]\nuse = \"open\"\nexternal_name = \"x\"\nargs_input = true\n",
        );
        assert_eq!(ids, vec!["config.unknown_key"; 3]);
    }

    /// 診断の種類ごとに、英語の定型文が異なる（利用者が、警告を区別できる）。
    #[test]
    fn actions_6_13_each_launch_ext_diagnostic_has_its_own_english_message() {
        let kinds = [
            LaunchExtDiag::EntryInvalid,
            LaunchExtDiag::ExtInvalid,
            LaunchExtDiag::MethodUnknown,
            LaunchExtDiag::MethodUnusable,
        ];
        let messages: std::collections::HashSet<&str> = kinds.iter().map(|k| k.message()).collect();
        assert_eq!(messages.len(), kinds.len());
        assert!(messages.iter().all(|m| !m.is_empty() && m.is_ascii()));
        let ids: std::collections::HashSet<&str> = kinds.iter().map(|k| k.id()).collect();
        assert_eq!(ids.len(), kinds.len());
        assert!(ids.iter().all(|i| i.starts_with("launch.ext_")));
        assert!(kinds.iter().all(|k| k.severity() == Severity::Warn));
    }

    /// 拡張子の書式（config-redesign/7.6）。 不正な拡張子だけを無視し、正しい拡張子は有効のまま。
    #[test]
    fn config_redesign_7_6_invalid_extensions_are_ignored_one_by_one() {
        let ok16 = "a".repeat(16);
        let long17 = "a".repeat(17);
        let text = format!(
            "[[launch.extensions]]\next = [\"good\", \".txt\", \"a b\", \"*.log\", \"\", \"p\\\\q\", \"{long17}\", \"{ok16}\", \"GOOD\"]\nmethods = [\"open\"]\n"
        );
        let (p, ids) = read(&text);
        // 不正なのは、`.txt`、`a b`、`*.log`、空、`p\q`、17 文字の 6 個。
        assert_eq!(ids, vec!["launch.ext_invalid"; 6]);
        assert_eq!(labels(&p, "C:\\d\\x.good"), l(&["open"]));
        assert_eq!(labels(&p, &format!("C:\\d\\x.{ok16}")), l(&["open"]));
        assert!(labels(&p, "C:\\d\\x.txt").is_empty());
        // すべて不正なら、その定義は何も変えない。 設定の全体は読む。
        let (p, ids) = read("[[launch.extensions]]\next = [\".exe\"]\nmethods = []\n");
        assert_eq!(ids, vec!["launch.ext_invalid"]);
        assert_eq!(labels(&p, "C:\\d\\a.exe"), l(&["open"]));
    }

    /// 旧い `[[args_ext]]` は読まず、移行の案内になる（config-redesign/2.1）。 内蔵の既定のまま。
    #[test]
    fn config_redesign_2_1_the_old_args_ext_array_is_migrated_not_read() {
        use crate::common::config_legacy::report_legacy;
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(
            b"[[args_ext]]\next = \"lnk\"\nargs_input = false\n",
            &mut bag,
        ) else {
            panic!()
        };
        report_legacy(&doc, &mut bag);
        let p = read_args_policy(&doc, &externals(), &mut bag);
        doc.report_unknown(&mut bag);
        assert_eq!(p, ArgsPolicy::builtin());
        let ids: Vec<_> = bag.all().iter().map(|d| d.id).collect();
        assert_eq!(ids, vec!["config.migrated_key"]);
    }

    /// 方法の選択（actions/6.17、6.20）: 名前で選ぶ。 大文字と小文字を区別しない。 一致しない・なしは既定の方法（外部アプリケーションだけの一覧では先頭）。 方法がなければ `None`。
    #[test]
    fn actions_6_20_pick_selects_by_name_and_falls_back_to_the_default() {
        let (p, _) = read(
            "[[launch.extensions]]\next = \"txt\"\nmethods = [\"Notepad\", \"Vim\", \"Emacs\"]\n",
        );
        let t = target("C:\\d\\a.txt");
        let name = |n: Option<&str>| p.pick(&t, n).map(|m| m.name().to_string());
        assert_eq!(name(None).as_deref(), Some("Notepad"));
        assert_eq!(name(Some("Vim")).as_deref(), Some("Vim"));
        assert_eq!(name(Some(" emacs ")).as_deref(), Some("Emacs"));
        assert_eq!(name(Some("Gone")).as_deref(), Some("Notepad"));
        assert!(p.pick(&target("C:\\d\\a.zip"), Some("Vim")).is_none());
        assert!(p.pick(&target("C:\\d\\a.zip"), None).is_none());
    }

    /// 方法の一覧の行（actions/6.17）: 外部アプリは名前と実行ファイル、`open` と `cmd` はパスが空。
    #[test]
    fn actions_6_17_list_rows_show_the_name_and_the_executable() {
        assert_eq!(
            ArgsMethod::Open.list_row(),
            ("open".to_string(), String::new())
        );
        assert_eq!(
            ArgsMethod::Cmd.list_row(),
            ("cmd".to_string(), String::new())
        );
        assert_eq!(ArgsMethod::Open.name(), "open");
        assert_eq!(ArgsMethod::Cmd.name(), "cmd");
        let vim = ArgsMethod::External(app("Vim", &["{path}"]));
        assert_eq!(
            vim.list_row(),
            ("Vim".to_string(), "C:\\Prog\\Vim.exe".to_string())
        );
    }

    /// フォルダー専用の外部アプリは、引数入力の対象（フォルダーでないファイル）を受け付けないため、警告して除く（actions/6.13）。
    #[test]
    fn actions_6_13_a_folders_only_application_is_dropped_with_a_warning() {
        let mut apps = externals();
        let mut dirs_only = app("Dirs", &["{path}"]);
        dirs_only.kinds = AcceptedKinds::Folders;
        apps.push(dirs_only);
        let mut files_only = app("Files", &["{path}"]);
        files_only.kinds = AcceptedKinds::Files;
        apps.push(files_only);
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(
            b"[[launch.extensions]]\next = \"txt\"\nmethods = [\"Dirs\", \"Files\"]\n",
            &mut bag,
        ) else {
            panic!()
        };
        let p = read_args_policy(&doc, &apps, &mut bag);
        let ids: Vec<_> = bag.all().iter().map(|d| d.id).collect();
        assert_eq!(ids, vec!["launch.ext_method_unusable"]);
        assert_eq!(labels(&p, "C:\\d\\a.txt"), l(&["ext:Files"]));
    }
}
