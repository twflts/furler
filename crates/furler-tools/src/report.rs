//! Furler の状態のレポート（`furler-report`。 `nfr/10.6`、`nfr/10.7`）。
//!
//! 収集（OS と保存先の読み取り）は、バイナリが行い、この module は、収集した値を整形する純粋な関数だけを持つ。
//! 設定の解釈（[`collect_config`]）と、ログの集計（[`collect_log`]）は、OS を呼ばない。

use crate::inspect::{FileKind, FileSummary, Verdict, jst, safe};
use crate::redact::Redactor;
use furler_core::appconfig::{ReadEnv, settings_from_load};
use furler_core::common::cli;
use furler_core::common::config_read::{ConfigError, ConfigLoad, parse};
use furler_core::common::diag::DiagBag;
use furler_core::index::snapshot_mgr::snapshot_file_name;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::Path;

/// ログの末尾から出す行数。
pub const LOG_TAIL_LINES: usize = 50;
/// `--full` で出す、パスの件数（ファイルごと）。
pub const SAMPLE_PATHS: usize = 20;

/// OS と実行環境の値（読めなかった項目は `None`）。
#[derive(Clone, Debug, Default)]
pub struct OsFacts {
    /// 製品名。
    pub product_name: Option<String>,
    /// ビルド番号。
    pub build: Option<String>,
    /// 更新番号。
    pub revision: Option<u32>,
    /// 表示の版。
    pub display_version: Option<String>,
    /// システムの DPI。
    pub dpi: Option<u32>,
    /// アプリのテーマがダークか。
    pub apps_dark: Option<bool>,
    /// 透明効果が有効か。
    pub transparency: Option<bool>,
    /// ハイ コントラストか。
    pub high_contrast: Option<bool>,
    /// Furler が起動中か。
    pub furler_running: Option<bool>,
}

/// インデックス 1 件の設定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexFact {
    /// 名前。
    pub name: String,
    /// 検索の対象。
    pub target: String,
    /// 有効な定義の数。
    pub definitions: usize,
    /// スナップショットのファイル名。
    pub snapshot_file: String,
}

/// 設定ファイルの状態。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigState {
    /// ファイルがない（内蔵の既定値で動作する）。
    Missing,
    /// 読めた。
    Loaded,
    /// 読めず、既定値で動作する。 理由。
    Defaulted(String),
}

/// 設定ファイルの収集結果。
#[derive(Clone, Debug)]
pub struct ConfigFacts {
    /// 状態。
    pub state: ConfigState,
    /// ファイルの大きさ（バイト）。
    pub bytes: Option<u64>,
    /// 更新時刻（UNIX 時刻の秒）。
    pub modified: Option<i64>,
    /// 読み取りの警告（ログと同じ 1 行の形式）。
    pub warnings: Vec<String>,
    /// 主な設定の要約（項目、値）。
    pub summary: Vec<(String, String)>,
    /// インデックスの設定。
    pub indexes: Vec<IndexFact>,
    /// `hook_keys` が 1 つ以上あるか。
    pub has_hook_keys: bool,
    /// `win_tap_guard` が `off` か。
    pub win_tap_off: bool,
}

/// ログの集計。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogFacts {
    /// ファイルの大きさ（バイト）。
    pub bytes: u64,
    /// 行数。
    pub lines: usize,
    /// 重大度ごとの行数。
    pub by_severity: BTreeMap<String, usize>,
    /// 警告とエラーの、`重大度 識別子` ごとの行数。
    pub by_id: BTreeMap<String, usize>,
    /// 末尾の行。
    pub tail: Vec<String>,
}

/// レポートの入力（収集した値）。
#[derive(Clone, Debug)]
pub struct ReportInput {
    /// ツールの版。
    pub tool_version: String,
    /// 生成時刻（UNIX 時刻の秒）。
    pub generated_at: i64,
    /// OS と実行環境。
    pub os: OsFacts,
    /// 設定用フォルダー。
    pub config_dir: String,
    /// `--config` で指定した設定ファイル。
    pub config_file: Option<String>,
    /// ローカル用フォルダー。
    pub local_dir: String,
    /// 設定。
    pub config: ConfigFacts,
    /// 保存ファイルの要約。
    pub files: Vec<FileSummary>,
    /// ログ。 ファイルがない、または含めないとき `None`。
    pub log: Option<LogFacts>,
    /// `--full` のとき、ファイル名ごとのパス。 そうでなければ空。
    pub samples: Vec<(String, Vec<String>)>,
    /// `--full` か。
    pub full: bool,
}

/// 設定のバイト列を解釈する。 `None` は、ファイルがない。
#[must_use]
pub fn collect_config(raw: Option<&[u8]>, env: &ReadEnv<'_>) -> ConfigFacts {
    let mut bag = DiagBag::new();
    let load = match raw {
        Some(bytes) => parse(bytes, &mut bag),
        None => ConfigLoad::Defaulted(ConfigError::Missing),
    };
    let state = match &load {
        ConfigLoad::Loaded(_) => ConfigState::Loaded,
        ConfigLoad::Defaulted(ConfigError::Missing) => ConfigState::Missing,
        ConfigLoad::Defaulted(e) => ConfigState::Defaulted(format!("{e:?}")),
    };
    let s = settings_from_load(&load, env, &mut bag);
    let warnings = warning_lines(&bag);
    let chords = |list: &[furler_core::keys::chord::KeyChord]| {
        if list.is_empty() {
            "なし".to_string()
        } else {
            list.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("、")
        }
    };
    let w = &s.ui.window;
    let opt = |v: Option<String>| v.unwrap_or_else(|| "（既定）".to_string());
    let summary = vec![
        (
            "インデックス".to_string(),
            format!("{} 個", s.indexes.indexes.len()),
        ),
        (
            "外部アプリケーション".to_string(),
            format!("{} 個", s.externals.len()),
        ),
        ("履歴の記録".to_string(), s.history.enabled.to_string()),
        (
            "呼び出しキー（RegisterHotKey）".to_string(),
            chords(&s.hotkeys),
        ),
        (
            "呼び出しキー（hook_keys）".to_string(),
            chords(&s.hook_hotkeys),
        ),
        ("win_tap_guard".to_string(), format!("{:?}", s.win_tap_mode)),
        (
            "win_tap_window_ms".to_string(),
            s.win_tap_window_ms.to_string(),
        ),
        ("ui.style".to_string(), format!("{:?}", s.ui.style)),
        ("ui.theme".to_string(), format!("{:?}", s.ui.theme)),
        ("ui.list.rows".to_string(), s.ui.rows.to_string()),
        ("ui.list.scrollbar".to_string(), s.ui.scrollbar.to_string()),
        ("ui.icons.enabled".to_string(), s.ui.icons.to_string()),
        (
            "ui.close_on_blur".to_string(),
            s.ui.close_on_blur.to_string(),
        ),
        ("ui.ime_live".to_string(), s.ui.ime_live.to_string()),
        (
            "ui.backdrop.type".to_string(),
            opt(w.backdrop.map(|v| format!("{v:?}"))),
        ),
        (
            "ui.backdrop.background_opacity".to_string(),
            opt(w.background_opacity.map(|v| v.to_string())),
        ),
        (
            "ui.backdrop.window_opacity".to_string(),
            opt(w.window_opacity.map(|v| v.to_string())),
        ),
        ("ui.window.title_bar".to_string(), w.title_bar.to_string()),
        (
            "ui.window.remember_position".to_string(),
            w.remember_position.to_string(),
        ),
        (
            "ui.window.placement.monitor".to_string(),
            w.placement.monitor.to_string(),
        ),
        (
            "ui.window.placement.width".to_string(),
            w.placement.width.to_string(),
        ),
        (
            "ui.window.placement.height".to_string(),
            w.placement.height.to_string(),
        ),
        (
            "ui.window.placement.left".to_string(),
            w.placement.left.to_string(),
        ),
        (
            "ui.window.placement.top".to_string(),
            w.placement.top.to_string(),
        ),
    ];
    let indexes = s
        .indexes
        .indexes
        .iter()
        .map(|i| IndexFact {
            name: i.name.clone(),
            target: format!("{:?}", i.search_target),
            definitions: i.definitions.len(),
            snapshot_file: snapshot_file_name(&i.name),
        })
        .collect();
    ConfigFacts {
        state,
        bytes: raw.map(|b| b.len() as u64),
        modified: None,
        warnings,
        summary,
        indexes,
        has_hook_keys: !s.hook_hotkeys.is_empty(),
        win_tap_off: matches!(s.win_tap_mode, furler_core::keys::wintap::WinTapMode::Off),
    }
}

/// 診断を、ログと同じ 1 行の形式にする。 上限を超えて捨てた分は、件数の 1 行にする。
fn warning_lines(bag: &DiagBag) -> Vec<String> {
    let mut lines: Vec<String> = bag.all().iter().map(|d| d.log_text()).collect();
    if bag.dropped() > 0 {
        lines.push(format!("（上限のため、さらに {} 件を省略）", bag.dropped()));
    }
    lines
}

/// ログの本文を集計する。 `bytes` は、ファイルの大きさ。 各行は、`<時刻> <重大度> <識別子> <メッセージ>`。
#[must_use]
pub fn collect_log(text: &str, bytes: u64) -> LogFacts {
    let mut f = LogFacts {
        bytes,
        ..LogFacts::default()
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    f.lines = lines.len();
    for line in &lines {
        let mut it = line.splitn(4, ' ');
        let (_, sev, id) = (it.next(), it.next(), it.next());
        let Some(sev) = sev.filter(|s| matches!(*s, "INFO" | "WARN" | "ERROR")) else {
            *f.by_severity.entry("不明".to_string()).or_default() += 1;
            continue;
        };
        *f.by_severity.entry(sev.to_string()).or_default() += 1;
        if sev != "INFO" {
            *f.by_id
                .entry(format!("{sev} {}", id.unwrap_or("?")))
                .or_default() += 1;
        }
    }
    let skip = lines.len().saturating_sub(LOG_TAIL_LINES);
    f.tail = lines[skip..].iter().map(|l| (*l).to_string()).collect();
    f
}

/// 製品名を、ビルド番号に合わせる。 Windows 11 は、レジストリの `ProductName` が、`Windows 10 …` のままである（ビルド 22000 以降は 11）。
#[must_use]
pub fn display_product_name(product: Option<&str>, build: Option<&str>) -> Option<String> {
    let product = product?;
    let is_11 = build
        .and_then(|b| b.trim().parse::<u32>().ok())
        .is_some_and(|b| b >= 22_000);
    match product.strip_prefix("Windows 10") {
        Some(rest) if is_11 => Some(format!("Windows 11{rest}")),
        _ => Some(product.to_string()),
    }
}

fn yes_no(v: Option<bool>, yes: &str, no: &str) -> String {
    match v {
        Some(true) => yes.to_string(),
        Some(false) => no.to_string(),
        None => "不明".to_string(),
    }
}

fn kind_label(k: Option<FileKind>) -> &'static str {
    match k {
        Some(FileKind::Snapshot) => "スナップショット",
        Some(FileKind::History) => "履歴",
        None => "不明",
    }
}

/// 確認が要る点の一覧（`## 確認が要る点`）。
#[must_use]
pub fn notes(input: &ReportInput) -> Vec<String> {
    let mut n = Vec::new();
    let c = &input.config;
    if let ConfigState::Defaulted(why) = &c.state {
        n.push(format!(
            "設定ファイルを読めず、内蔵の既定値で動作している（{why}）"
        ));
    }
    if !c.warnings.is_empty() {
        n.push(format!(
            "設定の読み取りに警告がある（{} 件）",
            c.warnings.len()
        ));
    }
    for f in &input.files {
        match &f.verdict {
            Verdict::Invalid(e) => n.push(format!(
                "{} の検証に失敗している（{e}）。 Furler は、{}",
                safe(&f.name),
                if f.kind == Some(FileKind::History) {
                    "履歴を空にして起動する"
                } else {
                    "このファイルを使わず、作り直す"
                }
            )),
            Verdict::Skipped(e) => n.push(format!("{} を読まなかった（{e}）", safe(&f.name))),
            Verdict::Valid => {}
        }
    }
    for i in &c.indexes {
        if !input.files.iter().any(|f| f.name == i.snapshot_file) {
            n.push(format!(
                "インデックス「{}」のスナップショットがない（初回の作成の前、または作成に失敗している）",
                safe(&i.name)
            ));
        }
    }
    if let Some(log) = &input.log {
        let errors = log.by_severity.get("ERROR").copied().unwrap_or(0);
        if errors > 0 {
            n.push(format!("ログに ERROR が {errors} 行ある"));
        }
    }
    if c.has_hook_keys && c.win_tap_off {
        n.push(
            "hook_keys が指定され、win_tap_guard が off である。 Win を使う呼び出しキーで、スタートメニューなどが開く場合は、win_tap_guard を swallow にする".to_string(),
        );
    }
    n
}

/// レポートの本文を作る。 `redactor` で、個人を特定できる部分を置き換える。
#[must_use]
pub fn render(input: &ReportInput, redactor: &Redactor) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Furler の状態のレポート");
    let _ = writeln!(
        out,
        "生成: {} JST、ツールの版: {}、パスの出力（--full）: {}",
        jst(input.generated_at),
        input.tool_version,
        if input.full { "あり" } else { "なし" }
    );
    render_environment(&mut out, input);
    render_config(&mut out, input);
    render_files(&mut out, input);
    render_log(&mut out, input);
    let notes = notes(input);
    let _ = writeln!(out, "\n## 確認が要る点");
    if notes.is_empty() {
        let _ = writeln!(out, "なし");
    }
    for n in notes {
        let _ = writeln!(out, "- {n}");
    }
    redactor.apply(&out)
}

fn render_environment(out: &mut String, input: &ReportInput) {
    let o = &input.os;
    let dash = |v: &Option<String>| v.clone().unwrap_or_else(|| "不明".to_string());
    let _ = writeln!(out, "\n## 環境");
    let product = display_product_name(o.product_name.as_deref(), o.build.as_deref());
    let _ = writeln!(
        out,
        "- OS: {}（表示の版 {}）",
        dash(&product),
        dash(&o.display_version)
    );
    let _ = writeln!(
        out,
        "- ビルド: {}.{}",
        dash(&o.build),
        o.revision
            .map_or_else(|| "不明".to_string(), |r| r.to_string())
    );
    let _ = writeln!(
        out,
        "- 表示倍率: {}",
        o.dpi.map_or_else(
            || "不明".to_string(),
            |d| format!("{} %（DPI {d}）", d * 100 / 96)
        )
    );
    let _ = writeln!(
        out,
        "- アプリのテーマ: {}",
        yes_no(o.apps_dark, "ダーク", "ライト")
    );
    let _ = writeln!(
        out,
        "- 透明効果: {}",
        yes_no(o.transparency, "有効", "無効")
    );
    let _ = writeln!(
        out,
        "- ハイ コントラスト: {}",
        yes_no(o.high_contrast, "有効", "無効")
    );
    let _ = writeln!(
        out,
        "- Furler: {}",
        yes_no(o.furler_running, "起動中", "起動していない")
    );
}

fn render_config(out: &mut String, input: &ReportInput) {
    let c = &input.config;
    let _ = writeln!(out, "\n## 設定");
    let _ = writeln!(out, "- 設定用フォルダー: {}", input.config_dir);
    if let Some(file) = &input.config_file {
        let _ = writeln!(out, "- 設定ファイル（--config）: {file}");
    }
    let _ = writeln!(out, "- ローカル用フォルダー: {}", input.local_dir);
    let state = match &c.state {
        ConfigState::Missing => "ファイルがない（内蔵の既定値で動作する）".to_string(),
        ConfigState::Loaded => "読めた".to_string(),
        ConfigState::Defaulted(why) => format!("読めず、既定値で動作する（{why}）"),
    };
    let size = c
        .bytes
        .map_or_else(String::new, |b| format!("、{b} バイト"));
    let when = c
        .modified
        .map_or_else(String::new, |t| format!("、更新 {} JST", jst(t)));
    let _ = writeln!(out, "- config.toml: {state}{size}{when}");
    if c.warnings.is_empty() {
        let _ = writeln!(out, "- 読み取りの警告: なし");
    } else {
        let _ = writeln!(out, "- 読み取りの警告: {} 件", c.warnings.len());
        for w in &c.warnings {
            let _ = writeln!(out, "    - {}", safe(w));
        }
    }
    let _ = writeln!(out, "\n### 主な設定");
    for (k, v) in &c.summary {
        let _ = writeln!(out, "- {}: {}", safe(k), safe(v));
    }
    let _ = writeln!(out, "\n### インデックス");
    if c.indexes.is_empty() {
        let _ = writeln!(out, "なし");
    }
    for i in &c.indexes {
        let _ = writeln!(
            out,
            "- {}: 検索の対象 {}、定義 {} 個、スナップショット {}",
            safe(&i.name),
            safe(&i.target),
            i.definitions,
            safe(&i.snapshot_file)
        );
    }
}

fn render_files(out: &mut String, input: &ReportInput) {
    let _ = writeln!(out, "\n## 保存ファイル");
    if input.files.is_empty() {
        let _ = writeln!(out, "スナップショットと履歴は、見つからない");
    }
    for f in &input.files {
        let verdict = match &f.verdict {
            Verdict::Valid => "検証に成功".to_string(),
            Verdict::Invalid(e) => format!("検証に失敗 {e}"),
            Verdict::Skipped(e) => format!("読まなかった: {e}"),
        };
        let _ = writeln!(
            out,
            "- {}: {}、{} バイト、更新 {}、版 {}、項目 {}、{verdict}",
            safe(&f.name),
            kind_label(f.kind),
            f.bytes,
            f.modified
                .map_or_else(|| "不明".to_string(), |t| format!("{} JST", jst(t))),
            f.format_version
                .map_or_else(|| "不明".to_string(), |v| v.to_string()),
            f.items
                .map_or_else(|| "不明".to_string(), |n| n.to_string()),
        );
    }
    for (name, paths) in &input.samples {
        let _ = writeln!(out, "\n### {name} のパス（先頭の {} 件まで）", SAMPLE_PATHS);
        for p in paths {
            let _ = writeln!(out, "- {p}");
        }
    }
}

fn render_log(out: &mut String, input: &ReportInput) {
    let _ = writeln!(out, "\n## ログ（furler.log）");
    let Some(log) = &input.log else {
        let _ = writeln!(out, "含めない、またはファイルがない");
        return;
    };
    let _ = writeln!(out, "- 大きさ: {} バイト、{} 行", log.bytes, log.lines);
    let sev: Vec<String> = log
        .by_severity
        .iter()
        .map(|(k, v)| format!("{k} {v}"))
        .collect();
    let _ = writeln!(
        out,
        "- 重大度ごとの行数: {}",
        if sev.is_empty() {
            "なし".to_string()
        } else {
            sev.join("、")
        }
    );
    if log.by_id.is_empty() {
        let _ = writeln!(out, "- 警告とエラーの識別子: なし");
    } else {
        let _ = writeln!(out, "- 警告とエラーの識別子ごとの行数:");
        for (k, v) in &log.by_id {
            let _ = writeln!(out, "    - {}: {v}", safe(k));
        }
    }
    let _ = writeln!(out, "\n### 末尾の {} 行まで", LOG_TAIL_LINES);
    for l in &log.tail {
        // パスの出力（`--full`）がないとき、ログの診断の `[path: ...]` も出力しない（利用者の指定したフォルダーの名前が、
        // プロファイルの外にあっても、含まれるため。 全体レビュー CFG-03）。
        if input.full {
            let _ = writeln!(out, "{}", safe(l));
        } else {
            let _ = writeln!(out, "{}", safe(&mask_log_paths(l)));
        }
    }
}

/// 末尾だけを読んだログ（`truncated` が真）の、先頭の途中で切れた行を捨てる。 捨てないと、断片の行が「不明」の重大度として
/// 数えられ、行数が合わない（全体レビュー CFG-08）。 改行がなければ、全体が断片のため、空にする。
#[must_use]
pub fn drop_partial_first_line(text: &str, truncated: bool) -> &str {
    if !truncated {
        return text;
    }
    text.split_once('\n').map_or("", |(_, rest)| rest)
}

/// ログの 1 行の、診断のパス（` [path: ...]`）を伏せる。 パスに `]` を含み得るため、行の最後の `]` までを置き換える。
#[must_use]
pub fn mask_log_paths(line: &str) -> String {
    const MARK: &str = "[path: ";
    let Some(start) = line.find(MARK) else {
        return line.to_string();
    };
    match line.rfind(']') {
        Some(end) if end > start => {
            format!("{}[path: <omitted>]{}", &line[..start], &line[end + 1..])
        }
        _ => format!("{}[path: <omitted>]", &line[..start]),
    }
}

/// `furler-report` の使い方の文。
pub const USAGE: &str = "\
使い方: furler-report [オプション]
  Furler の状態を、テキストで出力する（読み取りだけ。 ファイルを作らず、書き換えない）。
  既定では、ユーザー名、コンピューター名、ユーザー プロファイル配下のパスを置き換え、
  インデックスの項目のパスと、履歴のパスと、ログの診断のパス（`[path: ...]`）を出力しない。

  --full         インデックスの項目のパスと、履歴のパスを、ファイルごとに先頭の 20 件まで含める
                 （置き換えは、--full でも行う。 内容を確認してから、送ること）
  --no-log       ログ（furler.log）を含めない
  --out <ファイル>  標準出力でなく、UTF-8 のファイルに書く（コンソールの文字コードに依存しない）
  --config <ファイル>      本体に指定した設定ファイル
  --profile-dir <フォルダー> 本体に指定したプロファイルのフォルダー
  --data-dir <フォルダー>   本体に指定したデータのフォルダー
                 指定した場所は、出力で <config>、<profile-dir>、<data-dir> に置き換える
  --help         この説明
";

/// `furler-report` の引数。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReportArgs {
    /// パスを含める。
    pub full: bool,
    /// ログを含めない。
    pub no_log: bool,
    /// 出力先のファイル。
    pub out: Option<String>,
    /// 保存先の指定（`--config`、`--profile-dir`、`--data-dir`。 `command-line/6.1`）。
    pub locations: cli::Options,
    /// 使い方だけを表示する。
    pub help: bool,
}

/// 指定した保存先を置き換える規則（`command-line/6.3`）。
#[must_use]
pub fn location_rules(
    config: Option<&Path>,
    profile_dir: Option<&Path>,
    data_dir: Option<&Path>,
) -> Vec<(String, String)> {
    [
        (config, "<config>"),
        (profile_dir, "<profile-dir>"),
        (data_dir, "<data-dir>"),
    ]
    .into_iter()
    .filter_map(|(path, to)| path.map(|p| (p.to_string_lossy().into_owned(), to.to_string())))
    .collect()
}

/// 引数を解析する。
///
/// # Errors
/// 未知のオプション、`--out` の値の欠落、余分な引数のとき。
pub fn parse_report_args(args: &[String]) -> Result<ReportArgs, String> {
    let mut a = ReportArgs::default();
    let mut locations = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            // 値の欠落と重複の扱いは、本体と同じにする（コアの解析に渡す）。
            "--config" | "--profile-dir" | "--data-dir" => {
                locations.push(OsString::from(arg));
                locations.extend(it.next().map(OsString::from));
            }
            "--full" => a.full = true,
            "--no-log" => a.no_log = true,
            "--help" | "-h" => a.help = true,
            "--out" => a.out = Some(it.next().ok_or("--out に値がない")?.clone()),
            s if s.starts_with("--") => return Err(format!("未知のオプション: {s}")),
            s => return Err(format!("余分な引数: {s}")),
        }
    }
    a.locations = cli::parse_args(&locations).map_err(|e| e.message())?;
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::summarize;
    use furler_core::actions::Fs;
    use furler_core::rules::root::{RootProbe, RootStatus};

    struct AnyRoot;
    impl RootProbe for AnyRoot {
        fn probe(&self, canonical: &str) -> RootStatus {
            RootStatus::Ok {
                long_path: canonical.to_string(),
            }
        }
    }

    struct AnyFs;
    impl Fs for AnyFs {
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

    fn env(_: &str) -> Option<String> {
        Some("C:\\Users\\u".to_string())
    }

    fn facts(text: Option<&str>) -> ConfigFacts {
        let env = ReadEnv {
            lookup: &env,
            fs: &AnyFs,
            root: &AnyRoot,
        };
        collect_config(text.map(str::as_bytes), &env)
    }

    fn input(config: ConfigFacts) -> ReportInput {
        ReportInput {
            tool_version: "9.9.9".to_string(),
            generated_at: 0,
            os: OsFacts::default(),
            config_dir: "C:\\Users\\u\\AppData\\Roaming\\Furler".to_string(),
            config_file: None,
            local_dir: "C:\\Users\\u\\AppData\\Local\\Furler".to_string(),
            config,
            files: Vec::new(),
            log: None,
            samples: Vec::new(),
            full: false,
        }
    }

    fn value<'a>(c: &'a ConfigFacts, key: &str) -> &'a str {
        &c.summary
            .iter()
            .find(|(k, _)| k == key)
            .expect("項目がある")
            .1
    }

    /// window-placement/7.3: 設定の報告に、配置の 5 項目が、設定ファイルと同じ書き方で出る。
    #[test]
    fn command_line_6_1_the_report_accepts_the_location_options() {
        let v = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let a = parse_report_args(&v(&[
            "--config",
            "c.toml",
            "--profile-dir",
            "p",
            "--data-dir",
            "d",
            "--full",
        ]))
        .expect("全部");
        assert!(a.full);
        assert_eq!(a.locations.config.as_deref(), Some("c.toml"));
        assert_eq!(a.locations.profile_dir.as_deref(), Some("p"));
        assert_eq!(a.locations.data_dir.as_deref(), Some("d"));
        assert!(parse_report_args(&v(&["--config"])).is_err());
        assert!(parse_report_args(&v(&["--data-dir", "a", "--data-dir", "b"])).is_err());
    }

    #[test]
    fn command_line_6_3_the_given_locations_are_replaced() {
        let rules = location_rules(
            Some(Path::new(r"D:\me\work\a.toml")),
            Some(Path::new(r"D:\me\work")),
            Some(Path::new(r"E:\me-data")),
        );
        let text = r"D:\me\work\a.toml D:\me\work\data\x E:\me-data\furler.log";
        assert_eq!(
            Redactor::new(&rules).apply(text),
            r"<config> <profile-dir>\data\x <data-dir>\furler.log"
        );
        assert!(location_rules(None, None, None).is_empty());
    }

    #[test]
    fn window_placement_7_3_report_lists_the_placement_settings() {
        let defaults = facts(None);
        let expected = [
            ("monitor", "\"active\""),
            ("width", "\"auto\""),
            ("height", "\"auto\""),
            ("left", "\"center\""),
            ("top", "\"20%\""),
        ];
        for (key, text) in expected {
            assert_eq!(
                value(&defaults, &format!("ui.window.placement.{key}")),
                text
            );
        }
        let set = facts(Some(
            "[ui.window.placement]\nmonitor = 2\nwidth = \"60%\"\nheight = 700\nleft = 40\ntop = \"center\"\n",
        ));
        let got: Vec<&str> = ["monitor", "width", "height", "left", "top"]
            .iter()
            .map(|k| value(&set, &format!("ui.window.placement.{k}")))
            .collect();
        assert_eq!(got, ["2", "\"60%\"", "700", "40", "\"center\""]);
        let cursor = facts(Some("[ui.window.placement]\nmonitor = \"Cursor\"\n"));
        assert_eq!(value(&cursor, "ui.window.placement.monitor"), "\"cursor\"");
    }

    /// list-scrollbar/5.3: 設定の報告に、`ui.list.scrollbar` の有効な値が出る。
    #[test]
    fn list_scrollbar_5_3_report_lists_the_scrollbar_setting() {
        assert_eq!(value(&facts(None), "ui.list.scrollbar"), "false");
        let on = facts(Some("[ui.list]\nscrollbar = true\n"));
        assert_eq!(value(&on, "ui.list.scrollbar"), "true");
        let bad = facts(Some("[ui.list]\nscrollbar = \"yes\"\n"));
        assert_eq!(
            value(&bad, "ui.list.scrollbar"),
            "false",
            "不正な値は、既定"
        );
    }

    /// `nfr/10.6`: 設定がない、構文の誤り、正常。
    #[test]
    fn nfr_10_6_config_states_are_told_apart() {
        let missing = facts(None);
        assert_eq!(missing.state, ConfigState::Missing);
        assert_eq!(missing.bytes, None);
        let bad = facts(Some("[ui\nrows = 5"));
        assert!(
            matches!(&bad.state, ConfigState::Defaulted(e) if e.contains("Syntax")),
            "{:?}",
            bad.state
        );
        assert!(
            bad.warnings
                .iter()
                .any(|w| w.starts_with("WARN") || w.starts_with("ERROR")),
            "{:?}",
            bad.warnings
        );
        let text = "[ui.list]\nrows = 7\n[hotkey]\nhook_keys = [\"W-a\"]\nwin_tap_guard = \"swallow\"\nwin_tap_window_ms = 300\n";
        let ok = facts(Some(text));
        assert_eq!(ok.state, ConfigState::Loaded);
        assert_eq!(ok.bytes, Some(text.len() as u64));
        assert_eq!(value(&ok, "ui.list.rows"), "7");
        assert_eq!(value(&ok, "呼び出しキー（hook_keys）"), "W-a");
        assert_eq!(value(&ok, "win_tap_guard"), "Swallow");
        assert_eq!(value(&ok, "win_tap_window_ms"), "300");
        assert!(ok.has_hook_keys && !ok.win_tap_off);
        let default = facts(Some(""));
        assert_eq!(value(&default, "呼び出しキー（hook_keys）"), "なし");
        assert!(!default.has_hook_keys && default.win_tap_off);
    }

    /// 読み取りの警告（範囲外の値）は、ログと同じ形式の 1 行で、報告される。
    #[test]
    fn nfr_10_6_config_warnings_are_listed_in_log_format() {
        let c = facts(Some("[ui.list]\nrows = 9999\n[unknown_section]\nx = 1\n"));
        assert!(c.warnings.len() >= 2, "{:?}", c.warnings);
        assert!(
            c.warnings
                .iter()
                .all(|w| w.starts_with("WARN ") || w.starts_with("ERROR ")),
            "{:?}",
            c.warnings
        );
    }

    /// 診断の上限を超えた分は、件数だけを書く。
    #[test]
    fn nfr_10_6_warnings_over_the_bag_limit_are_summarized_by_count() {
        use furler_core::common::diag::{CommonDiag, Detail, Diag};
        use furler_core::common::limits::DIAG_BAG_MAX;
        let mut bag = DiagBag::new();
        for i in 0..(DIAG_BAG_MAX + 25) {
            bag.push(Diag::new(
                CommonDiag::ConfigUnknownKey,
                Detail::Count(i as u64),
            ));
        }
        let lines = warning_lines(&bag);
        assert_eq!(lines.len(), DIAG_BAG_MAX + 1);
        assert_eq!(
            lines.last().map(String::as_str),
            Some("（上限のため、さらに 25 件を省略）")
        );
        let mut bag = DiagBag::new();
        bag.push(Diag::new(CommonDiag::ConfigUnknownKey, Detail::Count(1)));
        let lines = warning_lines(&bag);
        assert_eq!(lines.len(), 1);
        assert!(!lines[0].contains("省略"));
    }

    /// 実機の確認（`tests/gui/verify_tools.ps1`）の設定が、警告なしで読め、`hook_keys` と `win_tap_guard` を持つ。
    #[test]
    fn nfr_10_6_the_verify_tools_fixture_reads_without_warnings() {
        let text = include_str!("../../../tests/gui/configs/config_tools.toml");
        let c = facts(Some(text));
        assert_eq!(c.state, ConfigState::Loaded);
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert_eq!(c.indexes.len(), 1);
        assert_eq!(c.indexes[0].name, "ToolsTest");
        assert!(c.has_hook_keys && !c.win_tap_off);
    }

    #[test]
    fn nfr_10_6_indexes_list_name_target_definitions_and_snapshot_file() {
        let c = facts(Some(
            "[[indexes.index]]\nname = \"apps\"\npaths = [\"C:\\\\Windows\"]\n",
        ));
        assert_eq!(c.indexes.len(), 1, "{:?}", c.warnings);
        assert_eq!(c.indexes[0].name, "apps");
        assert_eq!(c.indexes[0].definitions, 1);
        assert_eq!(c.indexes[0].snapshot_file, snapshot_file_name("apps"));
        assert_eq!(value(&c, "インデックス"), "1 個");
    }

    #[test]
    fn nfr_10_6_log_is_counted_by_severity_and_id_and_tail_is_limited() {
        let mut text = String::new();
        for i in 0..60 {
            text.push_str(&format!(
                "2026-12-11T00:00:{:02}Z INFO started.ok line {i}\n",
                i % 60
            ));
        }
        text.push_str("2026-12-11T00:01:00Z WARN config.invalid_value bad [key: ui.list.rows]\n");
        text.push_str(
            "2026-12-11T00:01:01Z WARN config.invalid_value bad [key: ui.icons.enabled]\n",
        );
        text.push_str("2026-12-11T00:01:02Z ERROR storage.unavailable x\n\n");
        text.push_str("garbage line\n");
        let f = collect_log(&text, 1234);
        assert_eq!(f.bytes, 1234);
        assert_eq!(f.lines, 64);
        assert_eq!(f.by_severity.get("INFO"), Some(&60));
        assert_eq!(f.by_severity.get("WARN"), Some(&2));
        assert_eq!(f.by_severity.get("ERROR"), Some(&1));
        assert_eq!(f.by_severity.get("不明"), Some(&1));
        assert_eq!(f.by_id.get("WARN config.invalid_value"), Some(&2));
        assert_eq!(f.by_id.get("ERROR storage.unavailable"), Some(&1));
        assert!(!f.by_id.keys().any(|k| k.starts_with("INFO")));
        assert_eq!(f.tail.len(), LOG_TAIL_LINES);
        assert_eq!(f.tail.last().map(String::as_str), Some("garbage line"));
        assert_eq!(collect_log("", 0), LogFacts::default());
        // 行数が上限ちょうどのとき、すべてを残す。
        let exact = "2026-12-11T00:00:00Z INFO a b\n".repeat(LOG_TAIL_LINES);
        assert_eq!(collect_log(&exact, 1).tail.len(), LOG_TAIL_LINES);
    }

    #[test]
    fn nfr_10_6_notes_point_at_problems_and_stay_empty_for_a_healthy_state() {
        let mut healthy = input(facts(Some(INDEX_CONFIG)));
        let mut snap = history_like(true);
        snap.kind = Some(FileKind::Snapshot);
        snap.name = healthy.config.indexes[0].snapshot_file.clone();
        healthy.files = vec![snap];
        assert!(notes(&healthy).is_empty(), "{:?}", notes(&healthy));
        // 破損した履歴、読まなかったファイル、警告、ERROR、設定を読めない。
        let mut broken = healthy.clone();
        let mut hist = history_like(false);
        hist.name = "history.bin".to_string();
        broken.files = vec![hist, summarize("idx_zz.snap", b"junk", None)];
        broken.config = facts(Some("[ui\n"));
        broken.log = Some(collect_log("2026-12-11T00:00:00Z ERROR x.y z\n", 1));
        let n = notes(&broken).join("\n");
        assert!(n.contains("履歴を空にして起動する"), "{n}");
        assert!(n.contains("idx_zz.snap を読まなかった"), "{n}");
        assert!(n.contains("設定ファイルを読めず"), "{n}");
        assert!(n.contains("ERROR が 1 行"), "{n}");
        // スナップショットがないインデックス。
        let mut missing = input(facts(Some(
            "[[indexes.index]]\nname = \"apps\"\npaths = [\"C:\\\\Windows\"]\n",
        )));
        assert!(
            notes(&missing)
                .join("\n")
                .contains("「apps」のスナップショットがない")
        );
        let mut snap = history_like(true);
        snap.name = missing.config.indexes[0].snapshot_file.clone();
        missing.files = vec![snap];
        assert!(
            !notes(&missing)
                .join("\n")
                .contains("スナップショットがない")
        );
        // hook_keys があり、win_tap_guard が off。
        let hook = input(facts(Some(&format!(
            "{INDEX_CONFIG}[hotkey]\nhook_keys = [\"W-a\"]\n"
        ))));
        let mut hook = hook;
        hook.files = healthy.files.clone();
        assert!(
            notes(&hook).join("\n").contains("win_tap_guard を swallow"),
            "{:?}",
            notes(&hook)
        );
        let mut guarded = input(facts(Some(&format!(
            "{INDEX_CONFIG}[hotkey]\nhook_keys = [\"W-a\"]\nwin_tap_guard = \"mask\"\n"
        ))));
        guarded.files = healthy.files.clone();
        assert!(notes(&guarded).is_empty(), "{:?}", notes(&guarded));
        // ERROR がなければ、ログの note は出ない（WARN だけのログ）。
        let mut warn_only = healthy.clone();
        warn_only.log = Some(collect_log("2026-12-11T00:00:00Z WARN x.y z\n", 1));
        assert!(notes(&warn_only).is_empty(), "{:?}", notes(&warn_only));
    }

    /// 有効なインデックスが 1 つある設定（警告が出ない最小の設定）。
    const INDEX_CONFIG: &str = "[[indexes.index]]\nname = \"apps\"\npaths = [\"C:\\\\Windows\"]\n";

    fn history_like(valid: bool) -> FileSummary {
        FileSummary {
            name: String::new(),
            kind: Some(FileKind::History),
            bytes: 10,
            modified: None,
            format_version: Some(1),
            items: valid.then_some(1),
            verdict: if valid {
                Verdict::Valid
            } else {
                Verdict::Invalid("Crc".to_string())
            },
        }
    }

    /// `nfr/10.7`: 置き換えは、出力の全体（ログの行を含む）に適用する。 パスは、既定では出さない。
    #[test]
    fn nfr_10_7_render_redacts_names_everywhere_and_omits_paths_unless_full() {
        let mut i = input(facts(Some("")));
        i.log = Some(collect_log(
            "2026-12-11T00:00:00Z WARN a.b path C:\\Users\\alice\\x\n",
            1,
        ));
        i.os.product_name = Some("Windows 11 Pro".to_string());
        i.os.dpi = Some(144);
        i.os.apps_dark = Some(true);
        i.files = vec![summarize(
            "history.bin",
            &crate::inspect::tests::history_bytes(),
            Some(0),
        )];
        let r = Redactor::new(&[
            ("C:\\Users\\alice".to_string(), "%USERPROFILE%".to_string()),
            ("C:\\Users\\u".to_string(), "%USERPROFILE%".to_string()),
        ]);
        let text = render(&i, &r);
        assert!(!text.contains("alice"), "{text}");
        assert!(!text.contains("C:\\Users\\u\\"), "{text}");
        assert!(text.contains("%USERPROFILE%\\x"), "{text}");
        assert!(
            text.contains("%USERPROFILE%\\AppData\\Roaming\\Furler"),
            "{text}"
        );
        assert!(
            text.contains("150 %（DPI 144）") && text.contains("ダーク"),
            "{text}"
        );
        assert!(text.contains("パスの出力（--full）: なし"), "{text}");
        assert!(text.contains("history.bin: 履歴、"), "{text}");
        let mut other = i.clone();
        other.files = vec![
            summarize("idx_a.snap", &crate::inspect::tests::snapshot_bytes(), None),
            summarize("x.dat", b"zzzz", None),
        ];
        let other_text = render(&other, &r);
        assert!(
            other_text.contains("idx_a.snap: スナップショット、"),
            "{other_text}"
        );
        assert!(other_text.contains("x.dat: 不明、"), "{other_text}");
        assert!(
            !text.contains("new.exe"),
            "既定では、履歴のパスを出さない: {text}"
        );
        // --full: パスを出す。 置き換えは、行う。
        i.full = true;
        i.samples = vec![(
            "history.bin".to_string(),
            vec!["C:\\Users\\alice\\new.exe".to_string()],
        )];
        let text = render(&i, &r);
        assert!(text.contains("パスの出力（--full）: あり"), "{text}");
        assert!(text.contains("%USERPROFILE%\\new.exe"), "{text}");
        assert!(!text.contains("alice"), "{text}");
    }

    #[test]
    fn nfr_10_6_render_lists_every_section_and_unknown_values_as_unknown() {
        let text = render(&input(facts(None)), &Redactor::default());
        for h in [
            "## 環境",
            "## 設定",
            "### 主な設定",
            "### インデックス",
            "## 保存ファイル",
            "## ログ（furler.log）",
            "## 確認が要る点",
        ] {
            assert!(text.contains(h), "{h}: {text}");
        }
        assert!(text.contains("- アプリのテーマ: 不明"), "{text}");
        assert!(text.contains("- Furler: 不明"), "{text}");
        assert!(
            text.contains("ファイルがない（内蔵の既定値で動作する）"),
            "{text}"
        );
        assert!(text.contains("含めない、またはファイルがない"), "{text}");
        assert!(
            text.contains("スナップショットと履歴は、見つからない"),
            "{text}"
        );
    }

    /// Windows 11 のレジストリの製品名は `Windows 10 …` のため、ビルド 22000 以降は、11 と表示する。
    #[test]
    fn nfr_10_6_windows_11_product_name_is_corrected_by_build_number() {
        let f = |p: Option<&str>, b: Option<&str>| display_product_name(p, b);
        assert_eq!(
            f(Some("Windows 10 Pro"), Some("26300")).as_deref(),
            Some("Windows 11 Pro")
        );
        assert_eq!(
            f(Some("Windows 10 Pro"), Some("22000")).as_deref(),
            Some("Windows 11 Pro")
        );
        assert_eq!(
            f(Some("Windows 10 Pro"), Some("21999")).as_deref(),
            Some("Windows 10 Pro")
        );
        assert_eq!(
            f(Some("Windows 10 Pro"), None).as_deref(),
            Some("Windows 10 Pro")
        );
        assert_eq!(
            f(Some("Windows 10 Pro"), Some("x")).as_deref(),
            Some("Windows 10 Pro")
        );
        assert_eq!(
            f(Some("Windows 11 Pro"), Some("26300")).as_deref(),
            Some("Windows 11 Pro")
        );
        assert_eq!(
            f(Some("Windows Server 2025"), Some("26300")).as_deref(),
            Some("Windows Server 2025")
        );
        assert_eq!(f(None, Some("26300")), None);
        let mut i = input(facts(None));
        i.os.product_name = Some("Windows 10 Pro".to_string());
        i.os.build = Some("26300".to_string());
        assert!(render(&i, &Redactor::default()).contains("- OS: Windows 11 Pro（"));
    }

    #[test]
    fn nfr_10_6_report_args_are_parsed_strictly() {
        let v = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert_eq!(parse_report_args(&[]), Ok(ReportArgs::default()));
        let a = parse_report_args(&v(&["--full", "--no-log", "--out", "r.txt"])).expect("全部");
        assert_eq!(
            a,
            ReportArgs {
                locations: cli::Options::default(),
                full: true,
                no_log: true,
                out: Some("r.txt".to_string()),
                help: false
            }
        );
        assert!(parse_report_args(&v(&["-h"])).expect("help").help);
        assert!(parse_report_args(&v(&["--out"])).is_err());
        assert_eq!(
            parse_report_args(&v(&["--nope"])),
            Err("未知のオプション: --nope".to_string())
        );
        assert_eq!(
            parse_report_args(&v(&["extra"])),
            Err("余分な引数: extra".to_string())
        );
    }

    /// 全体レビュー CFG-03: パスの出力（`--full`）がないとき、ログの末尾の `[path: ...]` を伏せる。
    #[test]
    fn nfr_10_7_log_paths_are_omitted_unless_full() {
        assert_eq!(
            mask_log_paths(
                r"2026-12-15 WARN scan.skipped_folder skipped [path: D:\SecretClient\HR]"
            ),
            "2026-12-15 WARN scan.skipped_folder skipped [path: <omitted>]"
        );
        // パスに `]` を含んでも、残らない。 後ろの文字は残す。
        assert_eq!(
            mask_log_paths(r"x [path: D:\a]b\c] tail"),
            "x [path: <omitted>] tail"
        );
        // 印より前にだけ `]` がある行（`]` が印の前）は、行の最後まで伏せる。
        assert_eq!(
            mask_log_paths("a] b [path: D:\\x"),
            "a] b [path: <omitted>]"
        );
        assert_eq!(mask_log_paths("no path here"), "no path here");
        assert_eq!(
            mask_log_paths("open [path: D:\\x"),
            "open [path: <omitted>]"
        );
    }

    /// 全体レビュー CFG-08: 末尾だけを読んだログは、先頭の断片の行を捨てる。
    #[test]
    fn nfr_10_6_a_truncated_log_drops_its_partial_first_line() {
        assert_eq!(drop_partial_first_line("tial line\nA\nB\n", true), "A\nB\n");
        assert_eq!(drop_partial_first_line("whole\nA\n", false), "whole\nA\n");
        assert_eq!(drop_partial_first_line("no newline", true), "");
        assert_eq!(drop_partial_first_line("", true), "");
        // 捨てた後の集計は、不明の重大度を数えない。
        let f = collect_log(drop_partial_first_line("ial\n2026 INFO a.b x\n", true), 99);
        assert_eq!(f.lines, 1);
        assert!(!f.by_severity.contains_key("不明"), "{:?}", f.by_severity);
    }

    /// 全体レビュー CFG-08: 利用者の文字列（ログの行、ファイル名）の制御文字と書字方向の制御は、可視化し、構造を壊さない。
    #[test]
    fn nfr_10_6_control_characters_in_user_strings_are_made_visible() {
        let mut i = input(facts(None));
        i.log = Some(LogFacts {
            bytes: 10,
            lines: 1,
            tail: vec!["x \u{202E}evil\n## 偽の見出し\u{1b}[31m".to_string()],
            ..LogFacts::default()
        });
        i.files = vec![crate::inspect::summarize("idx_a\nb.snap", b"", None)];
        let text = render(&i, &Redactor::default());
        assert!(
            !text.contains('\u{202E}') && !text.contains('\u{1b}'),
            "{text}"
        );
        assert!(
            !text.lines().any(|l| l.starts_with("## 偽の見出し")),
            "{text}"
        );
        assert!(!text.lines().any(|l| l.starts_with("b.snap")), "{text}");
    }
}
