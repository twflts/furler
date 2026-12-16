//! 行と状態の書式（`ui/8.1`〜`8.8`、`3.1`）。 TOML の解析と検証、既定、配置。
//!
//! 候補の行と状態の行は、要素の列として書く。 要素の種類にもキーにも、安全な表示（`safe_text`）を無効にする手段はない。
//! 名前とパスは、常に `render_name` と `render_dir` を通る（要件 8.7）。

use super::decor::{
    DecorEnv, RegexRule, Role, RowContext, Select, StyleRule, When, decorate,
    ensure_extension_distinct,
};
use super::listmodel::CountSummary;
use super::safe_text::{self, Rendered, Seg, Style, TruncateFrom, min_ext_keep_cols, truncate};
use super::settings::UiDiag;
use super::status::{StatusInfo, StatusKind, status_value};
pub use super::textstyle::ColorSpec;
use super::textstyle::{Attrs, Decor, Patch};
use crate::common::config_read::{ConfigDoc, Item, Section};
use crate::common::diag::{Detail, Diag, DiagBag, SafeText};
use crate::index::flags::ItemFlags;
use std::ops::Range;

/// 要素の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElemKind {
    /// 選択の記号（行）。
    Mark,
    /// アイコン（行）。
    Icon,
    /// 名前（行）。
    Name,
    /// パス（行）。
    Dir,
    /// 項目の種類（行。 `ui/8.10`）。
    Kind,
    /// 検索モード（状態）。
    Mode,
    /// インデックスの名前（状態）。
    Index,
    /// 一致の件数（状態）。
    Count,
    /// インデックスの作業の状態（状態）。
    State,
    /// 選択した件数（状態）。
    Selection,
    /// 警告（状態）。
    Notice,
    /// 種類の絞り込み（状態。 `ui/8.11`）。
    Filter,
    /// 固定の文字列（共通）。
    Text,
    /// 空白（共通）。
    Space,
    /// 残りの桁を埋める空白（共通）。
    Fill,
}

/// 書式が使われる場所。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// 候補の行。
    Row,
    /// 状態の行。
    Status,
}

impl ElemKind {
    fn from_name(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "mark" => Self::Mark,
            "icon" => Self::Icon,
            "name" => Self::Name,
            "dir" => Self::Dir,
            "kind" => Self::Kind,
            "mode" => Self::Mode,
            "index" => Self::Index,
            "count" => Self::Count,
            "state" => Self::State,
            "selection" => Self::Selection,
            "notice" => Self::Notice,
            "filter" => Self::Filter,
            "text" => Self::Text,
            "space" => Self::Space,
            "fill" => Self::Fill,
            _ => return None,
        })
    }

    fn allowed_in(self, ctx: Context) -> bool {
        match self {
            Self::Mark | Self::Icon | Self::Name | Self::Dir | Self::Kind => ctx == Context::Row,
            Self::Mode
            | Self::Index
            | Self::Count
            | Self::State
            | Self::Selection
            | Self::Notice
            | Self::Filter => ctx == Context::Status,
            Self::Text | Self::Space | Self::Fill => true,
        }
    }

    /// この種類で使えるキー（`type` を除く）。
    fn allowed_keys(self) -> &'static [&'static str] {
        match self {
            Self::Icon | Self::Fill => &[],
            Self::Space => &["width"],
            Self::Kind => &[
                "dir",
                "link",
                "system",
                "cloud",
                "file",
                "color",
                "bold",
                "italic",
                "underline",
                "strike",
                "styles",
                "prefix",
                "suffix",
                "max_width",
                "ellipsis",
                "truncate",
            ],
            Self::Text => &[
                "text",
                "color",
                "bold",
                "italic",
                "underline",
                "strike",
                "styles",
                "prefix",
                "suffix",
                "max_width",
                "ellipsis",
                "truncate",
            ],
            Self::Mark | Self::Name | Self::Dir => &[
                "color",
                "bold",
                "italic",
                "underline",
                "strike",
                "styles",
                "prefix",
                "suffix",
                "max_width",
                "ellipsis",
                "truncate",
            ],
            _ => &[
                "color",
                "bold",
                "italic",
                "underline",
                "strike",
                "prefix",
                "suffix",
                "max_width",
                "ellipsis",
                "truncate",
            ],
        }
    }
}

/// 要素 1 つの書式。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elem {
    /// 種類。
    pub kind: ElemKind,
    /// 色。
    pub color: ColorSpec,
    /// 飾り（太字、斜体、下線、取り消し線）。 規則の前の初期値（要件 14.3）。
    pub attrs: Attrs,
    /// 装飾の規則（要件 14）。 候補の行の `mark`、`name`、`dir`、`kind`、`text` だけが持つ。
    pub styles: Vec<StyleRule>,
    /// 値があるときだけ、値の前に表示する文字列。
    pub prefix: String,
    /// 値があるときだけ、値の後に表示する文字列。
    pub suffix: String,
    /// 最大の桁数（`cell_width` の合計）。
    pub max_width: Option<usize>,
    /// 省略の記号。
    pub ellipsis: String,
    /// 省略する位置。
    pub truncate: TruncateFrom,
    /// `text` の文字列。
    pub text: String,
    /// `space` の桁数。
    pub width: usize,
    /// `kind` の、種類ごとの文字列。
    pub kind_labels: KindLabels,
}

/// 要素 `kind` の、種類ごとの文字列（`ui/8.10`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindLabels {
    /// フォルダー。
    pub dir: String,
    /// 再解析ポイント（リンク、ジャンクション）。
    pub link: String,
    /// システム属性。
    pub system: String,
    /// 内容がローカルにない（クラウド）。
    pub cloud: String,
    /// どれにも当たらない（ファイル）。
    pub file: String,
}

impl Default for KindLabels {
    fn default() -> Self {
        Self {
            dir: "\\".to_string(),
            link: "@".to_string(),
            system: String::new(),
            cloud: String::new(),
            file: String::new(),
        }
    }
}

impl KindLabels {
    /// 印から、当てはまる種類の文字列を、フォルダー、リンク、システム、クラウドの順に連結する。 どれにも当たらなければ、
    /// ファイルの文字列。
    #[must_use]
    pub fn text(&self, flags: ItemFlags) -> String {
        let parts = [
            (ItemFlags::DIR, &self.dir),
            (ItemFlags::REPARSE, &self.link),
            (ItemFlags::SYSTEM, &self.system),
            (ItemFlags::ONLINE_ONLY, &self.cloud),
        ];
        let mut out = String::new();
        let mut any = false;
        for (bit, label) in parts {
            if flags.has(bit) {
                any = true;
                out.push_str(label);
            }
        }
        if any { out } else { self.file.clone() }
    }
}

impl Elem {
    /// 要素の指定（飾りと色）。 規則の前の初期値で、前後の文字列にも使う（要件 14.3）。
    #[must_use]
    pub fn base_decor(&self) -> Decor {
        Decor {
            attrs: self.attrs,
            color: self.color,
        }
    }

    /// 種類だけを指定した、既定の要素。
    #[must_use]
    pub fn new(kind: ElemKind) -> Self {
        Self {
            kind,
            color: ColorSpec::Default,
            attrs: Attrs::default(),
            styles: Vec::new(),
            prefix: String::new(),
            suffix: String::new(),
            max_width: None,
            ellipsis: "…".to_string(),
            truncate: TruncateFrom::End,
            text: String::new(),
            width: 1,
            kind_labels: KindLabels::default(),
        }
    }
}

/// 1 行ぶんの要素の列。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineFormat {
    /// 要素。
    pub elements: Vec<Elem>,
}

/// 書式（複数行）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    /// 行。
    pub lines: Vec<LineFormat>,
}

impl Format {
    /// 要素の指定または規則のどれかが、斜体を指定しているか。 斜体のフォントを作るかの判定に使う（要件 14）。
    #[must_use]
    pub fn uses_italic(&self) -> bool {
        self.lines.iter().flat_map(|l| &l.elements).any(|e| {
            e.attrs.has(Attrs::ITALIC) || e.styles.iter().any(|r| r.patch.italic == Some(true))
        })
    }
}

/// 既定の候補の行。 `mark`、`icon`、`name`、`fill`、`dir`（目立たせない色、先頭を省略）の 1 行。
#[must_use]
pub fn default_row_format() -> Format {
    let mut mark = Elem::new(ElemKind::Mark);
    mark.suffix = " ".to_string();
    let mut dir = Elem::new(ElemKind::Dir);
    dir.color = ColorSpec::Dim;
    dir.truncate = TruncateFrom::Start;
    Format {
        lines: vec![LineFormat {
            elements: vec![
                mark,
                Elem::new(ElemKind::Icon),
                Elem::new(ElemKind::Name),
                Elem::new(ElemKind::Fill),
                dir,
            ],
        }],
    }
}

/// 既定の状態の行の、警告の要素。 長い警告が、他の要素と重ならないよう、桁数を限り、超える分は省略する（全文は、ログにある）。
fn notice_element() -> Elem {
    let mut e = Elem::new(ElemKind::Notice);
    e.suffix = "  ".to_string();
    e.max_width = Some(NOTICE_MAX_COLS);
    e
}

/// 既定の状態の行の、警告の最大の桁数（`cell_width` の合計）。
const NOTICE_MAX_COLS: usize = 36;

/// 既定の状態の行。
#[must_use]
pub fn default_status_format() -> Format {
    let with = |kind: ElemKind, prefix: &str, suffix: &str| {
        let mut e = Elem::new(kind);
        e.prefix = prefix.to_string();
        e.suffix = suffix.to_string();
        e
    };
    Format {
        lines: vec![LineFormat {
            elements: vec![
                with(ElemKind::Mode, "", " "),
                // 種類の絞り込み（`ui/8.11`）。 すべての間は値がなく、描かない（従来の見た目のまま）。
                with(ElemKind::Filter, "", " "),
                with(ElemKind::Index, "[", "]"),
                Elem::new(ElemKind::Fill),
                // 警告（最新と総数）。 要件 5.1、5.2。 なかったため、警告が、ログにだけ残っていた（全体レビュー A6 の確認で判明）。
                notice_element(),
                with(ElemKind::Selection, "", "  "),
                Elem::new(ElemKind::Count),
                with(ElemKind::State, " ", ""),
            ],
        }],
    }
}

fn parse_truncate(s: &str) -> Option<TruncateFrom> {
    match s.trim().to_ascii_lowercase().as_str() {
        "end" => Some(TruncateFrom::End),
        "start" => Some(TruncateFrom::Start),
        "middle" => Some(TruncateFrom::Middle),
        _ => None,
    }
}

/// 飾りのキーと、対応するビット。
const ATTR_KEYS: [(&str, u8); 4] = [
    ("bold", Attrs::BOLD),
    ("italic", Attrs::ITALIC),
    ("underline", Attrs::UNDERLINE),
    ("strike", Attrs::STRIKE),
];

/// 1 つの要素の規則の数の上限。
const MAX_STYLE_RULES: usize = 16;
/// 1 つの要素の、正規表現の規則の数の上限（描画のたびに評価するため。 PoC-18）。
const MAX_REGEX_RULES: usize = 4;

/// 真偽のキー（なければ `None`、型の誤りは `scratch` に警告）。
fn optional_bool(sec: &Section<'_>, key: &str, scratch: &mut DiagBag) -> Option<bool> {
    sec.contains(key).then(|| sec.get_bool(key, false, scratch))
}

/// `when`（項目の条件）を読む。 未知のキーと型の誤りは `None`。
fn parse_when(rule: &Section<'_>, scratch: &mut DiagBag) -> Option<When> {
    let Some(sec) = rule.subsection("when", scratch) else {
        // 表でない値は、`subsection` が `scratch` に警告する。 なければ条件なし。
        return Some(When::default());
    };
    let keys = sec.key_names();
    const KEYS: [&str; 6] = ["dir", "link", "system", "cloud", "pinned", "index"];
    if keys.iter().any(|k| !KEYS.contains(&k.as_str())) {
        return None;
    }
    Some(When {
        dir: optional_bool(&sec, "dir", scratch),
        link: optional_bool(&sec, "link", scratch),
        system: optional_bool(&sec, "system", scratch),
        cloud: optional_bool(&sec, "cloud", scratch),
        pinned: optional_bool(&sec, "pinned", scratch),
        index: sec.get_opt_str("index", scratch),
    })
}

/// 規則 1 つを読む。 誤りは `None`。
fn parse_style_rule(sec: &Section<'_>, kind: ElemKind, scratch: &mut DiagBag) -> Option<StyleRule> {
    let keys = sec.key_names();
    const KEYS: [&str; 8] = [
        "match",
        "pattern",
        "when",
        "bold",
        "italic",
        "underline",
        "strike",
        "color",
    ];
    if keys.iter().any(|k| !KEYS.contains(&k.as_str())) {
        return None;
    }
    let match_name = if sec.contains("match") {
        sec.get_opt_str("match", scratch)?
    } else {
        "all".to_string()
    };
    let is_name = kind == ElemKind::Name;
    let has_match_kinds = is_name || kind == ElemKind::Dir;
    // 一致の指定は、名前と親ディレクトリだけが、全体以外を使える。 拡張子と拡張子を除く名前は、名前だけ（要件 14.4）。
    let select = match match_name.trim().to_ascii_lowercase().as_str() {
        "all" => Select::All,
        "ext" if is_name => Select::Ext,
        "stem" if is_name => Select::Stem,
        "hit" if has_match_kinds => Select::Hit,
        "regex" if has_match_kinds => {
            let source = sec.get_opt_str("pattern", scratch)?;
            Select::Regex(RegexRule::new(&source).ok()?)
        }
        _ => return None,
    };
    if !matches!(select, Select::Regex(_)) && sec.contains("pattern") {
        return None;
    }
    let color = if sec.contains("color") {
        Some(ColorSpec::parse(&sec.get_opt_str("color", scratch)?, true)?)
    } else {
        None
    };
    Some(StyleRule {
        select,
        when: parse_when(sec, scratch)?,
        patch: Patch {
            bold: optional_bool(sec, "bold", scratch),
            italic: optional_bool(sec, "italic", scratch),
            underline: optional_bool(sec, "underline", scratch),
            strike: optional_bool(sec, "strike", scratch),
            color,
        },
    })
}

/// `styles`（規則の配列）を読む。 数の超過と規則の誤りは `None`（書式全体の誤り）。
fn parse_styles(
    sec: &Section<'_>,
    kind: ElemKind,
    scratch: &mut DiagBag,
) -> Option<Vec<StyleRule>> {
    let items = sec.get_array("styles", scratch)?;
    if items.len() > MAX_STYLE_RULES {
        return None;
    }
    let mut rules = Vec::with_capacity(items.len());
    for item in &items {
        let Item::Table(rule_sec) = item else {
            return None;
        };
        rules.push(parse_style_rule(rule_sec, kind, scratch)?);
    }
    let regex_count = rules
        .iter()
        .filter(|r| matches!(r.select, Select::Regex(_)))
        .count();
    (regex_count <= MAX_REGEX_RULES).then_some(rules)
}

/// 要素 1 つを検証して読む。 誤りは `None`（書式全体の誤り）。
fn parse_elem(sec: &Section<'_>, ctx: Context) -> Option<Elem> {
    let keys = sec.key_names();
    let mut scratch = DiagBag::new();
    let kind_name = sec.get_opt_str("type", &mut scratch)?;
    let kind = ElemKind::from_name(&kind_name).filter(|k| k.allowed_in(ctx))?;
    let allowed = kind.allowed_keys();
    if keys
        .iter()
        .any(|k| k != "type" && !allowed.contains(&k.as_str()))
    {
        return None;
    }
    let mut e = Elem::new(kind);
    if sec.contains("color") {
        e.color = ColorSpec::parse(&sec.get_opt_str("color", &mut scratch)?, false)?;
    }
    for (key, flag) in ATTR_KEYS {
        if sec.contains(key) {
            let on = sec.get_bool(key, false, &mut scratch);
            e.attrs = e.attrs.with(flag, on);
        }
    }
    if sec.contains("styles") {
        // 規則は、候補の行の、`mark`、`name`、`dir`、`kind`、`text` だけが持つ（`allowed_keys` が、種類を絞る）。
        if ctx != Context::Row {
            return None;
        }
        e.styles = parse_styles(sec, kind, &mut scratch)?;
    }
    // 前置と後置と省略の記号は、ファイル名と同じく、書字方向の制御などを可視化する（全体レビュー UIR-06。 `ui/4.2`）。
    e.prefix = sec
        .get_opt_str("prefix", &mut scratch)
        .map(|s| safe_text::render_dir(&s).text())
        .unwrap_or_default();
    e.suffix = sec
        .get_opt_str("suffix", &mut scratch)
        .map(|s| safe_text::render_dir(&s).text())
        .unwrap_or_default();
    if sec.contains("max_width") {
        let v = sec.get_int("max_width", 1..=100_000, 0, &mut scratch);
        e.max_width = Some(usize::try_from(v).ok().filter(|v| *v >= 1)?);
    }
    if sec.contains("ellipsis") {
        e.ellipsis = safe_text::render_dir(&sec.get_opt_str("ellipsis", &mut scratch)?).text();
    }
    if sec.contains("truncate") {
        e.truncate = parse_truncate(&sec.get_opt_str("truncate", &mut scratch)?)?;
        // 名前は、拡張子を残すため、末尾の省略だけを受け付ける。
        if kind == ElemKind::Name && e.truncate != TruncateFrom::End {
            return None;
        }
    }
    if kind == ElemKind::Text {
        e.text = sec.get_opt_str("text", &mut scratch)?;
    }
    if kind == ElemKind::Kind {
        let labels = &mut e.kind_labels;
        for (key, slot) in [
            ("dir", &mut labels.dir),
            ("link", &mut labels.link),
            ("system", &mut labels.system),
            ("cloud", &mut labels.cloud),
            ("file", &mut labels.file),
        ] {
            if sec.contains(key) {
                *slot = sec.get_opt_str(key, &mut scratch)?;
            }
        }
    }
    if kind == ElemKind::Space {
        let v = sec.get_int("width", 1..=200, 0, &mut scratch);
        e.width = usize::try_from(v).ok().filter(|v| *v >= 1)?;
    }
    scratch.all().is_empty().then_some(e)
}

fn parse_line(line: &Section<'_>, ctx: Context) -> Option<LineFormat> {
    let mut scratch = DiagBag::new();
    let items = line.get_array("elements", &mut scratch)?;
    if items.is_empty() || !scratch.all().is_empty() {
        return None;
    }
    let mut elements = Vec::with_capacity(items.len());
    for item in &items {
        let Item::Table(sec) = item else { return None };
        elements.push(parse_elem(sec, ctx)?);
    }
    // `fill` は、1 行に 1 つまで。
    (elements.iter().filter(|e| e.kind == ElemKind::Fill).count() <= 1)
        .then_some(LineFormat { elements })
}

fn read_format(
    doc: &ConfigDoc,
    section: &str,
    ctx: Context,
    default: &Format,
    diag: UiDiag,
    bag: &mut DiagBag,
) -> Format {
    let mut scratch = DiagBag::new();
    let ui = doc.section("ui", &mut scratch);
    // `ui` が表でないことは、`ui` を読む側が警告する。 ここで、書式の誤りを重ねない（CFG-07）。
    if !scratch.all().is_empty() {
        return default.clone();
    }
    let Some(sec) = ui.subsection(section, &mut scratch) else {
        // 書かれていない: 既定を使う。 表でない値は、誤り。
        if !scratch.all().is_empty() {
            bag.push(Diag::new(
                diag,
                Detail::Key {
                    key: SafeText::from_config(&format!("ui.{section}")),
                    line: None,
                },
            ));
        }
        return default.clone();
    };
    // `line` がない表は、書式の指定ではない（`[ui.status]` は、書体や余白だけを持てる）。 既定を使い、警告しない。
    if !sec.contains("line") {
        return default.clone();
    }
    let lines = sec.items("line", &mut scratch);
    let parsed: Option<Vec<LineFormat>> = if lines.is_empty() || !scratch.all().is_empty() {
        None
    } else {
        lines.iter().map(|l| parse_line(l, ctx)).collect()
    };
    match parsed {
        Some(lines) => Format { lines },
        None => {
            // 最初の誤りで読むのをやめるため、残りの行の中身を、未知のキーとして報告しない。
            for l in &lines {
                l.skip_all();
            }
            bag.push(Diag::new(
                diag,
                Detail::Key {
                    key: SafeText::from_config(&format!("ui.{section}.line")),
                    line: None,
                },
            ));
            default.clone()
        }
    }
}

/// `[[ui.list.line]]` を読む。 誤りは、書式全体を既定にして警告する（要件 8.6）。
pub fn read_row_format(doc: &ConfigDoc, bag: &mut DiagBag) -> Format {
    read_format(
        doc,
        "list",
        Context::Row,
        &default_row_format(),
        UiDiag::RowInvalid,
        bag,
    )
}

/// `[[ui.status.line]]` を読む。 誤りは、書式全体を既定にして警告する。
pub fn read_status_format(doc: &ConfigDoc, bag: &mut DiagBag) -> Format {
    read_format(
        doc,
        "status",
        Context::Status,
        &default_status_format(),
        UiDiag::StatusInvalid,
        bag,
    )
}

/// 要素の種類に対応する、装飾の要素の種類。 `mark`、`name`、`dir`、`kind`、`notice` 以外は、固定の文字列と同じ。
#[must_use]
pub fn role_of(kind: ElemKind) -> Role {
    match kind {
        ElemKind::Mark => Role::Mark,
        ElemKind::Name => Role::Name,
        ElemKind::Dir => Role::Dir,
        ElemKind::Kind => Role::Kind,
        ElemKind::Notice => Role::Notice,
        _ => Role::Text,
    }
}

/// 文字列の幅（画素）を測る。 Windows では、フォントに対する `GetTextExtentPoint32W`。
pub trait Measure {
    /// 表示する文字列の幅。 `attrs` の飾り（太字、斜体）のフォントで測る（要件 14.13）。
    fn width(&self, s: &str, attrs: Attrs) -> i32;
}

/// 配置した部品の内容。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// アイコンの領域。
    Icon,
    /// 文字列。 `Style::Ext` は下線、`Style::Mark` は記号の色で描く。
    Text(Rendered),
}

/// 配置した部品。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// 左端（行の左端からの画素）。
    pub x: i32,
    /// 幅（画素）。 描画は、この幅で切り取る。
    pub width: i32,
    /// 元の要素の種類。
    pub kind: ElemKind,
    /// 要素の色の指定。 描画は、文字ごとの装飾（`Seg::decor`）の色を使う。
    pub color: ColorSpec,
    /// 拡張子の補いが働いた（要件 14.10）。 警告の判定（`should_warn_ext_restored`）に使う。
    pub restored: bool,
    /// 内容。
    pub content: Content,
}

impl Piece {
    /// 最後の文字が、斜体か。 斜体の字形は、文字の送り幅の外（右）へ張り出すため、描画は、切り取りの範囲を右に広げる（要件 14.13）。
    #[must_use]
    pub fn ends_with_italic(&self) -> bool {
        match &self.content {
            Content::Text(r) => r
                .segs
                .last()
                .is_some_and(|s| s.decor.attrs.has(Attrs::ITALIC)),
            Content::Icon => false,
        }
    }
}

/// 要素の値の取得元。
pub trait LineSource {
    /// 行の文脈（項目の印、検索しているインデックス、現在の行か）。 `hits` は空である（要素ごとに `value` が持つ）。
    fn context(&self) -> RowContext<'_>;

    /// 要素の値。 要素の指定と規則で装飾した結果。 値がないとき `None`（前後の文字列も表示しない）。
    fn value(&self, elem: &Elem, env: &DecorEnv) -> Option<Value>;
}

/// 要素の値。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// アイコン。
    Icon,
    /// 文字列。 名前とパスは、`safe_text` を通し、規則で装飾した結果。
    Text(Rendered),
}

/// 候補 1 件の、行の要素の値。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowData {
    /// 複数選択の印（`*`）を付ける。
    pub marked: bool,
    /// 強調表示中の現在の行（要件 14.7）。
    pub current: bool,
    /// 検索しているインデックスの名前（`when.index` の判定）。
    pub index: String,
    /// 名前。
    pub name: String,
    /// パス（ディレクトリ）。
    pub dir: String,
    /// 種類と属性の印（`index/9.5`）。
    pub flags: ItemFlags,
    /// 名前の、検索語に一致した部分（バイトの範囲）。
    pub name_hits: Vec<Range<usize>>,
    /// パスの、検索語に一致した部分（バイトの範囲）。
    pub dir_hits: Vec<Range<usize>>,
}

/// 要素の文字列を、規則で装飾する。
fn decorated(text: &str, elem: &Elem, ctx: &RowContext<'_>, env: &DecorEnv) -> Value {
    Value::Text(decorate(
        text,
        role_of(elem.kind),
        elem.base_decor(),
        &elem.styles,
        ctx,
        env,
    ))
}

impl LineSource for RowData {
    fn context(&self) -> RowContext<'_> {
        RowContext {
            flags: self.flags,
            index: &self.index,
            current: self.current,
            hits: &[],
        }
    }

    fn value(&self, elem: &Elem, env: &DecorEnv) -> Option<Value> {
        let with_hits = |hits| RowContext {
            hits,
            ..self.context()
        };
        match elem.kind {
            ElemKind::Mark => {
                let mark = if self.marked { "*" } else { " " };
                Some(decorated(mark, elem, &with_hits(&[]), env))
            }
            ElemKind::Icon => Some(Value::Icon),
            ElemKind::Name => Some(decorated(
                &self.name,
                elem,
                &with_hits(&self.name_hits),
                env,
            )),
            ElemKind::Dir => (!self.dir.is_empty())
                .then(|| decorated(&self.dir, elem, &with_hits(&self.dir_hits), env)),
            ElemKind::Kind => {
                let label = elem.kind_labels.text(self.flags);
                (!label.is_empty()).then(|| decorated(&label, elem, &with_hits(&[]), env))
            }
            // 固定の文字列も、設定ファイル由来のため、可視化を通す。
            ElemKind::Text => {
                (!elem.text.is_empty()).then(|| decorated(&elem.text, elem, &with_hits(&[]), env))
            }
            _ => None,
        }
    }
}

impl LineSource for StatusInfo {
    fn context(&self) -> RowContext<'_> {
        RowContext {
            flags: ItemFlags::EMPTY,
            index: "",
            current: false,
            hits: &[],
        }
    }

    fn value(&self, elem: &Elem, env: &DecorEnv) -> Option<Value> {
        let k = match elem.kind {
            ElemKind::Mode => StatusKind::Mode,
            ElemKind::Index => StatusKind::Index,
            ElemKind::Count => StatusKind::Count,
            ElemKind::State => StatusKind::State,
            ElemKind::Selection => StatusKind::Selection,
            ElemKind::Notice => StatusKind::Notice,
            ElemKind::Filter => StatusKind::Filter,
            ElemKind::Text => {
                return (!elem.text.is_empty())
                    .then(|| decorated(&elem.text, elem, &self.context(), env));
            }
            _ => return None,
        };
        // 状態の値は、設定ファイル由来の文字列（インデックスの名前）を含むため、可視化を通す。
        status_value(k, self)
            .filter(|s| !s.is_empty())
            .map(|s| decorated(&s, elem, &self.context(), env))
    }
}

/// `CountSummary` の文字列から作る、状態の値（試験用の補助）。
#[must_use]
pub fn count_text(c: &CountSummary) -> String {
    c.text()
}

fn px_of(r: &Rendered, m: &dyn Measure) -> i32 {
    r.segs
        .iter()
        .map(|s| m.width(&s.text, s.decor.attrs))
        .fold(0i32, i32::saturating_add)
}

/// `lo..=hi` で、`fits` が真になる最大の桁数。 範囲の中で、`fits` は、桁数が小さいほど真になりやすい（単調）とする。
/// `lo` でも収まらなければ `None`。
fn largest_fit(lo: usize, hi: usize, fits: &dyn Fn(usize) -> bool) -> Option<usize> {
    if lo > hi || !fits(lo) {
        return None;
    }
    let (mut lo, mut hi) = (lo, hi);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some(lo)
}

/// 幅（画素）に収まるように省略する。 収まる最大の桁数を、二分探索で求める。 1 桁も収まらなければ空。
fn fit_px(
    r: &Rendered,
    px: i32,
    from: TruncateFrom,
    ellipsis: &str,
    keep_ext: bool,
    m: &dyn Measure,
) -> Rendered {
    if px_of(r, m) <= px {
        return r.clone();
    }
    if px <= 0 {
        return Rendered::default();
    }
    let fits = |cols: usize| px_of(&truncate(r, cols, from, ellipsis, keep_ext), m) <= px;
    let cols = r.cols();
    // 画素の幅は、桁数に対して、拡張子を残せない小さい桁数と、残せる桁数の境で、増減が逆になる（二分探索が、収まる大きい
    // 桁数を捨てる）。 境の上（拡張子を残す）を先に探し、収まらなければ、境の下を探す（`ui/4.5`、`ui/8.7`）。
    let keep_min = (keep_ext && from == TruncateFrom::End)
        .then(|| min_ext_keep_cols(r, ellipsis))
        .flatten()
        .filter(|&k| k <= cols);
    let best = keep_min
        .and_then(|k| largest_fit(k, cols, &fits))
        .or_else(|| largest_fit(0, keep_min.map_or(cols, |k| k - 1), &fits))
        .unwrap_or(0);
    let lo = best;
    let t = truncate(r, lo, from, ellipsis, keep_ext);
    if px_of(&t, m) <= px {
        t
    } else {
        Rendered::default()
    }
}

#[derive(Clone, Debug)]
struct Slot<'a> {
    elem: &'a Elem,
    /// 値（`None` は、値なし）。
    content: Option<Rendered>,
    icon: bool,
    /// 固定の幅（`space`、アイコン、`mark` の領域）。
    fixed_px: i32,
}

impl Slot<'_> {
    fn is_fill(&self) -> bool {
        self.elem.kind == ElemKind::Fill
    }

    /// 前後の文字列を含む幅。
    fn px(&self, m: &dyn Measure) -> i32 {
        if self.icon || self.fixed_px > 0 {
            return self.fixed_px;
        }
        match &self.content {
            Some(c) if !c.segs.is_empty() => m
                .width(&self.elem.prefix, self.elem.attrs)
                .saturating_add(px_of(c, m))
                .saturating_add(m.width(&self.elem.suffix, self.elem.attrs)),
            _ => 0,
        }
    }

    fn content_px(&self, m: &dyn Measure) -> i32 {
        self.content.as_ref().map_or(0, |c| px_of(c, m))
    }

    /// 内容を `deficit` 画素だけ小さくする。 小さくできた量を返す。
    fn shrink(&mut self, deficit: i32, keep_ext: bool, m: &dyn Measure) -> i32 {
        let Some(content) = self.content.clone() else {
            return 0;
        };
        let before = self.px(m);
        let budget = self.content_px(m).saturating_sub(deficit);
        let from = if self.elem.kind == ElemKind::Name {
            TruncateFrom::End
        } else {
            self.elem.truncate
        };
        let fitted = fit_px(&content, budget, from, &self.elem.ellipsis, keep_ext, m);
        self.content = Some(fitted);
        before - self.px(m)
    }
}

fn build_slots<'a>(
    line: &'a LineFormat,
    src: &dyn LineSource,
    icon_cell_px: i32,
    m: &dyn Measure,
    env: &DecorEnv,
) -> Vec<Slot<'a>> {
    line.elements
        .iter()
        .map(|elem| {
            let mut slot = Slot {
                elem,
                content: None,
                icon: false,
                fixed_px: 0,
            };
            match elem.kind {
                ElemKind::Fill => {}
                ElemKind::Icon => {
                    slot.icon = true;
                    slot.fixed_px = icon_cell_px;
                }
                ElemKind::Space => {
                    slot.fixed_px = m
                        .width(" ", elem.attrs)
                        .saturating_mul(i32::try_from(elem.width).unwrap_or(1))
                }
                _ => match src.value(elem, env) {
                    Some(Value::Icon) => {
                        slot.icon = true;
                        slot.fixed_px = icon_cell_px;
                    }
                    Some(Value::Text(r)) => slot.content = (!r.segs.is_empty()).then_some(r),
                    None => {}
                },
            }
            if let (Some(max), Some(c)) = (elem.max_width, slot.content.as_ref()) {
                let from = if elem.kind == ElemKind::Name {
                    TruncateFrom::End
                } else {
                    elem.truncate
                };
                slot.content = Some(truncate(
                    c,
                    max,
                    from,
                    &elem.ellipsis,
                    elem.kind == ElemKind::Name,
                ));
            }
            slot
        })
        .collect()
}

/// 1 行を配置する。 `avail_px` は、行の幅。 幅が足りないとき、`max_width` のない `dir`、`name`、残りの `dir`、`notice`、
/// `index` の順に削る（後ろの 2 つは、状態の行で、右端の件数と作業の状態を残すため）。
/// 削った結果、値が空になった要素は、前後の文字列も含めて表示しない。
pub fn layout_line(
    line: &LineFormat,
    src: &dyn LineSource,
    avail_px: i32,
    icon_cell_px: i32,
    m: &dyn Measure,
    env: &DecorEnv,
) -> Vec<Piece> {
    let mut slots = build_slots(line, src, icon_cell_px, m, env);
    let ctx = src.context();
    let total = |slots: &[Slot<'_>]| {
        slots
            .iter()
            .map(|s| s.px(m))
            .fold(0i32, i32::saturating_add)
    };
    let mut deficit = total(&slots).saturating_sub(avail_px);
    // 順序: 最大桁数のない dir、name、最大桁数のある dir、notice、index。
    for (kind, only_unlimited) in [
        (ElemKind::Dir, true),
        (ElemKind::Name, false),
        (ElemKind::Dir, false),
        (ElemKind::Notice, false),
        (ElemKind::Index, false),
    ] {
        for slot in slots
            .iter_mut()
            .filter(|s| s.elem.kind == kind && (!only_unlimited || s.elem.max_width.is_none()))
        {
            if deficit <= 0 {
                break;
            }
            deficit -= slot.shrink(deficit, kind == ElemKind::Name, m);
        }
    }
    let used = total(&slots);
    let fill_px = avail_px.saturating_sub(used).max(0);
    let mut x = 0i32;
    let mut out = Vec::new();
    for slot in &slots {
        if slot.is_fill() {
            x = x.saturating_add(fill_px);
            continue;
        }
        let width = slot.px(m);
        if width == 0 {
            continue;
        }
        let base = slot.elem.base_decor();
        let mut restored = false;
        let content = if slot.icon {
            Content::Icon
        } else {
            let mut segs: Vec<Seg> = Vec::new();
            if !slot.elem.prefix.is_empty() {
                segs.push(Seg {
                    text: slot.elem.prefix.clone(),
                    style: Style::Plain,
                    decor: base,
                });
            }
            if let Some(c) = &slot.content {
                // 省略の後に、拡張子が直前の文字と区別できるかを確かめ、補う（要件 14.10。 名前だけが拡張子を持つ）。
                let mut shown = c.clone();
                if slot.elem.kind == ElemKind::Name {
                    restored = ensure_extension_distinct(&mut shown, base, &ctx, env);
                }
                segs.extend(shown.segs);
            }
            if !slot.elem.suffix.is_empty() {
                segs.push(Seg {
                    text: slot.elem.suffix.clone(),
                    style: Style::Plain,
                    decor: base,
                });
            }
            Content::Text(Rendered { segs })
        };
        out.push(Piece {
            x,
            width,
            kind: slot.elem.kind,
            color: slot.elem.color,
            restored,
            content,
        });
        x = x.saturating_add(width);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};
    use crate::ui::decor::RowOptions;
    use crate::ui::safe_text::render_name;
    use crate::ui::theme::{Palette, Rgb};

    /// 1 桁 8 画素。 可視化した記号は、文字数で数える。
    struct Cols8;

    impl Measure for Cols8 {
        fn width(&self, s: &str, _attrs: Attrs) -> i32 {
            i32::try_from(render_cols(s)).unwrap_or(0) * 8
        }
    }

    fn render_cols(s: &str) -> usize {
        Rendered {
            segs: vec![Seg {
                text: s.to_string(),
                style: Style::Plain,
                decor: Decor::default(),
            }],
        }
        .cols()
    }

    fn load(text: &str) -> (ConfigDoc, DiagBag) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse")
        };
        (doc, bag)
    }

    fn row(text: &str) -> (Format, Vec<&'static str>) {
        let (doc, mut bag) = load(text);
        let f = read_row_format(&doc, &mut bag);
        doc.report_unknown(&mut bag);
        (f, bag.all().iter().map(|d| d.id).collect())
    }

    fn status(text: &str) -> (Format, Vec<&'static str>) {
        let (doc, mut bag) = load(text);
        let f = read_status_format(&doc, &mut bag);
        doc.report_unknown(&mut bag);
        (f, bag.all().iter().map(|d| d.id).collect())
    }

    fn one_line(elements: &str) -> String {
        format!("[[ui.list.line]]\nelements = [{elements}]\n")
    }

    #[test]
    fn ui_8_5_missing_format_uses_the_default_without_a_warning() {
        let (f, ids) = row("");
        assert_eq!(f, default_row_format());
        assert!(ids.is_empty());
        let (f, ids) = status("[ui]\n");
        assert_eq!(f, default_status_format());
        assert!(ids.is_empty());
    }

    #[test]
    fn ui_3_1_the_default_row_is_mark_icon_name_fill_dir() {
        let kinds: Vec<ElemKind> = default_row_format().lines[0]
            .elements
            .iter()
            .map(|e| e.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                ElemKind::Mark,
                ElemKind::Icon,
                ElemKind::Name,
                ElemKind::Fill,
                ElemKind::Dir
            ]
        );
        let dir = &default_row_format().lines[0].elements[4];
        assert_eq!(
            (dir.color, dir.truncate),
            (ColorSpec::Dim, TruncateFrom::Start)
        );
    }

    #[test]
    fn ui_8_3_valid_formats_are_read_with_every_element_key() {
        let text = one_line(
            "{ type = \"mark\", suffix = \" \", color = \"accent\", bold = true }, { type = \"icon\" }, { type = \"name\", max_width = 60, ellipsis = \"...\" }, { type = \"text\", text = \" - \", color = \"#102030\" }, { type = \"space\", width = 2 }, { type = \"fill\" }, { type = \"dir\", color = \"dim\", truncate = \"middle\", prefix = \"(\", suffix = \")\" }",
        );
        let (f, ids) = row(&text);
        assert!(ids.is_empty(), "{ids:?}");
        let e = &f.lines[0].elements;
        assert_eq!(e.len(), 7);
        assert_eq!(
            (
                e[0].kind,
                e[0].suffix.as_str(),
                e[0].color,
                e[0].attrs.has(Attrs::BOLD)
            ),
            (ElemKind::Mark, " ", ColorSpec::Accent, true)
        );
        assert_eq!((e[2].max_width, e[2].ellipsis.as_str()), (Some(60), "..."));
        assert_eq!(
            (e[3].text.as_str(), e[3].color),
            (" - ", ColorSpec::Rgb(Rgb(0x10, 0x20, 0x30)))
        );
        assert_eq!(e[4].width, 2);
        assert_eq!(
            (e[6].truncate, e[6].prefix.as_str(), e[6].suffix.as_str()),
            (TruncateFrom::Middle, "(", ")")
        );
    }

    #[test]
    fn ui_8_4_multiple_lines_are_read_in_order() {
        let text = format!(
            "{}{}",
            one_line("{ type = \"name\" }"),
            one_line("{ type = \"dir\" }")
        );
        let (f, ids) = row(&text);
        assert!(ids.is_empty());
        assert_eq!(f.lines.len(), 2);
        assert_eq!(f.lines[0].elements[0].kind, ElemKind::Name);
        assert_eq!(f.lines[1].elements[0].kind, ElemKind::Dir);
        // mark と name のない行も、有効。
        assert!(row(&one_line("{ type = \"dir\" }")).1.is_empty());
    }

    #[test]
    fn ui_8_6_every_kind_of_error_resets_the_whole_row_format_with_one_warning() {
        let bad = [
            one_line("{ type = \"bogus\" }"),
            one_line("{ type = \"icon\", underline = true }"),
            one_line("{ type = \"fill\", italic = true }"),
            one_line("{ type = \"space\", strike = true }"),
            one_line("{ type = \"name\", ext_style = \"plain\" }"),
            one_line("{ type = \"name\", safe = false }"),
            one_line("{ type = \"name\", truncate = \"start\" }"),
            one_line("{ type = \"name\", truncate = \"sideways\" }"),
            one_line("{ type = \"name\", max_width = 0 }"),
            one_line("{ type = \"name\", max_width = -3 }"),
            one_line("{ type = \"name\", max_width = \"10\" }"),
            one_line("{ type = \"name\", color = \"red\" }"),
            one_line("{ type = \"name\", color = \"#FFF\" }"),
            one_line("{ type = \"name\", bold = \"yes\" }"),
            one_line("{ type = \"name\", prefix = 3 }"),
            one_line("{ type = \"mode\" }"),
            one_line("{ type = \"count\" }"),
            one_line("{ type = \"icon\", color = \"dim\" }"),
            one_line("{ type = \"fill\", prefix = \"x\" }"),
            one_line("{ type = \"space\" }"),
            one_line("{ type = \"space\", width = 0 }"),
            one_line("{ type = \"text\" }"),
            one_line("{ type = \"text\", text = 5 }"),
            one_line("{ type = \"fill\" }, { type = \"name\" }, { type = \"fill\" }"),
            one_line("{ color = \"dim\" }"),
            one_line("{ type = 3 }"),
            one_line("3"),
            one_line(""),
            "[[ui.list.line]]\n".to_string(),
            "[[ui.list.line]]\nelements = \"name\"\n".to_string(),
            "[ui]\nlist = 3\n".to_string(),
            "[ui.list]\nline = []\n".to_string(),
            format!(
                "{}[[ui.list.line]]\nelements = [{{ type = \"bogus\" }}]\n",
                one_line("{ type = \"name\" }")
            ),
        ];
        for text in bad {
            let (f, ids) = row(&text);
            assert_eq!(f, default_row_format(), "{text}");
            assert_eq!(ids, vec!["ui.row_invalid"], "{text}");
        }
        // `line` のない表は、書式の指定ではない（`[ui.status]` は、書体や余白だけを持てる）。 既定を使い、警告しない。
        let (f, ids) = row("[ui.list]\n");
        assert_eq!(f, default_row_format());
        assert!(ids.is_empty());
    }

    #[test]
    fn ui_8_3_every_truncate_position_is_read() {
        for (word, want) in [
            ("end", TruncateFrom::End),
            ("start", TruncateFrom::Start),
            ("middle", TruncateFrom::Middle),
        ] {
            let (f, ids) = row(&one_line(&format!(
                "{{ type = \"dir\", truncate = \"{word}\" }}"
            )));
            assert!(ids.is_empty(), "{word}: {ids:?}");
            assert_eq!(f.lines[0].elements[0].truncate, want, "{word}");
        }
    }

    /// 書式の誤りで読まなかった行の中身を、未知のキーとして報告しない。 誤りの警告は、1 件だけにする（CFG-07）。
    #[test]
    fn cfg_07_a_bad_line_hides_the_keys_of_every_line_after_it() {
        let text = format!(
            "{}{}",
            one_line("{ type = \"bogus\" }, { type = \"name\", color = \"red\" }"),
            one_line("{ type = \"name\", mystery = 1 }"),
        );
        let (f, ids) = row(&text);
        assert_eq!(f, default_row_format());
        assert_eq!(ids, vec!["ui.row_invalid"]);
    }

    /// `ui` が表でないとき、その誤りだけを報告する。 行と状態の書式の誤りを、別に報告しない（CFG-07）。
    #[test]
    fn cfg_07_a_non_table_ui_does_not_add_row_and_status_format_errors() {
        let (doc, mut bag) = load("ui = \"dark\"\n");
        assert_eq!(read_row_format(&doc, &mut bag), default_row_format());
        let _ = read_status_format(&doc, &mut bag);
        assert!(bag.all().is_empty(), "{:?}", bag.all());
    }

    #[test]
    fn ui_8_6_a_row_format_error_does_not_affect_the_status_format_and_vice_versa() {
        let text = format!(
            "{}[[ui.status.line]]\nelements = [{{ type = \"count\" }}]\n",
            one_line("{ type = \"bogus\" }")
        );
        let (doc, mut bag) = load(&text);
        assert_eq!(read_row_format(&doc, &mut bag), default_row_format());
        let s = read_status_format(&doc, &mut bag);
        assert_eq!(s.lines[0].elements.len(), 1);
        assert_eq!(bag.all().len(), 1);
    }

    #[test]
    fn ui_8_8_status_formats_accept_status_kinds_and_reject_row_kinds() {
        let ok = "[[ui.status.line]]\nelements = [{ type = \"mode\", suffix = \" \" }, { type = \"index\", prefix = \"[\", suffix = \"]\" }, { type = \"fill\" }, { type = \"notice\" }, { type = \"selection\" }, { type = \"count\" }, { type = \"state\" }, { type = \"text\", text = \"x\" }, { type = \"space\", width = 1 }]\n";
        let (f, ids) = status(ok);
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(f.lines[0].elements.len(), 9);
        let (f, ids) = status("[[ui.status.line]]\nelements = [{ type = \"name\" }]\n");
        assert_eq!(f, default_status_format());
        assert_eq!(ids, vec!["ui.status_invalid"]);
    }

    #[test]
    fn ui_8_6_unknown_keys_in_other_places_are_reported_by_the_common_check_once() {
        let (_, ids) =
            row("[ui.row]\nbogus = 1\n[[ui.list.line]]\nelements = [{ type = \"name\" }]\n");
        assert_eq!(ids, vec!["config.unknown_key"]);
    }

    fn pieces_text(p: &[Piece]) -> String {
        p.iter()
            .map(|p| match &p.content {
                Content::Icon => "<icon>".to_string(),
                Content::Text(r) => r.text(),
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    /// `marked`: 複数選択の印を付ける（`*`）。
    fn data(name: &str, dir: &str, marked: bool) -> RowData {
        RowData {
            marked,
            current: false,
            index: String::new(),
            name: name.to_string(),
            dir: dir.to_string(),
            flags: ItemFlags::default(),
            name_hits: Vec::new(),
            dir_hits: Vec::new(),
        }
    }

    /// 装飾の環境（既定の装飾が有効、補いを許さない、ハイ コントラストでない）。
    fn env() -> DecorEnv {
        env_with(RowOptions::default())
    }

    fn env_with(opts: RowOptions) -> DecorEnv {
        let c = Rgb(1, 2, 3);
        DecorEnv {
            opts,
            palette: Palette {
                bg: c,
                fg: c,
                sel_bg: c,
                sel_fg: c,
                dim: c,
                accent: c,
                mark: c,
            },
            high_contrast: false,
        }
    }

    #[test]
    fn ui_3_1_default_row_layout_pins_the_path_to_the_right_edge() {
        let line = &default_row_format().lines[0];
        let p = layout_line(line, &data("a.txt", "C:\\x", true), 400, 16, &Cols8, &env());
        assert_eq!(pieces_text(&p), "* |<icon>|a.txt|C:\\x");
        let dir = p.last().unwrap();
        assert_eq!(dir.x + dir.width, 400, "パスは、右端に揃う");
        assert_eq!(p[0].x, 0);
        let unselected = layout_line(
            line,
            &data("a.txt", "C:\\x", false),
            400,
            16,
            &Cols8,
            &env(),
        );
        assert_eq!(
            unselected[0].width, p[0].width,
            "選択の有無で、位置が変わらない"
        );
    }

    /// 全体レビュー UIR-06: 前置、後置、省略の記号の書字方向の制御は、可視化する。 空の省略記号で、内容が残らないとき、前置と後置も出さない。
    #[test]
    fn ui_4_2_affixes_are_made_visible_and_an_empty_ellipsis_leaves_no_affixes() {
        let (f, _) = row(&one_line(
            "{ type = \"dir\", prefix = \"\\u202E(\", suffix = \")\\u200F\", ellipsis = \"\\u202E\" }",
        ));
        let e = &f.lines[0].elements[0];
        assert_eq!(e.prefix, "‹U+202E›(");
        assert_eq!(e.suffix, ")‹U+200F›");
        assert_eq!(e.ellipsis, "‹U+202E›");
        // 省略の記号が空で、幅 1 に全角の文字列が収まらないとき、前置と後置だけが残らない。
        let line = LineFormat {
            elements: {
                let mut d = Elem::new(ElemKind::Dir);
                d.prefix = "(".into();
                d.suffix = ")".into();
                d.ellipsis = String::new();
                d.max_width = Some(1);
                vec![d]
            },
        };
        assert_eq!(
            pieces_text(&layout_line(
                &line,
                &data("a", "全角", false),
                400,
                16,
                &Cols8,
                &env()
            )),
            ""
        );
    }

    #[test]
    fn ui_8_9_prefix_and_suffix_are_hidden_when_the_value_is_absent() {
        let line = LineFormat {
            elements: {
                let mut d = Elem::new(ElemKind::Dir);
                d.prefix = "(".into();
                d.suffix = ")".into();
                vec![Elem::new(ElemKind::Name), d]
            },
        };
        assert_eq!(
            pieces_text(&layout_line(
                &line,
                &data("a", "", false),
                400,
                16,
                &Cols8,
                &env()
            )),
            "a"
        );
        assert_eq!(
            pieces_text(&layout_line(
                &line,
                &data("a", "D", false),
                400,
                16,
                &Cols8,
                &env()
            )),
            "a|(D)"
        );
    }

    #[test]
    fn ui_8_2_row_values_of_the_icon_and_the_count_text() {
        assert_eq!(
            data("a", "", false).value(&Elem::new(ElemKind::Icon), &env()),
            Some(Value::Icon)
        );
        let c = CountSummary {
            total: 1_234,
            shown: 1_000,
            limited: true,
        };
        assert_eq!(count_text(&c), "1234 (top 1000)");
    }

    /// `space` は、指定の桁数の幅を取る。 `text` は、その文字列を表示する。
    #[test]
    fn ui_8_2_space_and_text_elements_take_their_width() {
        let mut space = Elem::new(ElemKind::Space);
        space.width = 2;
        let mut text = Elem::new(ElemKind::Text);
        text.text = " - ".into();
        let line = LineFormat {
            elements: vec![
                Elem::new(ElemKind::Name),
                space,
                text,
                Elem::new(ElemKind::Dir),
            ],
        };
        let p = layout_line(&line, &data("ab", "D", false), 400, 16, &Cols8, &env());
        assert_eq!(pieces_text(&p), "ab|| - |D");
        let xs: Vec<(i32, i32)> = p.iter().map(|x| (x.x, x.width)).collect();
        assert_eq!(xs, vec![(0, 16), (16, 16), (32, 24), (56, 8)]);
    }

    /// 幅が足りずに値が空になった要素は、前後の文字列も表示しない。
    #[test]
    fn ui_8_9_a_dir_shrunk_to_nothing_hides_its_prefix_and_suffix() {
        let mut dir = Elem::new(ElemKind::Dir);
        dir.prefix = "(".into();
        dir.suffix = ")".into();
        let line = LineFormat {
            elements: vec![Elem::new(ElemKind::Name), dir],
        };
        let p = layout_line(
            &line,
            &data("abc", "C:\\long\\path", false),
            24,
            16,
            &Cols8,
            &env(),
        );
        assert_eq!(pieces_text(&p), "abc");
    }

    /// パスの省略の位置は、最大の桁数でも、幅の不足による省略でも、要素の指定に従う。 名前は、常に末尾を省略する。
    #[test]
    fn ui_8_3_the_truncate_position_applies_to_max_width_and_to_shrinking() {
        // どちらの要素も、先頭の省略を指定する。 5 桁は、最大の桁数か、行の幅（1 桁 8 画素）で与える。
        let cut = |kind, max_width, avail, d: &RowData| {
            let mut e = Elem::new(kind);
            e.truncate = TruncateFrom::Start;
            e.max_width = max_width;
            pieces_text(&layout_line(
                &LineFormat { elements: vec![e] },
                d,
                avail,
                16,
                &Cols8,
                &env(),
            ))
        };
        for (kind, d, want) in [
            (ElemKind::Dir, data("n", "C:\\abcdefgh", false), "…efgh"),
            (ElemKind::Name, data("abcdefgh", "", false), "abcd…"),
        ] {
            assert_eq!(cut(kind, Some(5), 400, &d), want, "{kind:?} max_width");
            assert_eq!(cut(kind, None, 5 * 8, &d), want, "{kind:?} shrink");
        }
    }

    #[test]
    fn ui_8_9_a_narrow_row_shrinks_the_dir_first_then_the_name_keeping_the_extension() {
        let line = &default_row_format().lines[0];
        let d = data(
            "very_long_file_name.exe",
            "C:\\Users\\someone\\Documents",
            false,
        );
        // 十分な幅: そのまま。
        let wide = layout_line(line, &d, 800, 16, &Cols8, &env());
        assert!(
            pieces_text(&wide).contains("very_long_file_name.exe")
                && pieces_text(&wide).contains("C:\\Users\\someone\\Documents")
        );
        // 少し足りない: パスだけが省略される。
        let mid = layout_line(line, &d, 400, 16, &Cols8, &env());
        let text = pieces_text(&mid);
        assert!(text.contains("very_long_file_name.exe"), "{text}");
        assert!(
            text.contains('…') && !text.contains("C:\\Users\\someone\\Documents"),
            "{text}"
        );
        // 名前の幅しかない: パスは消え、名前は残る。
        let tight = layout_line(line, &d, 16 + 16 + 23 * 8, 16, &Cols8, &env());
        assert_eq!(
            tight.iter().filter(|p| p.kind == ElemKind::Dir).count(),
            0,
            "{}",
            pieces_text(&tight)
        );
        assert!(pieces_text(&tight).contains("very_long_file_name.exe"));
        // さらに狭い: 名前が、拡張子を残して省略される。
        let narrow = layout_line(line, &d, 16 + 16 + 12 * 8, 16, &Cols8, &env());
        let text = pieces_text(&narrow);
        assert!(text.contains('…') && text.contains(".exe"), "{text}");
        for p in &narrow {
            assert!(p.x + p.width <= 16 + 16 + 12 * 8, "幅を超えた: {p:?}");
        }
    }

    #[test]
    fn ui_8_3_max_width_counts_columns_and_the_status_line_lays_out_with_fill() {
        let mut name = Elem::new(ElemKind::Name);
        name.max_width = Some(8);
        let line = LineFormat {
            elements: vec![name, Elem::new(ElemKind::Fill), Elem::new(ElemKind::Dir)],
        };
        let p = layout_line(
            &line,
            &data("abcdefghijklmnop.txt", "D", false),
            400,
            16,
            &Cols8,
            &env(),
        );
        let Content::Text(r) = &p[0].content else {
            panic!()
        };
        assert!(r.cols() <= 8 && r.text().ends_with(".txt"), "{}", r.text());
        let info = StatusInfo {
            ui_mode: crate::keys::controller::UiMode::Normal,
            search_mode: crate::search::mode::Mode::Substring,
            index_name: "Start Menu".into(),
            count: CountSummary {
                total: 3,
                shown: 3,
                limited: false,
            },
            activity: crate::ui::status::Activity::Indexing,
            selected: 2,
            notice: None,
            kind_filter: crate::search::mode::KindFilter::All,
        };
        let p = layout_line(
            &default_status_format().lines[0],
            &info,
            600,
            16,
            &Cols8,
            &env(),
        );
        assert_eq!(
            pieces_text(&p),
            "substring |[Start Menu]|2 selected  |3| Indexing..."
        );
        let last = p.last().unwrap();
        assert_eq!(last.x + last.width, 600);
    }

    fn long_status() -> StatusInfo {
        StatusInfo {
            ui_mode: crate::keys::controller::UiMode::Normal,
            search_mode: crate::search::mode::Mode::Substring,
            index_name: "A very long index name for the status row".into(),
            count: CountSummary {
                total: 3,
                shown: 3,
                limited: false,
            },
            activity: crate::ui::status::Activity::Indexing,
            selected: 2,
            notice: Some("The settings file could not be read.".into()),
            kind_filter: crate::search::mode::KindFilter::All,
        }
    }

    /// 幅が足りないとき、警告、インデックス名の順に縮め、右端の件数と作業の状態を残す（全体レビュー UIR-14）。
    #[test]
    fn ui_8_6_a_narrow_status_row_shrinks_the_notice_and_the_index_and_keeps_the_right_end() {
        let line = &default_status_format().lines[0];
        let info = long_status();
        let wide = layout_line(line, &info, 2000, 16, &Cols8, &env());
        let full = pieces_text(&wide);
        assert!(full.contains("A very long index name") && full.contains("could not be read"));
        let width_of = |avail: i32| {
            let p = layout_line(line, &info, avail, 16, &Cols8, &env());
            let used = p.last().map_or(0, |l| l.x + l.width);
            (pieces_text(&p), used)
        };
        // 少し足りない: 警告だけを縮め、インデックス名は、そのまま。
        let need: i32 = wide.iter().map(|p| p.width).sum();
        let (text, used) = width_of(need - 80);
        assert!(used <= need - 80, "{used}: {text}");
        assert!(
            text.contains("A very long index name for the status row"),
            "{text}"
        );
        assert!(
            !text.contains("could not be read.") && text.contains("Indexing..."),
            "{text}"
        );
        // とても狭い: インデックス名も縮める。 件数と作業の状態は、残る。
        let (text, used) = width_of(need - 330);
        assert!(used <= need - 330, "{used}: {text}");
        assert!(
            !text.contains("status row") && text.contains("|3|") && text.ends_with("Indexing..."),
            "{text}"
        );
    }

    #[test]
    fn ui_8_7_no_format_can_disable_the_safe_display_of_names_and_paths() {
        // 名前とパスの値は、要素の種類に関わらず、可視化を通る。 index 名の状態の値も同様。
        let line = LineFormat {
            elements: vec![Elem::new(ElemKind::Name), Elem::new(ElemKind::Dir)],
        };
        let p = layout_line(
            &line,
            &data("invoice\u{202E}txt.exe", "C:\\a\u{202E}b", false),
            2_000,
            16,
            &Cols8,
            &env(),
        );
        let text = pieces_text(&p);
        assert!(
            !text.contains('\u{202E}') && text.contains("‹U+202E›"),
            "{text}"
        );
        let Content::Text(r) = &p[0].content else {
            panic!()
        };
        assert_eq!(r.ext().as_deref(), Some(".exe"));
        let mut info = StatusInfo {
            ui_mode: crate::keys::controller::UiMode::Normal,
            search_mode: crate::search::mode::Mode::Substring,
            index_name: "x\u{202E}y".into(),
            count: CountSummary {
                total: 0,
                shown: 0,
                limited: false,
            },
            activity: crate::ui::status::Activity::Idle,
            selected: 0,
            notice: None,
            kind_filter: crate::search::mode::KindFilter::All,
        };
        let p = layout_line(
            &default_status_format().lines[0],
            &info,
            600,
            16,
            &Cols8,
            &env(),
        );
        assert!(!pieces_text(&p).contains('\u{202E}'));
        info.index_name = "ok".into();
        let mut text_elem = Elem::new(ElemKind::Text);
        text_elem.text = "t\u{200B}".into();
        let p = layout_line(
            &LineFormat {
                elements: vec![text_elem],
            },
            &info,
            600,
            16,
            &Cols8,
            &env(),
        );
        assert!(!pieces_text(&p).contains('\u{200B}'));
    }

    /// 書式の組み合わせ × 名前 × 幅で、拡張子が残り、制御文字が可視化され、幅を超えないことを確認する。
    #[test]
    fn ui_8_7_property_extension_survives_and_controls_are_visible_in_every_format() {
        let names = [
            "invoice\u{202E}txt.exe",
            "pay\u{200B}pal.exe",
            "報告書_2026_最終版_修正済み.docx",
            "very_long_file_name_with_many_words.pdf",
            "x.tar.gz",
            "ctl\u{0007}name\u{001B}.txt",
            "a\u{200D}b.exe",
            "e\u{0301}e\u{0301}e\u{0301}e\u{0301}e\u{0301}e\u{0301}.exe",
        ];
        let dirs = [
            "C:\\Users\\someone\\Documents\\Projects\\alpha\\beta",
            "D:\\x\u{202E}y",
            "",
        ];
        let mut formats: Vec<LineFormat> = vec![default_row_format().lines[0].clone()];
        for with_icon in [false, true] {
            for dir_first in [false, true] {
                for max in [None, Some(10usize), Some(30)] {
                    for fill in [false, true] {
                        let mut name = Elem::new(ElemKind::Name);
                        name.max_width = max;
                        let mut dir = Elem::new(ElemKind::Dir);
                        dir.truncate = TruncateFrom::Middle;
                        let mut elems = vec![];
                        if with_icon {
                            elems.push(Elem::new(ElemKind::Icon));
                        }
                        if dir_first {
                            elems.extend([dir, name]);
                        } else {
                            elems.push(name);
                            if fill {
                                elems.push(Elem::new(ElemKind::Fill));
                            }
                            elems.push(dir);
                        }
                        formats.push(LineFormat { elements: elems });
                    }
                }
            }
        }
        let mut checked = 0;
        for f in &formats {
            for n in names {
                for d in dirs {
                    for avail in [160, 240, 400, 640, 1_200] {
                        let p = layout_line(f, &data(n, d, false), avail, 16, &Cols8, &env());
                        checked += 1;
                        let text = pieces_text(&p);
                        assert!(!text.chars().any(|c| (c as u32) < 0x20 || matches!(c as u32, 0x200B | 0x202E | 0x200D if !text.contains("👨"))), "{text}");
                        let end = p.last().map_or(0, |x| x.x + x.width);
                        assert!(end <= avail, "幅 {avail} を超えた {end}: {text}");
                        // 名前が表示されている場合、拡張子が残る（幅に収まる限り）。
                        let full = render_name(n);
                        let name_piece = p.iter().find(|x| x.kind == ElemKind::Name);
                        let cut_name = match (full.ext(), name_piece) {
                            (
                                Some(ext),
                                Some(Piece {
                                    content: Content::Text(r),
                                    ..
                                }),
                            ) if r.text().contains('…') => Some((ext, r.text(), r.ext())),
                            _ => None,
                        };
                        if let Some((ext, shown, shown_ext)) = cut_name {
                            assert!(
                                shown.ends_with(&ext) || shown_ext.is_some(),
                                "拡張子が失われた: {shown} 元 {n:?} 幅 {avail}"
                            );
                        }
                    }
                }
            }
        }
        assert!(checked > 1_000, "{checked}");
    }

    /// 既定の状態の行に、警告（最新と総数）が出る（要件 ui/5.1）。 長い警告でも、行の幅に収まり、検索モードと件数を残す。
    #[test]
    fn ui_5_1_the_default_status_line_shows_the_latest_warning_within_the_width() {
        let info = StatusInfo {
            ui_mode: crate::keys::controller::UiMode::Normal,
            search_mode: crate::search::mode::Mode::Substring,
            index_name: "V2".into(),
            count: CountSummary {
                total: 60,
                shown: 60,
                limited: false,
            },
            activity: crate::ui::status::Activity::Idle,
            selected: 0,
            notice: Some("Saving failed. It will be retried at the next save. (2 warnings)".into()),
            kind_filter: crate::search::mode::KindFilter::All,
        };
        let p = layout_line(
            &default_status_format().lines[0],
            &info,
            640,
            16,
            &Cols8,
            &env(),
        );
        let text = pieces_text(&p);
        assert!(text.contains("Saving failed"), "{text}");
        assert!(text.contains("substring") && text.contains("60"), "{text}");
        let last = p.last().unwrap();
        assert!(last.x + last.width <= 640, "{text}");
    }

    fn flags(bits: u8) -> ItemFlags {
        ItemFlags::from_bits(bits).unwrap()
    }

    #[test]
    fn ui_8_10_kind_labels_concatenate_in_order_and_fall_back_to_file() {
        let d = KindLabels::default();
        assert_eq!(d.text(flags(ItemFlags::DIR)), "\\");
        // ジャンクション（フォルダーと再解析）は、フォルダー、リンクの順。
        assert_eq!(d.text(flags(ItemFlags::DIR | ItemFlags::REPARSE)), "\\@");
        assert_eq!(d.text(flags(ItemFlags::REPARSE)), "@");
        // 既定では、システムとクラウドとファイルは空。
        assert_eq!(
            d.text(flags(ItemFlags::SYSTEM | ItemFlags::ONLINE_ONLY)),
            ""
        );
        assert_eq!(d.text(flags(0)), "");
        let all = KindLabels {
            dir: "D".into(),
            link: "L".into(),
            system: "S".into(),
            cloud: "C".into(),
            file: "F".into(),
        };
        assert_eq!(
            all.text(flags(
                ItemFlags::DIR | ItemFlags::REPARSE | ItemFlags::SYSTEM | ItemFlags::ONLINE_ONLY
            )),
            "DLSC"
        );
        assert_eq!(
            all.text(flags(ItemFlags::SYSTEM | ItemFlags::ONLINE_ONLY)),
            "SC"
        );
        assert_eq!(all.text(flags(ItemFlags::ONLINE_ONLY)), "C");
        // どれにも当たらない（ピン留めだけを含む）なら、ファイルの文字列。
        assert_eq!(all.text(flags(0)), "F");
        assert_eq!(all.text(flags(ItemFlags::PINNED)), "F");
    }

    #[test]
    fn ui_8_10_kind_element_is_read_and_hidden_when_its_text_is_empty() {
        let (f, ids) = row(&one_line(
            "{ type = \"name\" }, { type = \"kind\", file = \"f\", link = \"~\", prefix = \"(\", suffix = \")\" }",
        ));
        assert!(ids.is_empty(), "{ids:?}");
        let kind = &f.lines[0].elements[1];
        assert_eq!(kind.kind, ElemKind::Kind);
        assert_eq!(
            (
                kind.kind_labels.dir.as_str(),
                kind.kind_labels.link.as_str()
            ),
            ("\\", "~")
        );
        let text = |bits: u8| {
            let mut d = data("a", "", false);
            d.flags = flags(bits);
            pieces_text(&layout_line(&f.lines[0], &d, 400, 16, &Cols8, &env()))
        };
        assert_eq!(text(0), "a|(f)");
        assert_eq!(text(ItemFlags::DIR | ItemFlags::REPARSE), "a|(\\~)");
        // 既定の文字列（システムは空）だけなら、前後の文字列も描かない。
        assert_eq!(text(ItemFlags::SYSTEM), "a");
        // 未知のキー、状態の行での使用は、書式の誤り。
        let (f, ids) = row(&one_line("{ type = \"kind\", folder = \"x\" }"));
        assert_eq!((f, ids), (default_row_format(), vec!["ui.row_invalid"]));
        let (f, ids) = status("[[ui.status.line]]\nelements = [{ type = \"kind\" }]\n");
        assert_eq!(
            (f, ids),
            (default_status_format(), vec!["ui.status_invalid"])
        );
        // 既定の行の書式は、種類の要素を持たない。
        assert!(
            default_row_format().lines[0]
                .elements
                .iter()
                .all(|e| e.kind != ElemKind::Kind)
        );
    }

    #[test]
    fn ui_8_11_filter_element_shows_files_or_folders_and_nothing_for_all() {
        use crate::search::mode::KindFilter;
        let info = |kind_filter| StatusInfo {
            ui_mode: crate::keys::controller::UiMode::Normal,
            search_mode: crate::search::mode::Mode::Substring,
            index_name: "A".into(),
            count: CountSummary {
                total: 3,
                shown: 3,
                limited: false,
            },
            activity: crate::ui::status::Activity::Idle,
            selected: 0,
            notice: None,
            kind_filter,
        };
        let line = &default_status_format().lines[0];
        let text = |k| pieces_text(&layout_line(line, &info(k), 600, 16, &Cols8, &env()));
        // すべての間は、従来の既定の状態の行と同じ。
        assert_eq!(text(KindFilter::All), "substring |[A]|3");
        assert_eq!(text(KindFilter::Files), "substring |Files |[A]|3");
        assert_eq!(text(KindFilter::Folders), "substring |Folders |[A]|3");
        // 候補の行での使用は、書式の誤り。
        let (f, ids) = row(&one_line("{ type = \"filter\" }"));
        assert_eq!((f, ids), (default_row_format(), vec!["ui.row_invalid"]));
        let (_, ids) =
            status("[[ui.status.line]]\nelements = [{ type = \"filter\", prefix = \"<\" }]\n");
        assert!(ids.is_empty(), "{ids:?}");
    }

    // ---- 文字の装飾（要件 14。 13.6） ----

    fn styled_name(styles: &str) -> String {
        one_line(&format!("{{ type = \"name\", styles = [{styles}] }}"))
    }

    fn name_rules(styles: &str) -> Vec<StyleRule> {
        let (f, ids) = row(&styled_name(styles));
        assert!(ids.is_empty(), "{styles}: {ids:?}");
        f.lines[0].elements[0].styles.clone()
    }

    fn rejected(text: &str) {
        let (f, ids) = row(text);
        assert_eq!(f, default_row_format(), "{text}");
        assert_eq!(ids, vec!["ui.row_invalid"], "{text}");
    }

    /// 要素の飾り（太字、斜体、下線、取り消し線）を読む。 指定しないものは、飾りなし。
    #[test]
    fn ui_8_3_element_attributes_are_read_for_every_kind_that_draws_text() {
        let (f, ids) = row(&one_line(
            "{ type = \"name\", bold = true, italic = true, underline = true, strike = true }, \
             { type = \"dir\", italic = true }, { type = \"mark\", strike = true }, \
             { type = \"kind\", underline = true }, { type = \"text\", text = \"x\", bold = true }",
        ));
        assert!(ids.is_empty(), "{ids:?}");
        let attrs = |i: usize| f.lines[0].elements[i].attrs.bits();
        assert_eq!(attrs(0), 15);
        assert_eq!(attrs(1), Attrs::ITALIC);
        assert_eq!(attrs(2), Attrs::STRIKE);
        assert_eq!(attrs(3), Attrs::UNDERLINE);
        assert_eq!(attrs(4), Attrs::BOLD);
        let (status, ids) =
            status_of("[[ui.status.line]]\nelements = [{ type = \"mode\", italic = true }]\n");
        assert!(ids.is_empty());
        assert!(status.lines[0].elements[0].attrs.has(Attrs::ITALIC));
        // 偽の指定は、飾りなし。
        let (f, _) = row(&one_line("{ type = \"name\", bold = false }"));
        assert_eq!(f.lines[0].elements[0].attrs, Attrs::default());
    }

    fn status_of(text: &str) -> (Format, Vec<&'static str>) {
        status(text)
    }

    /// 規則の正常な読み取り: 既定の `match`（全体）、各 `match`、`when` の全キー、属性、色。
    #[test]
    fn ui_14_3_style_rules_are_read_in_order_with_all_keys() {
        let rules = name_rules(
            "{ color = \"dim\" }, \
             { match = \"ext\", underline = false, color = \"#2060C0\" }, \
             { match = \"stem\", italic = true }, \
             { match = \"hit\", bold = true }, \
             { match = \"regex\", pattern = '^\\d{8}_', strike = true, color = \"default\" }, \
             { when = { dir = true, link = false, system = true, cloud = true, pinned = false, index = \"Docs\" }, bold = true }",
        );
        assert_eq!(rules.len(), 6);
        assert_eq!(rules[0].select, Select::All);
        assert_eq!(rules[0].patch.color, Some(ColorSpec::Dim));
        assert_eq!(rules[1].select, Select::Ext);
        assert_eq!(rules[1].patch.underline, Some(false));
        assert_eq!(
            rules[1].patch.color,
            Some(ColorSpec::Rgb(Rgb(0x20, 0x60, 0xC0)))
        );
        assert_eq!(rules[2].select, Select::Stem);
        assert_eq!(rules[3].select, Select::Hit);
        assert_eq!(
            rules[4].select,
            Select::Regex(RegexRule::new("^\\d{8}_").unwrap())
        );
        assert_eq!(rules[4].patch.strike, Some(true));
        assert_eq!(rules[4].patch.color, Some(ColorSpec::Default));
        assert_eq!(
            rules[5].when,
            When {
                dir: Some(true),
                link: Some(false),
                system: Some(true),
                cloud: Some(true),
                pinned: Some(false),
                index: Some("Docs".into()),
            }
        );
        // 指定しない属性は `None`（先の指定を残す）。
        assert_eq!(
            rules[3].patch,
            Patch {
                bold: Some(true),
                ..Patch::default()
            }
        );
    }

    /// `dir` には、`hit` と `regex` を指定できる。 `ext` と `stem` は、名前だけ。 ほかの要素は、全体だけ（要件 14.4）。
    #[test]
    fn ui_14_4_match_kinds_depend_on_the_element() {
        let one = |kind: &str, rule: &str| {
            one_line(&format!("{{ type = \"{kind}\", styles = [{rule}] }}"))
        };
        let ok = |kind: &str, rule: &str| {
            let (f, ids) = row(&one(kind, rule));
            assert!(ids.is_empty(), "{kind} {rule}: {ids:?}");
            assert_eq!(f.lines[0].elements[0].styles.len(), 1);
        };
        ok("dir", "{ match = \"hit\" }");
        ok("dir", "{ match = \"regex\", pattern = \"a\" }");
        for kind in ["mark", "name", "dir", "kind"] {
            ok(kind, "{ match = \"all\", bold = true }");
        }
        ok("text\", text = \"x", "{ bold = true }");
        for bad_match in [
            "{ match = \"ext\" }",
            "{ match = \"stem\" }",
            "{ match = \"hit\" }",
            "{ match = \"regex\", pattern = \"a\" }",
        ] {
            for kind in ["mark", "kind"] {
                rejected(&one(kind, bad_match));
            }
            rejected(&one("text\", text = \"x", bad_match));
        }
        for bad_match in ["{ match = \"ext\" }", "{ match = \"stem\" }"] {
            rejected(&one("dir", bad_match));
        }
    }

    /// 規則の誤りは、書式の全体を既定にして、`ui.row_invalid` を 1 回警告する（要件 14.14）。
    #[test]
    fn ui_14_14_invalid_style_rules_reset_the_whole_row_format() {
        let bad = [
            "{ bogus = true }",
            "{ match = \"bogus\" }",
            "{ match = 3 }",
            "{ match = \"regex\" }",
            "{ match = \"all\", pattern = \"a\" }",
            "{ match = \"hit\", pattern = \"a\" }",
            "{ match = \"regex\", pattern = \"(\" }",
            "{ match = \"regex\", pattern = \"(?-i)a\" }",
            "{ match = \"regex\", pattern = 3 }",
            "{ bold = \"yes\" }",
            "{ italic = 1 }",
            "{ color = \"red\" }",
            "{ color = \"#FFF\" }",
            "{ color = 3 }",
            "{ when = { bogus = true } }",
            "{ when = { dir = \"yes\" } }",
            "{ when = { index = 3 } }",
            "{ when = 3 }",
        ];
        for rule in bad {
            rejected(&styled_name(rule));
        }
        // 規則の表でない値と、配列でない値。
        rejected(&one_line("{ type = \"name\", styles = [3] }"));
        rejected(&one_line("{ type = \"name\", styles = \"x\" }"));
        // 正規表現が長すぎる（128 文字を超える）。
        let long = "a".repeat(129);
        rejected(&styled_name(&format!(
            "{{ match = \"regex\", pattern = \"{long}\" }}"
        )));
        let ok = "a".repeat(128);
        assert_eq!(
            name_rules(&format!("{{ match = \"regex\", pattern = \"{ok}\" }}")).len(),
            1
        );
    }

    /// 規則の数の上限: 16 個まで。 正規表現の規則は 4 個まで（要件 14.14）。
    #[test]
    fn ui_14_14_rule_count_limits() {
        let plain = |n: usize| vec!["{ bold = true }"; n].join(", ");
        assert_eq!(name_rules(&plain(16)).len(), 16);
        rejected(&styled_name(&plain(17)));
        let regex = |n: usize| vec!["{ match = \"regex\", pattern = \"a\" }"; n].join(", ");
        assert_eq!(name_rules(&regex(4)).len(), 4);
        rejected(&styled_name(&regex(5)));
        // 正規表現の規則の数は、要素ごと。 ほかの規則と合わせて 16 個以内なら、4 個までの正規表現と並べられる。
        let mixed = format!("{}, {}", plain(12), regex(4));
        assert_eq!(name_rules(&mixed).len(), 16);
    }

    /// `styles` は、候補の行の要素だけが持つ。 状態の行と、`icon`、`fill`、`space` は、持てない。
    #[test]
    fn ui_14_3_styles_are_only_for_row_text_elements() {
        let (_, ids) =
            status("[[ui.status.line]]\nelements = [{ type = \"mode\", styles = [] }]\n");
        assert_eq!(ids, vec!["ui.status_invalid"]);
        let (_, ids) = status(
            "[[ui.status.line]]\nelements = [{ type = \"text\", text = \"x\", styles = [] }]\n",
        );
        assert_eq!(ids, vec!["ui.status_invalid"]);
        for kind in ["icon", "fill"] {
            rejected(&one_line(&format!("{{ type = \"{kind}\", styles = [] }}")));
        }
        rejected(&one_line("{ type = \"space\", styles = [] }"));
        // 空の配列は、規則なし。
        assert!(name_rules("").is_empty());
    }

    /// 規則を持つ書式の等値の比較（`RegexRule` は、式の文字列で比べる）。
    #[test]
    fn ui_14_14_formats_with_regex_rules_compare_by_source() {
        let a = styled_name("{ match = \"regex\", pattern = \"a+\" }");
        let b = styled_name("{ match = \"regex\", pattern = \"b+\" }");
        assert_eq!(row(&a).0, row(&a).0);
        assert_ne!(row(&a).0, row(&b).0);
    }

    /// 斜体の使用: 要素の指定か、規則のどれかが `italic = true` のとき。 `false` と、ほかの飾りだけでは、真にならない。
    #[test]
    fn ui_14_13_uses_italic_looks_at_elements_and_rules() {
        assert!(!default_row_format().uses_italic());
        assert!(!default_status_format().uses_italic());
        let uses = |elements: &str| row(&one_line(elements)).0.uses_italic();
        assert!(uses("{ type = \"name\", italic = true }"));
        assert!(uses(
            "{ type = \"name\" }, { type = \"dir\", styles = [{ italic = true }] }"
        ));
        assert!(!uses(
            "{ type = \"name\", italic = false, bold = true, styles = [{ italic = false }] }"
        ));
        assert!(!uses(
            "{ type = \"name\", styles = [{ underline = true, strike = true }] }"
        ));
        assert!(
            status("[[ui.status.line]]\nelements = [{ type = \"mode\", italic = true }]\n")
                .0
                .uses_italic()
        );
    }

    // ---- 行の内容の組み立てと、幅の測り方（要件 14。 13.8） ----

    /// 最後の文字が斜体の部品は、描画が右に切り取りを広げる。 前後の文字列（装飾は要素の指定）も、最後の文字に数える。
    #[test]
    fn ui_14_13_a_piece_ending_with_italic_is_reported() {
        let off = RowOptions {
            defaults: false,
            ..RowOptions::default()
        };
        let f = format_of(
            "{ type = \"icon\" }, { type = \"name\", styles = [{ match = \"stem\", italic = true }] }, \
             { type = \"dir\", suffix = \"|\", italic = true }",
        );
        let p = layout_line(
            &f.lines[0],
            &data("abc", "D", false),
            400,
            16,
            &Cols8,
            &env_with(off),
        );
        let by_kind = |k: ElemKind| p.iter().find(|x| x.kind == k).unwrap().ends_with_italic();
        assert!(!by_kind(ElemKind::Icon), "an icon has no text");
        // 名前: 拡張子のない名前の全体が斜体。
        assert!(by_kind(ElemKind::Name));
        // 親ディレクトリ: 要素の指定が斜体で、後ろの文字列も同じ。
        assert!(by_kind(ElemKind::Dir));
        // 最後の文字が斜体でなければ、偽（拡張子だけが斜体でない名前）。
        let g = format_of("{ type = \"name\", styles = [{ match = \"stem\", italic = true }] }");
        let q = layout_line(
            &g.lines[0],
            &data("abc.txt", "", false),
            400,
            16,
            &Cols8,
            &env_with(off),
        );
        assert!(!q[0].ends_with_italic());
    }

    /// 要素の種類と、装飾の要素の種類の対応。 一致の指定（`hit`、`regex`）は、名前と親ディレクトリだけが使える。
    #[test]
    fn ui_14_4_role_of_maps_every_element_kind() {
        use crate::ui::decor::Role;
        let table = [
            (ElemKind::Mark, Role::Mark),
            (ElemKind::Name, Role::Name),
            (ElemKind::Dir, Role::Dir),
            (ElemKind::Kind, Role::Kind),
            (ElemKind::Notice, Role::Notice),
            (ElemKind::Icon, Role::Text),
            (ElemKind::Mode, Role::Text),
            (ElemKind::Index, Role::Text),
            (ElemKind::Count, Role::Text),
            (ElemKind::State, Role::Text),
            (ElemKind::Selection, Role::Text),
            (ElemKind::Filter, Role::Text),
            (ElemKind::Text, Role::Text),
            (ElemKind::Space, Role::Text),
            (ElemKind::Fill, Role::Text),
        ];
        for (kind, role) in table {
            assert_eq!(role_of(kind), role, "{kind:?}");
        }
    }

    /// 親ディレクトリの要素にも、検索語に一致した部分の規則が当たる（名前の要素とは別の一致の範囲）。
    #[test]
    fn ui_14_6_dir_hits_reach_the_dir_element_rules() {
        let f = format_of(
            "{ type = \"name\", styles = [{ match = \"hit\", bold = true }] }, \
             { type = \"dir\", styles = [{ match = \"hit\", italic = true }] }",
        );
        let off = RowOptions {
            defaults: false,
            ..RowOptions::default()
        };
        let mut d = data("abc", "C:\\xyz", false);
        d.name_hits = std::iter::once(0..1).collect();
        d.dir_hits = std::iter::once(3..4).collect();
        let p = layout_line(&f.lines[0], &d, 400, 16, &Cols8, &env_with(off));
        let dir = p.iter().find(|x| x.kind == ElemKind::Dir).unwrap();
        assert_eq!(
            segs_of(dir),
            vec![
                ("C:\\".to_string(), Decor::default()),
                ("x".to_string(), deco(&[Attrs::ITALIC])),
                ("yz".to_string(), Decor::default()),
            ]
        );
        assert_eq!(
            segs_of(name_piece(&p))[0],
            ("a".to_string(), deco(&[Attrs::BOLD]))
        );
    }

    /// 文字の幅が、文字ごとに違う（`W` は 10 画素、ほかは 3 画素。 省略の記号も 3 画素）。
    struct Proportional;

    impl Measure for Proportional {
        fn width(&self, s: &str, _attrs: Attrs) -> i32 {
            s.chars().map(|c| if c == 'W' { 10 } else { 3 }).sum()
        }
    }

    fn name_with_ext(base: &str, ext: &str) -> Rendered {
        let seg = |text: &str, style| Seg {
            text: text.to_string(),
            style,
            decor: Decor::default(),
        };
        Rendered {
            segs: vec![seg(base, Style::Plain), seg(ext, Style::Ext)],
        }
    }

    fn text_of(r: &Rendered) -> String {
        r.segs.iter().map(|s| s.text.as_str()).collect()
    }

    /// 全体レビュー UIR-01: 文字の幅が違うフォントで、拡張子を残して収まる幅があるなら、拡張子を落とさない（`ui/4.5`、`ui/8.7`）。
    /// 桁数に対する画素の幅は、拡張子を残せない小さい桁数と、残せる桁数の境で、増減が逆になるため、区間ごとに探す。
    #[test]
    fn ui_8_7_fit_px_keeps_the_extension_when_a_narrower_fit_exists_with_it() {
        let r = name_with_ext("WWWWWWWW", ".iii");
        // 24 画素: 「WW…」（23。 拡張子なし）より、「….iii」（15。 拡張子つき）を選ぶ。
        let fitted = fit_px(&r, 24, TruncateFrom::End, "…", true, &Proportional);
        assert_eq!(text_of(&fitted), "….iii");
        // 25 画素: 「W….iii」（25）。 広いほうを選ぶ。
        let fitted = fit_px(&r, 25, TruncateFrom::End, "…", true, &Proportional);
        assert_eq!(text_of(&fitted), "W….iii");
        // 拡張子つきでは収まらない幅（14 画素）は、拡張子を落として、収まる最大。
        let fitted = fit_px(&r, 14, TruncateFrom::End, "…", true, &Proportional);
        assert!(px_of(&fitted, &Proportional) <= 14);
        assert_eq!(text_of(&fitted), "W…");
        // keep_ext が偽なら、拡張子を残さない（従来どおり）。
        let fitted = fit_px(&r, 25, TruncateFrom::End, "…", false, &Proportional);
        assert_eq!(text_of(&fitted), "WW…");
    }

    /// `largest_fit`: 範囲の端、1 点だけの範囲、空の範囲、`lo` で収まらない場合。
    #[test]
    fn ui_8_7_largest_fit_returns_the_largest_fitting_value_in_the_range() {
        assert_eq!(largest_fit(0, 5, &|n| n <= 2), Some(2));
        assert_eq!(largest_fit(0, 5, &|_| true), Some(5));
        assert_eq!(largest_fit(3, 3, &|_| true), Some(3), "1 点だけの範囲");
        assert_eq!(largest_fit(4, 3, &|_| true), None, "空の範囲");
        assert_eq!(largest_fit(2, 5, &|n| n < 2), None, "lo で収まらない");
        assert_eq!(largest_fit(2, 5, &|n| n <= 2), Some(2));
    }

    /// 拡張子を残す境の直後だけが収まるとき（境の前の桁数は、収まるが、拡張子を残さない）、拡張子を残す側を選ぶ。
    #[test]
    fn ui_8_7_fit_px_prefers_the_extension_keeping_range_right_above_the_boundary() {
        // 「WWWW.iii」（8 桁）: 24 画素。 5 桁（「….iii」。 15）が収まり、6 桁（「W….iii」。 25）は収まらない。 3 桁（「WW…」。
        // 23）は、拡張子を残さないが、収まる。
        let r = name_with_ext("WWWW", ".iii");
        let fitted = fit_px(&r, 24, TruncateFrom::End, "…", true, &Proportional);
        assert_eq!(text_of(&fitted), "….iii");
    }

    /// 太字の文字を、2 倍の幅で測る（装飾した幅で配置と省略をすることの確認）。
    struct BoldWide;

    impl Measure for BoldWide {
        fn width(&self, s: &str, attrs: Attrs) -> i32 {
            let w = Cols8.width(s, attrs);
            if attrs.has(Attrs::BOLD) { w * 2 } else { w }
        }
    }

    fn format_of(elements: &str) -> Format {
        let (f, ids) = row(&one_line(elements));
        assert!(ids.is_empty(), "{ids:?}");
        f
    }

    fn name_piece(pieces: &[Piece]) -> &Piece {
        pieces.iter().find(|p| p.kind == ElemKind::Name).unwrap()
    }

    fn segs_of(piece: &Piece) -> Vec<(String, Decor)> {
        match &piece.content {
            Content::Text(r) => r.segs.iter().map(|s| (s.text.clone(), s.decor)).collect(),
            Content::Icon => Vec::new(),
        }
    }

    fn deco(flags: &[u8]) -> Decor {
        Decor {
            attrs: flags.iter().fold(Attrs::default(), |a, f| a.with(*f, true)),
            color: ColorSpec::Default,
        }
    }

    /// 同じ種類の要素が 2 つあり、規則が異なる行: 要素ごとの規則を使う。
    #[test]
    fn ui_14_3_two_elements_of_one_kind_use_their_own_rules() {
        let f = format_of(
            "{ type = \"name\", suffix = \"|\", styles = [{ bold = true }] }, \
             { type = \"name\", styles = [{ italic = true }] }",
        );
        let d = data("ab", "", false);
        let p = layout_line(
            &f.lines[0],
            &d,
            400,
            16,
            &Cols8,
            &env_with(RowOptions {
                defaults: false,
                ..RowOptions::default()
            }),
        );
        let names: Vec<&Piece> = p.iter().filter(|x| x.kind == ElemKind::Name).collect();
        assert_eq!(names.len(), 2);
        assert_eq!(
            segs_of(names[0])[0],
            ("ab".to_string(), deco(&[Attrs::BOLD]))
        );
        assert_eq!(
            segs_of(names[1])[0],
            ("ab".to_string(), deco(&[Attrs::ITALIC]))
        );
    }

    /// 前後の文字列は、要素の指定の飾りと色を使う。
    #[test]
    fn ui_14_3_prefix_and_suffix_use_the_element_decor() {
        let f = format_of(
            "{ type = \"name\", prefix = \"[\", suffix = \"]\", italic = true, color = \"dim\" }",
        );
        let p = layout_line(
            &f.lines[0],
            &data("a", "", false),
            400,
            16,
            &Cols8,
            &env_with(RowOptions {
                defaults: false,
                ..RowOptions::default()
            }),
        );
        let base = Decor {
            attrs: deco(&[Attrs::ITALIC]).attrs,
            color: ColorSpec::Dim,
        };
        assert_eq!(
            segs_of(&p[0]),
            vec![("[".into(), base), ("a".into(), base), ("]".into(), base)]
        );
    }

    /// 複数選択の印（`marked`）は記号を変え、現在の行（`current`）は変えない。
    #[test]
    fn ui_14_7_marked_and_current_are_separate_notions() {
        let f = format_of("{ type = \"mark\" }, { type = \"name\" }");
        let text = |marked: bool, current: bool| {
            let mut d = data("a", "", marked);
            d.current = current;
            pieces_text(&layout_line(&f.lines[0], &d, 400, 16, &Cols8, &env()))
        };
        assert_eq!(text(true, false), "*|a");
        assert_eq!(text(false, true), " |a");
        assert_eq!(text(true, true), "*|a");
        assert_eq!(text(false, false), " |a");
    }

    /// 装飾した幅で配置と省略をする: 太字は 2 倍の幅で測り、幅に収まるまで省略する。 拡張子は残る。
    #[test]
    fn ui_14_13_layout_and_truncation_use_the_decorated_width() {
        let f = format_of("{ type = \"name\", bold = true }, { type = \"fill\" }");
        let d = data("abcdefgh.txt", "", false);
        let opts = RowOptions {
            defaults: false,
            ..RowOptions::default()
        };
        let plain = layout_line(&f.lines[0], &d, 400, 16, &BoldWide, &env_with(opts));
        assert_eq!(
            name_piece(&plain).width,
            12 * 8 * 2,
            "bold chars count twice"
        );
        // 120 画素 = 太字で 7 桁。 12 桁の名前を、拡張子を残して省略する。
        let tight = layout_line(&f.lines[0], &d, 120, 16, &BoldWide, &env_with(opts));
        let piece = name_piece(&tight);
        assert!(piece.width <= 120, "{}", piece.width);
        let Content::Text(r) = &piece.content else {
            panic!("text")
        };
        assert!(
            r.text().contains('…') && r.text().ends_with(".txt"),
            "{}",
            r.text()
        );
        // 太字でなければ、同じ幅に、もっと多くの文字が入る。
        let f2 = format_of("{ type = \"name\" }, { type = \"fill\" }");
        let normal = layout_line(&f2.lines[0], &d, 120, 16, &BoldWide, &env_with(opts));
        let Content::Text(r2) = &name_piece(&normal).content else {
            panic!("text")
        };
        assert!(r2.text().chars().count() > r.text().chars().count());
    }

    /// 拡張子の補い: 規則で区別がなくなると補い、部品に働いたことを持たせる。 既定の下線があれば補わない。
    #[test]
    fn ui_14_10_restore_is_reported_on_the_name_piece() {
        let f = format_of("{ type = \"mark\" }, { type = \"name\" }, { type = \"dir\" }");
        let d = data("a.txt", "C:\\d.e", false);
        let layout = |opts| layout_line(&f.lines[0], &d, 400, 16, &Cols8, &env_with(opts));
        let off = RowOptions {
            defaults: false,
            ..RowOptions::default()
        };
        let pieces = layout(off);
        let name = name_piece(&pieces);
        assert!(name.restored);
        assert_eq!(
            segs_of(name),
            vec![
                ("a".to_string(), Decor::default()),
                (".txt".to_string(), deco(&[Attrs::UNDERLINE])),
            ]
        );
        assert!(
            pieces
                .iter()
                .filter(|p| p.kind != ElemKind::Name)
                .all(|p| !p.restored)
        );
        // 既定の装飾が有効（拡張子の下線）なら、補わない。
        assert!(layout(RowOptions::default()).iter().all(|p| !p.restored));
        // 補いを許す設定なら、補わない。
        let plain_ok = RowOptions {
            defaults: false,
            allow_plain_extension: true,
        };
        let pieces = layout(plain_ok);
        assert!(pieces.iter().all(|p| !p.restored));
        assert_eq!(segs_of(name_piece(&pieces))[1].1, Decor::default());
        // 拡張子のない名前は、補わない。
        let no_ext = layout_line(
            &f.lines[0],
            &data("abc", "", false),
            400,
            16,
            &Cols8,
            &env_with(off),
        );
        assert!(no_ext.iter().all(|p| !p.restored));
    }

    /// 補いの判定は、省略の後に行う: 省略の記号が、拡張子の直前の文字になる。
    #[test]
    fn ui_14_10_restore_is_judged_after_truncation() {
        let f = format_of(
            "{ type = \"name\", styles = [{ match = \"stem\", underline = true }] }, { type = \"fill\" }",
        );
        let off = RowOptions {
            defaults: false,
            ..RowOptions::default()
        };
        let d = data("abcdefgh.txt", "", false);
        // 省略しない: 拡張子は下線がなく、直前の文字は下線 → 区別できる。
        let full = layout_line(&f.lines[0], &d, 400, 16, &Cols8, &env_with(off));
        assert!(!name_piece(&full).restored);
        // 省略する: 記号は先頭側の最後の文字（下線）の装飾を引き継ぎ、拡張子と区別できる。
        let cut = layout_line(&f.lines[0], &d, 8 * 9, 16, &Cols8, &env_with(off));
        let Content::Text(r) = &name_piece(&cut).content else {
            panic!("text")
        };
        assert!(
            r.text().contains('…') && r.text().ends_with(".txt"),
            "{}",
            r.text()
        );
        assert!(!name_piece(&cut).restored);
    }

    /// 状態の行の要素にも、要素の指定を使う。 `text` の固定の文字列も、装飾する。
    #[test]
    fn ui_14_3_status_elements_use_the_element_decor() {
        let (f, ids) = status(
            "[[ui.status.line]]\nelements = [{ type = \"mode\", italic = true }, \
             { type = \"text\", text = \"|\", bold = true }]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        let info = StatusInfo {
            ui_mode: crate::keys::controller::UiMode::Normal,
            search_mode: crate::search::mode::Mode::Substring,
            index_name: "Start Menu".into(),
            count: CountSummary {
                total: 3,
                shown: 3,
                limited: false,
            },
            activity: crate::ui::status::Activity::Idle,
            selected: 0,
            notice: None,
            kind_filter: crate::search::mode::KindFilter::All,
        };
        let p = layout_line(&f.lines[0], &info, 400, 16, &Cols8, &env());
        assert_eq!(p.len(), 2);
        assert_eq!(segs_of(&p[0])[0].1, deco(&[Attrs::ITALIC]));
        assert_eq!(
            segs_of(&p[1]),
            vec![("|".to_string(), deco(&[Attrs::BOLD]))]
        );
        assert!(p.iter().all(|x| !x.restored));
    }

    /// 項目の種類の要素: 文字列が空なら、前後の文字列も出さない。 規則の `when` は、項目の印で当たる。
    #[test]
    fn ui_14_2_kind_element_is_decorated_by_item_flags() {
        let f = format_of(
            "{ type = \"kind\", prefix = \"<\", suffix = \">\", \
             styles = [{ when = { dir = true }, bold = true }] }",
        );
        let off = RowOptions {
            defaults: false,
            ..RowOptions::default()
        };
        let mut dir = data("a", "", false);
        dir.flags = ItemFlags::from_bits(ItemFlags::DIR).unwrap();
        let p = layout_line(&f.lines[0], &dir, 400, 16, &Cols8, &env_with(off));
        assert_eq!(
            segs_of(&p[0]),
            vec![
                ("<".to_string(), Decor::default()),
                ("\\".to_string(), deco(&[Attrs::BOLD])),
                (">".to_string(), Decor::default()),
            ]
        );
        // ファイル（文字列が空）: 部品も出ない。
        let file = data("a", "", false);
        assert!(layout_line(&f.lines[0], &file, 400, 16, &Cols8, &env_with(off)).is_empty());
    }

    /// 検索語に一致した部分と、インデックスの名前を、規則の判定に使う。
    #[test]
    fn ui_14_6_hits_and_index_reach_the_rules() {
        let f = format_of(
            "{ type = \"name\", styles = [{ match = \"hit\", bold = true }, \
             { when = { index = \"docs\" }, italic = true }] }",
        );
        let off = RowOptions {
            defaults: false,
            ..RowOptions::default()
        };
        let mut d = data("abcd", "", false);
        d.name_hits = std::iter::once(1..3).collect();
        d.index = "Docs".to_string();
        let p = layout_line(&f.lines[0], &d, 400, 16, &Cols8, &env_with(off));
        assert_eq!(
            segs_of(&p[0]),
            vec![
                ("a".to_string(), deco(&[Attrs::ITALIC])),
                ("bc".to_string(), deco(&[Attrs::ITALIC, Attrs::BOLD])),
                ("d".to_string(), deco(&[Attrs::ITALIC])),
            ]
        );
    }
}
