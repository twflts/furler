//! 起動のオプションの解析と、保存先の決定（仕様 `command-line`）。
//!
//! OS に依存しない。 環境変数、絶対パス化、ドライブの種類は、呼び出し側が [`Env`] で渡す。

use super::diag::Severity;
use super::env_expand::expand_env;
use super::hash::fnv1a64;
use super::store::StorageLayout;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// `--help` と指定の誤りで表示する文。
pub const HELP_TEXT: &str = "\
Usage: furler.exe [options]

  --config <file>       Settings file to use
  --profile-dir <dir>   Folder for settings (config.toml) and data (data\\)
  --data-dir <dir>      Folder for history, index snapshots, log, and icon cache
  --log-level <level>   info, warn, or error (overrides [log] level)
  --quit                Quit the running Furler that uses the same data folder
  --version             Show the version
  --help                Show this help

--config and --data-dir take precedence over --profile-dir.";

/// 通知領域のツールチップの長さの上限（UTF-16 の単位。 `NOTIFYICONDATAW::szTip` の、終端を除く長さ）。
const TIP_MAX_UNITS: usize = 127;

/// 起動で行うこと。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Command {
    /// 常駐する。
    #[default]
    Run,
    /// ヘルプを表示する。
    Help,
    /// 版を表示する。
    Version,
    /// 起動中の Furler を終了する。
    Quit,
}

/// 解析した起動のオプション。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// 起動で行うこと。
    pub command: Command,
    /// `--config`。
    pub config: Option<String>,
    /// `--profile-dir`。
    pub profile_dir: Option<String>,
    /// `--data-dir`。
    pub data_dir: Option<String>,
    /// `--log-level`。
    pub log_level: Option<Severity>,
}

/// 設定ファイルの内容より優先する指定。 起動と再読み込みの両方で、読み取った設定に適用する。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    /// ログの下限。
    pub log_level: Option<Severity>,
    /// アイコンのキャッシュを、設定によらず、データ フォルダーの下に置くか（`command-line/1.10`）。
    pub own_icon_cache: bool,
}

impl Options {
    /// このオプションが、設定ファイルの内容より優先する指定。
    #[must_use]
    pub fn overrides(&self) -> Overrides {
        Overrides {
            log_level: self.log_level,
            own_icon_cache: self.data_dir.is_some(),
        }
    }
}

/// 指定の誤り（`command-line/4.1`、`4.2`、`1.11`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsageError {
    /// 未知のオプション、または余分な引数。
    Unknown(String),
    /// 値がない。
    MissingValue(&'static str),
    /// 値が空。
    Empty(&'static str),
    /// 同じオプションの重複。
    Duplicate(&'static str),
    /// `--log-level` の値の誤り。
    LogLevel(String),
    /// Unicode に変換できない引数。
    NotUnicode,
    /// 未定義の環境変数。
    Undefined(&'static str, String),
    /// `"` を含むパス。
    Quote(&'static str),
    /// ドライブ文字で始まる、ローカルの絶対パスにならない。
    NotLocal(&'static str, String),
    /// 既定のフォルダーが得られず、指定もない。
    NoDefault,
    /// `--config` の指定先がファイルでない。
    NoConfigFile(String),
}

impl UsageError {
    /// 画面に表示する英語の文。
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Unknown(a) => format!("Unknown option: {a}"),
            Self::MissingValue(o) => format!("{o} needs a value."),
            Self::Empty(o) => format!("The value of {o} is empty."),
            Self::Duplicate(o) => format!("{o} is given more than once."),
            Self::LogLevel(v) => format!("--log-level must be info, warn, or error: {v}"),
            Self::NotUnicode => "An argument is not valid Unicode.".to_string(),
            Self::Undefined(o, name) => {
                format!("{o} uses an environment variable that is not set: {name}")
            }
            Self::Quote(o) => format!(
                "The value of {o} contains a quotation mark. Remove the backslash before the closing quotation mark."
            ),
            Self::NotLocal(o, v) => format!("{o} must be a path on a local drive: {v}"),
            Self::NoDefault => {
                "The default folders cannot be found. Give --profile-dir.".to_string()
            }
            Self::NoConfigFile(p) => format!("The settings file was not found: {p}"),
        }
    }
}

/// 起動の引数（実行ファイルの名前を除く）を解析する。
///
/// # Errors
/// 未知のオプション、値の欠落と空、重複、`--log-level` の値の誤り、Unicode でない引数。
pub fn parse_args(args: &[OsString]) -> Result<Options, UsageError> {
    let mut o = Options::default();
    let (mut help, mut version, mut quit) = (false, false, false);
    let mut it = args
        .iter()
        .map(|a| a.to_str().ok_or(UsageError::NotUnicode));
    while let Some(arg) = it.next() {
        let arg = arg?;
        let flag = match arg {
            "--help" => Some((&mut help, "--help")),
            "--version" => Some((&mut version, "--version")),
            "--quit" => Some((&mut quit, "--quit")),
            _ => None,
        };
        if let Some((seen, name)) = flag {
            if std::mem::replace(seen, true) {
                return Err(UsageError::Duplicate(name));
            }
            continue;
        }
        let name = match arg {
            "--config" => "--config",
            "--profile-dir" => "--profile-dir",
            "--data-dir" => "--data-dir",
            "--log-level" => "--log-level",
            other => return Err(UsageError::Unknown(other.to_string())),
        };
        let value = it.next().transpose()?;
        let Some(value) = value.filter(|v| !v.starts_with("--")) else {
            return Err(UsageError::MissingValue(name));
        };
        if value.is_empty() {
            return Err(UsageError::Empty(name));
        }
        let slot = match name {
            "--config" => &mut o.config,
            "--profile-dir" => &mut o.profile_dir,
            "--data-dir" => &mut o.data_dir,
            _ => {
                if o.log_level.is_some() {
                    return Err(UsageError::Duplicate(name));
                }
                o.log_level = Some(match value.to_ascii_lowercase().as_str() {
                    "info" => Severity::Info,
                    "warn" => Severity::Warn,
                    "error" => Severity::Error,
                    _ => return Err(UsageError::LogLevel(value.to_string())),
                });
                continue;
            }
        };
        if slot.replace(value.to_string()).is_some() {
            return Err(UsageError::Duplicate(name));
        }
    }
    o.command = if help {
        Command::Help
    } else if version {
        Command::Version
    } else if quit {
        Command::Quit
    } else {
        Command::Run
    };
    Ok(o)
}

/// 保存先の決定に使う、OS の情報。
#[allow(missing_debug_implementations)]
pub struct Env<'a> {
    /// 環境変数の値。
    pub lookup: &'a dyn Fn(&str) -> Option<String>,
    /// 現在のフォルダーを基準にした絶対パス。
    pub absolute: &'a dyn Fn(&str) -> Option<String>,
    /// ドライブ（`C:\` の形）が、ネットワーク ドライブか。
    pub is_remote_drive: &'a dyn Fn(&str) -> bool,
}

/// 決定した保存先。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locations {
    /// 保存先の構成。
    pub layout: StorageLayout,
    /// `--profile-dir` のフォルダー（診断の出力の置き換えに使う）。
    pub profile_dir: Option<PathBuf>,
    /// 指定したフォルダーを区別する名前（`--profile-dir`、なければ `--data-dir` のフォルダー名）。
    pub custom_name: Option<String>,
}

fn is_drive_absolute(p: &str) -> bool {
    matches!(p.as_bytes(), [d, b':', b'\\', ..] if d.is_ascii_alphabetic())
}

fn resolve_path(option: &'static str, value: &str, env: &Env<'_>) -> Result<String, UsageError> {
    let not_local = || UsageError::NotLocal(option, value.to_string());
    let expanded = expand_env(value, env.lookup).map_err(|e| match e {
        super::env_expand::ExpandError::Undefined(name) => UsageError::Undefined(option, name),
        super::env_expand::ExpandError::TooLong => not_local(),
    })?;
    if expanded.contains('"') {
        return Err(UsageError::Quote(option));
    }
    let full = (env.absolute)(&expanded).ok_or_else(not_local)?;
    let drive = full.get(..3).filter(|_| is_drive_absolute(&full));
    match drive {
        Some(d) if !(env.is_remote_drive)(d) => Ok(full),
        _ => Err(not_local()),
    }
}

/// フォルダーの名前（最後の要素。 ドライブのルートは `D:`）。
fn folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches('\\');
    trimmed.rsplit('\\').next().unwrap_or(trimmed).to_string()
}

/// 設定ファイルとデータの場所を決める（`command-line/1.2`〜`1.6`、`1.11`）。 `--config` のファイルの存在は、調べない。
///
/// # Errors
/// パスの指定の誤り、または、必要な既定のフォルダーがない。
pub fn resolve_locations(
    opts: &Options,
    default: Option<&StorageLayout>,
    env: &Env<'_>,
) -> Result<Locations, UsageError> {
    let path = |option, value: &Option<String>| {
        value
            .as_deref()
            .map(|v| resolve_path(option, v, env))
            .transpose()
    };
    let config = path("--config", &opts.config)?;
    let profile = path("--profile-dir", &opts.profile_dir)?;
    let data = path("--data-dir", &opts.data_dir)?;
    let custom_name = profile.as_deref().or(data.as_deref()).map(folder_name);
    let profile_dir = profile.as_deref().map(PathBuf::from);
    let local_dir = data
        .map(PathBuf::from)
        .or_else(|| profile.as_deref().map(|p| Path::new(p).join("data")))
        .or_else(|| default.map(|d| d.local_dir.clone()))
        .ok_or(UsageError::NoDefault)?;
    let default_config = default.map(|d| d.config_dir.clone());
    let config_dir = match (&config, profile) {
        // `--config` があれば、設定用のフォルダーは使わない。
        (Some(_), _) => default_config.unwrap_or_default(),
        (None, Some(p)) => PathBuf::from(p),
        (None, None) => default_config.ok_or(UsageError::NoDefault)?,
    };
    Ok(Locations {
        layout: StorageLayout {
            config_dir,
            config_file: config.map(PathBuf::from),
            local_dir,
        },
        profile_dir,
        custom_name,
    })
}

/// 正規化の結果（`\\?\` で始まる形を含む）を、ドライブ文字の形にする。 ネットワーク上のパスは `None`。
#[must_use]
pub fn plain_path(canonical: &str) -> Option<String> {
    let p = canonical.strip_prefix(r"\\?\").unwrap_or(canonical);
    is_drive_absolute(p).then(|| p.to_string())
}

/// 存在する最も深い祖先を正規化し、残りの要素をつなぐ。 フォルダーを作らずに、同じフォルダーかを比べるために使う。
/// どの祖先も正規化できない場合は、入力のままを返す。
#[must_use]
pub fn canonical_path(path: &Path, canonicalize: &dyn Fn(&Path) -> Option<PathBuf>) -> PathBuf {
    let mut rest = Vec::new();
    let mut current = path;
    loop {
        if let Some(mut found) = canonicalize(current) {
            found.extend(rest.iter().rev());
            return found;
        }
        let (Some(parent), Some(name)) = (current.parent(), current.file_name()) else {
            return path.to_path_buf();
        };
        rest.push(name);
        current = parent;
    }
}

/// ミューテックスとウィンドウのクラスの名前。 接尾辞がなければ、`base` のまま（0.2.1 以前と同じ名前）。
#[must_use]
pub fn object_name(base: &str, suffix: Option<&str>) -> String {
    match suffix {
        Some(s) => format!("{base}.{s}"),
        None => base.to_string(),
    }
}

/// インスタンスの名前の接尾辞（`command-line/3.1`〜`3.3`）。 データ フォルダーが既定と同じなら `None`。
#[must_use]
pub fn instance_suffix(data: &str, default: Option<&str>) -> Option<String> {
    let normal = |p: &str| p.trim_end_matches('\\').to_lowercase();
    let data = normal(data);
    if default.is_some_and(|d| normal(d) == data) {
        return None;
    }
    Some(format!("{:016x}", fnv1a64(&[data.as_bytes()])))
}

/// 通知領域のツールチップ（`command-line/3.4`）。 `name` は、データ フォルダーが既定でないときの名前。
#[must_use]
pub fn tray_tip(name: Option<&str>) -> String {
    let full = match name {
        Some(n) => format!("Furler - {n}"),
        None => "Furler".to_string(),
    };
    let mut units = 0;
    full.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= TIP_MAX_UNITS
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, UsageError> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        parse_args(&args)
    }

    #[test]
    fn command_line_1_5_no_arguments_runs_with_the_defaults() {
        assert_eq!(parse(&[]), Ok(Options::default()));
        assert_eq!(parse(&[]).map(|o| o.overrides()), Ok(Overrides::default()));
    }

    #[test]
    fn command_line_1_4_each_option_takes_the_next_argument() {
        let o = parse(&[
            "--config",
            "c.toml",
            "--profile-dir",
            "p",
            "--data-dir",
            "d d",
            "--log-level",
            "WaRn",
        ])
        .unwrap();
        assert_eq!(o.command, Command::Run);
        assert_eq!(o.config.as_deref(), Some("c.toml"));
        assert_eq!(o.profile_dir.as_deref(), Some("p"));
        assert_eq!(o.data_dir.as_deref(), Some("d d"));
        assert_eq!(o.log_level, Some(Severity::Warn));
        assert_eq!(
            o.overrides(),
            Overrides {
                log_level: Some(Severity::Warn),
                own_icon_cache: true
            }
        );
    }

    #[test]
    fn command_line_2_2_log_levels_ignore_ascii_case() {
        for (v, s) in [
            ("info", Severity::Info),
            ("WARN", Severity::Warn),
            ("Error", Severity::Error),
        ] {
            assert_eq!(
                parse(&["--log-level", v]).unwrap().log_level,
                Some(s),
                "{v}"
            );
        }
    }

    #[test]
    fn command_line_5_1_commands_and_their_priority() {
        for (args, c) in [
            (&["--help"][..], Command::Help),
            (&["--version"][..], Command::Version),
            (&["--quit"][..], Command::Quit),
            (&["--quit", "--help"][..], Command::Help),
            (&["--quit", "--version"][..], Command::Version),
            (&["--version", "--help"][..], Command::Help),
        ] {
            assert_eq!(parse(args).unwrap().command, c, "{args:?}");
        }
    }

    #[test]
    fn command_line_4_1_wrong_arguments_are_errors() {
        use UsageError as E;
        for (args, want) in [
            (&["--nope"][..], E::Unknown("--nope".into())),
            (&["a.txt"][..], E::Unknown("a.txt".into())),
            (&["--config=x"][..], E::Unknown("--config=x".into())),
            (&["--config"][..], E::MissingValue("--config")),
            (&["--data-dir", "--quit"][..], E::MissingValue("--data-dir")),
            (&["--profile-dir", ""][..], E::Empty("--profile-dir")),
            (
                &["--config", "a", "--config", "b"][..],
                E::Duplicate("--config"),
            ),
            (
                &["--profile-dir", "a", "--profile-dir", "a"][..],
                E::Duplicate("--profile-dir"),
            ),
            (
                &["--data-dir", "a", "--data-dir", "b"][..],
                E::Duplicate("--data-dir"),
            ),
            (
                &["--log-level", "info", "--log-level", "info"][..],
                E::Duplicate("--log-level"),
            ),
            (&["--log-level", "debug"][..], E::LogLevel("debug".into())),
            (&["--help", "--help"][..], E::Duplicate("--help")),
            (&["--version", "--version"][..], E::Duplicate("--version")),
            (&["--quit", "--quit"][..], E::Duplicate("--quit")),
        ] {
            assert_eq!(parse(args), Err(want), "{args:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn command_line_4_1_an_argument_that_is_not_unicode_is_an_error() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![0xff]);
        assert_eq!(
            parse_args(std::slice::from_ref(&bad)),
            Err(UsageError::NotUnicode)
        );
        assert_eq!(
            parse_args(&[OsString::from("--config"), bad]),
            Err(UsageError::NotUnicode)
        );
    }

    #[test]
    fn command_line_4_1_every_error_names_what_is_wrong() {
        use UsageError as E;
        for (e, part) in [
            (E::Unknown("--x".into()), "--x"),
            (E::MissingValue("--config"), "--config needs"),
            (E::Empty("--data-dir"), "--data-dir is empty"),
            (E::Duplicate("--quit"), "--quit is given"),
            (E::LogLevel("debug".into()), "debug"),
            (E::NotUnicode, "Unicode"),
            (E::Undefined("--config", "NOPE".into()), "NOPE"),
            (E::Quote("--data-dir"), "--data-dir contains"),
            (E::NotLocal("--data-dir", r"\\s\x".into()), r"\\s\x"),
            (E::NoDefault, "--profile-dir"),
            (E::NoConfigFile(r"C:\no.toml".into()), r"C:\no.toml"),
        ] {
            assert!(e.message().contains(part), "{}", e.message());
        }
    }

    fn defaults() -> StorageLayout {
        StorageLayout {
            config_dir: PathBuf::from(r"C:\Roaming\Furler"),
            config_file: None,
            local_dir: PathBuf::from(r"C:\Local\Furler"),
        }
    }

    fn resolve_with(
        args: &[&str],
        default: Option<&StorageLayout>,
    ) -> Result<Locations, UsageError> {
        let lookup = |n: &str| (n == "BASE").then(|| r"D:\base".to_string());
        // 現在のフォルダーを `C:\cwd` とする、絶対パス化の代わり。
        let absolute = |p: &str| {
            Some(if p.starts_with(r"\\") || p.get(1..2) == Some(":") {
                p.to_string()
            } else {
                format!(r"C:\cwd\{p}")
            })
        };
        let remote = |d: &str| d.eq_ignore_ascii_case(r"Z:\");
        resolve_locations(
            &parse(args).unwrap(),
            default,
            &Env {
                lookup: &lookup,
                absolute: &absolute,
                is_remote_drive: &remote,
            },
        )
    }

    fn resolve(args: &[&str]) -> Result<Locations, UsageError> {
        resolve_with(args, Some(&defaults()))
    }

    #[test]
    fn command_line_1_5_without_options_the_defaults_are_used() {
        assert_eq!(
            resolve(&[]),
            Ok(Locations {
                layout: defaults(),
                profile_dir: None,
                custom_name: None
            })
        );
    }

    #[test]
    fn command_line_1_2_a_profile_holds_the_settings_and_the_data() {
        let l = resolve(&["--profile-dir", r"D:\p\work"]).unwrap();
        assert_eq!(l.layout.config_dir, PathBuf::from(r"D:\p\work"));
        assert_eq!(l.layout.config_file, None);
        assert_eq!(l.layout.local_dir, Path::new(r"D:\p\work").join("data"));
        assert_eq!(l.profile_dir, Some(PathBuf::from(r"D:\p\work")));
        assert_eq!(l.custom_name.as_deref(), Some("work"));
    }

    #[test]
    fn command_line_1_4_config_and_data_dir_take_precedence_over_the_profile() {
        let l = resolve(&[
            "--profile-dir",
            r"D:\p",
            "--config",
            r"D:\c\a.toml",
            "--data-dir",
            r"D:\d\",
        ])
        .unwrap();
        assert_eq!(l.layout.config_file, Some(PathBuf::from(r"D:\c\a.toml")));
        assert_eq!(l.layout.config_dir, defaults().config_dir);
        assert_eq!(l.layout.local_dir, PathBuf::from(r"D:\d\"));
        assert_eq!(l.custom_name.as_deref(), Some("p"));
        let l = resolve(&["--data-dir", r"D:\"]).unwrap();
        assert_eq!(l.layout.config_dir, defaults().config_dir);
        assert_eq!(l.custom_name.as_deref(), Some("D:"));
        let l = resolve(&["--config", r"D:\c\a.toml"]).unwrap();
        assert_eq!(l.layout.local_dir, defaults().local_dir);
        assert_eq!(l.custom_name, None);
    }

    #[test]
    fn command_line_1_6_relative_paths_and_variables_are_resolved() {
        let l = resolve(&["--data-dir", "d"]).unwrap();
        assert_eq!(l.layout.local_dir, PathBuf::from(r"C:\cwd\d"));
        let l = resolve(&["--config", r"%BASE%\c.toml"]).unwrap();
        assert_eq!(l.layout.config_file, Some(PathBuf::from(r"D:\base\c.toml")));
    }

    #[test]
    fn command_line_1_11_only_local_drive_paths_are_accepted() {
        for p in [r"\\server\share", r"\\?\C:\x", r"Z:\x", r"1:\x", "C:x"] {
            assert_eq!(
                resolve(&["--data-dir", p]),
                Err(UsageError::NotLocal("--data-dir", p.into())),
                "{p}"
            );
        }
    }

    #[test]
    fn command_line_4_1_undefined_variables_and_quotes_are_errors() {
        assert_eq!(
            resolve(&["--profile-dir", "%NOPE%"]),
            Err(UsageError::Undefined("--profile-dir", "NOPE".into()))
        );
        assert_eq!(
            resolve(&["--config", "D:\\x\""]),
            Err(UsageError::Quote("--config"))
        );
        let long = format!(r"D:\%BASE%{}", "a".repeat(40_000));
        assert_eq!(
            resolve(&["--data-dir", &long]),
            Err(UsageError::NotLocal("--data-dir", long.clone()))
        );
    }

    #[test]
    fn command_line_4_1_missing_default_folders_matter_only_when_needed() {
        assert_eq!(resolve_with(&[], None), Err(UsageError::NoDefault));
        assert_eq!(
            resolve_with(&["--data-dir", r"D:\d"], None),
            Err(UsageError::NoDefault)
        );
        let l = resolve_with(&["--profile-dir", r"D:\p"], None).unwrap();
        assert_eq!(l.layout.config_dir, PathBuf::from(r"D:\p"));
        let l = resolve_with(&["--config", r"D:\c.toml", "--data-dir", r"D:\d"], None).unwrap();
        assert_eq!(l.layout.config_dir, PathBuf::new());
    }

    #[test]
    fn command_line_3_3_the_same_folder_gives_the_same_instance() {
        let base = Some(r"C:\Local\Furler");
        assert_eq!(instance_suffix(r"c:\local\FURLER\", base), None);
        let a = instance_suffix(r"D:\Data", base).unwrap();
        assert_eq!(a.len(), 16);
        assert_eq!(instance_suffix(r"d:\data\", base), Some(a.clone()));
        assert_ne!(instance_suffix(r"D:\Data2", base), Some(a.clone()));
        assert_eq!(instance_suffix(r"D:\Data", None), Some(a));
    }

    #[test]
    fn command_line_1_11_a_canonical_path_on_a_share_is_not_local() {
        assert_eq!(plain_path(r"\\?\C:\a").as_deref(), Some(r"C:\a"));
        assert_eq!(plain_path(r"C:\a").as_deref(), Some(r"C:\a"));
        assert_eq!(plain_path(r"\\?\UNC\s\x"), None);
        assert_eq!(plain_path(r"\\s\x"), None);
    }

    #[test]
    fn command_line_3_3_missing_folders_are_appended_to_the_canonical_ancestor() {
        let canon = |p: &Path| (p == Path::new("/a")).then(|| PathBuf::from("/real"));
        assert_eq!(
            canonical_path(Path::new("/a/b/c"), &canon),
            PathBuf::from("/real/b/c")
        );
        assert_eq!(
            canonical_path(Path::new("/a"), &canon),
            PathBuf::from("/real")
        );
        assert_eq!(
            canonical_path(Path::new("/x/y"), &canon),
            PathBuf::from("/x/y")
        );
    }

    #[test]
    fn command_line_3_1_only_other_data_folders_get_a_suffix() {
        assert_eq!(object_name("Base", None), "Base");
        assert_eq!(object_name("Base", Some("0f")), "Base.0f");
    }

    #[test]
    fn command_line_3_4_the_tray_tip_names_the_folder_within_the_limit() {
        assert_eq!(tray_tip(None), "Furler");
        assert_eq!(tray_tip(Some("work")), "Furler - work");
        let long = "a".repeat(200);
        assert_eq!(tray_tip(Some(&long)).len(), 127);
        // 2 単位の文字は、途中で切らない。
        let wide = "😀".repeat(80);
        let tip = tray_tip(Some(&wide));
        assert_eq!(tip.encode_utf16().count(), 127);
    }

    #[test]
    fn command_line_5_1_the_help_lists_every_option() {
        for o in [
            "--config",
            "--profile-dir",
            "--data-dir",
            "--log-level",
            "--quit",
            "--version",
            "--help",
        ] {
            assert!(HELP_TEXT.contains(o), "{o}");
        }
    }
}
