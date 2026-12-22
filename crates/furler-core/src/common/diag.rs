//! 診断（警告とエラー）の型と、利用者向けの整形（`nfr/1.5`、`nfr/6.3`、`nfr/6.4`）。
//!
//! 各仕様は、自分の診断の種類を [`DiagKind`] で実装し、[`Diag`] にして渡す。
//! [`Detail`] は閉じた列挙型で、自由な文字列を受け取らない。 設定ファイル由来の文字列だけを
//! [`SafeText`] で受ける（検索語、検索結果のファイル名、履歴の内容を、ログと画面に出さないため）。

use super::limits::{DIAG_BAG_MAX, DIAG_PATH_MAX_CHARS, DIAG_TEXT_MAX_CHARS};
use std::fmt::Write as _;

/// 診断の重大度。 宣言の順が大小の順（`Info` < `Warn` < `Error`）で、ログの下限（`nfr/6.6`）の比較に使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// 通知。 警告の原因が解消したことなど、利用者の対応を要しない出来事（ログに残る。 画面の警告にならない）。
    Info,
    /// 警告。 動作を続ける。
    Warn,
    /// エラー。 操作が失敗した。
    Error,
}

impl Severity {
    /// ログと画面に使う英語の語。
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// 診断の種類。 各仕様が、自分の列挙型に実装する。
pub trait DiagKind: Copy {
    /// 種類の識別子（例: `config.unknown_key`）。 同じ識別子は、画面では 1 回だけ表示する。
    fn id(self) -> &'static str;
    /// 重大度。
    fn severity(self) -> Severity;
    /// 英語の定型文。 1 行で、制御文字を含まない。
    fn message(self) -> &'static str;
    /// この診断が、原因の解消を知らせるものであるとき、解消した警告の種類の識別子。 画面は、その警告を外す。
    fn resolves(self) -> Option<&'static str> {
        None
    }
    /// 真なら、利用者が対応できない警告で、画面に一定の時間表示した後、状態の行から外す（ログには残る）。
    fn auto_dismiss(self) -> bool {
        false
    }
    /// 真なら、画面に出さず、ログにだけ残す診断（詳細に、画面へ出せない情報を含むもの）。
    fn log_only(self) -> bool {
        false
    }
}

/// 書式制御文字（Unicode の一般カテゴリ Cf のうち、表示の並びや見え方を変えるもの）か。
/// 双方向の制御（U+202A〜U+202E、U+2066〜U+2069、U+200E、U+200F、U+061C）で、画面とログの文の並びが変わるのを防ぐ
/// （全体レビュー A27）。 ゼロ幅の文字（U+200B〜U+200D、U+2060〜U+2064、U+FEFF）と、ソフト ハイフン（U+00AD）も除く。
fn is_format_control(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
    )
}

/// 設定ファイルに由来する文字列。 制御文字と書式制御文字を除き、長さを制限する。
///
/// 設定ファイルから読んだ文字列（キーの名前、インデックスの名前など）だけを渡す。
/// ファイル名、検索語、履歴の内容を渡してはならない（呼び出し箇所を `nfr/6.3` の確認で照合する）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SafeText(String);

impl SafeText {
    /// 設定ファイル由来の文字列から作る。
    #[must_use]
    pub fn from_config(s: &str) -> Self {
        Self(
            s.chars()
                .filter(|c| !c.is_control() && !is_format_control(*c))
                .take(DIAG_TEXT_MAX_CHARS)
                .collect(),
        )
    }

    /// 読めなかったフォルダーのパスから作る（`watcher-scanner/4.5`）。 制御文字と書式制御文字を除き、先頭から
    /// `DIAG_PATH_MAX_CHARS` 文字までにする。 ログ専用の診断（`DiagKind::log_only`）だけに使う。
    #[must_use]
    pub fn from_path(s: &str) -> Self {
        Self(
            s.chars()
                .filter(|c| !c.is_control() && !is_format_control(*c))
                .take(DIAG_PATH_MAX_CHARS)
                .collect(),
        )
    }

    /// 文字列を返す。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 保存するデータの種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreKind {
    /// 設定ファイル。
    Config,
    /// 実行履歴。
    History,
    /// インデックスのスナップショット。
    Snapshot,
    /// ログ。
    Log,
    /// ウィンドウの位置。
    WindowPos,
}

impl StoreKind {
    fn label(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::History => "history",
            Self::Snapshot => "snapshot",
            Self::Log => "log",
            Self::WindowPos => "window_pos",
        }
    }
}

/// 診断の詳細。 許可する値だけを持つ閉じた列挙型にする（文字列を直接受ける変形を加えない）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    /// 詳細なし。
    None,
    /// 設定のキーと、行番号（分かる場合）。
    Key {
        /// キーの名前（設定ファイル由来）。
        key: SafeText,
        /// 行番号。
        line: Option<u32>,
    },
    /// 行番号。
    Line(u32),
    /// OS のエラー番号。
    OsError(u32),
    /// 件数。
    Count(u64),
    /// 利用者が設定ファイルで付けた名前（インデックス名など）。
    Name(SafeText),
    /// 名前（インデックス名など）と、OS のエラー番号。
    NameOsError {
        /// 利用者が設定ファイルで付けた名前。
        name: SafeText,
        /// OS のエラー番号。
        code: u32,
    },
    /// 旧い設定のキーと、その移行先（`config.migrated_key`。 `config-redesign/2.3`）。 移行先は、コードに埋め込んだ固定の文字列である。
    Moved {
        /// 旧いキーの名前（設定ファイル由来）。
        old: SafeText,
        /// 移行先のキーの名前（固定の文字列）。
        new: &'static str,
    },
    /// 読めなかったフォルダーのパス。 ログ専用の診断だけが持つ（`watcher-scanner/4.5`。 `nfr/6.3` の再確認済み）。
    Path(SafeText),
    /// 保存するデータの種類。
    Store(StoreKind),
    /// ソースの位置（パニックの記録用。 コンパイル時に決まる内部の識別だけで、利用者のデータを含まない）。
    Source {
        /// ソース ファイルの名前（パスの最後の成分）。
        file: SafeText,
        /// 行番号。
        line: u32,
    },
}

/// 設定のキー（行番号なし）の診断の詳細。 `text` は、設定ファイル由来のキーの名前（`[[launch.apps]]` の `launch.apps[0].name` のような表記）。
#[must_use]
pub fn key_detail(text: &str) -> Detail {
    Detail::Key {
        key: SafeText::from_config(text),
        line: None,
    }
}

/// 1 件の診断。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    /// 重大度。
    pub severity: Severity,
    /// 種類の識別子。
    pub id: &'static str,
    /// 英語の定型文。
    pub message: &'static str,
    /// 詳細。
    pub detail: Detail,
    /// この診断が、解消を知らせる警告の識別子（解消の通知のとき）。 画面は、その警告を外し、この診断を警告に加えない。
    pub resolves: Option<&'static str>,
    /// 画面に一定の時間表示した後、外す警告か（利用者が対応できない警告。 読めないフォルダーなど）。
    pub auto_dismiss: bool,
    /// 画面に出さず、ログにだけ残す診断か。
    pub log_only: bool,
}

impl Diag {
    /// 種類と詳細から作る。
    #[must_use]
    pub fn new<K: DiagKind>(kind: K, detail: Detail) -> Self {
        Self {
            severity: kind.severity(),
            id: kind.id(),
            message: kind.message(),
            detail,
            resolves: kind.resolves(),
            auto_dismiss: kind.auto_dismiss(),
            log_only: kind.log_only(),
        }
    }

    /// 利用者向けの 1 行の文字列にする。 OS のメッセージと内部の情報を含めない（`nfr/1.5`、`nfr/6.4`）。
    #[must_use]
    pub fn render(&self) -> String {
        let mut s = String::from(self.message);
        let _ = match &self.detail {
            Detail::None => Ok(()),
            Detail::Key { key, line: Some(l) } => write!(s, " [key: {}, line {l}]", key.as_str()),
            Detail::Key { key, line: None } => write!(s, " [key: {}]", key.as_str()),
            Detail::Line(l) => write!(s, " [line {l}]"),
            Detail::OsError(c) => write!(s, " [os error {c}]"),
            Detail::Count(n) => write!(s, " [count {n}]"),
            Detail::Name(n) => write!(s, " [name: {}]", n.as_str()),
            Detail::NameOsError { name, code } => {
                write!(s, " [name: {}, os error {code}]", name.as_str())
            }
            Detail::Moved { old, new } => write!(s, " [old: {}, new: {new}]", old.as_str()),
            Detail::Path(p) => write!(s, " [path: {}]", p.as_str()),
            Detail::Store(k) => write!(s, " [{}]", k.label()),
            Detail::Source { file, line } => write!(s, " [at {}:{line}]", file.as_str()),
        };
        s
    }

    /// ログの 1 行の、種別と識別子と詳細の部分（時刻は、ログが付ける）。
    #[must_use]
    pub fn log_text(&self) -> String {
        format!("{} {} {}", self.severity.label(), self.id, self.render())
    }
}

/// 識別子ごとの最初の診断だけを、順序を保って残す（画面用。 `DiagBag::shown` と同じ規則。 ログには、すべてを残す）。
///
/// 旧キーの診断（`config.migrated_key`）は、末尾に移す。 状態の行は、最新の警告を表示するため、旧い設定が見つかったことが、
/// 旧い設定の結果として起きる別の警告（例: 有効なインデックスがない）に隠れないようにする（`config-redesign/2.4`。
/// 実機の確認で、インデックス 0 件の警告だけが見えた）。
#[must_use]
pub fn first_per_id(diags: Vec<Diag>) -> Vec<Diag> {
    let mut seen: Vec<&'static str> = Vec::new();
    let (mut migrated, mut others): (Vec<Diag>, Vec<Diag>) = diags
        .into_iter()
        .filter(|d| {
            let first = !seen.contains(&d.id);
            seen.push(d.id);
            first
        })
        .partition(|d| d.id == CommonDiag::ConfigMigratedKey.id());
    others.append(&mut migrated);
    others
}

/// 診断を集める。 同じ識別子は、画面では 1 回だけ数える。 ログには、すべてを渡す。
#[derive(Debug, Default)]
pub struct DiagBag {
    all: Vec<Diag>,
    /// 追加した診断の識別子（最初の 1 件の判定を、件数に関わらず、一定の時間で行う）。
    seen: std::collections::HashSet<&'static str>,
    dropped: u64,
}

impl DiagBag {
    /// 空の入れ物を作る。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 診断を追加する。 同じ識別子の診断が、まだなければ `true` を返す。
    /// 件数が上限に達した後も、識別子ごとの最初の 1 件は保持する（軽微な診断が多数あっても、別の種類の診断を失わない。
    /// 保持する数は、識別子の種類の数で抑えられる。 全体レビュー CFG-11）。
    pub fn push(&mut self, d: Diag) -> bool {
        let first = self.seen.insert(d.id);
        if first || self.all.len() < DIAG_BAG_MAX {
            self.all.push(d);
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
        first
    }

    /// すべての診断（ログ用）。
    #[must_use]
    pub fn all(&self) -> &[Diag] {
        &self.all
    }

    /// 識別子ごとの最初の診断（画面用）。
    #[must_use]
    pub fn shown(&self) -> Vec<&Diag> {
        let mut seen: Vec<&'static str> = Vec::new();
        let mut out = Vec::new();
        for d in &self.all {
            if !seen.contains(&d.id) {
                seen.push(d.id);
                out.push(d);
            }
        }
        out
    }

    /// 上限を超えて、保持しなかった診断の数。
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// 保持している診断を、取り出す（次の入れ物に移すとき）。
    pub fn take(&mut self) -> Vec<Diag> {
        self.seen.clear();
        std::mem::take(&mut self.all)
    }
}

/// `nfr` が発行する診断の種類（設定、保存先、ストア、内部エラー）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommonDiag {
    /// 設定ファイルの構文の誤り。
    ConfigSyntax,
    /// 設定ファイルが上限を超えた。
    ConfigTooLarge,
    /// 設定ファイルが UTF-8 でない。
    ConfigNotUtf8,
    /// 設定ファイルを読めない。
    ConfigUnreadable,
    /// 設定の未知のキー。
    ConfigUnknownKey,
    /// 旧い版の設定のキー。 読まずに、移行先を案内する（`config-redesign/2.1`）。
    ConfigMigratedKey,
    /// 設定の値が、型または範囲として不正。
    ConfigInvalidValue,
    /// パスの環境変数が未定義。
    ConfigEnvUndefined,
    /// 保存先を決められない、または作成できない。
    StorageUnavailable,
    /// 保存先に書き込めない。
    StorageReadOnly,
    /// データの保存に失敗した（一時的な失敗）。
    StoreWriteFailed,
    /// ストアの内容が破損している。
    StoreCorrupt,
    /// ストアのファイルが上限を超えた。
    StoreTooLarge,
    /// ストアのファイルを読めなかった（入出力の失敗。 破損ではない）。
    StoreUnreadable,
    /// 内部のエラー（パニック）。
    InternalPanic,
}

impl DiagKind for CommonDiag {
    fn id(self) -> &'static str {
        match self {
            Self::ConfigSyntax => "config.syntax",
            Self::ConfigTooLarge => "config.too_large",
            Self::ConfigNotUtf8 => "config.not_utf8",
            Self::ConfigUnreadable => "config.unreadable",
            Self::ConfigUnknownKey => "config.unknown_key",
            Self::ConfigMigratedKey => "config.migrated_key",
            Self::ConfigInvalidValue => "config.invalid_value",
            Self::ConfigEnvUndefined => "config.env_undefined",
            Self::StorageUnavailable => "storage.unavailable",
            Self::StorageReadOnly => "storage.read_only",
            Self::StoreWriteFailed => "store.write_failed",
            Self::StoreCorrupt => "store.corrupt",
            Self::StoreTooLarge => "store.too_large",
            Self::StoreUnreadable => "store.unreadable",
            Self::InternalPanic => "internal.panic",
        }
    }

    fn severity(self) -> Severity {
        match self {
            Self::InternalPanic => Severity::Error,
            _ => Severity::Warn,
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::ConfigSyntax => {
                "The settings file has a syntax error. Built-in defaults are used."
            }
            Self::ConfigTooLarge => {
                "The settings file is too large and was not read. Built-in defaults are used."
            }
            Self::ConfigNotUtf8 => {
                "The settings file is not valid UTF-8. Built-in defaults are used."
            }
            Self::ConfigUnreadable => {
                "The settings file could not be read. Built-in defaults are used."
            }
            Self::ConfigUnknownKey => "Unknown setting ignored.",
            Self::ConfigMigratedKey => {
                "A setting from an older version was not read. See the log for the new name, or run furler-inspect --migrate-config."
            }
            Self::ConfigInvalidValue => "Invalid setting value. The default is used for this item.",
            Self::ConfigEnvUndefined => {
                "An environment variable in a path is not defined. This definition is disabled."
            }
            Self::StorageUnavailable => "The data folder is unavailable. Nothing will be saved.",
            Self::StorageReadOnly => "The data folder is not writable. Nothing will be saved.",
            Self::StoreWriteFailed => "Saving failed. It will be retried at the next save.",
            Self::StoreCorrupt => "Saved data is damaged and was not used.",
            Self::StoreTooLarge => "Saved data is too large and was not used.",
            Self::StoreUnreadable => "Saved data could not be read and was not used.",
            Self::InternalPanic => "An internal error occurred.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 双方向の制御文字とゼロ幅の文字は、画面とログに出さない（全体レビュー A27）。
    #[test]
    fn nfr_6_3_safe_text_drops_bidirectional_and_zero_width_format_characters() {
        let t = SafeText::from_config("a\u{202E}b\u{200B}c\u{2066}d\u{FEFF}e\u{00AD}f\ng");
        assert_eq!(t.as_str(), "abcdefg");
        assert_eq!(SafeText::from_config("日本語 ok").as_str(), "日本語 ok");
    }

    const ALL_COMMON: [CommonDiag; 15] = [
        CommonDiag::ConfigSyntax,
        CommonDiag::ConfigTooLarge,
        CommonDiag::ConfigNotUtf8,
        CommonDiag::ConfigUnreadable,
        CommonDiag::ConfigUnknownKey,
        CommonDiag::ConfigMigratedKey,
        CommonDiag::ConfigInvalidValue,
        CommonDiag::ConfigEnvUndefined,
        CommonDiag::StorageUnavailable,
        CommonDiag::StorageReadOnly,
        CommonDiag::StoreWriteFailed,
        CommonDiag::StoreCorrupt,
        CommonDiag::StoreTooLarge,
        CommonDiag::StoreUnreadable,
        CommonDiag::InternalPanic,
    ];

    /// 設定のキーの詳細は、行番号を持たず、キーの名前から制御文字と書式制御文字を除く（nfr/6.3）。
    #[test]
    fn nfr_6_3_key_detail_has_no_line_and_a_sanitized_key() {
        assert_eq!(
            key_detail("external[0].name"),
            Detail::Key {
                key: SafeText::from_config("external[0].name"),
                line: None,
            }
        );
        let Detail::Key { key, line } = key_detail("a\nb\u{202E}c") else {
            panic!("a key detail");
        };
        assert_eq!(key.as_str(), "abc");
        assert_eq!(line, None);
    }

    fn details() -> Vec<Detail> {
        vec![
            Detail::None,
            Detail::Key {
                key: SafeText::from_config("ui.rows"),
                line: Some(3),
            },
            Detail::Key {
                key: SafeText::from_config("a\nb\u{0}c"),
                line: None,
            },
            Detail::Line(7),
            Detail::OsError(5),
            Detail::Count(u64::MAX),
            Detail::Name(SafeText::from_config("Start\tMenu\r\n")),
            Detail::Store(StoreKind::History),
            Detail::Moved {
                old: SafeText::from_config("default_index\n\u{202E}"),
                new: "indexes.default",
            },
            Detail::Path(SafeText::from_path("C:\\a\nb\\c")),
            Detail::Source {
                file: SafeText::from_config("y.rs"),
                line: 42,
            },
        ]
    }

    #[test]
    fn nfr_1_5_nfr_6_4_render_is_one_line_without_control_chars() {
        for kind in ALL_COMMON {
            for d in details() {
                let text = Diag::new(kind, d).render();
                assert!(!text.chars().any(char::is_control), "{text:?}");
                let log = Diag::new(kind, Detail::None).log_text();
                assert!(!log.chars().any(char::is_control), "{log:?}");
            }
        }
    }

    #[test]
    fn nfr_6_3_safe_text_removes_control_chars_and_limits_length() {
        assert_eq!(SafeText::from_config("a\nb\u{0}c\u{7f}").as_str(), "abc");
        let long = "x".repeat(200);
        assert_eq!(
            SafeText::from_config(&long).as_str().chars().count(),
            DIAG_TEXT_MAX_CHARS
        );
        let multibyte = "あ".repeat(100);
        assert_eq!(
            SafeText::from_config(&multibyte).as_str().chars().count(),
            DIAG_TEXT_MAX_CHARS
        );
    }

    #[test]
    fn nfr_6_4_render_uses_only_fixed_message_and_allowed_detail() {
        let d = Diag::new(
            CommonDiag::ConfigUnknownKey,
            Detail::Key {
                key: SafeText::from_config("ui.foo"),
                line: Some(12),
            },
        );
        assert_eq!(
            d.render(),
            "Unknown setting ignored. [key: ui.foo, line 12]"
        );
        let d = Diag::new(CommonDiag::StoreCorrupt, Detail::Store(StoreKind::Snapshot));
        assert_eq!(
            d.render(),
            "Saved data is damaged and was not used. [snapshot]"
        );
    }

    /// config-redesign/2.3: 旧いキーと移行先が、1 行の詳細になる。 制御文字は除く。
    #[test]
    fn config_redesign_2_3_a_migrated_key_names_the_old_and_the_new_key() {
        let d = Diag::new(
            CommonDiag::ConfigMigratedKey,
            Detail::Moved {
                old: SafeText::from_config("default_index\n"),
                new: "indexes.default",
            },
        );
        assert_eq!(d.id, "config.migrated_key");
        assert_eq!(d.severity, Severity::Warn);
        assert!(
            d.render()
                .ends_with("[old: default_index, new: indexes.default]")
        );
        assert!(!d.log_only, "the screen shows it once, the log shows each");
    }

    /// config-redesign/2.4: 同じ ID は、画面では 1 回だけ数え、ログには、すべてを渡す。
    #[test]
    fn config_redesign_2_4_many_migrated_keys_are_shown_once() {
        let mut bag = DiagBag::new();
        for new in ["indexes.default", "indexes.exclude", "keys.bindings"] {
            bag.push(Diag::new(
                CommonDiag::ConfigMigratedKey,
                Detail::Moved {
                    old: SafeText::from_config("old"),
                    new,
                },
            ));
        }
        assert_eq!(bag.all().len(), 3, "the log keeps every diagnostic");
        let shown = bag.shown();
        assert_eq!(shown.len(), 1, "the screen shows the id once");
    }

    #[test]
    fn nfr_1_5_ids_are_unique_and_messages_are_english_ascii() {
        let mut ids: Vec<&str> = ALL_COMMON.iter().map(|k| k.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ALL_COMMON.len());
        for k in ALL_COMMON {
            assert!(k.message().is_ascii() && !k.message().is_empty());
            assert!(k.id().is_ascii());
        }
    }

    /// 共通の診断は、どれも解消の通知ではない（既定の実装を使う）。 解消の通知にすると、画面が別の警告を外す。
    #[test]
    fn nfr_6_1_common_diags_resolve_no_other_warning() {
        for k in ALL_COMMON {
            assert_eq!(Diag::new(k, Detail::None).resolves, None, "{k:?}");
        }
    }

    #[test]
    fn nfr_6_1_bag_shows_each_id_once_but_keeps_all_for_the_log() {
        let mut bag = DiagBag::new();
        assert!(bag.push(Diag::new(CommonDiag::ConfigUnknownKey, Detail::Line(1))));
        assert!(!bag.push(Diag::new(CommonDiag::ConfigUnknownKey, Detail::Line(2))));
        assert!(bag.push(Diag::new(CommonDiag::StoreCorrupt, Detail::None)));
        assert_eq!(bag.all().len(), 3);
        assert_eq!(bag.shown().len(), 2);
        assert_eq!(
            bag.shown().first().map(|d| d.detail.clone()),
            Some(Detail::Line(1))
        );
    }

    /// 画面に出す診断は、識別子ごとの最初の 1 件だけにする（全体レビュー UIR-04。 `DiagBag::shown` と同じ規則）。
    #[test]
    fn nfr_6_1_first_per_id_keeps_the_first_of_each_id_in_order() {
        let list = vec![
            Diag::new(CommonDiag::ConfigUnknownKey, Detail::Line(1)),
            Diag::new(CommonDiag::StoreCorrupt, Detail::None),
            Diag::new(CommonDiag::ConfigUnknownKey, Detail::Line(2)),
            Diag::new(CommonDiag::StoreCorrupt, Detail::None),
        ];
        let out = first_per_id(list);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].detail, Detail::Line(1));
        assert_eq!(out[1].id, "store.corrupt");
        assert!(first_per_id(Vec::new()).is_empty());
    }

    /// config-redesign/2.4: 旧キーの診断は、画面の警告の末尾（状態の行に表示される最新の位置）に移る。 ほかの順序は保つ。
    #[test]
    fn config_redesign_2_4_the_migrated_key_diagnostic_is_the_latest_on_the_screen() {
        let moved = |new| {
            Diag::new(
                CommonDiag::ConfigMigratedKey,
                Detail::Moved {
                    old: SafeText::from_config("old"),
                    new,
                },
            )
        };
        let list = vec![
            moved("a"),
            Diag::new(CommonDiag::ConfigUnknownKey, Detail::Line(1)),
            moved("b"),
            Diag::new(CommonDiag::StoreCorrupt, Detail::None),
        ];
        let ids: Vec<&str> = first_per_id(list).iter().map(|d| d.id).collect();
        assert_eq!(
            ids,
            ["config.unknown_key", "store.corrupt", "config.migrated_key"]
        );
    }

    #[test]
    fn nfr_7_2_bag_is_bounded() {
        let mut bag = DiagBag::new();
        for i in 0..(DIAG_BAG_MAX + 25) {
            bag.push(Diag::new(
                CommonDiag::ConfigUnknownKey,
                Detail::Count(i as u64),
            ));
        }
        assert_eq!(bag.all().len(), DIAG_BAG_MAX);
        assert_eq!(bag.dropped(), 25);
    }

    /// 取り出した後は、同じ識別子の診断が、再び最初になる。
    #[test]
    fn nfr_6_1_take_forgets_the_seen_ids() {
        let mut bag = DiagBag::new();
        assert!(bag.push(Diag::new(CommonDiag::StoreCorrupt, Detail::None)));
        assert_eq!(bag.take().len(), 1);
        assert!(bag.push(Diag::new(CommonDiag::StoreCorrupt, Detail::None)));
    }

    /// 上限の後も、別の識別子の最初の診断は、保持する（全体レビュー CFG-11）。 同じ識別子の 2 件目以降は、捨てる。
    #[test]
    fn nfr_7_2_a_full_bag_still_keeps_the_first_diagnostic_of_a_new_id() {
        let mut bag = DiagBag::new();
        for i in 0..(DIAG_BAG_MAX + 5) {
            bag.push(Diag::new(
                CommonDiag::ConfigUnknownKey,
                Detail::Count(i as u64),
            ));
        }
        assert!(bag.push(Diag::new(CommonDiag::StoreCorrupt, Detail::None)));
        assert!(!bag.push(Diag::new(CommonDiag::StoreCorrupt, Detail::None)));
        assert_eq!(bag.all().len(), DIAG_BAG_MAX + 1);
        assert_eq!(bag.dropped(), 6);
        let ids: Vec<&str> = bag.shown().iter().map(|d| d.id).collect();
        assert_eq!(ids, vec!["config.unknown_key", "store.corrupt"]);
    }

    #[test]
    fn nfr_6_4_panic_is_error_severity() {
        assert_eq!(CommonDiag::InternalPanic.severity(), Severity::Error);
        assert_eq!(CommonDiag::ConfigSyntax.severity(), Severity::Warn);
    }
}
