//! 定義の設定の読み取りと、設定の誤りの扱い（`path-rules` の要件 5.2、7）。
//!
//! 1 つの定義の誤りは、その定義だけを無効にして警告する。 他の定義の処理は続ける。
//! 診断に、パターンの内容とディレクトリのパスを含めない（定義の識別とキーの名前だけ）。

use super::canon::{PathError, canonicalize_path};
use super::definition::{Definition, MatchTarget, Options};
use super::pattern::{Pattern, PatternError, PatternKind, PatternLimits};
use super::root::{RootProbe, RootStatus};
use crate::common::config_read::{Item, Section};
use crate::common::diag::{Detail, Diag, DiagBag, DiagKind, SafeText, Severity};
use crate::common::env_expand::{ExpandError, expand_env};

/// 1 つの定義が持てるパターンの数（含めると除外の合計）。 正規表現のコンパイルの大きさが数に比例して増えるための設計上の上限。
pub const MAX_PATTERNS_PER_DEFINITION: usize = 64;

/// `path-rules` が発行する診断の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulesDiag {
    /// 対象ディレクトリが、未指定、相対パス、使えない文字を含む、`..` が根を越える、ディレクトリでない。
    DirInvalid,
    /// 対象ディレクトリが存在しない。
    DirMissing,
    /// 対象ディレクトリがネットワーク上にある。
    DirNetwork,
    /// パターンの種別が未知の値。
    TypeUnknown,
    /// パターンが長すぎる。
    PatternTooLong,
    /// パターンの構文の誤り、または複雑すぎる。
    PatternInvalid,
    /// パターンの数が上限を超えた。
    TooManyPatterns,
    /// キーの型または値の誤り。
    KeyInvalid,
    /// `[indexes] exclude` の要素が、書式の誤り、長すぎる、構文の誤り、複雑すぎる。
    ExcludeInvalid,
    /// `[indexes] exclude` の要素の数が上限を超えた。
    ExcludeTooMany,
    /// `[indexes] exclude` の要素の環境変数が未定義。
    ExcludeEnvUndefined,
    /// `paths` の要素が、書式の誤り、正規表現、相対パス、根を決められない、ディレクトリでない根。
    PathsInvalid,
    /// `paths` の要素のパスが存在しない。
    PathsMissing,
    /// `paths` の要素のパスが、ネットワーク上にある。
    PathsNetwork,
    /// `paths` の要素の環境変数が未定義。
    PathsEnvUndefined,
    /// `paths` の要素の数が上限を超えた。
    PathsTooMany,
}

impl DiagKind for RulesDiag {
    fn id(self) -> &'static str {
        match self {
            Self::DirInvalid => "rules.dir_invalid",
            Self::DirMissing => "rules.dir_missing",
            Self::DirNetwork => "rules.dir_network",
            Self::TypeUnknown => "rules.type_unknown",
            Self::PatternTooLong => "rules.pattern_too_long",
            Self::PatternInvalid => "rules.pattern_invalid",
            Self::TooManyPatterns => "rules.too_many_patterns",
            Self::KeyInvalid => "rules.key_invalid",
            Self::ExcludeInvalid => "rules.exclude_invalid",
            Self::ExcludeTooMany => "rules.exclude_too_many",
            Self::ExcludeEnvUndefined => "rules.exclude_env_undefined",
            Self::PathsInvalid => "rules.paths_invalid",
            Self::PathsMissing => "rules.paths_missing",
            Self::PathsNetwork => "rules.paths_network",
            Self::PathsEnvUndefined => "rules.paths_env_undefined",
            Self::PathsTooMany => "rules.paths_too_many",
        }
    }

    fn severity(self) -> Severity {
        Severity::Warn
    }

    fn message(self) -> &'static str {
        match self {
            Self::DirInvalid => {
                "The target directory is not an absolute local directory path. This definition is ignored."
            }
            Self::DirMissing => "The target directory does not exist. This definition is ignored.",
            Self::DirNetwork => "Network locations are not supported. This definition is ignored.",
            Self::TypeUnknown => "Unknown pattern type. This definition is ignored.",
            Self::PatternTooLong => "A pattern is too long. This definition is ignored.",
            Self::PatternInvalid => {
                "A pattern is invalid or too complex. This definition is ignored."
            }
            Self::TooManyPatterns => {
                "Too many patterns in one definition. This definition is ignored."
            }
            Self::KeyInvalid => "Invalid value in an index definition. This definition is ignored.",
            Self::ExcludeInvalid => {
                "An entry of the exclude list in [indexes] is invalid or too complex. This entry is ignored."
            }
            Self::ExcludeTooMany => {
                "Too many entries in the exclude list in [indexes]. The extra entries are ignored."
            }
            Self::ExcludeEnvUndefined => {
                "An environment variable in the exclude list in [indexes] is not defined. This entry is ignored."
            }
            Self::PathsInvalid => {
                "An entry of paths is not a usable absolute path or wildcard. This entry is ignored."
            }
            Self::PathsMissing => "A path in paths does not exist. This entry is ignored.",
            Self::PathsNetwork => {
                "Network locations are not supported in paths. This entry is ignored."
            }
            Self::PathsEnvUndefined => {
                "An environment variable in paths is not defined. This entry is ignored."
            }
            Self::PathsTooMany => "Too many entries in paths. The extra entries are ignored.",
        }
    }
}

/// `[indexes] exclude`（すべてのインデックスに共通の除外リスト）の要素の数の上限。 定義のパターンの上限と同じ理由。
pub const MAX_GLOBAL_EXCLUDE: usize = 64;

/// 1 つのインデックスの `paths` の要素の数の上限。 `[indexes] exclude` と同じ理由。
pub const MAX_PATHS: usize = 64;

/// 定義の読み取りに渡す、呼び出し側の情報。
pub struct DefCtx<'a> {
    /// 定義の識別（利用者が書いたインデックスの名前と定義の番号。 例: `main definition 1`）。 診断に使う。
    pub label: &'a str,
    /// 環境変数の取得。
    pub lookup: &'a dyn Fn(&str) -> Option<String>,
    /// 対象ディレクトリの検証。
    pub root: &'a dyn RootProbe,
}

impl std::fmt::Debug for DefCtx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DefCtx")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// 定義の設定のセクションから、定義を作る。 誤りがあれば、診断を発行して `None` を返す。
///
/// すべてのキーを先に読む（読んだ印を付け、無効な定義のキーが未知のキーとして警告されないようにする）。
#[must_use]
pub fn read_definition(sec: &Section, ctx: &DefCtx, bag: &mut DiagBag) -> Option<Definition> {
    let mut ok = true;

    let dir_text = sec.get_path("dir", ctx.lookup, bag);
    let include_items = sec.get_array("include", bag);
    let exclude_items = sec.get_array("exclude", bag);
    let match_text = sec.get_opt_str("match_target", bag);
    let options = read_options(sec, bag);

    // dir: 環境変数の未定義と型の誤りは、`get_path` が警告済みである。 ここでは、未指定と型の誤りを警告する。
    // 型の誤りは、`get_path` の文が「既定値を使う」と示すが、`dir` に既定値はないため、定義を使わないことも知らせる。
    if !sec.contains("dir") {
        push(bag, RulesDiag::DirInvalid, ctx, "dir");
    } else if !sec.is_string("dir") {
        push(bag, RulesDiag::KeyInvalid, ctx, "dir");
    }
    let root = dir_text.and_then(|d| resolve_root(&d, ctx, bag));
    ok &= root.is_some();

    // 前後の空白を除き、ASCII の大文字と小文字を区別しない（`config-redesign/11.1`）。
    let target = match match_text.as_deref().map(str::trim) {
        None if !sec.contains("match_target") => MatchTarget::Name,
        Some(s) if s.eq_ignore_ascii_case("name") => MatchTarget::Name,
        Some(s) if s.eq_ignore_ascii_case("path") => MatchTarget::Path,
        _ => {
            push(bag, RulesDiag::KeyInvalid, ctx, "match_target");
            ok = false;
            MatchTarget::Name
        }
    };

    ok &= check_array_type(sec, "include", include_items.is_some(), ctx, bag);
    ok &= check_array_type(sec, "exclude", exclude_items.is_some(), ctx, bag);
    let raw_count =
        include_items.as_ref().map_or(0, Vec::len) + exclude_items.as_ref().map_or(0, Vec::len);
    let (include, exclude) = if raw_count > MAX_PATTERNS_PER_DEFINITION {
        push(bag, RulesDiag::TooManyPatterns, ctx, "include");
        ok = false;
        // 読まない表の中身を、未知のキーとして報告しない（CFG-07）。
        for item in include_items.into_iter().chain(exclude_items).flatten() {
            skip_table(&item);
        }
        (Vec::new(), Vec::new())
    } else {
        let inc = compile_patterns(include_items, "include", target, ctx, bag, &mut ok);
        let exc = compile_patterns(exclude_items, "exclude", target, ctx, bag, &mut ok);
        (inc, exc)
    };

    let root = root.filter(|_| ok)?;
    Some(Definition::new(
        root,
        target,
        include,
        exclude,
        options,
        ctx.label.to_string(),
    ))
}

/// 配列の要素が表なら、その中身を、読み済みにする（読まない要素の、未知のキーの報告を防ぐ）。
fn skip_table(item: &Item) {
    if let Item::Table(t) = item {
        t.skip_all();
    }
}

/// `[[index.definition]]` の配列から、有効な定義だけを集める。 すべて無効なら、空のリストを返す（扱いは `index` が定める）。
///
/// 定義の番号は、1 から数える。 識別は `<label_prefix> definition <番号>` である。
#[must_use]
pub fn read_definitions(
    sections: &[Section],
    label_prefix: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
    root: &dyn RootProbe,
    bag: &mut DiagBag,
) -> Vec<Definition> {
    let mut out = Vec::new();
    for (i, sec) in sections.iter().enumerate() {
        let label = format!("{label_prefix} definition {}", i + 1);
        let ctx = DefCtx {
            label: &label,
            lookup,
            root,
        };
        if let Some(d) = read_definition(sec, &ctx, bag) {
            out.push(d);
        }
    }
    out
}

/// `[indexes]` の `exclude`（全体の除外）を読む（`path-rules/10.1`、`10.6`〜`10.8`）。 既定は空。
/// 文字列の要素（と、種別がワイルドカードの表）は、`%名前%` を展開し、`/` を `\` にし、末尾の `\` を除く。
/// 正規表現は、そのまま使う。 誤りの要素だけを使わず、要素ごとに警告する。 診断の詳細は、キーの名前（添字つき）だけである。
#[must_use]
pub fn read_global_exclude(
    top: &Section,
    lookup: &dyn Fn(&str) -> Option<String>,
    bag: &mut DiagBag,
) -> Vec<Pattern> {
    let Some(items) = top.get_array("exclude", bag) else {
        return Vec::new();
    };
    let limits = PatternLimits::default();
    let key_of = |i: usize| format!("indexes.exclude[{i}]");
    let mut out = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        if i >= MAX_GLOBAL_EXCLUDE {
            // 警告は 1 回だけ。 残りの表は、読まないため、中身を未知のキーとして報告しない（CFG-07）。
            if i == MAX_GLOBAL_EXCLUDE {
                bag.push(Diag::new(
                    RulesDiag::ExcludeTooMany,
                    Detail::Key {
                        key: SafeText::from_config("indexes.exclude"),
                        line: None,
                    },
                ));
            }
            skip_table(&item);
            continue;
        }
        let key = key_of(i);
        let warn = |bag: &mut DiagBag, kind: RulesDiag| {
            bag.push(Diag::new(
                kind,
                Detail::Key {
                    key: SafeText::from_config(&key),
                    line: None,
                },
            ));
        };
        let (kind, source) = match item {
            Item::Str(s) => (PatternKind::Wildcard, s.to_string()),
            Item::Table(t) => match read_table_pattern(&t, bag) {
                Ok(v) => v,
                Err(_) => {
                    warn(bag, RulesDiag::ExcludeInvalid);
                    continue;
                }
            },
            _ => {
                warn(bag, RulesDiag::ExcludeInvalid);
                continue;
            }
        };
        let source = if kind == PatternKind::Wildcard {
            match expand_env(&source, lookup) {
                Ok(expanded) => normalize_path_wildcard(&expanded),
                Err(ExpandError::Undefined(_)) => {
                    warn(bag, RulesDiag::ExcludeEnvUndefined);
                    continue;
                }
                Err(ExpandError::TooLong) => {
                    warn(bag, RulesDiag::ExcludeInvalid);
                    continue;
                }
            }
        } else {
            source
        };
        match Pattern::compile(kind, &source, &limits) {
            Ok(p) => out.push(p),
            Err(_) => warn(bag, RulesDiag::ExcludeInvalid),
        }
    }
    out
}

/// インデックスの設定の `paths` を読み、定義にする（`path-rules/11`）。 既定は空。
///
/// 要素は、ディレクトリのパス（配下のすべて）、ファイルのフルパス（そのファイルだけ）、ワイルドカード（最初の `*` または `?` より前の、
/// 最も深いディレクトリを根にする）。 `[indexes] exclude` と同じ前処理（環境変数の展開、`/` の置換、末尾の `\` の除去）をする。
/// 誤りの要素だけを使わず、要素ごとに警告する。 診断の詳細は、インデックスの名前と、キー（添字つき）だけである。
#[must_use]
pub fn read_paths(
    sec: &Section,
    label_prefix: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
    probe: &dyn RootProbe,
    bag: &mut DiagBag,
) -> Vec<Definition> {
    let Some(items) = sec.get_array("paths", bag) else {
        return Vec::new();
    };
    let warn = |bag: &mut DiagBag, kind: RulesDiag, key: &str| {
        bag.push(Diag::new(
            kind,
            Detail::Key {
                key: SafeText::from_config(&format!("{label_prefix} {key}")),
                line: None,
            },
        ));
    };
    let mut out = Vec::new();
    for (j, item) in items.into_iter().enumerate() {
        if j >= MAX_PATHS {
            if j == MAX_PATHS {
                warn(bag, RulesDiag::PathsTooMany, "paths");
            }
            skip_table(&item);
            continue;
        }
        let key = format!("paths[{j}]");
        let source = match item {
            Item::Str(s) => s.to_string(),
            // 正規表現は、対象ディレクトリを決められないため、使えない（要件 11.7）。
            Item::Table(t) => match read_table_pattern(&t, bag) {
                Ok((PatternKind::Wildcard, source)) => source,
                _ => {
                    warn(bag, RulesDiag::PathsInvalid, &key);
                    continue;
                }
            },
            _ => {
                warn(bag, RulesDiag::PathsInvalid, &key);
                continue;
            }
        };
        let expanded = match expand_env(&source, lookup) {
            Ok(v) => v,
            Err(ExpandError::Undefined(_)) => {
                warn(bag, RulesDiag::PathsEnvUndefined, &key);
                continue;
            }
            Err(ExpandError::TooLong) => {
                warn(bag, RulesDiag::PathsInvalid, &key);
                continue;
            }
        };
        let text = normalize_path_wildcard(&expanded);
        // `\\?\` の `?` を、ワイルドカードと取り違えないため、判定の前に接頭辞を除く。
        let text = match strip_verbatim_prefix(&text) {
            Ok(rest) => rest.to_string(),
            Err(kind) => {
                warn(bag, kind, &key);
                continue;
            }
        };
        let label = format!("{label_prefix} paths {}", j + 1);
        let built = if text.contains(['*', '?']) {
            wildcard_definition(&text, &label, probe)
        } else {
            path_definition(&text, &label, probe)
        };
        match built {
            Ok(d) => out.push(d),
            Err(kind) => warn(bag, kind, &key),
        }
    }
    out
}

/// `\\?\` の接頭辞を除く（通常の形に扱える）。 `\\?\UNC\` は、ネットワークである。
fn strip_verbatim_prefix(text: &str) -> Result<&str, RulesDiag> {
    let Some(rest) = text.strip_prefix("\\\\?\\") else {
        return Ok(text);
    };
    if rest
        .get(..4)
        .is_some_and(|h| h.eq_ignore_ascii_case("UNC\\"))
    {
        return Err(RulesDiag::PathsNetwork);
    }
    Ok(rest)
}

/// ディレクトリを、正準化し、存在とネットワークを確認し、長い名前に展開する（`paths` の要素用）。
fn probe_directory(dir: &str, probe: &dyn RootProbe) -> Result<String, RulesDiag> {
    let canonical = canonicalize_path(dir).map_err(|e| match e {
        PathError::Network => RulesDiag::PathsNetwork,
        _ => RulesDiag::PathsInvalid,
    })?;
    match probe.probe(&canonical) {
        RootStatus::Ok { long_path } => Ok(canonicalize_path(&long_path).unwrap_or(canonical)),
        RootStatus::NotFound | RootStatus::Error(_) => Err(RulesDiag::PathsMissing),
        RootStatus::NotDirectory => Err(RulesDiag::PathsInvalid),
        RootStatus::Network => Err(RulesDiag::PathsNetwork),
    }
}

/// ワイルドカードを含まない要素。 ディレクトリなら、配下のすべて。 ファイルなら、そのファイルだけ。
fn path_definition(
    text: &str,
    label: &str,
    probe: &dyn RootProbe,
) -> Result<Definition, RulesDiag> {
    let canonical = canonicalize_path(text).map_err(|e| match e {
        PathError::Network => RulesDiag::PathsNetwork,
        _ => RulesDiag::PathsInvalid,
    })?;
    match probe.probe(&canonical) {
        RootStatus::Ok { long_path } => {
            let root = canonicalize_path(&long_path).unwrap_or(canonical);
            Ok(Definition::new(
                root,
                MatchTarget::Path,
                Vec::new(),
                Vec::new(),
                Options::default(),
                label.to_string(),
            ))
        }
        RootStatus::NotDirectory => {
            // ファイル: 親ディレクトリを根にし、そのファイルのパスだけを含める。 Windows のファイル名には `*` と `?` を
            // 使えないため、パスをそのままワイルドカードにしてよい。
            let (parent, _) = canonical.rsplit_once('\\').ok_or(RulesDiag::PathsInvalid)?;
            let parent = if parent.ends_with(':') {
                format!("{parent}\\")
            } else {
                parent.to_string()
            };
            let root = probe_directory(&parent, probe)?;
            // 照合のパターンは、正準化し、長い名前に展開した根と、ファイル名で作る（根と、パターンの固定部を、そろえる）。
            let file_name = canonical
                .rsplit_once('\\')
                .map(|(_, f)| f)
                .ok_or(RulesDiag::PathsInvalid)?;
            let pattern = Pattern::compile(
                PatternKind::Wildcard,
                &join_root(&root, file_name),
                &PatternLimits::default(),
            )
            .map_err(|_| RulesDiag::PathsInvalid)?;
            Ok(Definition::new(
                root,
                MatchTarget::Path,
                vec![pattern],
                Vec::new(),
                Options {
                    recurse: false,
                    ..Options::default()
                },
                label.to_string(),
            ))
        }
        RootStatus::NotFound | RootStatus::Error(_) => Err(RulesDiag::PathsMissing),
        RootStatus::Network => Err(RulesDiag::PathsNetwork),
    }
}

/// ワイルドカードを含む要素。 最初の `*` または `?` より前の、最後の `\` までを、根にする。
fn wildcard_definition(
    text: &str,
    label: &str,
    probe: &dyn RootProbe,
) -> Result<Definition, RulesDiag> {
    let first = text.find(['*', '?']).ok_or(RulesDiag::PathsInvalid)?;
    let prefix = text.get(..first).ok_or(RulesDiag::PathsInvalid)?;
    let cut = prefix.rfind('\\').ok_or(RulesDiag::PathsInvalid)?;
    let root_text = prefix
        .get(..cut)
        .filter(|r| !r.is_empty())
        .ok_or(RulesDiag::PathsInvalid)?;
    let root_text = if root_text.ends_with(':') {
        format!("{root_text}\\")
    } else {
        root_text.to_string()
    };
    let root = probe_directory(&root_text, probe)?;
    // 照合のパターンは、正準化し、長い名前に展開した根と、最初のワイルドカードを含む要素から後ろで作る。 `.`、`..`、連続した
    // `\`、8.3 の短い名前の固定部を、根と同じ形にそろえるため（そろえないと、根の配下の項目が、どれも一致しない）。
    let rest = text.get(cut + 1..).ok_or(RulesDiag::PathsInvalid)?;
    let pattern = Pattern::compile(
        PatternKind::Wildcard,
        &join_root(&root, rest),
        &PatternLimits::default(),
    )
    .map_err(|_| RulesDiag::PathsInvalid)?;
    Ok(Definition::new(
        root,
        MatchTarget::Path,
        vec![pattern],
        Vec::new(),
        Options::default(),
        label.to_string(),
    ))
}

/// 根（`C:\\` か、末尾に `\\` のないパス）と、相対の部分を、`\\` で結ぶ。
fn join_root(root: &str, rest: &str) -> String {
    if root.ends_with('\\') {
        format!("{root}{rest}")
    } else {
        format!("{root}\\{rest}")
    }
}

fn read_options(sec: &Section, bag: &mut DiagBag) -> Options {
    let d = Options::default();
    Options {
        recurse: sec.get_bool("recurse", d.recurse, bag),
        hidden: sec.get_bool("hidden", d.hidden, bag),
        system: sec.get_bool("system", d.system, bag),
        follow_links: sec.get_bool("follow_links", d.follow_links, bag),
        include_dirs: sec.get_bool("include_dirs", d.include_dirs, bag),
    }
}

/// 配列でない値（型の誤り）は、除外の取りこぼしを避けるため、定義を無効にする。 `get_array` が警告済みである。
fn check_array_type(
    sec: &Section,
    key: &str,
    read_ok: bool,
    ctx: &DefCtx,
    bag: &mut DiagBag,
) -> bool {
    if !read_ok && sec.contains(key) {
        push(bag, RulesDiag::KeyInvalid, ctx, key);
        return false;
    }
    true
}

/// 対象ディレクトリを、正準化し、存在とネットワークを確認し、長い名前に展開する。
fn resolve_root(dir: &str, ctx: &DefCtx, bag: &mut DiagBag) -> Option<String> {
    let canonical = match canonicalize_path(dir) {
        Ok(c) => c,
        Err(PathError::Network) => {
            push(bag, RulesDiag::DirNetwork, ctx, "dir");
            return None;
        }
        Err(_) => {
            push(bag, RulesDiag::DirInvalid, ctx, "dir");
            return None;
        }
    };
    match ctx.root.probe(&canonical) {
        RootStatus::Ok { long_path } => Some(canonicalize_path(&long_path).unwrap_or(canonical)),
        RootStatus::NotFound | RootStatus::Error(_) => {
            push(bag, RulesDiag::DirMissing, ctx, "dir");
            None
        }
        RootStatus::NotDirectory => {
            push(bag, RulesDiag::DirInvalid, ctx, "dir");
            None
        }
        RootStatus::Network => {
            push(bag, RulesDiag::DirNetwork, ctx, "dir");
            None
        }
    }
}

/// パターンの配列をコンパイルする。 誤りの要素ごとに警告し、`ok` を偽にする。
fn compile_patterns(
    items: Option<Vec<Item<'_>>>,
    key: &str,
    target: MatchTarget,
    ctx: &DefCtx,
    bag: &mut DiagBag,
    ok: &mut bool,
) -> Vec<Pattern> {
    let limits = PatternLimits::default();
    let mut out = Vec::new();
    for (i, item) in items.unwrap_or_default().into_iter().enumerate() {
        let element_key = format!("{key}[{i}]");
        let (kind, mut source) = match item {
            Item::Str(s) => (PatternKind::Wildcard, s.to_string()),
            Item::Table(t) => match read_table_pattern(&t, bag) {
                Ok(v) => v,
                Err(d) => {
                    push(bag, d, ctx, &element_key);
                    *ok = false;
                    continue;
                }
            },
            _ => {
                push(bag, RulesDiag::KeyInvalid, ctx, &element_key);
                *ok = false;
                continue;
            }
        };
        // 照合の対象がパスのワイルドカードは、正準形（区切りは `\`、末尾に区切りなし）に寄せる（全体レビュー S9）。
        if kind == PatternKind::Wildcard && target == MatchTarget::Path {
            source = normalize_path_wildcard(&source);
        }
        match Pattern::compile(kind, &source, &limits) {
            Ok(p) => out.push(p),
            Err(e) => {
                let d = match e {
                    PatternError::TooLong => RulesDiag::PatternTooLong,
                    PatternError::Invalid => RulesDiag::PatternInvalid,
                    PatternError::UnknownKind => RulesDiag::TypeUnknown,
                };
                push(bag, d, ctx, &element_key);
                *ok = false;
            }
        }
    }
    out
}

/// パス対象のワイルドカードで、`/` を `\` にし、末尾の `\` を除く（`C:\` のようなドライブの根は残す）。
/// 正準化したパスには `/` も末尾の `\` もなく、そのままでは、一致しないパターンになるため。
fn normalize_path_wildcard(pattern: &str) -> String {
    let mut p = pattern.replace('/', "\\");
    while p.ends_with('\\') && !p.ends_with(":\\") && p.len() > 1 {
        p.pop();
    }
    p
}

/// `{ type = "regex", pattern = '...' }` を読む。
fn read_table_pattern(t: &Section, bag: &mut DiagBag) -> Result<(PatternKind, String), RulesDiag> {
    let kind_text = t.get_opt_str("type", bag);
    let pattern = t.get_opt_str("pattern", bag);
    let kind = match kind_text.as_deref() {
        None if !t.contains("type") => PatternKind::Wildcard,
        Some(s) if s.eq_ignore_ascii_case("wildcard") => PatternKind::Wildcard,
        Some(s) if s.eq_ignore_ascii_case("regex") => PatternKind::Regex,
        Some(_) => return Err(RulesDiag::TypeUnknown),
        None => return Err(RulesDiag::KeyInvalid),
    };
    pattern.map(|p| (kind, p)).ok_or(RulesDiag::KeyInvalid)
}

/// 診断を発行する。 詳細は、定義の識別とキーの名前だけである（パターンの内容とパスを入れない）。
fn push(bag: &mut DiagBag, kind: RulesDiag, ctx: &DefCtx, key: &str) {
    let text = format!("{} {key}", ctx.label);
    bag.push(Diag::new(
        kind,
        Detail::Key {
            key: SafeText::from_config(&text),
            line: None,
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigDoc, ConfigLoad, parse};
    use crate::index::event::{Attrs, EntryKind};
    use crate::rules::definition::Judge;

    struct FakeRoot(RootStatus);

    impl RootProbe for FakeRoot {
        fn probe(&self, canonical: &str) -> RootStatus {
            match &self.0 {
                RootStatus::Ok { long_path } if long_path.is_empty() => RootStatus::Ok {
                    long_path: canonical.to_string(),
                },
                other => other.clone(),
            }
        }
    }

    fn ok_root() -> FakeRoot {
        FakeRoot(RootStatus::Ok {
            long_path: String::new(),
        })
    }

    fn env(name: &str) -> Option<String> {
        match name {
            "USERPROFILE" => Some("C:\\Users\\u".to_string()),
            _ => None,
        }
    }

    fn load(text: &str) -> ConfigDoc {
        let mut bag = DiagBag::new();
        match parse(text.as_bytes(), &mut bag) {
            ConfigLoad::Loaded(d) => d,
            ConfigLoad::Defaulted(e) => panic!("{e:?}"),
        }
    }

    fn read_all(text: &str, probe: &dyn RootProbe) -> (Vec<Definition>, DiagBag, ConfigDoc) {
        let doc = load(text);
        let mut bag = DiagBag::new();
        let secs = doc.root().items("definition", &mut bag);
        let defs = read_definitions(&secs, "main", &env, probe, &mut bag);
        (defs, bag, doc)
    }

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    /// パス対象のワイルドカードは、`/` と末尾の `\` を正準形に寄せる（全体レビュー S9）。 名前対象は、そのまま。
    #[test]
    fn path_rules_1_1_path_target_wildcards_are_normalized_to_the_canonical_form() {
        let text = "[[definition]]\ndir = 'C:\\Docs'\nmatch_target = \"path\"\nexclude = ['C:/Docs/Tmp', 'C:\\Docs\\Old\\', 'C:\\']\n";
        let (defs, bag, _) = read_all(text, &ok_root());
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        let ex = defs.first().unwrap().exclude_patterns();
        assert!(ex[0].is_match("C:\\Docs\\Tmp"));
        assert!(ex[1].is_match("C:\\Docs\\Old"));
        assert!(ex[2].is_match("C:\\"), "ドライブの根の区切りは残す");
        assert_eq!(normalize_path_wildcard("C:/a//b/"), "C:\\a\\\\b");
        assert_eq!(
            normalize_path_wildcard("//"),
            "\\",
            "区切りだけの要素を、空にしない"
        );
        let name = "[[definition]]\ndir = 'C:\\Docs'\nexclude = ['a/b']\n";
        let (defs, _, _) = read_all(name, &ok_root());
        assert!(defs[0].exclude_patterns()[0].is_match("a/b"));
    }

    /// `match` は、大文字小文字を区別せずに `name` を受け付ける。 文字列でない値は、定義を無効にする。
    #[test]
    fn path_rules_2_1_match_accepts_name_in_any_case_and_rejects_a_non_string() {
        let (defs, bag, _) = read_all(
            "[[definition]]\ndir = 'C:\\ok'\nmatch_target = \"NAME\"\n",
            &ok_root(),
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(defs[0].target(), MatchTarget::Name);
        let (defs, bag, _) = read_all(
            "[[definition]]\ndir = 'C:\\ok'\nmatch_target = 1\n",
            &ok_root(),
        );
        assert!(defs.is_empty());
        assert!(ids(&bag).contains(&"rules.key_invalid"), "{:?}", ids(&bag));
    }

    /// 診断の文は、種類ごとに異なる、空でない英語の文である（同じ文なら、利用者が原因を区別できない）。
    #[test]
    fn path_rules_7_5_diagnostic_messages_are_distinct_english_sentences() {
        use RulesDiag::*;
        let kinds = [
            DirInvalid,
            DirMissing,
            DirNetwork,
            TypeUnknown,
            PatternTooLong,
            PatternInvalid,
            TooManyPatterns,
            KeyInvalid,
            ExcludeInvalid,
            ExcludeTooMany,
            ExcludeEnvUndefined,
            PathsInvalid,
            PathsMissing,
            PathsNetwork,
            PathsEnvUndefined,
            PathsTooMany,
        ];
        let mut messages: Vec<&str> = kinds.iter().map(|k| k.message()).collect();
        for m in &messages {
            assert!(m.is_ascii() && m.ends_with(" ignored."), "{m}");
        }
        messages.sort_unstable();
        messages.dedup();
        assert_eq!(messages.len(), kinds.len());
    }

    /// 定義の読み取りの情報のデバッグ表示は、識別だけを示す。
    #[test]
    fn path_rules_7_5_definition_context_debug_shows_the_label() {
        let ctx = DefCtx {
            label: "main definition 2",
            lookup: &env,
            root: &ok_root(),
        };
        let text = format!("{ctx:?}");
        assert!(
            text.starts_with("DefCtx") && text.contains("main definition 2"),
            "{text}"
        );
    }

    #[test]
    fn path_rules_7_5_valid_definition_with_defaults() {
        let (defs, bag, _) = read_all(
            "[[definition]]\ndir = '%USERPROFILE%\\Documents/'\n",
            &ok_root(),
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        let d = defs.first().unwrap();
        assert_eq!(d.root(), "C:\\Users\\u\\Documents");
        assert_eq!(*d.options(), Options::default());
        assert_eq!(d.target(), MatchTarget::Name);
        assert_eq!(d.label(), "main definition 1");
    }

    #[test]
    fn path_rules_1_1_pattern_forms_and_all_keys() {
        let text = r#"
[[definition]]
dir = 'C:\Docs'
include = ["*.docx", { type = "regex", pattern = '^report_\d+\.pdf$' }, { pattern = "*.txt" }]
exclude = ["~$*", { type = "regex", pattern = '(?i)\\node_modules$' }]
match_target = "path"
recurse = false
hidden = false
system = true
follow_links = true
include_dirs = true
"#;
        let (defs, mut bag, doc) = read_all(text, &ok_root());
        doc.report_unknown(&mut bag);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        let d = defs.first().unwrap();
        assert_eq!(d.target(), MatchTarget::Path);
        assert_eq!(d.include_patterns().len(), 3);
        assert_eq!(d.exclude_patterns().len(), 2);
        assert_eq!(d.include_patterns()[2].kind(), PatternKind::Wildcard);
        assert_eq!(
            *d.options(),
            Options {
                recurse: false,
                hidden: false,
                system: true,
                follow_links: true,
                include_dirs: true
            }
        );
        assert_eq!(
            d.judge("C:\\Docs\\report_12.pdf", EntryKind::File, Attrs::default()),
            Judge::Skip
        );
    }

    #[test]
    fn path_rules_5_2_relative_and_invalid_dirs_disable_only_that_definition() {
        let text = r#"
[[definition]]
dir = 'docs\sub'
[[definition]]
dir = 'C:\ok'
[[definition]]
dir = 'C:\a\..\..'
[[definition]]
dir = 'C:\a|b'
[[definition]]
[[definition]]
dir = 3
"#;
        let (defs, bag, doc) = read_all(text, &ok_root());
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].root(), "C:\\ok");
        let mut bag2 = bag;
        doc.report_unknown(&mut bag2);
        assert!(!ids(&bag2).contains(&"config.unknown_key"));
        // 同じ id の診断は、まとめて数えられる。 識別のために、定義の番号を確認する。
        let keys: Vec<String> = bag2
            .all()
            .iter()
            .filter_map(|d| match &d.detail {
                Detail::Key { key, .. } => Some(key.as_str().to_string()),
                _ => None,
            })
            .collect();
        for needle in [
            "main definition 1 dir",
            "main definition 3 dir",
            "main definition 4 dir",
            "main definition 5 dir",
        ] {
            assert!(keys.iter().any(|k| k == needle), "{needle} in {keys:?}");
        }
    }

    #[test]
    fn path_rules_5_1_a_dir_that_is_not_one_string_says_that_the_definition_is_ignored() {
        for value in ["['C:\\x', 'C:\\y']", "3", "true"] {
            let text = format!("[[definition]]\ndir = {value}\n");
            let (d, bag, _) = read_all(&text, &ok_root());
            assert!(d.is_empty(), "{value}");
            assert_eq!(
                ids(&bag),
                vec!["config.invalid_value", "rules.key_invalid"],
                "{value}"
            );
        }
    }

    #[test]
    fn path_rules_5_3_and_5_5_probe_failures_disable_the_definition() {
        let t = "[[definition]]\ndir = 'C:\\x'\n";
        let (d, bag, _) = read_all(t, &FakeRoot(RootStatus::NotFound));
        assert!(d.is_empty());
        assert_eq!(ids(&bag), vec!["rules.dir_missing"]);
        let (_, bag, _) = read_all(t, &FakeRoot(RootStatus::Error(5)));
        assert_eq!(ids(&bag), vec!["rules.dir_missing"]);
        let (_, bag, _) = read_all(t, &FakeRoot(RootStatus::NotDirectory));
        assert_eq!(ids(&bag), vec!["rules.dir_invalid"]);
        let (_, bag, _) = read_all(t, &FakeRoot(RootStatus::Network));
        assert_eq!(ids(&bag), vec!["rules.dir_network"]);
        let (_, bag, _) = read_all("[[definition]]\ndir = '\\\\server\\share'\n", &ok_root());
        assert_eq!(ids(&bag), vec!["rules.dir_network"]);
    }

    #[test]
    fn path_rules_6_3_long_path_from_probe_replaces_the_short_name() {
        let probe = FakeRoot(RootStatus::Ok {
            long_path: "C:\\Program Files\\Long Name".to_string(),
        });
        let (defs, bag, _) = read_all("[[definition]]\ndir = 'C:\\PROGRA~1\\LONGNA~1'\n", &probe);
        assert!(bag.all().is_empty());
        assert_eq!(defs[0].root(), "C:\\Program Files\\Long Name");
    }

    #[test]
    fn path_rules_7_1_to_7_3_pattern_errors_disable_the_definition() {
        let long = "a".repeat(1025);
        for (inc, want) in [
            (
                "{ type = \"regex\", pattern = \"(\" }",
                "rules.pattern_invalid",
            ),
            (
                "{ type = \"regex\", pattern = '\\p{L}' }",
                "rules.pattern_invalid",
            ),
            (
                "{ type = \"regex\", pattern = '(a{100}){100}' }",
                "rules.pattern_invalid",
            ),
            ("{ type = \"glob\", pattern = \"*\" }", "rules.type_unknown"),
            ("{ type = \"regex\" }", "rules.key_invalid"),
            ("{ type = 3, pattern = \"a\" }", "rules.key_invalid"),
            ("3", "rules.key_invalid"),
            (&format!("\"{long}\""), "rules.pattern_too_long"),
        ] {
            let text = format!(
                "[[definition]]\ndir = 'C:\\ok'\ninclude = [{inc}]\n[[definition]]\ndir = 'C:\\other'\n"
            );
            let (defs, bag, _) = read_all(&text, &ok_root());
            assert_eq!(defs.len(), 1, "{inc}");
            assert_eq!(defs[0].root(), "C:\\other");
            assert!(ids(&bag).contains(&want), "{inc}: {:?}", ids(&bag));
        }
    }

    #[test]
    fn path_rules_7_2_exclude_type_errors_never_drop_the_exclusion_silently() {
        let (defs, bag, _) = read_all(
            "[[definition]]\ndir = 'C:\\ok'\nexclude = \"*.tmp\"\n",
            &ok_root(),
        );
        assert!(defs.is_empty());
        assert!(ids(&bag).contains(&"rules.key_invalid"));
        let (defs, _, _) = read_all(
            "[[definition]]\ndir = 'C:\\ok'\nmatch_target = \"paht\"\n",
            &ok_root(),
        );
        assert!(defs.is_empty());
    }

    #[test]
    fn path_rules_7_3_pattern_count_limit() {
        let many = |n: usize| {
            let items: Vec<String> = (0..n).map(|i| format!("\"*.e{i}\"")).collect();
            format!(
                "[[definition]]\ndir = 'C:\\ok'\ninclude = [{}]\n",
                items.join(", ")
            )
        };
        let (defs, bag, _) = read_all(&many(64), &ok_root());
        assert_eq!((defs.len(), bag.all().len()), (1, 0));
        let (defs, bag, _) = read_all(&many(65), &ok_root());
        assert!(defs.is_empty());
        assert_eq!(ids(&bag), vec!["rules.too_many_patterns"]);
    }

    #[test]
    fn path_rules_7_5_env_undefined_disables_the_definition() {
        let (defs, bag, _) = read_all("[[definition]]\ndir = '%NOPE%\\x'\n", &ok_root());
        assert!(defs.is_empty());
        assert_eq!(ids(&bag), vec!["config.env_undefined"]);
    }

    #[test]
    fn path_rules_7_5_diagnostics_never_contain_pattern_text_or_paths() {
        let text = "[[definition]]\ndir = 'C:\\secret_dir'\ninclude = [{ type = \"regex\", pattern = \"(secret_pattern\" }]\n";
        let (_, bag, _) = read_all(text, &ok_root());
        for d in bag.all() {
            let line = d.render();
            assert!(
                !line.contains("secret_pattern") && !line.contains("secret_dir"),
                "{line}"
            );
            assert!(d.id.starts_with("rules.") || d.id.starts_with("config."));
        }
        assert!(!bag.all().is_empty());
    }

    #[test]
    fn path_rules_7_6_all_invalid_gives_an_empty_list() {
        let (defs, bag, _) = read_all(
            "[[definition]]\ndir = 'x'\n[[definition]]\ndir = 'y'\n",
            &ok_root(),
        );
        assert!(defs.is_empty());
        assert_eq!(ids(&bag), vec!["rules.dir_invalid", "rules.dir_invalid"]);
    }

    // ---- `[indexes] exclude`（`path-rules/10`）----

    fn global(text: &str) -> (Vec<Pattern>, DiagBag) {
        let doc = load(&format!("[indexes]\n{text}"));
        let mut bag = DiagBag::new();
        let patterns = read_global_exclude(&doc.section("indexes", &mut bag), &env, &mut bag);
        doc.report_unknown(&mut bag);
        (patterns, bag)
    }

    fn matches(p: &Pattern, subject: &str) -> bool {
        p.is_match(subject)
    }

    #[test]
    fn path_rules_10_1_the_list_defaults_to_empty_without_warnings() {
        let (p, bag) = global("");
        assert!(p.is_empty() && bag.all().is_empty());
        let (p, bag) = global("exclude = []\n");
        assert!(p.is_empty() && bag.all().is_empty(), "{:?}", ids(&bag));
    }

    #[test]
    fn path_rules_10_6_10_7_string_entries_expand_variables_and_are_normalized() {
        let text = "exclude = ['%USERPROFILE%\\Downloads', 'C:/Docs/Tmp/', 'C:\\', 'D:\\a\\*.tmp', { pattern = 'E:/x/' }]\n";
        let (p, bag) = global(text);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(p.len(), 5);
        assert!(matches(&p[0], "C:\\Users\\u\\Downloads"));
        // `/` は `\` に、末尾の `\` は除く（ディレクトリの指定が、末尾の区切りの有無に左右されない）
        assert!(matches(&p[1], "C:\\Docs\\Tmp"));
        assert!(!matches(&p[1], "C:\\Docs\\Tmp\\"));
        // ドライブの根は、`C:\` のまま
        assert!(matches(&p[2], "C:\\") && !matches(&p[2], "C:"));
        assert!(matches(&p[3], "D:\\a\\x.tmp"));
        // ワイルドカードの表も、同じ前処理
        assert!(matches(&p[4], "E:\\x"));
    }

    #[test]
    fn path_rules_10_6_an_undefined_variable_drops_only_that_entry_and_regexes_are_not_expanded() {
        let text = "exclude = ['%NOPE%\\x', 'C:\\keep', { type = \"regex\", pattern = '%USERPROFILE%' }]\n";
        let (p, bag) = global(text);
        assert_eq!(ids(&bag), vec!["rules.exclude_env_undefined"]);
        assert_eq!(p.len(), 2);
        assert!(matches(&p[0], "C:\\keep"));
        // 正規表現の `%USERPROFILE%` は、展開されない（文字として一致する）
        assert!(matches(&p[1], "x%USERPROFILE%y"));
        assert!(!matches(&p[1], "C:\\Users\\u"));
        // 診断の詳細は、キーの名前だけで、パターンの内容を含まない
        let rendered = bag.all()[0].render();
        assert!(rendered.contains("indexes.exclude[0]"), "{rendered}");
        assert!(!rendered.contains("NOPE"), "{rendered}");
    }

    #[test]
    fn path_rules_10_8_each_invalid_entry_is_dropped_alone_with_its_own_warning() {
        let long = "x".repeat(1_025);
        let text = format!(
            "exclude = [\n  'C:\\ok1',\n  {{ type = \"glob\", pattern = 'a' }},\n  {{ type = \"regex\" }},\n  {{ type = \"regex\", pattern = '(' }},\n  '{long}',\n  3,\n  {{ type = \"regex\", pattern = '\\p{{L}}' }},\n  'C:\\ok2',\n]\n"
        );
        let (p, bag) = global(&text);
        assert_eq!(p.len(), 2, "{:?}", ids(&bag));
        assert!(matches(&p[0], "C:\\ok1") && matches(&p[1], "C:\\ok2"));
        assert_eq!(bag.all().len(), 6, "{:?}", ids(&bag));
        assert!(bag.all().iter().all(|d| d.id == "rules.exclude_invalid"));
    }

    #[test]
    fn path_rules_10_8_entries_above_the_limit_are_ignored_with_one_warning() {
        let entries: Vec<String> = (0..MAX_GLOBAL_EXCLUDE + 2)
            .map(|i| format!("'C:\\\\d{i}'"))
            .collect();
        let (p, bag) = global(&format!("exclude = [{}]\n", entries.join(", ")));
        assert_eq!(p.len(), MAX_GLOBAL_EXCLUDE);
        assert_eq!(ids(&bag), vec!["rules.exclude_too_many"]);
        // 64 個ちょうどは、警告しない
        let entries: Vec<String> = (0..MAX_GLOBAL_EXCLUDE)
            .map(|i| format!("'C:\\\\d{i}'"))
            .collect();
        let (p, bag) = global(&format!("exclude = [{}]\n", entries.join(", ")));
        assert_eq!((p.len(), bag.all().len()), (MAX_GLOBAL_EXCLUDE, 0));
    }

    #[test]
    fn path_rules_10_8_a_value_that_is_not_an_array_is_ignored_with_a_warning() {
        let (p, bag) = global("exclude = 'C:\\x'\n");
        assert!(p.is_empty());
        assert_eq!(bag.all().len(), 1, "{:?}", ids(&bag));
    }

    // ---- `paths`（`path-rules/11`）----

    /// パスごとに、ディレクトリ・ファイル・ネットワークを返す。 ほかは、存在しない。
    struct MapProbe {
        dirs: &'static [&'static str],
        files: &'static [&'static str],
        network: &'static [&'static str],
    }

    impl RootProbe for MapProbe {
        fn probe(&self, canonical: &str) -> RootStatus {
            let has = |l: &[&str]| l.iter().any(|x| x.eq_ignore_ascii_case(canonical));
            if has(self.dirs) {
                RootStatus::Ok {
                    long_path: canonical.to_string(),
                }
            } else if has(self.files) {
                RootStatus::NotDirectory
            } else if has(self.network) {
                RootStatus::Network
            } else {
                RootStatus::NotFound
            }
        }
    }

    const PROBE: MapProbe = MapProbe {
        dirs: &[
            "C:\\",
            "C:\\Tools",
            "C:\\Tools\\sub",
            "C:\\a",
            "C:\\Users\\u\\Documents",
            "D:\\Projects",
        ],
        files: &["C:\\Tools\\setup.exe", "C:\\top.txt"],
        network: &["\\\\srv\\share"],
    };

    fn read_paths_of(text: &str) -> (Vec<Definition>, DiagBag) {
        let doc = load(text);
        let mut bag = DiagBag::new();
        let defs = read_paths(&doc.root(), "Work", &env, &PROBE, &mut bag);
        doc.report_unknown(&mut bag);
        (defs, bag)
    }

    /// 上限を超えて読まない正規表現の表は、中身を、未知のキーとして報告しない（CFG-07）。
    #[test]
    fn cfg_07_tables_beyond_the_limits_are_not_reported_as_unknown_keys() {
        let regex = |n: usize| {
            (0..n)
                .map(|i| format!("{{ type = \"regex\", pattern = \"a{i}\" }}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (_, bag) = global(&format!("exclude = [{}]\n", regex(MAX_GLOBAL_EXCLUDE + 3)));
        assert_eq!(ids(&bag), vec!["rules.exclude_too_many"]);
        let wildcard = (0..MAX_PATHS + 3)
            .map(|i| format!("{{ type = \"wildcard\", pattern = 'C:\\p{i}' }}"))
            .collect::<Vec<_>>()
            .join(", ");
        let (_, bag) = read_paths_of(&format!("paths = [{wildcard}]\n"));
        assert_eq!(
            ids(&bag)
                .iter()
                .filter(|i| **i == "rules.paths_too_many")
                .count(),
            1
        );
        assert!(
            !ids(&bag).contains(&"config.unknown_key"),
            "{:?}",
            ids(&bag)
        );
        let (defs, bag, doc) = read_all(
            &format!(
                "[[definition]]\ndir = 'C:\\ok'\ninclude = [{}]\n",
                regex(MAX_PATTERNS_PER_DEFINITION + 1)
            ),
            &ok_root(),
        );
        let mut bag = bag;
        doc.report_unknown(&mut bag);
        assert!(defs.is_empty());
        assert_eq!(ids(&bag), vec!["rules.too_many_patterns"]);
    }

    fn judge_file(d: &Definition, path: &str) -> Judge {
        use crate::index::event::{Attrs, EntryKind};
        d.judge(path, EntryKind::File, Attrs::default())
    }

    #[test]
    fn path_rules_11_1_paths_defaults_to_empty_without_warnings() {
        let (d, bag) = read_paths_of("");
        assert!(d.is_empty() && bag.all().is_empty());
        let (d, bag) = read_paths_of("paths = []\n");
        assert!(d.is_empty() && bag.all().is_empty(), "{:?}", ids(&bag));
    }

    #[test]
    fn path_rules_11_2_a_directory_entry_registers_everything_under_it() {
        let (d, bag) = read_paths_of("paths = ['%USERPROFILE%\\Documents', 'D:/Projects/']\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].root(), "C:\\Users\\u\\Documents");
        assert_eq!(d[1].root(), "D:\\Projects", "`/` と末尾の `\\` を整える");
        assert_eq!(
            judge_file(&d[1], "D:\\Projects\\a\\b\\c.txt"),
            Judge::Include
        );
        assert!(d[1].options().recurse);
        assert_eq!(d[0].label(), "Work paths 1");
        assert_eq!(d[1].label(), "Work paths 2");
    }

    #[test]
    fn path_rules_11_3_a_file_entry_registers_only_that_file_and_does_not_recurse() {
        let (d, bag) = read_paths_of("paths = ['C:\\Tools\\setup.exe', 'C:\\top.txt']\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(d[0].root(), "C:\\Tools");
        assert_eq!(judge_file(&d[0], "C:\\Tools\\setup.exe"), Judge::Include);
        assert_eq!(judge_file(&d[0], "C:\\Tools\\other.exe"), Judge::Skip);
        assert!(!d[0].options().recurse);
        // ドライブ直下のファイル: 根は `C:\`
        assert_eq!(d[1].root(), "C:\\");
        assert_eq!(judge_file(&d[1], "C:\\top.txt"), Judge::Include);
    }

    #[test]
    fn path_rules_11_4_a_wildcard_entry_uses_the_deepest_fixed_directory_as_the_root() {
        let text =
            "paths = ['C:\\Tools\\*.exe', 'C:\\a\\b?\\c', 'C:\\*\\x', 'C:\\Tools\\sub\\*']\n";
        let (d, bag) = read_paths_of(text);
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        let roots: Vec<_> = d.iter().map(Definition::root).collect();
        assert_eq!(roots, ["C:\\Tools", "C:\\a", "C:\\", "C:\\Tools\\sub"]);
        // `*` は `\` を含む（サブフォルダーのファイルも一致する）。 ほかの拡張子は、一致しない
        assert_eq!(judge_file(&d[0], "C:\\Tools\\x.exe"), Judge::Include);
        assert_eq!(judge_file(&d[0], "C:\\Tools\\deep\\x.exe"), Judge::Include);
        assert_eq!(judge_file(&d[0], "C:\\Tools\\x.dll"), Judge::Skip);
        assert_eq!(judge_file(&d[1], "C:\\a\\bz\\c"), Judge::Include);
        assert_eq!(judge_file(&d[1], "C:\\a\\bzz\\c"), Judge::Skip);
    }

    /// 8.3 の短い名前の固定部を、長い名前に展開する代用品（`C:\\PROGRA~1` → `C:\\Program Files`）。
    struct ShortNameProbe;

    impl RootProbe for ShortNameProbe {
        fn probe(&self, canonical: &str) -> RootStatus {
            let long = |c: &str| {
                if c.eq_ignore_ascii_case("C:\\PROGRA~1") {
                    "C:\\Program Files".to_string()
                } else {
                    c.to_string()
                }
            };
            match canonical {
                c if c.to_ascii_lowercase().ends_with(".exe") => RootStatus::NotDirectory,
                c => RootStatus::Ok { long_path: long(c) },
            }
        }
    }

    fn read_paths_short(text: &str) -> (Vec<Definition>, DiagBag) {
        let doc = load(text);
        let mut bag = DiagBag::new();
        let defs = read_paths(&doc.root(), "Work", &env, &ShortNameProbe, &mut bag);
        (defs, bag)
    }

    /// 全体レビュー IDX-01: 根を正準化（`.`、`..`、連続した `\`）した結果と、照合のパターンを、そろえる（0 件一致にしない）。
    #[test]
    fn path_rules_11_4_a_non_canonical_wildcard_matches_under_its_canonical_root() {
        for text in [
            "paths = ['C:\\Tools\\.\\*.exe']\n",
            "paths = ['C:\\Tools\\sub\\..\\*.exe']\n",
            "paths = ['C:\\Tools\\\\*.exe']\n",
        ] {
            let (d, bag) = read_paths_short(text);
            assert!(bag.all().is_empty(), "{text}: {:?}", ids(&bag));
            assert_eq!(d[0].root(), "C:\\Tools", "{text}");
            assert_eq!(
                judge_file(&d[0], "C:\\Tools\\a.exe"),
                Judge::Include,
                "{text}"
            );
            assert_eq!(judge_file(&d[0], "C:\\Tools\\a.dll"), Judge::Skip, "{text}");
        }
    }

    /// 全体レビュー IDX-01: 固定部の 8.3 の短い名前（`%TEMP%` の展開など）を、長い名前に展開した根と、パターンをそろえる。
    #[test]
    fn path_rules_11_4_a_short_name_in_the_fixed_part_matches_under_the_long_root() {
        let (d, bag) = read_paths_short("paths = ['C:\\PROGRA~1\\*.exe']\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(d[0].root(), "C:\\Program Files");
        assert_eq!(
            judge_file(&d[0], "C:\\Program Files\\a.exe"),
            Judge::Include
        );
        // ファイルの指定: 親の短い名前を展開した根と、パターンをそろえる。
        let (d, bag) = read_paths_short("paths = ['C:\\PROGRA~1\\app.exe']\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(
            judge_file(&d[0], "C:\\Program Files\\app.exe"),
            Judge::Include
        );
    }

    /// 全体レビュー IDX-02: `\\?\` 接頭辞の `?` を、ワイルドカードとして扱わない。
    #[test]
    fn path_rules_11_4_the_verbatim_prefix_is_not_a_wildcard() {
        let (d, bag) =
            read_paths_short("paths = ['\\\\?\\C:\\Tools', '\\\\?\\C:\\Tools\\*.exe']\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].root(), "C:\\Tools");
        assert_eq!(judge_file(&d[1], "C:\\Tools\\a.exe"), Judge::Include);
        let (d, bag) = read_paths_short("paths = ['\\\\?\\UNC\\srv\\share\\*.txt']\n");
        assert!(d.is_empty());
        assert_eq!(ids(&bag), vec!["rules.paths_network"]);
    }

    #[test]
    fn path_rules_11_5_the_match_target_is_the_full_path() {
        let (d, _) = read_paths_of("paths = ['C:\\Tools\\*.exe', 'D:\\Projects']\n");
        assert!(d.iter().all(|x| x.target() == MatchTarget::Path));
        // 名前だけが一致しても、フルパスが一致しなければ、登録しない
        assert_eq!(judge_file(&d[0], "C:\\Tools\\x.exe"), Judge::Include);
    }

    #[test]
    fn path_rules_11_6_wildcard_tables_work_and_undefined_variables_drop_only_that_entry() {
        let text = "paths = [{ type = \"wildcard\", pattern = 'C:\\Tools\\*.exe' }, '%NOPE%\\x', 'C:\\Tools']\n";
        let (d, bag) = read_paths_of(text);
        assert_eq!(ids(&bag), vec!["rules.paths_env_undefined"]);
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].label(), "Work paths 3", "番号は、書かれた位置");
        let rendered = bag.all()[0].render();
        assert!(
            rendered.contains("paths[1]") && !rendered.contains("NOPE"),
            "{rendered}"
        );
    }

    #[test]
    fn path_rules_11_7_a_regex_entry_is_ignored_with_a_warning() {
        let text = "paths = [{ type = \"regex\", pattern = 'C:\\\\Tools' }, { pattern = 'C:\\Tools' }, 'C:\\Tools']\n";
        let (d, bag) = read_paths_of(text);
        assert_eq!(d.len(), 2, "種別を省略した表は、ワイルドカード");
        assert_eq!(ids(&bag), vec!["rules.paths_invalid"]);
    }

    #[test]
    fn path_rules_11_8_each_bad_entry_is_dropped_alone_with_its_own_diagnostic() {
        let text = "paths = ['C:\\Tools', 'rel\\dir', '*.exe', 'C:*.txt', 'C:\\Nope', '\\\\srv\\share', 'C:\\Tools\\setup.exe\\x', 3, 'C:\\Tools\\sub']\n";
        let (d, bag) = read_paths_of(text);
        assert_eq!(d.len(), 2, "{:?}", ids(&bag));
        assert_eq!(d[1].root(), "C:\\Tools\\sub");
        assert_eq!(
            ids(&bag),
            [
                "rules.paths_invalid",
                "rules.paths_invalid",
                "rules.paths_invalid",
                "rules.paths_missing",
                "rules.paths_network",
                "rules.paths_missing",
                "rules.paths_invalid",
            ]
        );
    }

    #[test]
    fn path_rules_11_8_a_missing_directory_for_a_wildcard_and_a_non_array_value_are_diagnosed() {
        let (d, bag) = read_paths_of("paths = ['C:\\Nope\\*.exe']\n");
        assert!(d.is_empty());
        assert_eq!(ids(&bag), vec!["rules.paths_missing"]);
        let (d, bag) = read_paths_of("paths = 'C:\\Tools'\n");
        assert!(d.is_empty());
        assert_eq!(bag.all().len(), 1);
    }

    #[test]
    fn path_rules_11_10_entries_above_the_limit_are_ignored_with_one_warning() {
        let many = |n: usize| {
            let items: Vec<&str> = (0..n).map(|_| "'C:\\Tools'").collect();
            format!("paths = [{}]\n", items.join(", "))
        };
        let (d, bag) = read_paths_of(&many(MAX_PATHS + 3));
        assert_eq!(d.len(), MAX_PATHS);
        assert_eq!(ids(&bag), vec!["rules.paths_too_many"]);
        let (d, bag) = read_paths_of(&many(MAX_PATHS));
        assert_eq!((d.len(), bag.all().len()), (MAX_PATHS, 0));
    }

    #[test]
    fn path_rules_11_4_wildcards_are_normalized_and_the_root_ends_before_the_first_wildcard() {
        // `/` は `\` に直し、根の決定とパターンの両方に反映する
        let (d, bag) = read_paths_of("paths = ['C:/Tools/*.exe']\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(d[0].root(), "C:\\Tools");
        assert_eq!(judge_file(&d[0], "C:\\Tools\\x.exe"), Judge::Include);
        // ワイルドカードが複数あっても、最初のものより前で切る（2 つ目のワイルドカードの手前ではない）
        let (d, bag) = read_paths_of("paths = ['C:\\a\\*\\*.txt']\n");
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        assert_eq!(d[0].root(), "C:\\a");
        assert_eq!(judge_file(&d[0], "C:\\a\\k\\x.txt"), Judge::Include);
    }

    /// ワイルドカードの根が UNC パスのときは、不正ではなく、ネットワークとして診断する。
    #[test]
    fn path_rules_11_8_a_wildcard_under_a_unc_root_is_diagnosed_as_network() {
        let (d, bag) = read_paths_of("paths = ['\\\\srv\\share\\*.txt']\n");
        assert!(d.is_empty());
        assert_eq!(ids(&bag), vec!["rules.paths_network"]);
    }

    #[test]
    fn path_rules_11_8_a_wildcard_whose_fixed_part_is_a_file_is_invalid_not_missing() {
        let (d, bag) = read_paths_of("paths = ['C:\\Tools\\setup.exe\\*']\n");
        assert!(d.is_empty());
        assert_eq!(ids(&bag), vec!["rules.paths_invalid"]);
    }
}
