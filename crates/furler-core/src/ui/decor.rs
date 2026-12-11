//! 文字の装飾の規則（`ui/14`）。 規則の解釈と、文字ごとの装飾の決定。 OS に依存しない。
//!
//! 要素の指定（`base`）を初期値にし、既定の規則（拡張子の下線）、利用者の規則の順に、指定された属性だけを上書きする。
//! 可視化した記号（要件 4.1）は、規則の対象にしない（要件 14.8）。 `decor` は `rowfmt` に依存しない（`Elem` を受け取らない）。

use super::safe_text::{
    Rendered, Seg, Style, extension_start_index, render_decorated, widen_to_clusters,
};
use super::textstyle::{Attrs, ColorSpec, Decor, Patch};
use super::theme::{Palette, Rgb};
use crate::index::config::SearchTarget;
use crate::index::flags::ItemFlags;
use crate::rules::pattern::{Pattern, PatternError, PatternKind, PatternLimits};
use crate::search::matcher::Matcher;
use crate::search::query::Query;
use std::iter::once;
use std::ops::Range;

/// 正規表現の規則。 `Pattern` は比較を持たないため、等値は式の文字列で比べる。
#[derive(Clone, Debug)]
pub struct RegexRule {
    source: String,
    pattern: Pattern,
}

impl RegexRule {
    /// 装飾の規則の上限（`PatternLimits::decor_rule`）で、正規表現をコンパイルする。
    ///
    /// # Errors
    /// 文字数の超過は [`PatternError::TooLong`]、構文の誤りと上限の超過は [`PatternError::Invalid`]。
    pub fn new(source: &str) -> Result<Self, PatternError> {
        let pattern = Pattern::compile(PatternKind::Regex, source, &PatternLimits::decor_rule())?;
        Ok(Self {
            source: source.to_string(),
            pattern,
        })
    }

    /// 式の文字列。
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// コンパイル済みのパターン。
    #[must_use]
    pub fn pattern(&self) -> &Pattern {
        &self.pattern
    }
}

impl PartialEq for RegexRule {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Eq for RegexRule {}

/// 規則が当たる文字の範囲の指定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Select {
    /// 要素の全体。
    All,
    /// 拡張子（最後の `.` 以降）。 名前の要素だけ。
    Ext,
    /// 拡張子を除く名前。 拡張子がなければ全体。 名前の要素だけ。
    Stem,
    /// 検索語に一致した部分。
    Hit,
    /// 正規表現に一致した部分。
    Regex(RegexRule),
}

/// 項目の条件。 指定した条件のすべてを満たす項目だけに、規則を適用する。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct When {
    /// フォルダー（真）か、ファイル（偽）か。
    pub dir: Option<bool>,
    /// リンク（ジャンクション、シンボリック リンク）か。
    pub link: Option<bool>,
    /// システム属性か。
    pub system: Option<bool>,
    /// 内容がローカルにない（OneDrive など）か。
    pub cloud: Option<bool>,
    /// ピン留めか。
    pub pinned: Option<bool>,
    /// 検索しているインデックスの名前（大文字小文字を区別しない）。
    pub index: Option<String>,
}

/// 装飾の規則 1 つ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleRule {
    /// 範囲の指定。
    pub select: Select,
    /// 項目の条件。
    pub when: When,
    /// 指定した属性。
    pub patch: Patch,
}

/// `[ui.row]` の指定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowOptions {
    /// 既定の装飾（拡張子の下線、選択の記号と警告の色）を使うか。
    pub defaults: bool,
    /// 拡張子を区別しない表示を、補わずに許すか（要件 14.11）。
    pub allow_plain_extension: bool,
}

impl Default for RowOptions {
    fn default() -> Self {
        Self {
            defaults: true,
            allow_plain_extension: false,
        }
    }
}

/// 色の決定に使う環境。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecorEnv {
    /// `[ui.row]` の指定。
    pub opts: RowOptions,
    /// 配色。
    pub palette: Palette,
    /// ハイ コントラストが有効か。
    pub high_contrast: bool,
}

/// 1 行の、項目ごとの文脈。
#[derive(Clone, Copy, Debug)]
pub struct RowContext<'a> {
    /// 項目の印。
    pub flags: ItemFlags,
    /// 検索しているインデックスの名前。
    pub index: &'a str,
    /// 強調表示中の現在の行か。
    pub current: bool,
    /// この要素の文字列の、検索語に一致した部分（バイトの範囲）。
    pub hits: &'a [Range<usize>],
}

/// 要素の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// 名前。
    Name,
    /// 親ディレクトリのパス。
    Dir,
    /// 選択の記号。
    Mark,
    /// 項目の種類。
    Kind,
    /// 固定の文字列。
    Text,
    /// 状態の行の警告（`notice`）。
    Notice,
}

/// `Hit` と `Regex` を評価する文字列の長さ（文字数）の上限。 超える文字列には、一致した部分を持たせない。
///
/// `regex-lite` の `find_iter` は、最悪が `O(m * n^2)` になる。 描画のたびに評価するため、`n` を抑える（PoC-18）。
pub const MAX_MATCH_CHARS: usize = 256;

/// 既定の規則 D1（拡張子の下線）。 名前の要素だけ、利用者の規則の前に置く。
fn default_ext_rule() -> StyleRule {
    StyleRule {
        select: Select::Ext,
        when: When::default(),
        patch: Patch {
            underline: Some(true),
            ..Patch::default()
        },
    }
}

fn when_matches(when: &When, ctx: &RowContext) -> bool {
    let flag_ok = |want: Option<bool>, bit: u8| want.is_none_or(|w| ctx.flags.has(bit) == w);
    flag_ok(when.dir, ItemFlags::DIR)
        && flag_ok(when.link, ItemFlags::REPARSE)
        && flag_ok(when.system, ItemFlags::SYSTEM)
        && flag_ok(when.cloud, ItemFlags::ONLINE_ONLY)
        && flag_ok(when.pinned, ItemFlags::PINNED)
        && when
            .index
            .as_ref()
            .is_none_or(|name| name.to_lowercase() == ctx.index.to_lowercase())
}

/// 規則が当たる文字の範囲を求めるときの、要素の文字列の情報。
struct Target<'a> {
    text: &'a str,
    chars: Vec<char>,
    /// 各文字の、バイトの位置（`text` の中）。
    byte_offsets: Vec<usize>,
    ext_start: Option<usize>,
    role: Role,
    /// 検索語に一致した部分（バイトの範囲）。
    hits: &'a [Range<usize>],
}

impl<'a> Target<'a> {
    fn new(text: &'a str, role: Role, hits: &'a [Range<usize>]) -> Self {
        Self {
            text,
            chars: text.chars().collect(),
            byte_offsets: text.char_indices().map(|(b, _)| b).collect(),
            ext_start: extension_start_index(text),
            role,
            hits,
        }
    }

    /// バイトの位置を、文字の位置にする（文字の途中なら、次の文字の位置）。
    fn char_index(&self, byte: usize) -> usize {
        self.byte_offsets.partition_point(|&offset| offset < byte)
    }

    /// バイトの範囲を、文字の塊の境界に広げた文字の範囲にする。 空のバイトの範囲は捨てる（結合文字の位置の空の範囲が、
    /// 塊への広がりで、空でなくならないようにする）。 広げた後に空の範囲が残っても、何も装飾しない。
    fn widened(&self, ranges: impl IntoIterator<Item = Range<usize>>) -> Vec<Range<usize>> {
        ranges
            .into_iter()
            .filter(|r| r.start < r.end)
            .map(|r| {
                widen_to_clusters(
                    &self.chars,
                    self.char_index(r.start)..self.char_index(r.end),
                )
            })
            .collect()
    }

    /// 検索語と正規表現の一致は、名前と親ディレクトリだけが持つ（要件 14.4）。 長すぎる文字列は、評価しない。
    fn matchable(&self) -> bool {
        matches!(self.role, Role::Name | Role::Dir) && self.chars.len() <= MAX_MATCH_CHARS
    }

    /// 規則が当たる文字の範囲（文字の位置）。
    fn ranges(&self, select: &Select) -> Vec<Range<usize>> {
        let count = self.chars.len();
        let is_name = self.role == Role::Name;
        match select {
            Select::All => once(0..count).collect(),
            Select::Ext if is_name => self.ext_start.map(|s| s..count).into_iter().collect(),
            Select::Stem if is_name => once(0..self.ext_start.unwrap_or(count)).collect(),
            Select::Hit if self.matchable() => self.widened(self.hits.iter().cloned()),
            Select::Regex(rule) if self.matchable() => {
                self.widened(rule.pattern().find_ranges(self.text))
            }
            Select::Ext | Select::Stem | Select::Hit | Select::Regex(_) => Vec::new(),
        }
    }
}

/// 規則を適用し、文字ごとの装飾を付けた表示用の文字列にする（拡張子の補いと省略の前）。
///
/// `base` は要素の指定。 `defaults` が真で、名前の要素なら、既定の規則 D1 を先に適用する。
/// 規則は、書かれた順に、`when` を満たすものだけ、指定した属性だけを上書きする（要件 14.3、14.5）。
#[must_use]
pub fn decorate(
    text: &str,
    role: Role,
    base: Decor,
    rules: &[StyleRule],
    ctx: &RowContext,
    env: &DecorEnv,
) -> Rendered {
    let target = Target::new(text, role, ctx.hits);
    let mut decors = vec![base; target.chars.len()];
    let default_rule = (env.opts.defaults && role == Role::Name).then(default_ext_rule);
    for rule in default_rule.iter().chain(rules) {
        if !when_matches(&rule.when, ctx) {
            continue;
        }
        for range in target.ranges(&rule.select) {
            for decor in decors.iter_mut().take(range.end).skip(range.start) {
                *decor = rule.patch.apply(*decor);
            }
        }
    }
    render_decorated(text, role == Role::Name, &|i| {
        decors.get(i).copied().unwrap_or(base)
    })
}

/// 拡張子の直前の（可視化した記号でない）文字の装飾。 なければ `None`。 省略の記号も、1 文字として数える。
fn char_before_extension(r: &Rendered, first_ext: usize) -> Option<Decor> {
    r.segs
        .get(..first_ext)?
        .iter()
        .rev()
        .find(|s| s.style != Style::Mark && !s.text.is_empty())
        .map(|s| s.decor)
}

/// 隣り合う、同じ役割と装飾の部分（記号を除く）を 1 つにする。
fn merge_adjacent_segs(segs: Vec<Seg>) -> Vec<Seg> {
    let mut merged: Vec<Seg> = Vec::with_capacity(segs.len());
    for seg in segs {
        match merged.last_mut() {
            Some(last)
                if last.style == seg.style
                    && last.decor == seg.decor
                    && seg.style != Style::Mark =>
            {
                last.text.push_str(&seg.text);
            }
            _ => merged.push(seg),
        }
    }
    merged
}

/// 拡張子が、直前の文字と同じ見た目になるとき、拡張子の下線を、直前の文字と逆にして補う（要件 4.4、14.10、14.11）。
///
/// 省略の後の `r` に対して呼ぶ。 基準は、拡張子の直前の（可視化した記号でない）文字で、なければ `base`（要素の指定）である。
/// 拡張子の文字のうち、飾りと表示する色（`effective_color`）が基準と同じものが 1 文字でもあれば、拡張子のすべての文字の下線を、
/// 基準の下線の逆にする。 色と、ほかの飾りは変えない。 `allow_plain_extension` が真なら、何もしない。
/// 補いを働かせたとき、真を返す。
pub fn ensure_extension_distinct(
    r: &mut Rendered,
    base: Decor,
    ctx: &RowContext,
    env: &DecorEnv,
) -> bool {
    if env.opts.allow_plain_extension {
        return false;
    }
    let Some(first_ext) = r.segs.iter().position(|s| s.style == Style::Ext) else {
        return false;
    };
    let reference = char_before_extension(r, first_ext).unwrap_or(base);
    let shown = |decor: Decor| effective_color(decor.color, Role::Name, ctx.current, env);
    let reference_color = shown(reference);
    let indistinct = r
        .segs
        .iter()
        .filter(|s| s.style == Style::Ext)
        .any(|s| s.decor.attrs == reference.attrs && shown(s.decor) == reference_color);
    if !indistinct {
        return false;
    }
    let underline = !reference.attrs.has(Attrs::UNDERLINE);
    for seg in r.segs.iter_mut().filter(|s| s.style == Style::Ext) {
        seg.decor.attrs = seg.decor.attrs.with(Attrs::UNDERLINE, underline);
    }
    r.segs = merge_adjacent_segs(std::mem::take(&mut r.segs));
    true
}

/// 表示する色。 順序: 選択した行は、選択の文字色。 ハイ コントラストは、固定の色（`#RRGGBB`）を使わない。
/// それ以外は、指定の色。 指定がなければ、文字の色（記号と `notice` は、既定の装飾が有効なら、記号の色）。
#[must_use]
pub fn effective_color(spec: ColorSpec, role: Role, current: bool, env: &DecorEnv) -> Rgb {
    let pal = env.palette;
    if current {
        return pal.sel_fg;
    }
    let spec = match spec {
        ColorSpec::Rgb(_) if env.high_contrast => ColorSpec::Default,
        other => other,
    };
    match spec {
        ColorSpec::Rgb(c) => c,
        ColorSpec::Dim => pal.dim,
        ColorSpec::Accent => pal.accent,
        ColorSpec::Default => match role {
            Role::Mark | Role::Notice if env.opts.defaults => pal.mark,
            _ => pal.fg,
        },
    }
}

/// 入力ボックスのラベルの色（要件 14.12）。 色の指定がなければ（`Default`）、`[ui.input.colors] label` の色（`label_default`）。
/// ハイ コントラストでは、固定の色（`#RRGGBB`）を使わず、同じ色にする（要件 14.16）。 `dim` と `accent` は、配色の色。
#[must_use]
pub fn label_color(
    spec: ColorSpec,
    label_default: Rgb,
    palette: &Palette,
    high_contrast: bool,
) -> Rgb {
    match spec {
        ColorSpec::Default => label_default,
        ColorSpec::Dim => palette.dim,
        ColorSpec::Accent => palette.accent,
        ColorSpec::Rgb(c) if !high_contrast => c,
        ColorSpec::Rgb(_) => label_default,
    }
}

/// 設定の読み込みごとに、1 回だけ警告するための判定。 読み込みごとに `reset` で戻す。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarnOnce {
    fired: bool,
}

impl WarnOnce {
    /// 警告を出すべきなら真（最初の 1 回だけ）。
    pub fn fire(&mut self) -> bool {
        !std::mem::replace(&mut self.fired, true)
    }

    /// 設定の読み込みで、戻す。
    pub fn reset(&mut self) {
        self.fired = false;
    }
}

/// 拡張子の補いの警告を、今出すか。 選択していない行で補いが働いたときの、最初の 1 回だけ真。
/// 選択した行は、色を使わず、補いが働きやすいため、警告の対象にしない（消費もしない）。
pub fn should_warn_ext_restored(restored: bool, current: bool, once: &mut WarnOnce) -> bool {
    restored && !current && once.fire()
}

/// 結果を待っている検索語の、保持する数の上限。 結果が来ない要求（取り消された検索）で、増え続けないようにする。
const MAX_PENDING_QUERIES: usize = 64;

/// 検索語に一致した部分の取り出し（要件 14.6）。
///
/// `ResultSet` は検索語を持たないため、検索の要求を出すときの `Query` を、要求の番号（`seq`）と対にして保持する。
/// 結果を表示するとき、その `seq` の `Query` から `Matcher` を作る。 画面のスレッドだけが使う。
#[derive(Debug, Default)]
pub struct HitSource {
    /// 結果を待っている検索語（要求の番号の昇順）。
    pending: Vec<(u64, Query)>,
    /// 表示中の結果の検索語。 検索語が不正で前回の結果が残るときは、前回のまま。
    shown: Option<Matcher>,
    /// 表示中の結果を求めたインデックスの、検索の対象が `path` か。 `name` なら、親ディレクトリに一致した部分はない。
    dir_is_searched: bool,
    /// 入力欄の文字列が、検索語であるか（実行モードと引数入力モードは偽。 要件 14.6）。
    active: bool,
}

impl HitSource {
    /// 空の状態。 検索語として有効（通常のモード）。
    #[must_use]
    pub fn new() -> Self {
        Self {
            active: true,
            ..Self::default()
        }
    }

    /// 検索の要求を出したときに、検索語を保持する。
    pub fn request(&mut self, seq: u64, query: Query) {
        self.pending.retain(|(s, _)| *s != seq);
        self.pending.push((seq, query));
        if self.pending.len() > MAX_PENDING_QUERIES {
            self.pending.remove(0);
        }
    }

    /// 要求の番号 `seq` の結果を表示するときに呼ぶ。 その検索語から `Matcher` を作り、`target` は、結果を求めたインデックスの検索の対象。
    /// 検索語を保持していない、または `Matcher` を作れない場合は、前回のまま（要件 5.3）。 `seq` 以前の検索語は捨てる。
    pub fn on_result(&mut self, seq: u64, target: SearchTarget) {
        let found = self
            .pending
            .iter()
            .find(|(s, _)| *s == seq)
            .and_then(|(_, q)| Matcher::build(q).ok());
        self.pending.retain(|(s, _)| *s > seq);
        if let Some(matcher) = found {
            self.shown = Some(matcher);
            self.dir_is_searched = target == SearchTarget::Path;
        }
    }

    /// 入力欄の文字列が、検索語であるかを設定する。 実行モードと引数入力モードでは偽（一致した部分を持たない）。
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// 設定の再読み込みなどで、保持している検索語と結果を捨てる。
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// 名前と親ディレクトリの、検索語に一致した部分（バイトの範囲）。
    #[must_use]
    pub fn hits(&self, name: &str, dir: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let Some(matcher) = self.shown.as_ref().filter(|_| self.active) else {
            return (Vec::new(), Vec::new());
        };
        let of = |text: &str| {
            // 評価しない長さの文字列は、照合もしない（`decorate` が使わない）。
            if text.chars().take(MAX_MATCH_CHARS + 1).count() > MAX_MATCH_CHARS {
                Vec::new()
            } else {
                matcher.hit_ranges(text)
            }
        };
        let dir_hits = if self.dir_is_searched {
            of(dir)
        } else {
            Vec::new()
        };
        (of(name), dir_hits)
    }
}

// 試験の期待値は、1 つの範囲だけの `Vec` を多く使う（`Vec<Range>` として、2 つ以上の場合と同じ型で比べるため）。
#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use crate::ui::safe_text::Style;
    use crate::ui::theme::Rgb;

    fn palette() -> Palette {
        let c = Rgb(1, 2, 3);
        Palette {
            bg: c,
            fg: c,
            sel_bg: c,
            sel_fg: c,
            dim: c,
            accent: c,
            mark: c,
        }
    }

    fn env(defaults: bool) -> DecorEnv {
        DecorEnv {
            opts: RowOptions {
                defaults,
                allow_plain_extension: false,
            },
            palette: palette(),
            high_contrast: false,
        }
    }

    fn ctx(flags: u8, index: &str) -> RowContext<'_> {
        RowContext {
            flags: ItemFlags::from_bits(flags).unwrap(),
            index,
            current: false,
            hits: &[],
        }
    }

    fn attrs(flags: &[u8]) -> Attrs {
        flags.iter().fold(Attrs::default(), |a, f| a.with(*f, true))
    }

    fn deco(flags: &[u8]) -> Decor {
        Decor {
            attrs: attrs(flags),
            color: ColorSpec::Default,
        }
    }

    fn rule(select: Select, patch: Patch) -> StyleRule {
        StyleRule {
            select,
            when: When::default(),
            patch,
        }
    }

    fn bold_patch() -> Patch {
        Patch {
            bold: Some(true),
            ..Patch::default()
        }
    }

    /// 結果を、(文字列, 役割, 装飾) の列にする。
    fn parts(r: &Rendered) -> Vec<(String, Style, Decor)> {
        r.segs
            .iter()
            .map(|s| (s.text.clone(), s.style, s.decor))
            .collect()
    }

    fn name(text: &str, base: Decor, rules: &[StyleRule], defaults: bool) -> Rendered {
        decorate(text, Role::Name, base, rules, &ctx(0, ""), &env(defaults))
    }

    /// 規則がなく、既定の装飾が有効: 拡張子だけが下線（要件 14.9）。
    #[test]
    fn ui_14_9_default_rule_underlines_only_the_extension() {
        let r = name("a.txt", Decor::default(), &[], true);
        assert_eq!(
            parts(&r),
            vec![
                ("a".into(), Style::Plain, Decor::default()),
                (".txt".into(), Style::Ext, deco(&[Attrs::UNDERLINE])),
            ]
        );
    }

    /// `defaults = "none"`: 拡張子にも、飾りを付けない（役割は `Ext` のまま）。
    #[test]
    fn ui_14_9_defaults_none_applies_nothing_to_the_extension() {
        let r = name("a.txt", Decor::default(), &[], false);
        assert_eq!(
            parts(&r),
            vec![
                ("a".into(), Style::Plain, Decor::default()),
                (".txt".into(), Style::Ext, Decor::default()),
            ]
        );
    }

    /// 既定の下線は、名前の要素だけにある。 親ディレクトリには付かない。
    #[test]
    fn ui_14_9_default_underline_is_for_the_name_role_only() {
        let r = decorate(
            "C:/a.txt",
            Role::Dir,
            Decor::default(),
            &[],
            &ctx(0, ""),
            &env(true),
        );
        assert_eq!(
            parts(&r),
            vec![("C:/a.txt".into(), Style::Plain, Decor::default())]
        );
    }

    /// 要素の指定が初期値になり、規則のない文字は、それを保つ（要件 14.3）。
    #[test]
    fn ui_14_3_base_decor_is_the_initial_value_of_every_char() {
        let base = Decor {
            attrs: attrs(&[Attrs::ITALIC]),
            color: ColorSpec::Accent,
        };
        let rules = [rule(Select::Ext, bold_patch())];
        let r = name("ab.c", base, &rules, false);
        let ext = Decor {
            attrs: attrs(&[Attrs::ITALIC, Attrs::BOLD]),
            color: ColorSpec::Accent,
        };
        assert_eq!(
            parts(&r),
            vec![
                ("ab".into(), Style::Plain, base),
                (".c".into(), Style::Ext, ext),
            ]
        );
    }

    /// 後の規則が、属性ごとに先の指定に勝つ。 指定しない属性は引き継ぐ（要件 14.5）。
    #[test]
    fn ui_14_5_later_rules_override_per_attribute_and_keep_the_rest() {
        let rules = [
            rule(
                Select::All,
                Patch {
                    bold: Some(true),
                    color: Some(ColorSpec::Dim),
                    ..Patch::default()
                },
            ),
            rule(
                Select::All,
                Patch {
                    italic: Some(true),
                    color: Some(ColorSpec::Accent),
                    ..Patch::default()
                },
            ),
        ];
        let r = name("abc", Decor::default(), &rules, false);
        let want = Decor {
            attrs: attrs(&[Attrs::BOLD, Attrs::ITALIC]),
            color: ColorSpec::Accent,
        };
        assert_eq!(parts(&r), vec![("abc".into(), Style::Plain, want)]);
    }

    /// `false` と `color = default` は、先の指定を解除する。 既定の下線も、規則で消せる。
    #[test]
    fn ui_14_5_false_and_default_color_clear_earlier_settings() {
        let rules = [
            rule(
                Select::All,
                Patch {
                    bold: Some(true),
                    color: Some(ColorSpec::Dim),
                    ..Patch::default()
                },
            ),
            rule(
                Select::All,
                Patch {
                    bold: Some(false),
                    color: Some(ColorSpec::Default),
                    ..Patch::default()
                },
            ),
            rule(
                Select::Ext,
                Patch {
                    underline: Some(false),
                    ..Patch::default()
                },
            ),
        ];
        let r = name("a.b", Decor::default(), &rules, true);
        assert_eq!(
            parts(&r),
            vec![
                ("a".into(), Style::Plain, Decor::default()),
                (".b".into(), Style::Ext, Decor::default()),
            ]
        );
    }

    /// `Ext` と `Stem` の範囲: 拡張子なし、先頭の `.` だけ、複数の `.`、末尾の `.`、日本語。
    #[test]
    fn ui_14_2_ext_and_stem_ranges_follow_the_safe_text_extension_rule() {
        let ext = [rule(Select::Ext, bold_patch())];
        let stem = [rule(Select::Stem, bold_patch())];
        let b = deco(&[Attrs::BOLD]);
        let n = Decor::default();
        let case = |text: &str, rules: &[StyleRule]| -> Vec<(String, bool)> {
            name(text, Decor::default(), rules, false)
                .segs
                .iter()
                .map(|s| (s.text.clone(), s.decor == b))
                .collect()
        };
        assert_eq!(
            case("a.b.c", &ext),
            vec![("a.b".to_string(), false), (".c".to_string(), true)]
        );
        assert_eq!(
            case("a.b.c", &stem),
            vec![("a.b".to_string(), true), (".c".to_string(), false)]
        );
        // 拡張子なし: `Ext` は当たらず、`Stem` は全体。
        assert_eq!(case("noext", &ext), vec![("noext".to_string(), false)]);
        assert_eq!(case("noext", &stem), vec![("noext".to_string(), true)]);
        // 先頭の `.` だけ、末尾の `.` は、拡張子なし。
        assert_eq!(case(".hidden", &ext), vec![(".hidden".to_string(), false)]);
        assert_eq!(case(".hidden", &stem), vec![(".hidden".to_string(), true)]);
        assert_eq!(case("end.", &ext), vec![("end.".to_string(), false)]);
        // 日本語（文字の位置で、バイトの位置でない）。
        assert_eq!(
            case("報告書.docx", &ext),
            vec![("報告書".to_string(), false), (".docx".to_string(), true)]
        );
        assert_eq!(n, Decor::default());
    }

    /// 可視化した記号は、規則を受けない（要件 14.8）。 前後の文字だけに適用する。
    #[test]
    fn ui_14_8_marks_never_receive_rule_decor() {
        let rules = [rule(Select::All, bold_patch())];
        let r = name("a\u{202E}b.exe", Decor::default(), &rules, true);
        let b = deco(&[Attrs::BOLD]);
        assert_eq!(
            parts(&r),
            vec![
                ("a".into(), Style::Plain, b),
                ("‹U+202E›".into(), Style::Mark, Decor::default()),
                ("b".into(), Style::Plain, b),
                (
                    ".exe".into(),
                    Style::Ext,
                    deco(&[Attrs::BOLD, Attrs::UNDERLINE])
                ),
            ]
        );
    }

    /// 項目の条件: 各条件が、それぞれの印にだけ反応する。 指定しない条件は、問わない。
    #[test]
    fn ui_14_2_when_conditions_each_test_their_own_flag() {
        let b = deco(&[Attrs::BOLD]);
        let styled = |when: When, flags: u8, index: &str| -> bool {
            let rules = [StyleRule {
                select: Select::All,
                when,
                patch: bold_patch(),
            }];
            let r = decorate(
                "x",
                Role::Name,
                Decor::default(),
                &rules,
                &ctx(flags, index),
                &env(false),
            );
            r.segs[0].decor == b
        };
        let cases: [(&str, When, u8); 5] = [
            (
                "dir",
                When {
                    dir: Some(true),
                    ..When::default()
                },
                ItemFlags::DIR,
            ),
            (
                "link",
                When {
                    link: Some(true),
                    ..When::default()
                },
                ItemFlags::REPARSE,
            ),
            (
                "system",
                When {
                    system: Some(true),
                    ..When::default()
                },
                ItemFlags::SYSTEM,
            ),
            (
                "cloud",
                When {
                    cloud: Some(true),
                    ..When::default()
                },
                ItemFlags::ONLINE_ONLY,
            ),
            (
                "pinned",
                When {
                    pinned: Some(true),
                    ..When::default()
                },
                ItemFlags::PINNED,
            ),
        ];
        for (label, when, bit) in cases {
            assert!(styled(when.clone(), bit, ""), "{label}: flag set");
            assert!(!styled(when.clone(), 0, ""), "{label}: flag clear");
            // 他の印だけが立っていても、当たらない。
            let other = ItemFlags::KNOWN & !bit;
            assert!(!styled(when, other, ""), "{label}: only other flags");
        }
        // `false` は「その印がない」を指定する（`dir = false` はファイル）。
        let file_only = When {
            dir: Some(false),
            ..When::default()
        };
        assert!(styled(file_only.clone(), 0, ""));
        assert!(!styled(file_only, ItemFlags::DIR, ""));
        // 条件なしは、常に当たる。
        assert!(styled(When::default(), ItemFlags::KNOWN, "any"));
    }

    /// インデックス名の条件: 大文字小文字を区別しない。 すべての条件を満たすときだけ当たる。
    #[test]
    fn ui_14_2_when_index_ignores_case_and_all_conditions_must_hold() {
        let b = deco(&[Attrs::BOLD]);
        let styled = |when: When, flags: u8, index: &str| -> bool {
            let rules = [StyleRule {
                select: Select::All,
                when,
                patch: bold_patch(),
            }];
            decorate(
                "x",
                Role::Name,
                Decor::default(),
                &rules,
                &ctx(flags, index),
                &env(false),
            )
            .segs[0]
                .decor
                == b
        };
        let by_index = When {
            index: Some("Docs".into()),
            ..When::default()
        };
        assert!(styled(by_index.clone(), 0, "docs"));
        assert!(styled(by_index.clone(), 0, "DOCS"));
        assert!(!styled(by_index, 0, "doc"));
        let both = When {
            dir: Some(true),
            index: Some("docs".into()),
            ..When::default()
        };
        assert!(styled(both.clone(), ItemFlags::DIR, "docs"));
        assert!(!styled(both.clone(), 0, "docs"));
        assert!(!styled(both, ItemFlags::DIR, "other"));
        // 日本語のインデックス名。
        let jp = When {
            index: Some("書類".into()),
            ..When::default()
        };
        assert!(styled(jp.clone(), 0, "書類"));
        assert!(!styled(jp, 0, "資料"));
    }

    /// 名前以外の要素: `All` は当たり、`Ext` と `Stem` は当たらない。 既定の下線もない。
    #[test]
    fn ui_14_4_non_name_roles_accept_only_the_whole_selection() {
        let rules = [
            rule(Select::All, bold_patch()),
            rule(
                Select::Ext,
                Patch {
                    italic: Some(true),
                    ..Patch::default()
                },
            ),
            rule(
                Select::Stem,
                Patch {
                    strike: Some(true),
                    ..Patch::default()
                },
            ),
        ];
        for role in [Role::Dir, Role::Mark, Role::Kind, Role::Text] {
            let r = decorate(
                "a.txt",
                role,
                Decor::default(),
                &rules,
                &ctx(0, ""),
                &env(true),
            );
            assert_eq!(
                parts(&r),
                vec![("a.txt".into(), Style::Plain, deco(&[Attrs::BOLD]))],
                "{role:?}"
            );
        }
    }

    /// 装飾は、表示する文字列を変えない（要件 14.17）。
    #[test]
    fn ui_14_17_decoration_never_changes_the_visible_text() {
        let rules = [
            rule(Select::Ext, bold_patch()),
            rule(
                Select::Stem,
                Patch {
                    italic: Some(true),
                    ..Patch::default()
                },
            ),
        ];
        for text in [
            "a.txt",
            "報告.docx",
            "x\u{200B}y.z",
            "..",
            "a.b.c",
            "",
            "e\u{301}.t",
        ] {
            let plain = crate::ui::safe_text::render_name(text);
            let decorated = name(text, Decor::default(), &rules, true);
            assert_eq!(decorated.text(), plain.text(), "{text:?}");
            assert_eq!(decorated.cols(), plain.cols(), "{text:?}");
        }
    }

    /// 正規表現の規則: 式の文字列で等値を比べ、上限（128 文字）を超える式は作れない。
    #[test]
    fn ui_14_14_regex_rule_compares_by_source_and_applies_the_decor_limits() {
        assert_eq!(RegexRule::new("a+").unwrap(), RegexRule::new("a+").unwrap());
        assert_ne!(RegexRule::new("a+").unwrap(), RegexRule::new("b+").unwrap());
        assert_eq!(RegexRule::new("a+").unwrap().source(), "a+");
        assert!(RegexRule::new(&"a".repeat(128)).is_ok());
        assert_eq!(
            RegexRule::new(&"a".repeat(129)).unwrap_err(),
            PatternError::TooLong
        );
        assert_eq!(RegexRule::new("(").unwrap_err(), PatternError::Invalid);
    }

    fn with_hits(text: &str, role: Role, rules: &[StyleRule], hits: &[[usize; 2]]) -> Rendered {
        let ranges: Vec<Range<usize>> = hits.iter().map(|h| h[0]..h[1]).collect();
        let c = RowContext {
            hits: &ranges,
            ..ctx(0, "")
        };
        decorate(text, role, Decor::default(), rules, &c, &env(false))
    }

    /// 装飾された文字（太字）だけを、連結して返す。
    fn bold_text(r: &Rendered) -> String {
        let b = deco(&[Attrs::BOLD]);
        r.segs
            .iter()
            .filter(|s| s.decor == b)
            .map(|s| s.text.as_str())
            .collect()
    }

    fn regex_rule(source: &str) -> StyleRule {
        rule(Select::Regex(RegexRule::new(source).unwrap()), bold_patch())
    }

    /// 検索語に一致した部分: バイトの範囲を、文字の位置に直して適用する（日本語を含む）。
    #[test]
    fn ui_14_6_hit_rule_decorates_the_matched_part_by_byte_ranges() {
        let rules = [rule(Select::Hit, bold_patch())];
        let r = with_hits("report_draft_v2.txt", Role::Name, &rules, &[[7, 12]]);
        assert_eq!(bold_text(&r), "draft");
        // 日本語: 「報告書_」は 10 バイト、「最終」は 6 バイト。
        let r = with_hits("報告書_最終.txt", Role::Name, &rules, &[[10, 16]]);
        assert_eq!(bold_text(&r), "最終");
        // 複数の範囲。
        let r = with_hits("abcabc", Role::Dir, &rules, &[[0, 1], [3, 4]]);
        assert_eq!(bold_text(&r), "aa");
        // 一致した部分がなければ、何も変えない。
        let r = with_hits("abc", Role::Name, &rules, &[]);
        assert_eq!(bold_text(&r), "");
    }

    /// 範囲は、結合文字と ZWJ の連なりの途中で切れない（要件 14.2）。
    #[test]
    fn ui_14_2_hit_ranges_are_widened_to_whole_clusters() {
        let rules = [rule(Select::Hit, bold_patch())];
        // "e" だけに一致しても、結合文字を含めて装飾する。
        let r = with_hits("ae\u{301}b", Role::Name, &rules, &[[1, 2]]);
        assert_eq!(bold_text(&r), "e\u{301}");
        // 絵文字の連なり（👨 ZWJ 👩）の一部に一致しても、連なり全体。
        let family = "x👨\u{200D}👩y";
        let r = with_hits(family, Role::Name, &rules, &[[1, 5]]);
        assert_eq!(bold_text(&r), "👨\u{200D}👩");
    }

    /// 結合文字の位置の空の範囲は、塊に広げず、何も装飾しない。
    #[test]
    fn ui_14_6_an_empty_range_at_a_combining_mark_decorates_nothing() {
        let rules = [rule(Select::Hit, bold_patch())];
        // "a" "e" U+0301（バイト 2〜3） "b"。 バイト 2 は、結合文字の位置。
        let text = "ae\u{301}b";
        assert_eq!(
            bold_text(&with_hits(text, Role::Name, &rules, &[[2, 2]])),
            ""
        );
        assert_eq!(
            bold_text(&with_hits(text, Role::Name, &rules, &[[1, 1]])),
            ""
        );
    }

    /// 同じ番号の結果を、もう一度表示しても、保持した検索語はなく、前回のまま（検索の対象も変わらない）。
    #[test]
    fn ui_14_6_a_shown_result_drops_its_own_query() {
        let mut src = HitSource::new();
        src.request(1, sub("doc"));
        src.on_result(1, SearchTarget::Name);
        // 同じ番号を、検索の対象を変えて、もう一度。 検索語は捨てたため、何も変わらない。
        src.on_result(1, SearchTarget::Path);
        assert_eq!(src.hits("doc", "doc"), (vec![0..3], Vec::new()));
        assert!(src.pending.is_empty());
    }

    /// 範囲が不正（空、文字の途中、文字列の外）でも、落ちず、誤った文字に適用しない。
    #[test]
    fn ui_14_6_malformed_hit_ranges_are_ignored_safely() {
        let rules = [rule(Select::Hit, bold_patch())];
        assert_eq!(
            bold_text(&with_hits("あい", Role::Name, &rules, &[[1, 2]])),
            ""
        );
        assert_eq!(
            bold_text(&with_hits("あい", Role::Name, &rules, &[[3, 3]])),
            ""
        );
        assert_eq!(
            bold_text(&with_hits("あい", Role::Name, &rules, &[[3, 99]])),
            "い"
        );
        assert_eq!(
            bold_text(&with_hits("あい", Role::Name, &rules, &[[40, 50]])),
            ""
        );
    }

    /// 正規表現: 一致した部分に適用する。 大文字小文字を区別せず、複数の一致に適用し、空の一致は除く。
    #[test]
    fn ui_14_2_regex_rule_decorates_every_non_empty_match() {
        let date = [regex_rule(r"^\d{8}_")];
        let r = with_hits("20261202_report.txt", Role::Name, &date, &[]);
        assert_eq!(bold_text(&r), "20261202_");
        let ci = [regex_rule("REPORT")];
        assert_eq!(
            bold_text(&with_hits("my_report.txt", Role::Name, &ci, &[])),
            "report"
        );
        let digits = [regex_rule("[0-9]+")];
        assert_eq!(
            bold_text(&with_hits("a12b345", Role::Dir, &digits, &[])),
            "12345"
        );
        let empty = [regex_rule("x*")];
        assert_eq!(bold_text(&with_hits("abc", Role::Name, &empty, &[])), "");
        let jp = [regex_rule("最終")];
        assert_eq!(
            bold_text(&with_hits("報告_最終版.txt", Role::Name, &jp, &[])),
            "最終"
        );
    }

    /// 1 つの規則の一致は 16 個まで（`find_ranges` の上限）。
    #[test]
    fn ui_14_6_a_regex_rule_decorates_at_most_sixteen_matches() {
        let rules = [regex_rule("a")];
        let r = with_hits(&"a".repeat(40), Role::Dir, &rules, &[]);
        assert_eq!(bold_text(&r), "a".repeat(16));
    }

    /// 256 文字までは評価し、257 文字からは、`Hit` も `Regex` も評価しない（`find_iter` の最悪を抑える）。
    #[test]
    fn ui_14_14_hit_and_regex_are_not_evaluated_beyond_256_chars() {
        let hit = [rule(Select::Hit, bold_patch())];
        let re = [regex_rule("a")];
        for len in [256usize, 257] {
            let text = "a".repeat(len);
            let expected = len <= MAX_MATCH_CHARS;
            let by_hit = bold_text(&with_hits(&text, Role::Name, &hit, &[[0, 1]]));
            let by_regex = bold_text(&with_hits(&text, Role::Name, &re, &[]));
            assert_eq!(!by_hit.is_empty(), expected, "hit, {len}");
            assert_eq!(!by_regex.is_empty(), expected, "regex, {len}");
        }
        // 全体の指定は、長さによらない。
        let all = [rule(Select::All, bold_patch())];
        assert_eq!(
            bold_text(&with_hits(&"a".repeat(300), Role::Name, &all, &[])).len(),
            300
        );
    }

    /// 一致の指定を使えない要素（記号、種類、固定の文字列）は、`Hit` と `Regex` に当たらない（要件 14.4）。
    #[test]
    fn ui_14_4_only_name_and_dir_accept_hit_and_regex() {
        let rules = [rule(Select::Hit, bold_patch()), regex_rule("a")];
        for role in [Role::Mark, Role::Kind, Role::Text] {
            let r = with_hits("aaa", role, &rules, &[[0, 3]]);
            assert_eq!(bold_text(&r), "", "{role:?}");
        }
    }

    /// 規則どうしが重なるとき、書かれた順に属性ごとに重ねる（一致の範囲が違っても）。
    #[test]
    fn ui_14_5_overlapping_match_rules_apply_in_order() {
        let rules = [
            rule(
                Select::Hit,
                Patch {
                    italic: Some(true),
                    ..Patch::default()
                },
            ),
            regex_rule("b"),
        ];
        let r = with_hits("abc", Role::Name, &rules, &[[0, 2]]);
        let it = deco(&[Attrs::ITALIC]);
        let both = deco(&[Attrs::ITALIC, Attrs::BOLD]);
        assert_eq!(
            parts(&r),
            vec![
                ("a".into(), Style::Plain, it),
                ("b".into(), Style::Plain, both),
                ("c".into(), Style::Plain, Decor::default()),
            ]
        );
    }

    // ---- 拡張子の補いと、表示する色（13.5） ----

    const FG: Rgb = Rgb(10, 10, 10);
    const DIM: Rgb = Rgb(20, 20, 20);
    const ACCENT: Rgb = Rgb(30, 30, 30);
    const MARK: Rgb = Rgb(40, 40, 40);
    const SEL_FG: Rgb = Rgb(50, 50, 50);
    const RED: Rgb = Rgb(200, 0, 0);

    fn env_with(defaults: bool, allow_plain: bool, high_contrast: bool) -> DecorEnv {
        DecorEnv {
            opts: RowOptions {
                defaults,
                allow_plain_extension: allow_plain,
            },
            palette: Palette {
                bg: Rgb(0, 0, 0),
                fg: FG,
                sel_bg: Rgb(0, 0, 1),
                sel_fg: SEL_FG,
                dim: DIM,
                accent: ACCENT,
                mark: MARK,
            },
            high_contrast,
        }
    }

    fn ctx_current(current: bool) -> RowContext<'static> {
        RowContext {
            current,
            ..ctx(0, "")
        }
    }

    fn colored(rgb: Rgb) -> Decor {
        Decor {
            color: ColorSpec::Rgb(rgb),
            ..Decor::default()
        }
    }

    /// 結果の部分の列を作る。
    fn rendered(segs: &[(&str, Style, Decor)]) -> Rendered {
        Rendered {
            segs: segs
                .iter()
                .map(|(text, style, decor)| Seg {
                    text: (*text).to_string(),
                    style: *style,
                    decor: *decor,
                })
                .collect(),
        }
    }

    /// 補いを呼び、(働いたか, 結果) を返す。
    fn ensure(r: &Rendered, base: Decor, current: bool, env: &DecorEnv) -> (bool, Rendered) {
        let mut out = r.clone();
        let restored = ensure_extension_distinct(&mut out, base, &ctx_current(current), env);
        (restored, out)
    }

    /// 拡張子のない名前と、拡張子が直前の文字と区別できる名前は、補わない。
    #[test]
    fn ui_14_10_no_restore_when_there_is_no_extension_or_it_is_distinct() {
        let env = env_with(false, false, false);
        let no_ext = rendered(&[("abc", Style::Plain, Decor::default())]);
        assert_eq!(
            ensure(&no_ext, Decor::default(), false, &env),
            (false, no_ext.clone())
        );
        let underlined = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, deco(&[Attrs::UNDERLINE])),
        ]);
        assert_eq!(
            ensure(&underlined, Decor::default(), false, &env),
            (false, underlined.clone())
        );
        let bold_ext = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, deco(&[Attrs::BOLD])),
        ]);
        assert!(!ensure(&bold_ext, Decor::default(), false, &env).0);
    }

    /// 飾りも色も同じなら、拡張子の下線を、直前の文字と逆にする。 色とほかの飾りは変えない。
    #[test]
    fn ui_14_10_restore_toggles_underline_opposite_to_the_preceding_char() {
        let env = env_with(false, false, false);
        let plain = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, Decor::default()),
        ]);
        let (restored, out) = ensure(&plain, Decor::default(), false, &env);
        assert!(restored);
        assert_eq!(
            parts(&out),
            vec![
                ("a".into(), Style::Plain, Decor::default()),
                (".t".into(), Style::Ext, deco(&[Attrs::UNDERLINE])),
            ]
        );
        // 直前の文字に下線があるときは、拡張子の下線を外す。
        let both = rendered(&[
            ("a", Style::Plain, deco(&[Attrs::UNDERLINE, Attrs::ITALIC])),
            (".t", Style::Ext, deco(&[Attrs::UNDERLINE, Attrs::ITALIC])),
        ]);
        let (restored, out) = ensure(&both, Decor::default(), false, &env);
        assert!(restored);
        assert_eq!(out.segs[1].decor, deco(&[Attrs::ITALIC]));
        assert_eq!(out.segs[0].decor, deco(&[Attrs::UNDERLINE, Attrs::ITALIC]));
    }

    /// 色が違えば区別できる。 色だけが同じ見た目（既定と同じ RGB）でも、同じ見た目として扱う。
    #[test]
    fn ui_14_10_color_difference_counts_by_the_shown_color() {
        let env = env_with(false, false, false);
        let red_ext = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, colored(RED)),
        ]);
        assert!(!ensure(&red_ext, Decor::default(), false, &env).0);
        // 文字の色（既定）と同じ RGB の指定は、表示する色が同じなので、区別がない。
        let same_rgb = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, colored(FG)),
        ]);
        assert!(ensure(&same_rgb, Decor::default(), false, &env).0);
        // ハイ コントラストでは、固定の色を使わないため、赤の指定でも区別がない。
        let hc = env_with(false, false, true);
        assert!(ensure(&red_ext, Decor::default(), false, &hc).0);
    }

    /// 選択した行は、すべて選択の文字色で表示するため、色の違いは、区別にならない。
    #[test]
    fn ui_14_10_on_the_current_row_only_attributes_distinguish() {
        let env = env_with(false, false, false);
        let red_ext = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, colored(RED)),
        ]);
        assert!(ensure(&red_ext, Decor::default(), true, &env).0);
        let underlined = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, deco(&[Attrs::UNDERLINE])),
        ]);
        assert!(!ensure(&underlined, Decor::default(), true, &env).0);
    }

    /// `allow_plain_extension` が真なら、補わない（要件 14.11）。
    #[test]
    fn ui_14_11_allow_plain_extension_disables_the_restore() {
        let env = env_with(false, true, false);
        let plain = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".t", Style::Ext, Decor::default()),
        ]);
        assert_eq!(
            ensure(&plain, Decor::default(), false, &env),
            (false, plain.clone())
        );
    }

    /// 基準の文字: 可視化した記号は飛ばす。 記号だけなら、要素の指定を基準にする。 省略の記号も基準になる。
    #[test]
    fn ui_14_10_reference_char_skips_marks_and_falls_back_to_the_element_decor() {
        let env = env_with(false, false, false);
        let bold = deco(&[Attrs::BOLD]);
        // 記号の前の文字（太字）が基準。 拡張子は太字でない → 区別がある。
        let skip = rendered(&[
            ("a", Style::Plain, bold),
            ("‹U+202E›", Style::Mark, Decor::default()),
            (".t", Style::Ext, Decor::default()),
        ]);
        assert!(!ensure(&skip, Decor::default(), false, &env).0);
        // 記号しかない: 要素の指定（太字）が基準。 拡張子が太字なら、区別がない。
        let only_mark = rendered(&[
            ("‹U+202E›", Style::Mark, Decor::default()),
            (".t", Style::Ext, bold),
        ]);
        assert!(ensure(&only_mark, bold, false, &env).0);
        assert!(!ensure(&only_mark, Decor::default(), false, &env).0);
        // 先頭が拡張子（直前の文字がない）: 要素の指定が基準。
        let no_before = rendered(&[(".t", Style::Ext, Decor::default())]);
        assert!(ensure(&no_before, Decor::default(), false, &env).0);
    }

    /// 省略の後に判定する: 省略の記号が、拡張子の直前の文字になる。
    #[test]
    fn ui_14_10_truncation_ellipsis_becomes_the_reference() {
        use crate::ui::safe_text::{TruncateFrom, truncate};
        let env = env_with(false, false, false);
        let mut name = decorate(
            "abcdefghij.txt",
            Role::Name,
            Decor::default(),
            &[],
            &ctx_current(false),
            &env,
        );
        name = truncate(&name, 9, TruncateFrom::End, "…", true);
        assert_eq!(name.text(), "abcd….txt");
        let (restored, out) = ensure(&name, Decor::default(), false, &env);
        assert!(restored);
        assert_eq!(out.text(), "abcd….txt");
        assert_eq!(
            out.segs.last().map(|s| s.decor),
            Some(deco(&[Attrs::UNDERLINE]))
        );
    }

    /// 拡張子の途中で規則の結果が変わり、1 文字でも基準と同じなら、拡張子の全体を補う。 補った後に同じ装飾の部分はまとめる。
    #[test]
    fn ui_14_10_partially_distinct_extension_is_restored_as_a_whole_and_merged() {
        let env = env_with(false, false, false);
        let r = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".e", Style::Ext, deco(&[Attrs::BOLD])),
            ("xt", Style::Ext, Decor::default()),
        ]);
        let (restored, out) = ensure(&r, Decor::default(), false, &env);
        assert!(restored);
        assert_eq!(
            parts(&out),
            vec![
                ("a".into(), Style::Plain, Decor::default()),
                (
                    ".e".into(),
                    Style::Ext,
                    deco(&[Attrs::BOLD, Attrs::UNDERLINE])
                ),
                ("xt".into(), Style::Ext, deco(&[Attrs::UNDERLINE])),
            ]
        );
        // 補った結果、同じ装飾になる隣り合う部分は、1 つにまとめる。
        let r = rendered(&[
            ("a", Style::Plain, Decor::default()),
            (".e", Style::Ext, deco(&[Attrs::UNDERLINE])),
            ("xt", Style::Ext, Decor::default()),
        ]);
        let (restored, out) = ensure(&r, Decor::default(), false, &env);
        assert!(restored);
        assert_eq!(
            parts(&out),
            vec![
                ("a".into(), Style::Plain, Decor::default()),
                (".ext".into(), Style::Ext, deco(&[Attrs::UNDERLINE])),
            ]
        );
    }

    /// 既定の装飾（拡張子の下線）が有効なら、規則がなくても補いは働かない。 無効にすると、補いが働く。
    #[test]
    fn ui_14_10_defaults_none_still_restores_but_defaults_all_does_not() {
        let name = |defaults: bool| {
            let env = env_with(defaults, false, false);
            let r = decorate(
                "a.txt",
                Role::Name,
                Decor::default(),
                &[],
                &ctx_current(false),
                &env,
            );
            ensure(&r, Decor::default(), false, &env)
        };
        let (restored_all, _) = name(true);
        assert!(!restored_all);
        let (restored_none, out) = name(false);
        assert!(restored_none);
        assert_eq!(out.segs[1].decor, deco(&[Attrs::UNDERLINE]));
    }

    /// 任意の規則（太字、下線、色）と文字列で、補いの後も、拡張子を持つ名前の拡張子は区別でき、文字列は変わらない（要件 8.7）。
    #[test]
    fn ui_8_7_property_extension_stays_distinct_and_text_is_unchanged() {
        let env = env_with(false, false, false);
        let patches = [
            Patch::default(),
            bold_patch(),
            Patch {
                underline: Some(true),
                ..Patch::default()
            },
            Patch {
                color: Some(ColorSpec::Dim),
                ..Patch::default()
            },
            Patch {
                italic: Some(true),
                strike: Some(true),
                ..Patch::default()
            },
        ];
        for text in [
            "a.txt",
            "報告.docx",
            "x\u{200B}y.z",
            "a.b.c",
            "noext",
            ".hidden",
            "e\u{301}.t",
        ] {
            for first in &patches {
                for second in &patches {
                    let rules = [rule(Select::All, *first), rule(Select::Ext, *second)];
                    let mut r = decorate(
                        text,
                        Role::Name,
                        Decor::default(),
                        &rules,
                        &ctx_current(false),
                        &env,
                    );
                    let before = r.text();
                    ensure_extension_distinct(&mut r, Decor::default(), &ctx_current(false), &env);
                    assert_eq!(r.text(), before, "{text}");
                    let Some(first_ext) = r.segs.iter().position(|s| s.style == Style::Ext) else {
                        continue;
                    };
                    let reference = char_before_extension(&r, first_ext).unwrap_or_default();
                    for seg in r.segs.iter().filter(|s| s.style == Style::Ext) {
                        let distinct = seg.decor.attrs != reference.attrs
                            || effective_color(seg.decor.color, Role::Name, false, &env)
                                != effective_color(reference.color, Role::Name, false, &env);
                        assert!(distinct, "{text}: {first:?} {second:?}");
                    }
                }
            }
        }
    }

    /// 表示する色: 選択した行、ハイ コントラスト、既定の色（記号と `notice` は、既定の装飾が有効なら記号の色）。
    #[test]
    fn ui_14_7_effective_color_order() {
        let env = env_with(true, false, false);
        let rgb = ColorSpec::Rgb(RED);
        // 選択した行: どの指定も、選択の文字色。
        for spec in [rgb, ColorSpec::Dim, ColorSpec::Accent, ColorSpec::Default] {
            assert_eq!(effective_color(spec, Role::Name, true, &env), SEL_FG);
        }
        assert_eq!(effective_color(rgb, Role::Name, false, &env), RED);
        assert_eq!(effective_color(ColorSpec::Dim, Role::Dir, false, &env), DIM);
        assert_eq!(
            effective_color(ColorSpec::Accent, Role::Kind, false, &env),
            ACCENT
        );
        for role in [Role::Name, Role::Dir, Role::Kind, Role::Text] {
            assert_eq!(
                effective_color(ColorSpec::Default, role, false, &env),
                FG,
                "{role:?}"
            );
        }
        for role in [Role::Mark, Role::Notice] {
            assert_eq!(
                effective_color(ColorSpec::Default, role, false, &env),
                MARK,
                "{role:?}"
            );
        }
        // 既定の装飾を使わない: 記号と `notice` も、文字の色。
        let none = env_with(false, false, false);
        assert_eq!(
            effective_color(ColorSpec::Default, Role::Mark, false, &none),
            FG
        );
        assert_eq!(
            effective_color(ColorSpec::Default, Role::Notice, false, &none),
            FG
        );
        // 指定の色は、既定の装飾の有無によらない。
        assert_eq!(
            effective_color(ColorSpec::Dim, Role::Mark, false, &none),
            DIM
        );
    }

    /// ハイ コントラスト: 固定の色（`#RRGGBB`）を使わない。 `dim` と `accent` は、配色の色（OS の色）を使う（要件 14.16）。
    #[test]
    fn ui_14_16_high_contrast_ignores_fixed_colors_only() {
        let hc = env_with(true, false, true);
        assert_eq!(
            effective_color(ColorSpec::Rgb(RED), Role::Name, false, &hc),
            FG
        );
        assert_eq!(
            effective_color(ColorSpec::Rgb(RED), Role::Mark, false, &hc),
            MARK
        );
        assert_eq!(effective_color(ColorSpec::Dim, Role::Dir, false, &hc), DIM);
        assert_eq!(
            effective_color(ColorSpec::Accent, Role::Name, false, &hc),
            ACCENT
        );
        assert_eq!(
            effective_color(ColorSpec::Rgb(RED), Role::Name, true, &hc),
            SEL_FG
        );
    }

    /// 警告は、設定の読み込みごとに 1 回だけ。 選択した行と、補いが働かない行は、消費しない。
    #[test]
    fn ui_14_10_warn_once_per_load_and_only_for_unselected_rows() {
        let mut once = WarnOnce::default();
        assert!(
            !should_warn_ext_restored(false, false, &mut once),
            "not restored"
        );
        assert!(
            !should_warn_ext_restored(true, true, &mut once),
            "current row"
        );
        assert!(
            should_warn_ext_restored(true, false, &mut once),
            "first unselected restore"
        );
        assert!(
            !should_warn_ext_restored(true, false, &mut once),
            "only once"
        );
        once.reset();
        assert!(
            should_warn_ext_restored(true, false, &mut once),
            "after reload"
        );
        let mut direct = WarnOnce::default();
        assert!(direct.fire());
        assert!(!direct.fire());
        direct.reset();
        assert!(direct.fire());
    }

    // ---- 検索語の保持（13.9） ----

    fn query(raw: &str, mode: crate::search::mode::Mode) -> Query {
        crate::search::query::parse_query(
            raw,
            mode,
            &crate::search::config::SearchConfig::default(),
        )
        .unwrap()
    }

    fn sub(raw: &str) -> Query {
        query(raw, crate::search::mode::Mode::Substring)
    }

    /// 結果の番号に対応する検索語で、名前の一致した部分を取り出す。
    #[test]
    fn ui_14_6_hits_use_the_query_of_the_displayed_result() {
        let mut src = HitSource::new();
        src.request(1, sub("abc"));
        src.request(2, sub("xyz"));
        assert_eq!(
            src.hits("abcxyz", "").0,
            Vec::<Range<usize>>::new(),
            "no result is shown yet"
        );
        src.on_result(1, SearchTarget::Name);
        assert_eq!(src.hits("abcxyz", "").0, vec![0..3]);
        // 2 番の結果を表示すると、2 番の検索語になる。
        src.on_result(2, SearchTarget::Name);
        assert_eq!(src.hits("abcxyz", "").0, vec![3..6]);
    }

    /// 古い検索語は捨てる。 結果の番号が検索語にない、または前回の結果のままなら、前回の検索語を使い続ける。
    #[test]
    fn ui_14_6_unknown_result_keeps_the_previous_query() {
        let mut src = HitSource::new();
        src.request(1, sub("abc"));
        src.on_result(1, SearchTarget::Name);
        // 検索語を保持していない番号（不正な検索語の要求は、結果が来ない）。
        src.on_result(2, SearchTarget::Name);
        assert_eq!(src.hits("abc", "").0, vec![0..3]);
        // 古い番号の検索語は、新しい結果の表示で捨てる。
        src.request(3, sub("b"));
        src.request(4, sub("c"));
        src.on_result(4, SearchTarget::Name);
        assert_eq!(src.hits("abc", "").0, vec![2..3]);
        src.on_result(3, SearchTarget::Name);
        assert_eq!(
            src.hits("abc", "").0,
            vec![2..3],
            "request 3 was dropped by result 4"
        );
    }

    /// 正規表現の検索語が、`Matcher` を作れない場合も、前回のまま。
    #[test]
    fn ui_14_6_a_query_that_cannot_build_a_matcher_keeps_the_previous_one() {
        let mut src = HitSource::new();
        src.request(1, sub("abc"));
        src.on_result(1, SearchTarget::Name);
        let bad = Query {
            raw: "(".into(),
            terms: vec!["(".into()],
            mode: crate::search::mode::Mode::Regex,
        };
        src.request(2, bad);
        src.on_result(2, SearchTarget::Name);
        assert_eq!(src.hits("abc", "").0, vec![0..3]);
    }

    /// 実行モードと引数入力モード（`set_active(false)`）は、一致した部分を持たない。 戻せば、また持つ。
    #[test]
    fn ui_14_6_inactive_input_has_no_hits() {
        let mut src = HitSource::new();
        src.request(1, sub("a"));
        src.on_result(1, SearchTarget::Path);
        src.set_active(false);
        assert_eq!(src.hits("a", "a"), (Vec::new(), Vec::new()));
        src.set_active(true);
        assert_eq!(src.hits("a", "a"), (vec![0..1], vec![0..1]));
    }

    /// 検索の対象が名前のインデックスは、親ディレクトリに一致した部分を持たない。 パスなら持つ。
    #[test]
    fn ui_14_6_dir_hits_only_when_the_index_searches_the_path() {
        let mut src = HitSource::new();
        src.request(1, sub("doc"));
        src.on_result(1, SearchTarget::Name);
        assert_eq!(src.hits("doc.txt", "C:\\docs"), (vec![0..3], Vec::new()));
        src.request(2, sub("doc"));
        src.on_result(2, SearchTarget::Path);
        assert_eq!(src.hits("doc.txt", "C:\\docs"), (vec![0..3], vec![3..6]));
    }

    /// ワイルドカードと、語のない検索は、一致した部分を持たない。 正規表現は、持つ。
    #[test]
    fn ui_14_6_wildcard_and_empty_queries_have_no_hits() {
        use crate::search::mode::Mode;
        let mut src = HitSource::new();
        src.request(1, query("a*", Mode::Wildcard));
        src.on_result(1, SearchTarget::Path);
        assert_eq!(src.hits("abc", "abc"), (Vec::new(), Vec::new()));
        src.request(2, sub(""));
        src.on_result(2, SearchTarget::Path);
        assert_eq!(src.hits("abc", "abc"), (Vec::new(), Vec::new()));
        src.request(3, query("b+", Mode::Regex));
        src.on_result(3, SearchTarget::Path);
        assert_eq!(src.hits("abbc", "b"), (vec![1..3], vec![0..1]));
    }

    /// 評価しない長さ（257 文字以上）の文字列は、一致した部分を求めない。 256 文字までは求める。
    #[test]
    fn ui_14_14_hits_are_not_computed_for_overlong_text() {
        let mut src = HitSource::new();
        src.request(1, sub("a"));
        src.on_result(1, SearchTarget::Path);
        let ok = "a".repeat(MAX_MATCH_CHARS);
        assert_eq!(src.hits(&ok, &ok).0.len(), 1, "merged into one range");
        let long = "a".repeat(MAX_MATCH_CHARS + 1);
        assert_eq!(src.hits(&long, &long), (Vec::new(), Vec::new()));
        // 日本語は、バイトでなく文字で数える。
        let jp = "あ".repeat(MAX_MATCH_CHARS);
        let mut jp_src = HitSource::new();
        jp_src.request(1, sub("あ"));
        jp_src.on_result(1, SearchTarget::Name);
        assert_eq!(jp_src.hits(&jp, "").0, vec![0..MAX_MATCH_CHARS * 3]);
    }

    /// 結果が来ない要求は、64 件まで保持し、超えたら古いものから捨てる。 `reset` で全部捨てる。
    #[test]
    fn ui_14_6_pending_queries_are_bounded_and_reset_clears_everything() {
        let mut src = HitSource::new();
        for seq in 1..=(MAX_PENDING_QUERIES as u64 + 5) {
            src.request(seq, sub("a"));
        }
        assert_eq!(src.pending.len(), MAX_PENDING_QUERIES);
        assert_eq!(src.pending.first().map(|p| p.0), Some(6));
        // 同じ番号の要求は、置き換える。
        src.request(70, sub("b"));
        assert_eq!(src.pending.iter().filter(|p| p.0 == 70).count(), 1);
        src.on_result(70, SearchTarget::Name);
        assert_eq!(src.hits("ab", "").0, vec![1..2]);
        src.reset();
        assert_eq!(src.hits("ab", ""), (Vec::new(), Vec::new()));
        assert!(src.pending.is_empty());
        assert!(src.active, "reset restores the active state");
    }

    /// ラベルの色: 指定がなければ `[ui.input.colors] label` の色。 ハイ コントラストは、固定の色を使わない。
    #[test]
    fn ui_14_12_label_color_falls_back_to_the_label_color() {
        let env = env_with(true, false, false);
        let pal = env.palette;
        let label = Rgb(77, 78, 79);
        assert_eq!(label_color(ColorSpec::Default, label, &pal, false), label);
        assert_eq!(label_color(ColorSpec::Dim, label, &pal, false), DIM);
        assert_eq!(label_color(ColorSpec::Accent, label, &pal, false), ACCENT);
        assert_eq!(label_color(ColorSpec::Rgb(RED), label, &pal, false), RED);
        // ハイ コントラスト: 固定の色だけを使わない。
        assert_eq!(label_color(ColorSpec::Rgb(RED), label, &pal, true), label);
        assert_eq!(label_color(ColorSpec::Dim, label, &pal, true), DIM);
        assert_eq!(label_color(ColorSpec::Accent, label, &pal, true), ACCENT);
        assert_eq!(label_color(ColorSpec::Default, label, &pal, true), label);
    }
}
