//! 実行の計画（`actions/2.4`〜`2.6`、`3.2`〜`3.8`、`6.2`〜`6.4`）。
//!
//! 何を、どの引数で、どのディレクトリで実行するかを、実行の前に、すべて決める。 計画が失敗したら、何も実行しない。
//! `cmd.exe` を経由する組み立てをしない。

use super::Fs;
use super::args_policy::ArgsMethod;
use super::external::{AcceptedKinds, Accepts, ExternalApp, exe_exists, is_bare_name};
use super::lnk;
use super::quote::{
    CMD_COMMAND_LINE_MAX_UNITS, COMMAND_LINE_MAX_UNITS, argv_quote, cmd_meta_in, cmd_meta_in_typed,
    has_unclosed_quote, split_typed_args, utf16_len,
};
use super::runmode::RunInput;
use super::target::{AbsPath, Target};

/// 一度に実行できる対象の最大の数。
pub const MAX_TARGETS: usize = 10;

/// 実行の 1 段階。 `ShellExecuteExW` の 1 回の呼び出し。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchStep {
    /// 実行するファイル、フォルダー、コマンド名、URL。
    pub file: String,
    /// 引数（`lpParameters`）。
    pub params: Option<String>,
    /// 作業ディレクトリ。 空なら、指定しない。
    pub dir: String,
    /// 成功したときに、履歴へ通知するパス（実行の対象）。
    pub notify: Vec<AbsPath>,
    /// `file` が孤立したサロゲートを含む名前のとき、元の UTF-16（最後の成分）。
    pub exact: Option<Box<[u16]>>,
}

impl LaunchStep {
    /// 対象そのものを開く段階か（`file` が通知の対象と同じ）。 存在の確認と、索引からの削除の対象になる。
    #[must_use]
    pub fn opens_target(&self) -> bool {
        matches!(self.notify.as_slice(), [only] if only.as_str() == self.file)
    }
}

/// 実行の計画。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    /// 順に実行する段階。
    pub steps: Vec<LaunchStep>,
}

/// 計画の失敗（実行しない）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// 対象が最大の数を超えた。
    TooManyTargets {
        /// 最大の数。
        max: usize,
    },
    /// 1 件しか受け取れない外部アプリケーションに、複数の対象がある。
    MultipleNotAccepted,
    /// コマンド ラインが長すぎる。
    CommandLineTooLong,
    /// `cmd.exe` で解釈されるスクリプトに、メタ文字を含む対象がある。
    CmdMeta(char),
    /// この対象は、引数を受け取れない。
    ArgsNotSupported,
    /// 外部アプリケーションの実行ファイルが存在しない。
    ExternalMissing,
    /// 実行する対象がない。
    NothingToRun,
    /// 孤立したサロゲートを含む名前の対象は、文字列として渡せない（外部アプリケーション）。
    UnrepresentableName,
    /// 外部アプリケーションが受け付けない種類の対象がある（`actions/3.13`）。
    KindNotAccepted {
        /// その外部アプリケーションが受け付ける種類。
        accepts: AcceptedKinds,
    },
    /// 入力された引数の一部（`{N}`）に `"` があり、引用符なしでは差し込めない（`actions/6.16`）。
    TypedArgInvalid,
}

fn dir_of(path: &AbsPath) -> String {
    // 親のないパス（ドライブの根）は、パス自身を作業ディレクトリにする。
    path.parent().unwrap_or(path.as_str()).to_string()
}

/// 検索結果の対象を、関連付けで開く（要件 2.1〜2.6）。 対象ごとに 1 段階。
///
/// # Errors
/// 件数が 10 を超えると [`PlanError::TooManyTargets`]、対象がなければ [`PlanError::NothingToRun`]。
pub fn plan_open(targets: &[Target]) -> Result<LaunchPlan, PlanError> {
    if targets.is_empty() {
        return Err(PlanError::NothingToRun);
    }
    if targets.len() > MAX_TARGETS {
        return Err(PlanError::TooManyTargets { max: MAX_TARGETS });
    }
    let steps = targets
        .iter()
        .map(|t| LaunchStep {
            file: t.path.as_str().to_string(),
            params: None,
            dir: dir_of(&t.path),
            notify: vec![t.path.clone()],
            exact: t.exact.clone(),
        })
        .collect();
    Ok(LaunchPlan { steps })
}

/// Win32 が、実行ファイル名から取り除く、末尾の空白とドット（`run.bat.` は `run.bat`）。 判定の前に、取り除く。
fn trim_trailing_dots_and_spaces(exe: &str) -> &str {
    exe.trim_end_matches([' ', '.'])
}

/// `.bat` と `.cmd`。 引数を、すべて引用符で囲む（`force`）。
fn is_script(exe: &str) -> bool {
    let lower = trim_trailing_dots_and_spaces(exe).to_ascii_lowercase();
    lower.ends_with(".bat") || lower.ends_with(".cmd")
}

/// `cmd.exe` が、コマンド ラインを解釈する実行ファイルか。 スクリプトと、`cmd.exe`（`cmd` を含む）自体である。
/// `cmd.exe` を直接指定した定義でも、対象のパスの `&` などが、別のコマンドとして解釈されるため、同じ検査をする。
/// `cmd.exe` の引数は、`/c` のスイッチが引用符で囲まれると解釈されなくなるため、強制の引用は、`is_script` だけに使う。
/// `.lnk` は、実行先が `.bat` でありうる（連鎖したショートカットを含む）ため、安全側に、真とする（全体レビュー ACT-03）。
fn is_interpreted_by_cmd(exe: &str) -> bool {
    if is_script(exe) {
        return true;
    }
    let exe = trim_trailing_dots_and_spaces(exe);
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    if file.eq_ignore_ascii_case("cmd.exe") || file.eq_ignore_ascii_case("cmd") {
        return true;
    }
    // 絶対パスに解決できなかった名前（`App Paths` で解決される名前など）は、実体の拡張子が分からない。
    // `.exe` と `.com` と明示していない場合は、スクリプトでありうるとして、同じ検査をする。
    let lower = exe.to_ascii_lowercase();
    lower.ends_with(".lnk")
        || (is_bare_name(exe) && !(lower.ends_with(".exe") || lower.ends_with(".com")))
}

/// 引数の書式の要素が、入力された引数の指定（要素の全体）のとき、その指定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TypedRef {
    /// `{args}`: 入力の全体。
    All,
    /// `{N}`、`{N:raw}`: N 番目（1 から）の引数。 `raw` は、引用せずに差し込む。
    Nth { index: usize, raw: bool },
}

impl TypedRef {
    fn parse(fmt: &str) -> Option<Self> {
        if fmt == "{args}" {
            return Some(Self::All);
        }
        let inner = fmt.strip_prefix('{')?.strip_suffix('}')?;
        let (digit, raw) = match inner.split_once(':') {
            Some((digit, "raw")) => (digit, true),
            Some(_) => return None,
            None => (inner, false),
        };
        match digit.as_bytes() {
            [d @ b'1'..=b'9'] => Some(Self::Nth {
                index: usize::from(d - b'0'),
                raw,
            }),
            _ => None,
        }
    }
}

/// コマンド ラインの 1 つの部分。
enum Piece {
    /// 1 つの引数（必要なときに引用する）。
    Arg(String),
    /// 引用せず、そのまま差し込む。
    Raw(String),
}

/// 入力された引数（引数入力モード）の展開（`actions/6.15`、`6.16`）。
struct Typed {
    /// 前後の空白を除いた入力の全体。
    text: String,
    /// 入力を分けた引数。
    args: Vec<String>,
}

impl Typed {
    fn new(text: &str) -> Self {
        Self {
            text: text.trim().to_string(),
            args: split_typed_args(text),
        }
    }

    /// 指定の位置の部分。 該当する入力がなければ `None`（その要素を省く）。
    fn piece(&self, r: TypedRef, by_cmd: bool) -> Result<Option<Piece>, PlanError> {
        match r {
            TypedRef::All => Ok((!self.text.is_empty()).then(|| Piece::Raw(self.text.clone()))),
            TypedRef::Nth { index, raw } => {
                let Some(value) = self.args.get(index - 1) else {
                    return Ok(None);
                };
                if !raw {
                    // `cmd.exe` は、C ランタイムの `\"` を解釈せず、`"` で引用符の開閉を切り替える。 後続の引数の境界と、
                    // `, ; =` の保護が崩れるため、拒否する（全体レビュー ACT-02）。
                    if by_cmd && value.contains('"') {
                        return Err(PlanError::TypedArgInvalid);
                    }
                    return Ok(Some(Piece::Arg(value.clone())));
                }
                // `{N:raw}`: 引用符なしで差し込むと、`"` が、後ろの引数の区切りを壊す。 空の値は、差し込むものがない。
                if value.contains('"') {
                    return Err(PlanError::TypedArgInvalid);
                }
                Ok((!value.is_empty()).then(|| Piece::Raw(value.clone())))
            }
        }
    }
}

/// 外部アプリケーションに、対象を渡す（要件 3.2〜3.8）。 段階は 1 つ。 入力された引数はない。
///
/// # Errors
/// 実行ファイルがない、複数の対象を受け取れない、`.bat` と `.cmd` にメタ文字を含む対象がある、
/// コマンド ラインが長すぎる、のいずれか。
pub fn plan_external(
    app: &ExternalApp,
    targets: &[Target],
    fs: &dyn Fs,
) -> Result<LaunchPlan, PlanError> {
    plan_external_with_args(app, targets, "", fs)
}

/// 外部アプリケーションに、対象と、入力された引数を渡す（要件 6.11、6.15、6.16）。
/// 引数の書式の `{args}`、`{N}`、`{N:raw}` の位置に、入力を差し込む。 どれもなければ、入力を末尾に、入力のまま続ける。
///
/// # Errors
/// [`plan_external`] の失敗に加えて、入力に `cmd.exe` の特殊文字がある（実行ファイルが `cmd.exe` で解釈されるとき）、
/// `{N:raw}` の値に `"` がある（[`PlanError::TypedArgInvalid`]）。
pub fn plan_external_with_args(
    app: &ExternalApp,
    targets: &[Target],
    typed_text: &str,
    fs: &dyn Fs,
) -> Result<LaunchPlan, PlanError> {
    if !exe_exists(&app.exe, fs) {
        return Err(PlanError::ExternalMissing);
    }
    if targets.len() > MAX_TARGETS {
        return Err(PlanError::TooManyTargets { max: MAX_TARGETS });
    }
    // 置換済みのパスを渡すと、別の（存在しない）名前になる。
    if targets.iter().any(|t| t.exact.is_some()) {
        return Err(PlanError::UnrepresentableName);
    }
    match app.accepts {
        Accepts::None => {}
        Accepts::One if targets.len() > 1 => return Err(PlanError::MultipleNotAccepted),
        Accepts::One | Accepts::Many if targets.is_empty() => return Err(PlanError::NothingToRun),
        Accepts::One | Accepts::Many => {}
    }
    // 1 件でも受け付けない種類があれば、起動しない（一部だけを渡すと、意図と異なる起動になるため）。
    // 対象を受け取らない定義は、検査しない。
    if app.accepts != Accepts::None && targets.iter().any(|t| !app.kinds.accepts(t.kind)) {
        return Err(PlanError::KindNotAccepted { accepts: app.kinds });
    }
    let script = is_script(&app.exe);
    if is_interpreted_by_cmd(&app.exe)
        && let Some(c) = targets.iter().find_map(|t| cmd_meta_in(t.path.as_str()))
    {
        return Err(PlanError::CmdMeta(c));
    }
    let typed = Typed::new(typed_text);
    if is_interpreted_by_cmd(&app.exe)
        && let Some(c) = cmd_meta_in_typed(&typed.text)
    {
        return Err(PlanError::CmdMeta(c));
    }
    let by_cmd = is_interpreted_by_cmd(&app.exe);
    let mut pieces: Vec<Piece> = Vec::new();
    for (i, fmt) in app.args.iter().enumerate() {
        if let Some(r) = TypedRef::parse(fmt) {
            // `{args}` の後ろに要素が続くとき、閉じていない `"` は、後続の引数の境界を壊す（全体レビュー ACT-02）。
            if r == TypedRef::All && i + 1 < app.args.len() && has_unclosed_quote(&typed.text) {
                return Err(PlanError::TypedArgInvalid);
            }
            pieces.extend(typed.piece(r, by_cmd)?);
        } else if fmt == "{paths}" {
            pieces.extend(
                targets
                    .iter()
                    .map(|t| Piece::Arg(t.path.as_str().to_string())),
            );
        } else if let Some(first) = targets.first() {
            pieces.push(Piece::Arg(fmt.replace("{path}", first.path.as_str())));
        } else {
            pieces.push(Piece::Arg(fmt.clone()));
        }
    }
    // 書式に入力の指定がなければ、入力を、書式の後ろに、入力のまま続ける。
    if !app.args.iter().any(|f| TypedRef::parse(f).is_some()) {
        pieces.extend(typed.piece(TypedRef::All, by_cmd)?);
    }
    let params = pieces
        .iter()
        .map(|p| match p {
            Piece::Arg(a) => argv_quote(a, script),
            Piece::Raw(r) => r.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    let total = utf16_len(&argv_quote(&app.exe, false))
        + usize::from(!params.is_empty())
        + utf16_len(&params);
    // `cmd.exe` が解釈するコマンド ラインは、8,191 文字までである（`cmd` が「長すぎる」で失敗しても、
    // 起動は成功として扱われるため、事前に拒否する。 全体レビュー A13）。
    let limit = if is_interpreted_by_cmd(&app.exe) {
        CMD_COMMAND_LINE_MAX_UNITS
    } else {
        COMMAND_LINE_MAX_UNITS
    };
    if total > limit {
        return Err(PlanError::CommandLineTooLong);
    }
    let dir = app
        .dir
        .clone()
        .or_else(|| targets.first().map(|t| dir_of(&t.path)))
        .unwrap_or_default();
    Ok(LaunchPlan {
        steps: vec![LaunchStep {
            file: app.exe.clone(),
            params: (!params.is_empty()).then_some(params),
            dir,
            // 対象を渡さない定義（`Accepts::None`）は、履歴に加算しない（全体レビュー A11）。
            notify: if app.accepts == Accepts::None {
                Vec::new()
            } else {
                targets.iter().map(|t| t.path.clone()).collect()
            },
            exact: None,
        }],
    })
}

/// `.lnk` の実行先が、`cmd.exe` で解釈されうるか。 実行先を特定できないときも、真とする（安全側）。
/// 実機（PoC-19 の `--lnkbat`）で、実行先が `.bat` と `cmd.exe` のショートカットは、引数の `&` の後ろを実行した。
/// 固定ドライブでないショートカットは、読み取りで待たされうるため、読まずに真とする。
fn lnk_may_reach_cmd(path: &str, fs: &dyn Fs) -> bool {
    if !fs.on_fixed_drive(path) {
        return true;
    }
    fs.read_prefix(path, lnk::LNK_READ_LIMIT)
        .and_then(|bytes| lnk::local_target(&bytes))
        .is_none_or(|target| is_interpreted_by_cmd(&target))
}

/// 引数つきで実行する（要件 6.2〜6.4、6.9〜6.11）。 `method` は、対象の拡張子の方法（`ArgsPolicy::methods_of` の 1 件）。
///
/// - `Open`: 引数は、入力のまま、別の引数として渡す（対象のパスと混ざらない）。 ただし、実行先が `cmd.exe` で解釈されうる `.lnk` は、
///   入力の特殊文字を拒否する。
/// - `Cmd`: `Open` と同じ。 ただし、対象のパスと入力に、`cmd.exe` の特殊文字があれば、実行しない。 コマンド ラインは 8,191 文字まで。
/// - `External`: 外部アプリケーションの書式で起動する。 入力は、書式の指定の位置、または末尾に、差し込む。
///
/// # Errors
/// 特殊文字は [`PlanError::CmdMeta`]、コマンド ラインが長すぎるときは [`PlanError::CommandLineTooLong`]、
/// 外部アプリケーションの失敗は [`plan_external_with_args`] と同じ。
pub fn plan_args(
    method: &ArgsMethod,
    target: &Target,
    args: &str,
    fs: &dyn Fs,
) -> Result<LaunchPlan, PlanError> {
    let limit = match method {
        ArgsMethod::External(app) => {
            return plan_external_with_args(app, std::slice::from_ref(target), args, fs);
        }
        ArgsMethod::Open => {
            // `.lnk` の実行先が `cmd.exe` で解釈されると、引数の特殊文字が実行される。 特殊文字があるときだけ、実行先を読む。
            if let Some(c) = cmd_meta_in_typed(args)
                && target
                    .path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                && lnk_may_reach_cmd(target.path.as_str(), fs)
            {
                return Err(PlanError::CmdMeta(c));
            }
            COMMAND_LINE_MAX_UNITS
        }
        ArgsMethod::Cmd => {
            let meta = cmd_meta_in(target.path.as_str()).or_else(|| cmd_meta_in_typed(args));
            if let Some(c) = meta {
                return Err(PlanError::CmdMeta(c));
            }
            CMD_COMMAND_LINE_MAX_UNITS
        }
    };
    let total = utf16_len(&argv_quote(target.path.as_str(), false))
        + usize::from(!args.is_empty())
        + utf16_len(args);
    if total > limit {
        return Err(PlanError::CommandLineTooLong);
    }
    Ok(LaunchPlan {
        steps: vec![LaunchStep {
            file: target.path.as_str().to_string(),
            params: (!args.is_empty()).then(|| args.to_string()),
            dir: dir_of(&target.path),
            notify: vec![target.path.clone()],
            exact: target.exact.clone(),
        }],
    })
}

/// 実行モードの入力を実行する（要件 4.1、4.5）。 作業ディレクトリは、プロファイル フォルダー。 履歴に通知しない。
#[must_use]
pub fn plan_run(input: &RunInput, profile_dir: &str) -> LaunchPlan {
    LaunchPlan {
        steps: vec![LaunchStep {
            file: input.target.clone(),
            params: (!input.params.is_empty()).then(|| input.params.clone()),
            dir: profile_dir.to_string(),
            notify: Vec::new(),
            exact: None,
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::super::quote::split_command_line;
    use super::*;
    use crate::actions::target::TargetKind;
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

    fn fs() -> SetFs {
        SetFs(
            [
                "C:\\Prog\\ed.exe".to_string(),
                "C:\\Prog\\run.bat".to_string(),
            ]
            .into_iter()
            .collect(),
        )
    }

    fn t(p: &str) -> Target {
        Target::new(p).unwrap()
    }

    fn app(exe: &str, args: &[&str]) -> ExternalApp {
        let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        ExternalApp {
            name: "X".into(),
            exe: exe.into(),
            accepts: super::super::external::accepts_of(&args),
            args,
            dir: None,
            kinds: AcceptedKinds::Any,
        }
    }

    fn params_of(a: &ExternalApp, typed: &str) -> Option<String> {
        let plan = plan_external_with_args(a, &[t("C:\\d\\a b.txt")], typed, &fs()).unwrap();
        plan.steps[0].params.clone()
    }

    /// 入力の指定がない書式は、入力を末尾に、入力のまま続ける（actions/6.15）。
    #[test]
    fn actions_6_15_typed_arguments_follow_the_format_when_no_placeholder_is_given() {
        let a = app("C:\\Prog\\ed.exe", &["{path}"]);
        assert_eq!(params_of(&a, ""), Some(r#""C:\d\a b.txt""#.into()));
        assert_eq!(
            params_of(&a, r#"-x "a b""#),
            Some(r#""C:\d\a b.txt" -x "a b""#.into())
        );
        // 前後の空白は除く。 空白だけの入力は、空と同じ。
        assert_eq!(params_of(&a, "  -x  "), Some(r#""C:\d\a b.txt" -x"#.into()));
        assert_eq!(params_of(&a, "   "), Some(r#""C:\d\a b.txt""#.into()));
        // 対象を受け取らない定義にも、入力は続く。
        let none = app("C:\\Prog\\ed.exe", &["-v"]);
        assert_eq!(params_of(&none, "z"), Some("-v z".into()));
        // 引数入力モードを使わない実行（plan_external）は、入力が空。
        let plan = plan_external(&a, &[t("C:\\d\\a b.txt")], &fs()).unwrap();
        assert_eq!(plan.steps[0].params, params_of(&a, ""));
    }

    /// `{args}` は、入力の全体を、その位置に、そのまま差し込む（actions/6.15）。
    #[test]
    fn actions_6_15_args_placeholder_inserts_the_whole_input_where_written() {
        let a = app("C:\\Prog\\ed.exe", &["{args}", "--", "{path}"]);
        assert_eq!(
            params_of(&a, r#"-x "a b""#),
            Some(r#"-x "a b" -- "C:\d\a b.txt""#.into())
        );
        // 入力が空なら、要素を省く。 末尾には、続けない（指定があるため）。
        assert_eq!(params_of(&a, ""), Some(r#"-- "C:\d\a b.txt""#.into()));
        // 要素の一部に書いたときは、通常の文字（未知の波括弧と同じ）。 入力は、末尾に続く。
        let part = app("C:\\Prog\\ed.exe", &["--o={args}"]);
        assert_eq!(params_of(&part, "z"), Some("--o={args} z".into()));
    }

    /// `{N}` は必要なときだけ引用する 1 つの引数、`{N:raw}` は引用符なし（config-redesign/8.1、8.2）。
    #[test]
    fn actions_6_16_numbered_placeholders_insert_the_nth_typed_argument() {
        let mixed = app("C:\\Prog\\ed.exe", &["{1}", "{path}", "{2}"]);
        assert_eq!(
            params_of(&mixed, r#"-R "a b""#),
            Some(r#"-R "C:\d\a b.txt" "a b""#.into())
        );
        // `{1:raw}` は、引用符を付けない（空白は、起動されたプログラムが分ける）。 `{1}` は、1 つの引数にする。
        let one = app("C:\\Prog\\ed.exe", &["vim", "{1:raw}"]);
        assert_eq!(
            params_of(&one, r#""vim: mode""#),
            Some("vim vim: mode".into())
        );
        let quoted = app("C:\\Prog\\ed.exe", &["vim", "{1}"]);
        assert_eq!(
            params_of(&quoted, r#""vim: mode""#),
            Some(r#"vim "vim: mode""#.into())
        );
        // 空白のない値には、引用符を付けない。 空の引数は、`{N}` では残り、`{N:raw}` では省く。
        assert_eq!(params_of(&quoted, "x"), Some("vim x".into()));
        assert_eq!(params_of(&quoted, r#""""#), Some(r#"vim """#.into()));
        assert_eq!(params_of(&one, r#""""#), Some("vim".into()));
        // N 番目がなければ、その要素を省く。 入力が空でも同じ。
        let three = app("C:\\Prog\\ed.exe", &["{1}", "{2}", "{3}"]);
        assert_eq!(params_of(&three, "a"), Some("a".into()));
        assert_eq!(params_of(&three, ""), None);
        // N は 1〜9。 範囲外、未知の修飾は、通常の文字（入力は、末尾に続く）。
        for fmt in ["{0}", "{10}", "{01}", "{1:quote}", "{1:Raw}", "{a}"] {
            let lit = app("C:\\Prog\\ed.exe", &[fmt]);
            assert_eq!(params_of(&lit, "z"), Some(format!("{fmt} z")), "{fmt}");
        }
        let nine = app("C:\\Prog\\ed.exe", &["{9}"]);
        assert_eq!(
            params_of(&nine, "1 2 3 4 5 6 7 8 nine"),
            Some("nine".into())
        );
    }

    /// `{N:raw}` の値に `"` があるとき、引用符なしでは差し込めない（actions/6.16）。
    #[test]
    fn actions_6_16_a_quote_in_a_raw_value_is_rejected() {
        let raw = app("C:\\Prog\\ed.exe", &["{1:raw}"]);
        let err = plan_external_with_args(&raw, &[t("C:\\d\\a.txt")], r#"a\"b"#, &fs());
        assert_eq!(err, Err(PlanError::TypedArgInvalid));
        // `{N}` と、`{args}` は、`"` を含められる。
        let quoted = app("C:\\Prog\\ed.exe", &["{1}"]);
        assert_eq!(params_of(&quoted, r#"a\"b"#), Some(r#""a\"b""#.into()));
        let all = app("C:\\Prog\\ed.exe", &["{args}"]);
        assert_eq!(params_of(&all, r#""a b""#), Some(r#""a b""#.into()));
    }

    /// `cmd.exe` が解釈する実行ファイルは、入力の特殊文字を拒否する（actions/6.10、6.11）。
    #[test]
    fn actions_6_10_typed_arguments_are_checked_for_cmd_interpreted_executables() {
        let bat = app("C:\\Prog\\run.bat", &["{path}"]);
        let target = [t("C:\\d\\a.txt")];
        assert_eq!(
            plan_external_with_args(&bat, &target, "x&y", &fs()),
            Err(PlanError::CmdMeta('&'))
        );
        // 対にならない `"` と、`( ) @` は、拒否しない。 引用符の中の特殊文字は、拒否する。
        for ok in [r#"a "b c""#, r#"a "b"#, "( ) @ , ; ="] {
            assert!(
                plan_external_with_args(&bat, &target, ok, &fs()).is_ok(),
                "{ok}"
            );
        }
        assert_eq!(
            plan_external_with_args(&bat, &target, r#""a&b""#, &fs()),
            Err(PlanError::CmdMeta('&'))
        );
        // 実行ファイルが `cmd.exe` で解釈されないときは、検査しない（`&` は、そのまま渡る）。
        let exe = app("C:\\Prog\\ed.exe", &["{path}"]);
        assert!(plan_external_with_args(&exe, &target, "x&y", &fs()).is_ok());
    }

    /// 全体レビュー ACT-02: `{args}` の後ろに要素が続くとき、閉じていない `"` は、後続の引数の境界を壊すため、拒否する。
    /// 後ろに要素がなければ、末尾までを 1 つにまとめるだけなので、そのまま渡す。
    #[test]
    fn actions_6_16_an_unclosed_quote_in_args_is_rejected_when_elements_follow() {
        let followed = app("C:\\Prog\\ed.exe", &["{args}", "--", "{path}"]);
        let target = [t("C:\\d\\a.txt")];
        assert_eq!(
            plan_external_with_args(&followed, &target, r#"-c "echo hi"#, &fs()),
            Err(PlanError::TypedArgInvalid)
        );
        assert!(plan_external_with_args(&followed, &target, r#"-c "echo hi""#, &fs()).is_ok());
        // `\"` は、引用符の文字（閉じていない引用ではない）。
        assert!(plan_external_with_args(&followed, &target, r#"a\"b"#, &fs()).is_ok());
        // 後ろに要素がない `{args}` は、そのまま渡す。
        let last = app("C:\\Prog\\ed.exe", &["{path}", "{args}"]);
        assert!(plan_external_with_args(&last, &target, r#"-c "echo hi"#, &fs()).is_ok());
        // 書式に入力の指定がなく、末尾に続ける場合も、そのまま渡す。
        let plain = app("C:\\Prog\\ed.exe", &["{path}"]);
        assert!(plan_external_with_args(&plain, &target, r#"-c "echo hi"#, &fs()).is_ok());
    }

    /// 全体レビュー ACT-02: `cmd.exe` が解釈する実行ファイルでは、`{N}` の値の `"` を拒否する
    /// （`cmd.exe` は、C ランタイムの `\"` を解釈せず、引用符の開閉が崩れる）。 それ以外の実行ファイルは、`\"` で渡す。
    #[test]
    fn actions_6_16_a_quote_in_a_quoted_value_is_rejected_for_cmd_executables() {
        let target = [t("C:\\d\\a.txt")];
        let bat = app("C:\\Prog\\run.bat", &["{1}", "{path}"]);
        assert_eq!(
            plan_external_with_args(&bat, &target, r#"a\"b"#, &fs()),
            Err(PlanError::TypedArgInvalid)
        );
        assert!(plan_external_with_args(&bat, &target, "a b", &fs()).is_ok());
        let exe = app("C:\\Prog\\ed.exe", &["{1}"]);
        assert!(plan_external_with_args(&exe, &target, r#"a\"b"#, &fs()).is_ok());
    }

    /// 全体レビュー ACT-03: 改行、末尾の空白とドットのある実行ファイル、`.lnk` の実行ファイルも、`cmd.exe` の検査の対象にする。
    #[test]
    fn actions_6_10_cmd_checks_cover_newlines_trailing_dots_and_lnk_executables() {
        let odd_fs = || {
            SetFs(
                [
                    "C:\\Prog\\run.bat.",
                    "C:\\Prog\\run.bat ",
                    "C:\\Prog\\run.cmd. .",
                    "C:\\Prog\\CMD.EXE.", // check_win_api: allow（試験の入力）
                    "C:\\Prog\\tool.lnk",
                    "C:\\Prog\\ed.exe.",
                    "C:\\Prog\\run.bat",
                ]
                .into_iter()
                .map(str::to_string)
                .collect(),
            )
        };
        let target = [t("C:\\d\\a.txt")];
        let bat = app("C:\\Prog\\run.bat", &["{path}"]);
        for nl in ["a\nb", "a\rb"] {
            assert!(
                matches!(
                    plan_external_with_args(&bat, &target, nl, &odd_fs()),
                    Err(PlanError::CmdMeta(_))
                ),
                "{nl:?}"
            );
        }
        // Win32 は、実行ファイル名の末尾の空白とドットを取り除く（`run.bat.` は `run.bat`）。
        for exe in [
            "C:\\Prog\\run.bat.",
            "C:\\Prog\\run.bat ",
            "C:\\Prog\\run.cmd. .",
            "C:\\Prog\\CMD.EXE.", // check_win_api: allow（試験の入力）
        ] {
            let a = app(exe, &["{path}"]);
            assert_eq!(
                plan_external_with_args(&a, &target, "x&y", &odd_fs()),
                Err(PlanError::CmdMeta('&')),
                "{exe}"
            );
        }
        // `.lnk` の実行ファイルは、実行先が分からないため、`cmd.exe` が解釈するものとして検査する。
        let lnk = app("C:\\Prog\\tool.lnk", &["{path}"]);
        assert_eq!(
            plan_external_with_args(&lnk, &target, "x&y", &odd_fs()),
            Err(PlanError::CmdMeta('&'))
        );
        // `.exe` は、そのまま。
        let exe = app("C:\\Prog\\ed.exe.", &["{path}"]);
        assert!(plan_external_with_args(&exe, &target, "x&y", &odd_fs()).is_ok());
    }

    /// 入力の分だけ、コマンド ラインの長さの上限を超える（actions/3.6）。
    #[test]
    fn actions_6_15_typed_arguments_count_toward_the_command_line_limit() {
        let a = app("C:\\Prog\\ed.exe", &["{path}"]);
        let long = "x".repeat(COMMAND_LINE_MAX_UNITS);
        assert_eq!(
            plan_external_with_args(&a, &[t("C:\\d\\a.txt")], &long, &fs()),
            Err(PlanError::CommandLineTooLong)
        );
    }

    /// `.lnk` を読める試験用のファイル システム。 `reads` に、読んだ回数を残す。
    struct LnkFs {
        bytes: Option<Vec<u8>>,
        fixed: bool,
        reads: std::cell::Cell<u32>,
    }

    impl LnkFs {
        /// `LinkInfo` の `LocalBasePath` が `to` の `.lnk`。 フラグは `HasLinkInfo`（ビット 1）だけ。
        fn to(to: &str) -> Self {
            let sample = crate::actions::lnk::tests::sample(1 << 1, &[], to.as_bytes(), None);
            Self::with(Some(sample))
        }

        fn with(bytes: Option<Vec<u8>>) -> Self {
            Self {
                bytes,
                fixed: true,
                reads: std::cell::Cell::new(0),
            }
        }
    }

    impl Fs for LnkFs {
        fn exists(&self, _: &str) -> bool {
            true
        }

        fn is_dir(&self, _: &str) -> bool {
            false
        }

        fn exists_exact(&self, _: &str, _: &[u16]) -> bool {
            true
        }

        fn read_prefix(&self, _: &str, _: usize) -> Option<Vec<u8>> {
            self.reads.set(self.reads.get() + 1);
            self.bytes.clone()
        }

        fn on_fixed_drive(&self, _: &str) -> bool {
            self.fixed
        }
    }

    fn open_lnk(args: &str, fs: &LnkFs) -> Result<LaunchPlan, PlanError> {
        plan_args(&ArgsMethod::Open, &t("C:\\d\\a.lnk"), args, fs)
    }

    /// 実行先が `cmd.exe` で解釈される `.lnk` は、`open` でも、特殊文字を含む引数を拒否する（actions/6.10）。
    #[test]
    fn actions_6_10_a_shortcut_to_a_batch_file_or_cmd_rejects_special_characters() {
        for to in [
            "C:\\tools\\run.bat",
            "C:\\tools\\RUN.CMD",
            "C:\\Windows\\System32\\cmd.exe", // check_win_api: allow（試験の入力）
            "C:\\Windows\\System32\\CMD.EXE", // check_win_api: allow（試験の入力）
        ] {
            let fs = LnkFs::to(to);
            assert_eq!(open_lnk("x&y", &fs), Err(PlanError::CmdMeta('&')), "{to}");
            assert_eq!(open_lnk("%X%", &fs), Err(PlanError::CmdMeta('%')), "{to}");
        }
    }

    /// 実行先が `cmd.exe` で解釈されない `.lnk` には、引数を、そのまま渡す（URL の `&` など。 actions/6.3、6.10）。
    #[test]
    fn actions_6_3_a_shortcut_to_a_program_passes_special_characters_verbatim() {
        let fs = LnkFs::to("C:\\Program Files\\Browser\\browser.exe");
        let plan = open_lnk("http://x/?a=1&b=%20", &fs).unwrap();
        assert_eq!(plan.steps[0].params.as_deref(), Some("http://x/?a=1&b=%20"));
        assert_eq!(plan.steps[0].file, "C:\\d\\a.lnk");
    }

    /// 実行先を特定できない `.lnk` と、固定ドライブにない `.lnk` は、特殊文字を拒否する（安全側。 actions/6.10）。
    #[test]
    fn actions_6_10_a_shortcut_with_an_unknown_target_rejects_special_characters() {
        // 読めない。
        let unreadable = LnkFs::with(None);
        assert_eq!(open_lnk("x&y", &unreadable), Err(PlanError::CmdMeta('&')));
        // `LinkInfo` がない（IDList だけの `.lnk`）。
        let no_info = LnkFs::with(Some(crate::actions::lnk::tests::sample(0, &[], b"", None)));
        assert_eq!(open_lnk("x|y", &no_info), Err(PlanError::CmdMeta('|')));
        // 固定ドライブでなければ、読まずに拒否する。
        let mut remote = LnkFs::to("C:\\tools\\app.exe");
        remote.fixed = false;
        assert_eq!(open_lnk("x&y", &remote), Err(PlanError::CmdMeta('&')));
        assert_eq!(remote.reads.get(), 0);
    }

    /// 特殊文字がない入力と、`.lnk` でない対象は、ファイルを読まない。
    #[test]
    fn actions_6_3_a_shortcut_is_read_only_when_the_arguments_have_special_characters() {
        let fs = LnkFs::to("C:\\tools\\run.bat");
        assert!(open_lnk("a \"b c\" ( @", &fs).is_ok());
        assert!(open_lnk("", &fs).is_ok());
        assert!(plan_args(&ArgsMethod::Open, &t("C:\\d\\a.exe"), "x&y", &fs).is_ok());
        assert_eq!(fs.reads.get(), 0);
        // 拡張子の大文字小文字は、区別しない。
        assert_eq!(
            plan_args(&ArgsMethod::Open, &t("C:\\d\\a.LNK"), "x&y", &fs),
            Err(PlanError::CmdMeta('&'))
        );
        assert_eq!(fs.reads.get(), 1);
    }

    /// 対象を渡さない定義は履歴に通知せず、対象の数と、`cmd.exe` 経由の長さの上限を、実行の前に確かめる（全体レビュー A11〜A13）。
    #[test]
    fn actions_3_6_external_apps_respect_the_notify_target_count_and_cmd_length_limits() {
        let fs = SetFs(
            ["C:\\e.exe".to_string(), "C:\\s.cmd".to_string()]
                .into_iter()
                .collect(),
        );
        let none =
            plan_external(&app("C:\\e.exe", &["--flag"]), &[t("C:\\d\\a.txt")], &fs).unwrap();
        assert!(none.steps[0].notify.is_empty(), "A11");
        let many: Vec<Target> = (0..=MAX_TARGETS)
            .map(|i| t(&format!("C:\\d\\f{i}")))
            .collect();
        assert_eq!(
            plan_external(&app("C:\\e.exe", &["{paths}"]), &many, &fs),
            Err(PlanError::TooManyTargets { max: MAX_TARGETS }),
            "A12"
        );
        let long = t(&format!("C:\\d\\{}", "a".repeat(9_000)));
        assert_eq!(
            plan_external(
                &app("C:\\s.cmd", &["{path}"]),
                std::slice::from_ref(&long),
                &fs
            ),
            Err(PlanError::CommandLineTooLong),
            "A13: コマンド インタープリター経由は 8,191 文字まで"
        );
        assert!(plan_external(&app("C:\\e.exe", &["{path}"]), &[long], &fs).is_ok());
    }

    #[test]
    fn actions_2_5_open_makes_one_step_per_target_with_the_parent_as_working_directory() {
        let plan = plan_open(&[t("C:\\a\\b.txt"), t("D:\\"), t("C:\\x")]).unwrap();
        assert_eq!(plan.steps.len(), 3);
        assert_eq!(plan.steps[0].file, "C:\\a\\b.txt");
        assert_eq!(plan.steps[0].dir, "C:\\a");
        assert_eq!(plan.steps[0].params, None);
        assert_eq!(plan.steps[1].dir, "D:\\", "親のないパスは、自身");
        assert_eq!(plan.steps[2].dir, "C:\\");
        assert!(plan.steps.iter().all(LaunchStep::opens_target));
    }

    #[test]
    fn actions_2_6_ten_targets_run_and_eleven_do_not() {
        let ten: Vec<Target> = (0..10).map(|i| t(&format!("C:\\f{i}"))).collect();
        assert!(plan_open(&ten).is_ok());
        let eleven: Vec<Target> = (0..11).map(|i| t(&format!("C:\\f{i}"))).collect();
        assert_eq!(
            plan_open(&eleven).unwrap_err(),
            PlanError::TooManyTargets { max: 10 }
        );
        assert_eq!(plan_open(&[]).unwrap_err(), PlanError::NothingToRun);
    }

    #[test]
    fn actions_3_2_path_placeholder_is_one_argument_and_the_working_directory_defaults_to_the_first_parent()
     {
        let a = app("C:\\Prog\\ed.exe", &["-m", "{path}"]);
        let plan = plan_external(&a, &[t("C:\\d\\my file&1.txt")], &fs()).unwrap();
        let step = &plan.steps[0];
        assert_eq!(step.file, "C:\\Prog\\ed.exe");
        assert_eq!(step.dir, "C:\\d");
        assert_eq!(
            split_command_line(step.params.as_deref().unwrap()),
            vec!["-m", "C:\\d\\my file&1.txt"]
        );
        assert_eq!(step.notify.len(), 1);
        assert!(!step.opens_target());
        let with_dir = ExternalApp {
            dir: Some("C:\\work".into()),
            ..a
        };
        assert_eq!(
            plan_external(&with_dir, &[t("C:\\d\\f")], &fs())
                .unwrap()
                .steps[0]
                .dir,
            "C:\\work"
        );
    }

    #[test]
    fn actions_3_3_paths_placeholder_expands_every_target_as_its_own_argument() {
        let a = app("C:\\Prog\\ed.exe", &["--open", "{paths}", "--end"]);
        let targets = [t("C:\\a b\\1.txt"), t("C:\\c\\2 & 3.txt")];
        let step = &plan_external(&a, &targets, &fs()).unwrap().steps[0];
        assert_eq!(
            split_command_line(step.params.as_deref().unwrap()),
            vec!["--open", "C:\\a b\\1.txt", "C:\\c\\2 & 3.txt", "--end"]
        );
        assert_eq!(step.notify.len(), 2);
    }

    #[test]
    fn actions_3_4_a_single_path_application_refuses_multiple_targets() {
        let a = app("C:\\Prog\\ed.exe", &["{path}"]);
        assert_eq!(
            plan_external(&a, &[t("C:\\a"), t("C:\\b")], &fs()).unwrap_err(),
            PlanError::MultipleNotAccepted
        );
        assert_eq!(
            plan_external(&a, &[], &fs()).unwrap_err(),
            PlanError::NothingToRun
        );
        // 対象を受け取らない外部アプリケーションは、対象がなくても起動する。
        let none = app("C:\\Prog\\ed.exe", &["--new"]);
        let plan = plan_external(&none, &[], &fs()).unwrap();
        assert_eq!(plan.steps[0].params.as_deref(), Some("--new"));
        assert_eq!(plan.steps[0].dir, "");
    }

    #[test]
    fn actions_3_8_scripts_refuse_cmd_metacharacters_and_force_quote_other_arguments() {
        let a = app("C:\\Prog\\run.bat", &["{path}", "x,y"]);
        for bad in [
            "C:\\a&b",
            "C:\\a|b",
            "C:\\a%PATH%",
            "C:\\a!b",
            "C:\\a^b",
            "C:\\(a)",
            "C:\\a@b",
            "C:\\a<b",
            "C:\\a>b",
        ] {
            assert!(
                matches!(
                    plan_external(&a, &[t(bad)], &fs()),
                    Err(PlanError::CmdMeta(_))
                ),
                "{bad}"
            );
        }
        let ok = plan_external(&a, &[t("C:\\my dir\\a=b;c,d.txt")], &fs()).unwrap();
        // `.bat` は、すべての引数を引用符で囲む（`,` `;` `=` が区切りになるため）。
        assert_eq!(
            ok.steps[0].params.as_deref(),
            Some("\"C:\\my dir\\a=b;c,d.txt\" \"x,y\"")
        );
        // `.exe` は、メタ文字を含む対象も、引数 1 つとして渡す。
        let exe = app("C:\\Prog\\ed.exe", &["{path}"]);
        assert!(plan_external(&exe, &[t("C:\\a&b|c")], &fs()).is_ok());
        let cmd = app("C:\\Prog\\run.CMD", &["{path}"]);
        let fs2 = SetFs(["C:\\Prog\\run.CMD".to_string()].into_iter().collect());
        assert!(matches!(
            plan_external(&cmd, &[t("C:\\a&b")], &fs2),
            Err(PlanError::CmdMeta('&'))
        ));
    }

    /// 孤立したサロゲートを含む名前の対象は、置換した文字列を渡さず、外部アプリケーションへの実行を拒否する（全体レビュー A2）。
    #[test]
    fn actions_3_4_a_lone_surrogate_name_is_not_passed_to_an_external_application() {
        let a = app("C:\\e.exe", &["{path}"]);
        let fs = SetFs(["C:\\e.exe".to_string()].into_iter().collect());
        let mut target = t("C:\\d\\a\u{FFFD}");
        target.exact = Some(vec![0x61, 0xD800].into_boxed_slice());
        assert_eq!(
            plan_external(&a, &[target], &fs),
            Err(PlanError::UnrepresentableName)
        );
    }

    /// `cmd.exe` を実行ファイルにした定義も、`.bat` と同じく、メタ文字を含む対象を拒否する（全体レビュー A3）。
    #[test]
    fn actions_3_8_cmd_exe_as_the_executable_refuses_cmd_metacharacters() {
        for exe in [
            "C:\\Windows\\System32\\cmd.exe", // check_win_api: allow（試験の入力） // check_win_api: allow
            "C:\\WINDOWS\\SYSTEM32\\CMD.EXE", // check_win_api: allow
            "C:/Windows/System32/cmd.exe",    // check_win_api: allow
            "cmd.exe",                        // check_win_api: allow
            "cmd",
        ] {
            let a = app(exe, &["/c", "{path}"]); // check_win_api: allow
            let fs = SetFs([exe.to_string()].into_iter().collect());
            assert_eq!(
                plan_external(&a, &[t("C:\\d\\a&calc.exe")], &fs),
                Err(PlanError::CmdMeta('&')),
                "{exe}"
            );
            // メタ文字がなければ実行でき、`/c` は引用符で囲まない（スイッチとして解釈されなくなるため）。
            let ok = plan_external(&a, &[t("C:\\d\\a.txt")], &fs).unwrap();
            assert_eq!(
                ok.steps[0].params.as_deref(),
                Some("/c C:\\d\\a.txt"),
                "{exe}"
            );
        }
        // 名前に `cmd` を含むだけの別のプログラムは、対象にしない。
        let other = app("C:\\Prog\\mycmd.exe", &["{path}"]); // check_win_api: allow
        let fs = SetFs(["C:\\Prog\\mycmd.exe".to_string()].into_iter().collect()); // check_win_api: allow
        assert!(plan_external(&other, &[t("C:\\a&b")], &fs).is_ok());
    }

    /// 名前だけで、絶対パスに解決できなかった実行ファイルは、スクリプトでありうるとして、メタ文字を拒否する
    /// （全体レビュー A4）。 `.exe` と `.com` を明示した名前は、対象にしない。
    #[test]
    fn actions_3_11_an_unresolved_bare_name_without_exe_or_com_refuses_cmd_metacharacters() {
        for exe in ["mytool", "chrome", "tool.cmd"] {
            let a = app(exe, &["{path}"]);
            assert_eq!(
                plan_external(&a, &[t("C:\\d\\a&calc.txt")], &fs()),
                Err(PlanError::CmdMeta('&')),
                "{exe}"
            );
        }
        let installed = SetFs(["C:\\Tools\\mytool.exe".to_string()].into_iter().collect());
        for exe in ["notepad.exe", "C:\\Tools\\mytool.exe", "tool.com"] {
            let a = app(exe, &["{path}"]);
            assert!(
                plan_external(&a, &[t("C:\\d\\a&calc.txt")], &installed).is_ok(),
                "{exe}"
            );
        }
    }

    #[test]
    fn actions_3_6_command_line_length_limit_is_checked_before_running() {
        let a = app("C:\\Prog\\ed.exe", &["{paths}"]);
        let long = |n: usize| t(&format!("C:\\{}", "a".repeat(n)));
        // 実行ファイルのパス（引用符なしで 14 文字）と、区切りの空白 1 文字を含めて、上限ちょうど。
        let exe_len = "C:\\Prog\\ed.exe".len();
        let room = COMMAND_LINE_MAX_UNITS - exe_len - 1;
        assert!(plan_external(&a, &[long(room - 3)], &fs()).is_ok());
        assert_eq!(
            plan_external(&a, &[long(room - 2)], &fs()).unwrap_err(),
            PlanError::CommandLineTooLong
        );
        // 複数の対象の合計。
        let many: Vec<Target> = (0..10).map(|_| long(3_300)).collect();
        assert_eq!(
            plan_external(&a, &many, &fs()).unwrap_err(),
            PlanError::CommandLineTooLong
        );
    }

    #[test]
    fn actions_3_10_a_missing_executable_is_refused_at_planning_time() {
        let a = app("C:\\Prog\\gone.exe", &["{path}"]);
        assert_eq!(
            plan_external(&a, &[t("C:\\a")], &fs()).unwrap_err(),
            PlanError::ExternalMissing
        );
        assert!(plan_external(&app("notepad.exe", &["{path}"]), &[t("C:\\a")], &fs()).is_ok());
    }

    /// `Open`: 入力のまま、別の引数として渡す。 通知は対象だけ（actions/6.2、6.3、6.9）。
    #[test]
    fn actions_6_3_open_passes_the_arguments_verbatim() {
        for ok in [
            "C:\\Tools\\a.exe",
            "C:\\Tools\\a.EXE",
            "C:\\Tools\\a.com",
            // `.lnk` は、実行先で扱いが変わる（別の試験）。
        ] {
            let plan =
                plan_args(&ArgsMethod::Open, &t(ok), "  --x \"a b\" & %PATH% ", &fs()).unwrap();
            assert_eq!(
                plan.steps[0].params.as_deref(),
                Some("  --x \"a b\" & %PATH% "),
                "引数は入力のまま"
            );
            assert_eq!(plan.steps[0].dir, "C:\\Tools");
            assert_eq!(plan.steps[0].file, ok);
            assert_eq!(plan.steps[0].notify.len(), 1, "通知は対象だけ");
        }
        let empty = plan_args(&ArgsMethod::Open, &t("C:\\a.exe"), "", &fs()).unwrap();
        assert_eq!(empty.steps[0].params, None);
    }

    /// `Cmd`: 特殊文字を含む対象のパスと入力を拒否し、それ以外は `Open` と同じ（actions/6.10）。
    #[test]
    fn actions_6_10_cmd_rejects_special_characters_in_the_path_and_the_arguments() {
        let plan = plan_args(
            &ArgsMethod::Cmd,
            &t("C:\\Tools\\a.bat"),
            "x \"a b\" ( @",
            &fs(),
        )
        .unwrap();
        assert_eq!(plan.steps[0].params.as_deref(), Some("x \"a b\" ( @"));
        assert_eq!(plan.steps[0].file, "C:\\Tools\\a.bat");
        assert_eq!(plan.steps[0].dir, "C:\\Tools");
        assert_eq!(plan.steps[0].notify.len(), 1);
        for (path, args, want) in [
            ("C:\\a&b.bat", "x", '&'),
            ("C:\\Tools\\a.bat", "x&y", '&'),
            ("C:\\Tools\\a.bat", "x %PATH%", '%'),
        ] {
            assert_eq!(
                plan_args(&ArgsMethod::Cmd, &t(path), args, &fs()),
                Err(PlanError::CmdMeta(want)),
                "{path} {args}"
            );
        }
        // 対象のパスの特殊文字が先（入力より）。
        assert_eq!(
            plan_args(&ArgsMethod::Cmd, &t("C:\\a|b.bat"), "x&y", &fs()),
            Err(PlanError::CmdMeta('|'))
        );
    }

    /// コマンド ラインの長さの上限: `Open` は 32,766、`Cmd` は 8,191（UTF-16 の符号単位。 actions/3.6、6.10）。
    #[test]
    fn actions_6_10_the_command_line_limit_depends_on_the_method() {
        // `C:\a.bat` は 8 符号単位（引用符なし）。 区切りの空白が 1。
        let at = |m: &ArgsMethod, n: usize| {
            plan_args(m, &t("C:\\a.bat"), &"x".repeat(n), &fs()).map(|_| ())
        };
        let cmd_max = CMD_COMMAND_LINE_MAX_UNITS - 9;
        assert_eq!(at(&ArgsMethod::Cmd, cmd_max), Ok(()));
        assert_eq!(
            at(&ArgsMethod::Cmd, cmd_max + 1),
            Err(PlanError::CommandLineTooLong)
        );
        let open_max = COMMAND_LINE_MAX_UNITS - 9;
        assert_eq!(at(&ArgsMethod::Open, open_max), Ok(()));
        assert_eq!(
            at(&ArgsMethod::Open, open_max + 1),
            Err(PlanError::CommandLineTooLong)
        );
        // 空の入力は、区切りの空白を数えない。
        assert_eq!(at(&ArgsMethod::Cmd, 0), Ok(()));
    }

    /// `External`: 外部アプリケーションの書式で起動し、入力を差し込む（actions/6.11）。
    #[test]
    fn actions_6_11_external_launches_through_the_external_definition() {
        let vim = ArgsMethod::External(app("C:\\Prog\\ed.exe", &["{1}", "{path}", "{2}"]));
        let plan = plan_args(&vim, &t("C:\\d\\a b.txt"), "-R \"x y\"", &fs()).unwrap();
        let step = &plan.steps[0];
        assert_eq!(step.file, "C:\\Prog\\ed.exe");
        assert_eq!(step.params.as_deref(), Some(r#"-R "C:\d\a b.txt" "x y""#));
        assert_eq!(step.dir, "C:\\d");
        assert_eq!(step.notify.len(), 1);
        // 作業ディレクトリは、定義の `dir` が先。
        let mut with_dir = app("C:\\Prog\\ed.exe", &["{path}"]);
        with_dir.dir = Some("C:\\work".into());
        let plan = plan_args(
            &ArgsMethod::External(with_dir),
            &t("C:\\d\\a.txt"),
            "",
            &fs(),
        )
        .unwrap();
        assert_eq!(plan.steps[0].dir, "C:\\work");
    }

    /// `External` の失敗は、外部アプリケーションの実行と同じ（actions/6.11）。
    #[test]
    fn actions_6_11_external_failures_are_the_same_as_for_external_applications() {
        let gone = ArgsMethod::External(app("C:\\Prog\\gone.exe", &["{path}"]));
        assert_eq!(
            plan_args(&gone, &t("C:\\d\\a.txt"), "", &fs()),
            Err(PlanError::ExternalMissing)
        );
        let mut files = app("C:\\Prog\\ed.exe", &["{path}"]);
        files.kinds = AcceptedKinds::Files;
        let folder = Target {
            kind: TargetKind::Folder,
            ..t("C:\\d\\a.txt")
        };
        assert_eq!(
            plan_args(&ArgsMethod::External(files), &folder, "", &fs()),
            Err(PlanError::KindNotAccepted {
                accepts: AcceptedKinds::Files
            })
        );
        let surrogate = Target {
            exact: Some(vec![0xD800].into_boxed_slice()),
            ..t("C:\\d\\a.txt")
        };
        assert_eq!(
            plan_args(
                &ArgsMethod::External(app("C:\\Prog\\ed.exe", &["{path}"])),
                &surrogate,
                "",
                &fs()
            ),
            Err(PlanError::UnrepresentableName)
        );
    }

    #[test]
    fn actions_4_5_run_mode_uses_the_profile_directory_and_notifies_nothing() {
        let plan = plan_run(
            &RunInput {
                target: "notepad".into(),
                params: "a b".into(),
            },
            "C:\\Users\\u",
        );
        let s = &plan.steps[0];
        assert_eq!(
            (s.file.as_str(), s.params.as_deref(), s.dir.as_str()),
            ("notepad", Some("a b"), "C:\\Users\\u")
        );
        assert!(s.notify.is_empty() && !s.opens_target());
        assert_eq!(
            plan_run(
                &RunInput {
                    target: "calc".into(),
                    params: String::new()
                },
                "C:\\u"
            )
            .steps[0]
                .params,
            None
        );
    }

    #[test]
    fn actions_3_12_3_13_targets_of_a_kind_the_application_does_not_accept_stop_the_launch() {
        use super::super::target::TargetKind;
        let typed = |p: &str, kind| Target { kind, ..t(p) };
        let file = typed("C:\\a.txt", TargetKind::File);
        let folder = typed("C:\\dir", TargetKind::Folder);
        let unknown = typed("C:\\x", TargetKind::Unknown);
        let with_kinds = |kinds| ExternalApp {
            kinds,
            ..app("C:\\Prog\\ed.exe", &["{paths}"])
        };
        // (設定, 対象, 受け付けるか)
        let cases = [
            (
                AcceptedKinds::Any,
                vec![file.clone(), folder.clone(), unknown.clone()],
                true,
            ),
            (AcceptedKinds::Files, vec![file.clone()], true),
            (AcceptedKinds::Files, vec![folder.clone()], false),
            (
                AcceptedKinds::Files,
                vec![file.clone(), folder.clone()],
                false,
            ),
            (AcceptedKinds::Files, vec![unknown.clone()], false),
            (AcceptedKinds::Folders, vec![folder.clone()], true),
            (
                AcceptedKinds::Folders,
                vec![folder.clone(), file.clone()],
                false,
            ),
            (AcceptedKinds::Folders, vec![unknown.clone()], false),
        ];
        for (kinds, targets, ok) in cases {
            let got = plan_external(&with_kinds(kinds), &targets, &fs());
            if ok {
                assert!(got.is_ok(), "{kinds:?} {targets:?}");
            } else {
                assert_eq!(
                    got.unwrap_err(),
                    PlanError::KindNotAccepted { accepts: kinds },
                    "{kinds:?} {targets:?}"
                );
            }
        }
        // 対象を受け取らない定義は、種類を検査しない。
        let no_targets = ExternalApp {
            kinds: AcceptedKinds::Files,
            ..app("C:\\Prog\\ed.exe", &["-x"])
        };
        assert!(plan_external(&no_targets, &[folder], &fs()).is_ok());
    }
}
