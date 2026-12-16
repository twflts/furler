//! 外部アプリケーションの定義（`actions/3.1`、`3.9`、`3.10`）。

use super::Fs;
use super::target::TargetKind;
use crate::common::config_read::ConfigDoc;
use crate::common::diag::{
    CommonDiag, Detail, Diag, DiagBag, DiagKind, SafeText, Severity, key_detail,
};

/// 対象を受け取る種別。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepts {
    /// 対象を受け取らない（書式の引数だけで起動する）。
    None,
    /// 1 件（`{path}`）。
    One,
    /// 複数件（`{paths}`）。
    Many,
}

/// 外部アプリケーションが受け付ける対象の種類（`[[launch.apps]] kinds`。 `actions/3.12`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AcceptedKinds {
    /// すべて（既定）。
    #[default]
    Any,
    /// ファイルだけ。
    Files,
    /// フォルダーだけ。
    Folders,
}

impl AcceptedKinds {
    /// 設定の値から。 大文字と小文字を区別しない。 未知の値は `None`。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        [
            ("any", Self::Any),
            ("files", Self::Files),
            ("folders", Self::Folders),
        ]
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(s.trim()))
        .map(|(_, k)| k)
    }

    /// 対象の種類を受け付けるか。 種類が分からない対象は、すべてを受け付ける定義だけが受け付ける。
    #[must_use]
    pub fn accepts(self, kind: TargetKind) -> bool {
        match self {
            Self::Any => true,
            Self::Files => kind == TargetKind::File,
            Self::Folders => kind == TargetKind::Folder,
        }
    }
}

/// 外部アプリケーション。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalApp {
    /// 名前（重複しない）。
    pub name: String,
    /// 実行ファイル（環境変数を展開済み）。
    pub exe: String,
    /// 引数の書式。 要素ごとに、1 つの引数になる。
    pub args: Vec<String>,
    /// 作業ディレクトリ（省略時は、最初の対象の親）。
    pub dir: Option<String>,
    /// 対象を受け取る種別。
    pub accepts: Accepts,
    /// 受け付ける対象の種類。
    pub kinds: AcceptedKinds,
}

/// 内蔵の起動の方法の名前（`[[launch.extensions]]` の `methods` で、内蔵の方法を指す）。 `[[launch.apps]]` の `name` には使えない。
pub const RESERVED_METHOD_NAMES: [&str; 2] = ["open", "cmd"];

/// `launch.apps`（外部アプリケーション）の診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalDiag {
    /// 名前の未指定、または重複。 その定義を無効にする。
    NameInvalid,
    /// `exe` の未指定。 その定義を無効にする。
    ExeMissing,
    /// `exe` が存在しない（定義は有効のまま。 実行のとき、再度確認する）。
    ExeNotFound,
    /// 名前が、内蔵の方法の名前（`open`、`cmd`）。 その定義を無効にする（`actions/3.15`）。
    NameReserved,
    /// `args` の要素の一部に、`{paths}`、`{args}`、`{N}`、`{N:raw}` を書いた（定義は有効のまま。 文字として渡る。 `actions/3.14`）。
    PlaceholderPartial,
    /// `args` に、廃止した `{N:quote}` を書いた。 その定義を無効にする（`config-redesign/8.3`）。
    PlaceholderQuote,
}

impl DiagKind for ExternalDiag {
    fn id(self) -> &'static str {
        match self {
            Self::NameInvalid => "launch.name_invalid",
            Self::NameReserved => "launch.name_reserved",
            Self::ExeMissing => "launch.exe_missing",
            Self::ExeNotFound => "launch.exe_not_found",
            Self::PlaceholderPartial => "launch.placeholder_partial",
            Self::PlaceholderQuote => "launch.placeholder_quote",
        }
    }

    fn severity(self) -> Severity {
        Severity::Warn
    }

    fn message(self) -> &'static str {
        match self {
            Self::NameInvalid => {
                "An external application has no name or a duplicate name. It is ignored."
            }
            Self::NameReserved => {
                "An external application is named open or cmd, which are reserved for the built-in methods. It is ignored."
            }
            Self::ExeMissing => "An external application has no executable. It is ignored.",
            Self::ExeNotFound => "The executable of an external application was not found.",
            Self::PlaceholderPartial => {
                "An argument of an external application uses {paths}, {args}, {N} or {N:raw} inside a longer text. It is passed as written."
            }
            Self::PlaceholderQuote => {
                "An argument of an external application uses {N:quote}, which is no longer supported. Use {N} instead. This definition is ignored."
            }
        }
    }
}

/// 引数の書式から、対象を受け取る種別を判定する。 `{paths}` だけの要素があれば `Many`、`{path}` を含む要素があれば `One`。
#[must_use]
pub fn accepts_of(args: &[String]) -> Accepts {
    if args.iter().any(|a| a == "{paths}") {
        Accepts::Many
    } else if args.iter().any(|a| a.contains("{path}")) {
        Accepts::One
    } else {
        Accepts::None
    }
}

/// 要素の全体が指定だけのときに限って展開する指定（`{paths}`、`{args}`、`{N}`、`{N:raw}`）か。 `{path}` は、一部でも展開する。
fn is_whole_element_token(inner: &str) -> bool {
    let n = inner.strip_suffix(":raw").unwrap_or(inner);
    matches!(inner, "paths" | "args") || matches!(n.as_bytes(), [b'1'..=b'9'])
}

/// `args` が、廃止した `{N:quote}`（N は 1〜9）を、要素のどこかに含むか。
#[must_use]
pub fn uses_quote_placeholder(args: &[String]) -> bool {
    args.iter()
        .any(|a| (b'1'..=b'9').any(|d| a.contains(&format!("{{{}:quote}}", char::from(d)))))
}

/// 引数の書式の要素に、全体が指定だけのときに限って展開する指定が、文字の一部として入っているか（展開されず、文字として渡る）。
#[must_use]
pub fn has_partial_placeholder(args: &[String]) -> bool {
    args.iter().any(|a| {
        let mut rest = a.as_str();
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            if let Some(close) = after.find('}') {
                let inner = &after[..close];
                if is_whole_element_token(inner) && a.len() != inner.len() + 2 {
                    return true;
                }
            }
            rest = after;
        }
        false
    })
}

/// ドライブ相対パス（`C:notepad.exe`）か。 ドライブの、カレント ディレクトリ基準で解決され、`actions/3.11` の、カレント
/// ディレクトリを探さない規則をすり抜ける（全体レビュー ACT-05）。
fn is_drive_relative(exe: &str) -> bool {
    let b = exe.as_bytes();
    b.len() >= 2
        && b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && !matches!(b.get(2), Some(b'\\' | b'/'))
}

/// 実行ファイルの存在を確認する。 パス区切りのない名前（`PATH` から探すもの）は、確認できないため、存在するとみなす。
/// ドライブ相対パスは、解決先がカレント ディレクトリに依存するため、存在しないものとして扱う。
#[must_use]
pub fn exe_exists(exe: &str, fs: &dyn Fs) -> bool {
    if is_drive_relative(exe) {
        return false;
    }
    if is_bare_name(exe) {
        true
    } else {
        fs.exists(exe)
    }
}

/// 実行ファイルの指定が、名前だけ（パスの区切りも、ドライブの指定もない）か。
#[must_use]
pub fn is_bare_name(exe: &str) -> bool {
    !exe.contains(['\\', '/', ':'])
}

/// 既定の `PATHEXT`（環境変数が未定義のとき）。
const DEFAULT_PATHEXT: &str = ".com;.exe;.bat;.cmd";

/// 絶対パス（ドライブ文字、または UNC）か。 `PATH` の相対の項目（カレント ディレクトリ基準）を除くために使う。
fn is_absolute_dir(dir: &str) -> bool {
    let b = dir.as_bytes();
    (b.len() >= 3
        && b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && b.get(2) == Some(&b'\\'))
        || dir.starts_with("\\\\")
}

/// 名前だけの `exe` を、絶対パスに解決する（`actions/3.11`）。
///
/// 探す場所は、`PATH` の絶対パスの項目（順序どおり）、`%SystemRoot%\System32`、`%SystemRoot%` である。
/// カレント ディレクトリと、`PATH` の相対の項目は探さない（Furler のカレント ディレクトリは、
/// 利用者が起動した場所であり、第三者がファイルを置けるフォルダーでありうるため）。
/// 拡張子は、`PATHEXT` の順に補う。 名前が `PATHEXT` の拡張子で終わる場合は、そのまま探す。
/// 見つからなければ `None`（`App Paths` で解決される名前など。 呼び出し側は、名前のまま扱う）。
#[must_use]
pub fn resolve_bare_exe(
    name: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
    fs: &dyn Fs,
) -> Option<String> {
    let pathext = lookup("PATHEXT").unwrap_or_else(|| DEFAULT_PATHEXT.to_string());
    let exts: Vec<&str> = pathext
        .split(';')
        .map(str::trim)
        .filter(|e| e.starts_with('.') && e.len() > 1)
        .collect();
    let lower = name.to_ascii_lowercase();
    let names: Vec<String> = if exts
        .iter()
        .any(|e| lower.ends_with(&e.to_ascii_lowercase()))
    {
        vec![name.to_string()]
    } else {
        exts.iter().map(|e| format!("{name}{e}")).collect()
    };
    let mut dirs: Vec<String> = lookup("PATH")
        .unwrap_or_default()
        .split(';')
        .map(|d| {
            d.trim()
                .trim_matches('"')
                .trim_end_matches('\\')
                .to_string()
        })
        .filter(|d| is_absolute_dir(&format!("{d}\\")))
        .collect();
    if let Some(root) = lookup("SystemRoot").filter(|r| is_absolute_dir(&format!("{r}\\"))) {
        let root = root.trim_end_matches('\\');
        dirs.push(format!("{root}\\System32"));
        dirs.push(root.to_string());
    }
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| format!("{d}\\{n}")))
        // 同名のフォルダー（`foo.com` など）は、実行ファイルではない（全体レビュー ACT-05）。
        .find(|candidate| fs.exists(candidate) && !fs.is_dir(candidate))
}

/// `[[launch.apps]]` を読む。
pub fn read_externals(
    doc: &ConfigDoc,
    lookup: &dyn Fn(&str) -> Option<String>,
    fs: &dyn Fs,
    bag: &mut DiagBag,
) -> Vec<ExternalApp> {
    let mut out: Vec<ExternalApp> = Vec::new();
    let launch = doc.section("launch", bag);
    for (i, sec) in launch.items("apps", bag).iter().enumerate() {
        let name_text = sec.get_opt_str("name", bag);
        let exe = sec.get_path("exe", lookup, bag);
        let args = sec.get_str_array("args", bag);
        let dir = sec.get_path("dir", lookup, bag);
        let label = format!("launch.apps[{i}]");
        // 誤りは、その定義の値を既定にして警告する（定義は有効のまま）。
        let kinds = match sec.get_opt_str("kinds", bag) {
            None => AcceptedKinds::Any,
            Some(s) => AcceptedKinds::from_name(&s).unwrap_or_else(|| {
                bag.push(Diag::new(
                    CommonDiag::ConfigInvalidValue,
                    key_detail(&format!("{label}.kinds")),
                ));
                AcceptedKinds::Any
            }),
        };

        let name = name_text
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty());
        let Some(name) = name else {
            bag.push(Diag::new(
                ExternalDiag::NameInvalid,
                key_detail(&format!("{label}.name")),
            ));
            continue;
        };
        if RESERVED_METHOD_NAMES
            .iter()
            .any(|r| r.eq_ignore_ascii_case(name))
        {
            bag.push(Diag::new(
                ExternalDiag::NameReserved,
                Detail::Name(SafeText::from_config(name)),
            ));
            continue;
        }
        if out.iter().any(|a| a.name.eq_ignore_ascii_case(name)) {
            bag.push(Diag::new(
                ExternalDiag::NameInvalid,
                Detail::Name(SafeText::from_config(name)),
            ));
            continue;
        }
        let Some(exe) = exe.filter(|e| !e.trim().is_empty()) else {
            // 環境変数の未定義と型の誤りは、`get_path` が警告済み。 未指定だけをここで警告する。
            if !sec.contains("exe") {
                bag.push(Diag::new(
                    ExternalDiag::ExeMissing,
                    Detail::Name(SafeText::from_config(name)),
                ));
            }
            continue;
        };
        // `args` の型の誤り（`get_str_array` が警告済み）は、引数なしの定義にせず、無効にする。
        if args.is_none() && sec.contains("args") {
            continue;
        }
        let args = args.unwrap_or_default();
        // 廃止した `{N:quote}` は、`{N}` に変わった。 黙って別の挙動にせず、定義を無効にして案内する。
        if uses_quote_placeholder(&args) {
            bag.push(Diag::new(
                ExternalDiag::PlaceholderQuote,
                Detail::Name(SafeText::from_config(name)),
            ));
            continue;
        }
        // 名前だけの指定は、絶対パスにする（カレント ディレクトリでの探索と、スクリプトの判定の素通りを避ける）。
        let exe = exe.trim().to_string();
        let exe = if is_bare_name(&exe) {
            resolve_bare_exe(&exe, lookup, fs).unwrap_or(exe)
        } else {
            exe
        };
        if !exe_exists(&exe, fs) {
            bag.push(Diag::new(
                ExternalDiag::ExeNotFound,
                Detail::Name(SafeText::from_config(name)),
            ));
        }
        if has_partial_placeholder(&args) {
            bag.push(Diag::new(
                ExternalDiag::PlaceholderPartial,
                Detail::Name(SafeText::from_config(name)),
            ));
        }
        out.push(ExternalApp {
            name: name.to_string(),
            accepts: accepts_of(&args),
            kinds,
            exe,
            args,
            dir: dir.filter(|d| !d.trim().is_empty()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};
    use std::collections::HashSet;

    struct SetFs(HashSet<String>);

    impl Fs for SetFs {
        fn exists(&self, p: &str) -> bool {
            self.0.contains(p)
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            false
        }
    }

    fn env(n: &str) -> Option<String> {
        (n == "PF").then(|| "C:\\Prog".to_string())
    }

    fn read(text: &str, existing: &[&str]) -> (Vec<ExternalApp>, DiagBag) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!()
        };
        let fs = SetFs(existing.iter().map(|s| (*s).to_string()).collect());
        let apps = read_externals(&doc, &env, &fs, &mut bag);
        doc.report_unknown(&mut bag);
        (apps, bag)
    }

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    #[test]
    fn actions_3_1_valid_definitions_expand_environment_variables_and_detect_accepts() {
        let text = "[[launch.apps]]\nname = \"Edit\"\nexe = '%PF%\\ed.exe'\nargs = [\"-m\", \"{path}\"]\ndir = 'C:\\work'\n[[launch.apps]]\nname = \"Many\"\nexe = 'C:\\Prog\\m.exe'\nargs = [\"{paths}\"]\n[[launch.apps]]\nname = \"None\"\nexe = 'tool'\n[[launch.apps]]\nname = \"Part\"\nexe = 'C:\\Prog\\p.exe'\nargs = [\"--file={path}\", \"{unknown}\"]\n";
        let (apps, bag) = read(
            text,
            &["C:\\Prog\\ed.exe", "C:\\Prog\\m.exe", "C:\\Prog\\p.exe"],
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(apps.len(), 4);
        assert_eq!(apps[0].exe, "C:\\Prog\\ed.exe");
        assert_eq!(apps[0].dir.as_deref(), Some("C:\\work"));
        assert_eq!(
            apps.iter().map(|a| a.accepts).collect::<Vec<_>>(),
            vec![Accepts::One, Accepts::Many, Accepts::None, Accepts::One]
        );
        assert_eq!(
            apps[3].args,
            vec!["--file={path}", "{unknown}"],
            "未知の波括弧の指定は、通常の文字"
        );
        assert_eq!(apps[2].dir, None);
    }

    #[test]
    fn actions_3_9_missing_and_duplicate_names_and_missing_exe_disable_only_that_definition() {
        let text = "[[launch.apps]]\nexe = 'C:\\a.exe'\n[[launch.apps]]\nname = \" \"\nexe = 'C:\\a.exe'\n[[launch.apps]]\nname = \"A\"\nexe = 'C:\\a.exe'\n[[launch.apps]]\nname = \"a\"\nexe = 'C:\\b.exe'\n[[launch.apps]]\nname = \"B\"\n[[launch.apps]]\nname = \"C\"\nexe = '%NOPE%\\c.exe'\n[[launch.apps]]\nname = \"D\"\nexe = 'C:\\d.exe'\nargs = \"x\"\n[[launch.apps]]\nname = \"E\"\nexe = 'C:\\e.exe'\n";
        let (apps, bag) = read(text, &["C:\\a.exe", "C:\\e.exe"]);
        assert_eq!(
            apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            vec!["A", "E"]
        );
        let got = ids(&bag);
        assert_eq!(
            got.iter().filter(|i| **i == "launch.name_invalid").count(),
            3
        );
        assert!(
            got.contains(&"launch.exe_missing")
                && got.contains(&"config.env_undefined")
                && got.contains(&"config.invalid_value")
        );
        assert!(!got.contains(&"config.unknown_key"));
    }

    #[test]
    fn actions_3_10_a_missing_executable_warns_but_keeps_the_definition_and_bare_names_are_not_checked()
     {
        let text = "[[launch.apps]]\nname = \"A\"\nexe = 'C:\\gone.exe'\n[[launch.apps]]\nname = \"B\"\nexe = 'notepad.exe'\n";
        let (apps, bag) = read(text, &[]);
        assert_eq!(apps.len(), 2);
        assert_eq!(ids(&bag), vec!["launch.exe_not_found"]);
        assert!(exe_exists("notepad.exe", &SetFs(HashSet::new())));
        assert!(!exe_exists("C:\\x\\y.exe", &SetFs(HashSet::new())));
    }

    fn env_path(n: &str) -> Option<String> {
        match n {
            "PATH" => Some("C:\\Tools;relative\\bin;;\"D:\\Quoted\\\";.;C:drive;ab".to_string()),
            "SystemRoot" => Some("C:\\Windows".to_string()),
            _ => None,
        }
    }

    fn resolve(name: &str, existing: &[&str]) -> Option<String> {
        let fs = SetFs(existing.iter().map(|s| (*s).to_string()).collect());
        resolve_bare_exe(name, &env_path, &fs)
    }

    /// `PATH` の絶対パスの項目と System32 だけを探す。 カレント ディレクトリと相対の項目は探さない。
    #[test]
    fn actions_3_11_a_bare_name_resolves_through_absolute_path_entries_only() {
        assert_eq!(
            resolve("notepad", &["C:\\Windows\\System32\\notepad.exe"]).as_deref(),
            Some("C:\\Windows\\System32\\notepad.exe")
        );
        // 相対の項目と、カレント ディレクトリにあるファイルは、見つけても使わない。
        assert_eq!(
            resolve(
                "notepad",
                &[
                    "relative\\bin\\notepad.exe",
                    "notepad.exe",
                    ".\\notepad.exe",
                    // ドライブ相対（`C:drive`）と、2 文字の相対の項目（`ab`）も、相対である。
                    "C:drive\\notepad.exe",
                    "ab\\notepad.exe"
                ]
            ),
            None
        );
        // `PATH` の順序と、引用符つきの項目。
        assert_eq!(
            resolve("t", &["D:\\Quoted\\t.exe", "C:\\Tools\\t.exe"]).as_deref(),
            Some("C:\\Tools\\t.exe")
        );
        assert_eq!(
            resolve("t", &["D:\\Quoted\\t.exe"]).as_deref(),
            Some("D:\\Quoted\\t.exe")
        );
    }

    /// 拡張子は、`PATHEXT` の順に補う。 `.cmd` に解決されたものは、スクリプトの判定の対象になる。
    #[test]
    fn actions_3_11_pathext_decides_the_extension_and_scripts_are_detected_after_resolution() {
        let both = ["C:\\Tools\\code.cmd", "C:\\Tools\\code.exe"];
        assert_eq!(
            resolve("code", &both).as_deref(),
            Some("C:\\Tools\\code.exe")
        );
        assert_eq!(
            resolve("code", &["C:\\Tools\\code.cmd"]).as_deref(),
            Some("C:\\Tools\\code.cmd")
        );
        // 拡張子つきの名前は、そのまま探す（`code.exe` は、`code.exe.exe` を探さない）。
        assert_eq!(
            resolve("code.cmd", &both).as_deref(),
            Some("C:\\Tools\\code.cmd")
        );
        assert_eq!(resolve("nothing", &both), None);
    }

    #[test]
    fn actions_3_11_read_externals_stores_the_resolved_path_and_keeps_unresolved_names() {
        let fs = SetFs(HashSet::from(["C:\\Tools\\mytool.cmd".to_string()]));
        let text = "[[launch.apps]]\nname = \"A\"\nexe = 'mytool'\n[[launch.apps]]\nname = \"B\"\nexe = 'chrome'\n";
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!()
        };
        let apps = read_externals(&doc, &env_path, &fs, &mut bag);
        assert_eq!(
            apps.first().map(|a| a.exe.as_str()),
            Some("C:\\Tools\\mytool.cmd")
        );
        assert_eq!(apps.get(1).map(|a| a.exe.as_str()), Some("chrome"));
    }

    /// `PATHEXT` の項目のうち、`.` で始まり、`.` だけでないものを拡張子にする。
    #[test]
    fn actions_3_11_pathext_entries_without_a_dot_or_with_only_a_dot_are_ignored() {
        let lookup = |n: &str| match n {
            "PATHEXT" => Some("exe;.;.cmd".to_string()),
            "PATH" => Some("C:\\Tools".to_string()),
            _ => None,
        };
        let fs = SetFs(
            [
                "C:\\Tools\\codeexe",
                "C:\\Tools\\code.",
                "C:\\Tools\\code.cmd",
            ]
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        );
        assert_eq!(
            resolve_bare_exe("code", &lookup, &fs).as_deref(),
            Some("C:\\Tools\\code.cmd")
        );
    }

    /// 全体レビュー ACT-05: 同名のフォルダーは、実行ファイルとして解決しない。 ドライブ相対パスは、名前だけとしても、存在するものとしても扱わない。
    #[test]
    fn actions_3_11_a_folder_is_not_an_executable_and_a_drive_relative_path_is_not_found() {
        let lookup = |k: &str| match k {
            "PATH" => Some("C:\\Dirs;C:\\Tools".to_string()),
            "PATHEXT" => Some(".com;.exe".to_string()),
            _ => None,
        };
        // `C:\Dirs\foo.com` はフォルダー、`C:\Tools\foo.exe` は、ファイル。
        let fs = SetFs(
            ["C:\\Dirs\\foo.com", "C:\\Tools\\foo.exe"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        );
        let fs = DirFs(fs, "C:\\Dirs\\foo.com");
        assert_eq!(
            resolve_bare_exe("foo", &lookup, &fs).as_deref(),
            Some("C:\\Tools\\foo.exe")
        );
        assert!(is_bare_name("notepad.exe"));
        assert!(!is_bare_name("C:notepad.exe"));
        let all = SetFs(
            ["C:notepad.exe", "z:x", "C:\\x.exe", "C:/x.exe"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        );
        assert!(!exe_exists("C:notepad.exe", &all), "ドライブ相対パス");
        assert!(!exe_exists("z:x", &all));
        assert!(exe_exists("C:\\x.exe", &all));
        assert!(exe_exists("C:/x.exe", &all));
        let none = SetFs(HashSet::new());
        assert!(exe_exists("notepad", &none), "名前だけは、存在するとみなす");
        assert!(!exe_exists("C:\\gone.exe", &none));
        // 先頭と末尾の空白は、取り除く。
        let (apps, _) = read(
            "[[launch.apps]]\nname = \"t\"\nexe = \"  C:\\\\Prog\\\\a.exe  \"\n",
            &["C:\\Prog\\a.exe"],
        );
        assert_eq!(apps[0].exe, "C:\\Prog\\a.exe");
    }

    /// `dir` に挙げたパスだけをフォルダーとする、`SetFs` の包み。
    struct DirFs(SetFs, &'static str);

    impl Fs for DirFs {
        fn exists(&self, p: &str) -> bool {
            self.0.exists(p)
        }

        fn is_dir(&self, p: &str) -> bool {
            p == self.1
        }

        fn exists_exact(&self, parent: &str, name: &[u16]) -> bool {
            self.0.exists_exact(parent, name)
        }
    }

    #[test]
    fn actions_3_11_only_names_without_a_path_separator_are_bare() {
        assert!(is_bare_name("notepad.exe"));
        assert!(!is_bare_name("C:\\x\\y.exe"));
        assert!(!is_bare_name("sub/y.exe"));
    }

    /// `exe` の環境変数が未定義のときは、`config.env_undefined` だけを出し、未指定（`external.exe_missing`）としない。
    #[test]
    fn actions_3_9_an_undefined_variable_in_exe_is_not_reported_as_a_missing_exe() {
        let (apps, bag) = read(
            "[[launch.apps]]\nname = \"C\"\nexe = '%NOPE%\\c.exe'\n",
            &[],
        );
        assert!(apps.is_empty());
        assert_eq!(ids(&bag), vec!["config.env_undefined"]);
    }

    /// 診断の種類ごとに、英語の定型文が異なる（利用者が、警告を区別できる）。
    #[test]
    fn actions_3_9_each_external_diagnostic_has_its_own_english_message() {
        let kinds = [
            ExternalDiag::NameInvalid,
            ExternalDiag::ExeMissing,
            ExternalDiag::ExeNotFound,
        ];
        let messages: HashSet<&str> = kinds.iter().map(|k| k.message()).collect();
        assert_eq!(messages.len(), kinds.len());
        assert!(messages.iter().all(|m| !m.is_empty() && m.is_ascii()));
    }

    #[test]
    fn actions_3_1_accepts_prefers_the_plural_placeholder() {
        let a = |v: &[&str]| accepts_of(&v.iter().map(|s| (*s).to_string()).collect::<Vec<_>>());
        assert_eq!(a(&["{path}", "{paths}"]), Accepts::Many);
        assert_eq!(
            a(&["x{paths}"]),
            Accepts::None,
            "要素の一部の複数形の指定は、通常の文字"
        );
        assert_eq!(a(&[]), Accepts::None);
    }

    #[test]
    fn actions_3_12_kinds_is_read_case_insensitively_and_errors_keep_the_definition() {
        let def = |kinds: &str| {
            format!(
                "[[launch.apps]]\nname = \"E\"\nexe = 'C:\\Prog\\e.exe'\nargs = [\"{{path}}\"]\n{kinds}"
            )
        };
        for (line, want) in [
            ("", AcceptedKinds::Any),
            ("kinds = \"any\"\n", AcceptedKinds::Any),
            ("kinds = \"Files\"\n", AcceptedKinds::Files),
            ("kinds = \"folders\"\n", AcceptedKinds::Folders),
        ] {
            let (apps, bag) = read(&def(line), &["C:\\Prog\\e.exe"]);
            assert!(bag.all().is_empty(), "{line}: {:?}", ids(&bag));
            assert_eq!(apps[0].kinds, want, "{line}");
        }
        for bad in ["kinds = \"dirs\"\n", "kinds = 1\n"] {
            let (apps, bag) = read(&def(bad), &["C:\\Prog\\e.exe"]);
            assert_eq!(apps.len(), 1, "定義は有効のまま: {bad}");
            assert_eq!(apps[0].kinds, AcceptedKinds::Any, "{bad}");
            assert_eq!(bag.all().len(), 1, "{bad}: {:?}", ids(&bag));
        }
    }

    #[test]
    fn actions_3_12_accepted_kinds_match_target_kinds() {
        use TargetKind::{File, Folder, Unknown};
        for (kinds, want) in [
            (AcceptedKinds::Any, [true, true, true]),
            (AcceptedKinds::Files, [true, false, false]),
            (AcceptedKinds::Folders, [false, true, false]),
        ] {
            assert_eq!(
                [File, Folder, Unknown].map(|k| kinds.accepts(k)),
                want,
                "{kinds:?}"
            );
        }
    }

    /// 要素の一部に書いた `{paths}`、`{args}`、`{N}`、`{N:raw}` は展開されないため、警告する（actions/3.14）。
    #[test]
    fn actions_3_14_partial_placeholders_are_detected() {
        let v = |xs: &[&str]| xs.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        for bad in [
            "--files={paths}",
            "x{args}",
            "--opt={1}",
            "{9:raw}x",
            "{path}{1}",
            "a{2:raw}",
        ] {
            assert!(has_partial_placeholder(&v(&[bad])), "{bad}");
        }
        for ok in [
            "{paths}",
            "{args}",
            "{1}",
            "{9:raw}",
            "--file={path}",
            "{unknown}",
            "{0}",
            "{10}",
            "{1:other}x",
            "{1:quote}",
            "{",
            "x}",
            "plain",
        ] {
            assert!(!has_partial_placeholder(&v(&[ok])), "{ok}");
        }
        assert!(!has_partial_placeholder(&[]));
    }

    #[test]
    fn actions_3_14_a_partial_placeholder_warns_but_keeps_the_definition() {
        let (apps, bag) = read(
            "[[launch.apps]]\nname = \"P\"\nexe = 'C:\\Prog\\p.exe'\nargs = [\"--f={paths}\"]\n[[launch.apps]]\nname = \"Q\"\nexe = 'C:\\Prog\\p.exe'\nargs = [\"{paths}\"]\n",
            &["C:\\Prog\\p.exe"],
        );
        assert_eq!(ids(&bag), vec!["launch.placeholder_partial"]);
        assert_eq!(apps.len(), 2);
    }

    /// 名前が `open`、`cmd`（大文字と小文字、前後の空白を区別しない）の定義は、予約名のため、警告して無効にする。 ほかの定義は有効のまま（actions/3.15）。
    #[test]
    fn actions_3_15_a_definition_named_like_a_builtin_method_is_rejected() {
        let (apps, bag) = read(
            "[[launch.apps]]\nname = \"open\"\nexe = 'C:\\Prog\\a.exe'\nargs = [\"{path}\"]\n[[launch.apps]]\nname = \" CMD \"\nexe = 'C:\\Prog\\a.exe'\nargs = [\"{path}\"]\n[[launch.apps]]\nname = \"Open2\"\nexe = 'C:\\Prog\\a.exe'\nargs = [\"{path}\"]\n",
            &["C:\\Prog\\a.exe"],
        );
        assert_eq!(
            ids(&bag),
            vec!["launch.name_reserved", "launch.name_reserved"]
        );
        assert_eq!(
            apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            ["Open2"]
        );
    }

    /// config-redesign/7.1、7.10: 外部アプリケーションは `[[launch.apps]]` から読む。 診断の詳細は、新しいキーの名前を使う。
    #[test]
    fn config_redesign_7_10_details_name_the_launch_apps_keys() {
        let (apps, bag) = read(
            "[[launch.apps]]\nname = \"A\"\nexe = 'C:\\a.exe'\nkinds = \"x\"\n[[launch.apps]]\nexe = 'C:\\b.exe'\n",
            &["C:\\a.exe", "C:\\b.exe"],
        );
        assert_eq!(apps.len(), 1);
        let text: Vec<String> = bag.all().iter().map(|d| d.render()).collect();
        assert_eq!(
            ids(&bag),
            vec!["config.invalid_value", "launch.name_invalid"]
        );
        assert!(text[0].contains("launch.apps[0].kinds"), "{text:?}");
        assert!(text[1].contains("launch.apps[1].name"), "{text:?}");
    }

    /// config-redesign/7.1: 旧い `[[external]]` は読まず、移行の案内になる（外部アプリケーションは 0 件）。
    #[test]
    fn config_redesign_2_1_the_old_external_array_is_migrated_not_read() {
        use crate::common::config_legacy::report_legacy;
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) =
            parse(b"[[external]]\nname = \"A\"\nexe = 'C:\\a.exe'\n", &mut bag)
        else {
            panic!()
        };
        report_legacy(&doc, &mut bag);
        let apps = read_externals(&doc, &env, &SetFs(HashSet::new()), &mut bag);
        doc.report_unknown(&mut bag);
        assert!(apps.is_empty());
        assert_eq!(ids(&bag), vec!["config.migrated_key"]);
    }

    /// config-redesign/8.3: `{N:quote}` を含む定義は、無効にして、`{N}` を案内する。 ほかの定義は有効のまま。 要素の一部でも同じ。
    #[test]
    fn config_redesign_8_3_a_definition_with_quote_placeholder_is_disabled_with_a_hint() {
        for arg in ["{1:quote}", "--o={9:quote}", "{5:quote}x"] {
            let text = format!(
                "[[launch.apps]]\nname = \"Q\"\nexe = 'C:\\Prog\\q.exe'\nargs = [\"{arg}\"]\n[[launch.apps]]\nname = \"Ok\"\nexe = 'C:\\Prog\\q.exe'\nargs = [\"{{1}}\"]\n"
            );
            let (apps, bag) = read(&text, &["C:\\Prog\\q.exe"]);
            assert_eq!(apps.len(), 1, "{arg}");
            assert_eq!(apps[0].name, "Ok");
            assert_eq!(ids(&bag), vec!["launch.placeholder_quote"], "{arg}");
            let text = bag.all()[0].render();
            assert!(text.contains("{N}") && text.contains("[name: Q]"), "{text}");
        }
        // `{0:quote}`、`{10:quote}` は、指定ではなく通常の文字である。
        let v = |x: &str| vec![x.to_string()];
        assert!(!uses_quote_placeholder(&v("{0:quote}")));
        assert!(!uses_quote_placeholder(&v("{10:quote}")));
        assert!(!uses_quote_placeholder(&v("{1}")));
        assert!(!uses_quote_placeholder(&v("{1:raw}")));
    }
}
