//! 変更イベントの適用と、範囲の置き換え（`index/4.1`〜`4.9`）。
//!
//! すべてのイベントは冪等で、順序の逆転に耐える。 判定は `Definition::judge` で、作成と同じ規則を使う。

use super::build::{ScopeListing, is_same_or_ancestor};
use super::data::{AddResult, IndexData, Version, split_path};
use super::diag::IndexDiag;
use super::event::{Attrs, ChangeEvent, EntryKind, EventPath, Probe};
use super::flags::ItemFlags;
use crate::common::diag::{Detail, Diag, SafeText};
use crate::rules::definition::Definition;
use std::collections::{HashMap, HashSet};

/// 列挙し直しの要求。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumerateRequest {
    /// 範囲。
    pub path: EventPath,
    /// 真なら、結果にない既存の項目を削除する。 偽なら、追加だけを行う（新しく作った節の取り込み。
    /// 置き換える既存の項目がなく、列挙の後に監視が追加した項目を消さない）。
    pub replace: bool,
}

impl EnumerateRequest {
    /// 置き換えを伴う要求。
    #[must_use]
    pub fn replacing(path: EventPath) -> Self {
        Self {
            path,
            replace: true,
        }
    }
}

/// 適用の結果。
#[derive(Clone, Debug, Default)]
pub struct ApplyOutcome {
    /// 列挙し直しを要求する範囲。 `watcher-scanner` が列挙し、`reconcile` に渡す。
    pub enumerate: Vec<EnumerateRequest>,
    /// 作成と再構築の完了後に、検証の差分走査が要るとき真。
    pub needs_diff_scan: bool,
    /// 利用者に示す警告。
    pub warnings: Vec<Diag>,
    /// 列挙の最中に圧縮（`epoch` の変化）が起き、削除を行わなかったとき真。 呼び出し側は、同じ範囲を列挙し直す。
    pub rescan_needed: bool,
}

/// 絶対パスの形（`C:\…`）か。
fn is_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3
        && b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && b.get(2) == Some(&b'\\')
}

/// 祖先のパス（根から順）。 `C:\a\b\f` なら `C:`、`C:\a`、`C:\a\b`。 最後の成分は含めない。
fn ancestors(path: &str) -> Vec<String> {
    let comps: Vec<&str> = path.split('\\').filter(|c| !c.is_empty()).collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in comps.iter().take(comps.len().saturating_sub(1)) {
        if !cur.is_empty() {
            cur.push('\\');
        }
        cur.push_str(c);
        out.push(if out.is_empty() {
            format!("{cur}\\")
        } else {
            cur.clone()
        });
    }
    out
}

/// 定義 `def` について、`path` の祖先のうち、節がなく、定義の対象ディレクトリの配下にあるものを、属性で判定する。
/// 1 つでも、存在しない、またはディレクトリでない、辿らない判定なら、偽。
fn ancestors_allow(data: &IndexData, def: &Definition, path: &str, probe: &mut dyn Probe) -> bool {
    for a in ancestors(path) {
        let a_trim = a.trim_end_matches('\\');
        if !def.covers(a_trim) || data.find_dir(a_trim).is_some() {
            continue;
        }
        match probe.probe(a_trim) {
            Some((EntryKind::Dir, attrs)) => {
                if !def.judge(a_trim, EntryKind::Dir, attrs).descends() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// 追加の判定の結果。
#[derive(Clone, Copy, Debug, Default)]
struct Decision {
    /// 項目として登録する。
    register: bool,
    /// ディレクトリの節を作り、配下を辿る。
    traverse: bool,
}

fn decide(
    data: &IndexData,
    defs: &[Definition],
    path: &str,
    kind: EntryKind,
    attrs: Attrs,
    probe: &mut dyn Probe,
) -> Decision {
    let mut d = Decision::default();
    for def in defs {
        if !def.covers(path) || def.is_pruned(path) {
            continue;
        }
        let j = def.judge(path, kind, attrs);
        let reg = j.registers();
        let trav = kind == EntryKind::Dir && j.descends() && def.options().recurse;
        if (reg || trav) && ancestors_allow(data, def, path, probe) {
            d.register |= reg;
            d.traverse |= trav;
        }
    }
    d
}

fn warn_limit(data_cap: &super::cap::CapCounter, out: &mut ApplyOutcome) {
    if data_cap.take_warning() {
        out.warnings
            .push(Diag::new(IndexDiag::LimitReached, Detail::None));
    }
}

/// 項目を登録する（親の節を作る）。
fn register_item(
    data: &mut IndexData,
    cap: &super::cap::CapCounter,
    path: &EventPath,
    flags: ItemFlags,
    out: &mut ApplyOutcome,
) {
    let Some((dir, name)) = split_path(&path.text) else {
        return;
    };
    let Some(dir_id) = data.ensure_dir(dir, None) else {
        return;
    };
    // 登録済みの項目は、印を変えない（`index/4.8`、`9.4`）。
    if data.add_item(dir_id, name, path.exact.as_deref(), flags) == AddResult::CapReached {
        warn_limit(cap, out);
    }
}

fn remove_path(data: &mut IndexData, path: &str) {
    if let Some((dir, name)) = split_path(path)
        && let Some(dir_id) = data.find_dir(dir)
        && let Some(item) = data.find_item(dir_id, name)
    {
        data.remove_item(item);
    }
    if let Some(node) = data.find_dir(path) {
        data.remove_dir_tree(node);
    }
}

/// 種別が分からないイベントの種別と属性を決める。 `known` があればそれ、なければ、`probe` で調べ、
/// 存在しなければ、ファイルとして扱う。 孤立したサロゲートを含む名前は、元の UTF-16 で調べる
/// （置換した名前のパスは、存在しない）。
fn resolve_kind(
    kind: Option<EntryKind>,
    attrs: Attrs,
    path: &EventPath,
    probe: &mut dyn Probe,
    known: Option<EntryKind>,
) -> (EntryKind, Attrs) {
    if let Some(k) = kind.or(known) {
        return (k, attrs);
    }
    let found = match &path.exact {
        Some(units) => probe.probe_exact(&path.text, units),
        None => probe.probe(&path.text),
    };
    found.unwrap_or((EntryKind::File, attrs))
}

/// イベントの列を適用する。
pub fn apply_batch(
    data: &mut IndexData,
    cap: &super::cap::CapCounter,
    defs: &[Definition],
    events: &[ChangeEvent],
    probe: &mut dyn Probe,
) -> ApplyOutcome {
    let mut out = ApplyOutcome::default();
    for ev in events {
        match ev {
            ChangeEvent::Added { path, kind, attrs } => {
                let (kind, attrs) = resolve_kind(*kind, *attrs, path, probe, None);
                apply_added(data, cap, defs, path, kind, attrs, probe, &mut out);
            }
            ChangeEvent::Removed { path } => {
                if is_absolute(&path.text) {
                    remove_path(data, &path.text);
                }
            }
            ChangeEvent::Modified { .. } => {}
            ChangeEvent::Renamed {
                from,
                to,
                kind,
                attrs,
            } => {
                apply_renamed(data, cap, defs, from, to, *kind, *attrs, probe, &mut out);
            }
            ChangeEvent::Rescan { scope } => {
                if is_absolute(&scope.text) {
                    out.enumerate
                        .push(EnumerateRequest::replacing(scope.clone()));
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn apply_added(
    data: &mut IndexData,
    cap: &super::cap::CapCounter,
    defs: &[Definition],
    path: &EventPath,
    kind: EntryKind,
    attrs: Attrs,
    probe: &mut dyn Probe,
    out: &mut ApplyOutcome,
) {
    if !is_absolute(&path.text) {
        return;
    }
    let d = decide(data, defs, &path.text, kind, attrs, probe);
    if d.register {
        register_item(data, cap, path, ItemFlags::from_entry(kind, attrs), out);
    }
    if d.traverse {
        // 新しく作る節は、置き換える既存の項目を持たない（取り込みは追加だけでよい）。
        let fresh = data.find_dir(&path.text).is_none();
        data.ensure_dir(&path.text, path.exact.as_deref());
        out.enumerate.push(EnumerateRequest {
            path: path.clone(),
            replace: !fresh,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_renamed(
    data: &mut IndexData,
    cap: &super::cap::CapCounter,
    defs: &[Definition],
    from: &EventPath,
    to: &EventPath,
    kind: Option<EntryKind>,
    attrs: Attrs,
    probe: &mut dyn Probe,
    out: &mut ApplyOutcome,
) {
    if !is_absolute(&from.text) || !is_absolute(&to.text) {
        return;
    }
    // 名前の変更は、属性を変えない。 元の項目があれば、その印を引き継ぐ（`index/9.2`）。 イベントに種類がない場合も、
    // 印から種類と属性が分かるため、確認の処理（ファイルの属性の読み直し）を呼ばない。
    let inherited = split_path(&from.text)
        .and_then(|(dir, name)| data.find_dir(dir).and_then(|d| data.find_item(d, name)))
        .map(|id| data.item_flags(id));
    let from_node = data.find_dir(&from.text);
    let known = from_node.map(|_| EntryKind::Dir).or(inherited.map(|f| {
        if f.is_dir() {
            EntryKind::Dir
        } else {
            EntryKind::File
        }
    }));
    let attrs = match (kind, inherited) {
        (None, Some(f)) => f.attrs(attrs.hidden),
        _ => attrs,
    };
    let (kind, attrs) = resolve_kind(kind, attrs, to, probe, known);
    rename_entry(
        data, cap, defs, from, to, kind, attrs, from_node, probe, out,
    );
    if let Some(f) = inherited
        && let Some(id) = data.find_item_by_path(&to.text)
    {
        data.set_item_flags(id, f);
    }
}

#[allow(clippy::too_many_arguments)]
fn rename_entry(
    data: &mut IndexData,
    cap: &super::cap::CapCounter,
    defs: &[Definition],
    from: &EventPath,
    to: &EventPath,
    kind: EntryKind,
    attrs: Attrs,
    from_node: Option<u32>,
    probe: &mut dyn Probe,
    out: &mut ApplyOutcome,
) {
    if kind == EntryKind::File {
        remove_path(data, &from.text);
        apply_added(data, cap, defs, to, EntryKind::File, attrs, probe, out);
        return;
    }
    // ディレクトリ: 旧い項目（フォルダー自体の登録）を除く。
    if let Some((dir, name)) = split_path(&from.text)
        && let Some(dir_id) = data.find_dir(dir)
        && let Some(item) = data.find_item(dir_id, name)
    {
        data.remove_item(item);
    }
    let Some(node) = from_node else {
        apply_added(data, cap, defs, to, EntryKind::Dir, attrs, probe, out);
        return;
    };
    let d = decide(data, defs, &to.text, EntryKind::Dir, attrs, probe);
    if !d.traverse {
        data.remove_dir_tree(node);
        if d.register {
            register_item(data, cap, to, ItemFlags::from_entry(kind, attrs), out);
        }
        return;
    }
    let Some((parent_path, name)) = split_path(&to.text) else {
        return;
    };
    let Some(parent) = data.ensure_dir(parent_path, None) else {
        return;
    };
    if data.is_under(parent, node) {
        // 自身の配下への移動は、節の循環を作るため、旧い節を捨てて、新しく作る。
        data.remove_dir_tree(node);
        apply_added(data, cap, defs, to, EntryKind::Dir, attrs, probe, out);
        return;
    }
    if let Some(stale) = data.find_dir(&to.text)
        && stale != node
    {
        let removes_the_source = data.is_under(node, stale);
        data.remove_dir_tree(stale);
        if removes_the_source {
            // 移動先が移動元の祖先のとき、移動元の節も削除される。 新しく作って、列挙で取り込む。
            apply_added(data, cap, defs, to, EntryKind::Dir, attrs, probe, out);
            return;
        }
    }
    if !data.rename_dir(node, parent, name, to.exact.as_deref()) {
        return;
    }
    if d.register {
        register_item(data, cap, to, ItemFlags::from_entry(kind, attrs), out);
    }
    // 覆う定義の集合が変わる移動（定義をまたぐ移動）は、配下の項目の判定が変わるため、再列挙する（全体レビュー I5）。
    // 定義の根が、移動元か移動先の配下にある場合も、判定が変わる（根の外になる。 全体レビュー IDX-04）。
    let crosses_definitions = defs.iter().any(|def| {
        def.covers(&from.text) != def.covers(&to.text)
            || is_same_or_ancestor(&from.text, def.root())
            || is_same_or_ancestor(&to.text, def.root())
    });
    if crosses_definitions
        || defs
            .iter()
            .any(|def| def.covers(&to.text) && def.path_sensitive())
    {
        out.enumerate.push(EnumerateRequest::replacing(to.clone()));
    }
}

/// `scope` 配下を、列挙の結果で取り込む。 返す値は、(追加した件数、削除した件数)。
///
/// `replace` が真のとき、範囲の配下のディレクトリにある、結果にない項目を削除する。 ただし、列挙の開始より後に追加された
/// 項目（項目の番号が `listed_at.len` 以上）は、削除しない。 監視のイベントが、列挙の後に追加した項目であり、列挙の結果に
/// ないためである。 列挙の最中に `epoch` が変わったときは、削除を行わず、`out.rescan_needed` を真にする。
/// `replace` が偽のときは、追加だけを行う。
pub fn reconcile_scope(
    data: &mut IndexData,
    cap: &super::cap::CapCounter,
    scope: &str,
    replace: bool,
    listed_at: Version,
    listing: &ScopeListing,
    out: &mut ApplyOutcome,
) -> (u64, u64) {
    let mut keep: HashMap<u32, HashSet<Vec<u8>>> = HashMap::new();
    let mut listed_dirs: HashSet<u32> = HashSet::new();
    let (mut added, mut removed) = (0u64, 0u64);
    for d in &listing.dirs {
        let Some(dir_id) = data.ensure_dir(&d.path, None) else {
            continue;
        };
        listed_dirs.insert(dir_id);
        for e in &d.entries {
            if replace {
                keep.entry(dir_id)
                    .or_default()
                    .insert(e.name.to_ascii_lowercase().into_bytes());
            }
            match data.add_item(dir_id, &e.name, e.exact.as_deref(), e.flags()) {
                AddResult::Added(_) => added += 1,
                // 要再走査は、登録済みの項目の印を、列挙の結果で更新する（`index/9.4`）。
                AddResult::Exists(id) => data.set_item_flags(id, e.flags()),
                AddResult::CapReached => warn_limit(cap, out),
            }
        }
    }
    if !replace {
        return (added, removed);
    }
    // 項目の番号が増え続けるのは、圧縮と差し替え（`epoch` の変化）がない間だけである。 変わった後は、番号で、列挙の後の
    // 追加を見分けられない。 削除すると、監視が追加した項目を消すため、削除を行わず、再列挙を求める（`index/4.9`）。
    if data.version().epoch != listed_at.epoch {
        out.rescan_needed = true;
        return (added, removed);
    }
    let protected_from = listed_at.len;
    let marks: Option<Vec<bool>> = data.find_dir(scope).map(|root| {
        (0..data.dir_slots() as u32)
            .map(|d| data.is_dir_alive(d) && data.is_under(d, root))
            .collect()
    });
    if let Some(marks) = marks {
        let stale: Vec<u32> = data
            .alive_items()
            .filter(|&id| u64::from(id) < protected_from)
            .filter(|&id| {
                data.item_dir(id).is_some_and(|d| {
                    marks.get(d as usize).copied().unwrap_or(false)
                        && !keep
                            .get(&d)
                            .is_some_and(|names| names.contains(data.names().lower_bytes(id)))
                })
            })
            .collect();
        for id in stale {
            if data.remove_item(id) {
                removed += 1;
            }
        }
        // 列挙の結果にない、項目のないディレクトリの節も、削除する（残ると、メモリとスナップショットに溜まり、差分走査が、
        // 消えたディレクトリを毎回訪ねる。 全体レビュー IDX-12）。
        if let Some(root) = data.find_dir(scope) {
            removed += data.retire_unlisted_empty_dirs(root, &listed_dirs);
        }
    }
    (added, removed)
}

/// 件数の上限の警告の詳細に使う、インデックスの名前。
#[must_use]
pub fn limit_warning(index_name: &str) -> Diag {
    Diag::new(
        IndexDiag::LimitReached,
        Detail::Name(SafeText::from_config(index_name)),
    )
}
