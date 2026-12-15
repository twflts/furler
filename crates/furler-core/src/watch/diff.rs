//! 差分走査（`watcher-scanner/3.1`、`3.2`、`3.6`、`4.2`）。
//!
//! ディレクトリごとに、列挙の結果と、索引の直下の名前を比べ、追加と削除のイベントを出す。
//! 出したイベントを、索引に適用すると、索引は、新しく作った場合と同じ内容になる。

use crate::common::limits::EXPANDED_PATH_MAX_UNITS;
use crate::index::build::record_ancestors;
use crate::index::event::{ChangeEvent, EntryKind, EventPath, ListError, Lister, Probe, RawEntry};
use crate::index::flags::ItemFlags;
use crate::index::set::IndexSet;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

/// 差分のイベントの出力先。
pub trait DiffSink {
    /// イベントを 1 件渡す。
    fn push(&mut self, ev: ChangeEvent);

    /// ディレクトリの処理の区切りで呼ぶ。 たまったイベントを、適用してよい（`probe` は、適用の確認に使う）。
    /// 既定は、何もしない。
    fn ready(&mut self, probe: &mut dyn Probe) {
        let _ = probe;
    }
}

impl DiffSink for Vec<ChangeEvent> {
    fn push(&mut self, ev: ChangeEvent) {
        Vec::push(self, ev);
    }
}

/// 差分走査の統計。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffStats {
    /// 列挙したディレクトリの数。
    pub dirs: u64,
    /// アクセス拒否で飛ばしたディレクトリの数（走査の最後に、1 つの警告にまとめる）。
    pub denied: u64,
    /// 消えて飛ばしたディレクトリの数。
    pub vanished: u64,
    /// その他のエラーで飛ばしたディレクトリの数。
    pub failed: u64,
    /// 循環を検出して打ち切ったディレクトリの数。
    pub cycles: u64,
    /// 中断されたか。
    pub cancelled: bool,
}

fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('\\') {
        format!("{dir}{name}")
    } else {
        format!("{dir}\\{name}")
    }
}

/// 差分走査を行う。 `index` のすべての定義を辿る。 呼び出し側は、先に `IndexSet::begin_diff_scan` を呼ぶ。
///
/// リンクを辿る定義では、`Lister::first_visit` が、ディレクトリの実体の識別子（ボリュームのシリアル番号とファイル ID）で、
/// 同じ実体の再訪（循環）を検出し、打ち切る。
pub fn diff_walk(
    lister: &mut dyn Lister,
    set: &IndexSet,
    index: usize,
    probe: &mut dyn Probe,
    sink: &mut dyn DiffSink,
    cancel: &AtomicBool,
) -> DiffStats {
    let defs = set.definitions(index);
    let mut stats = DiffStats::default();
    let mut emitted: HashSet<String> = HashSet::new();
    let mut raw: Vec<RawEntry> = Vec::new();
    for def in defs {
        // 共通の除外で根ごと除外された定義は、列挙しない（`index::build` と同じ。 `path-rules/10.5`）。
        if def.is_root_excluded() {
            continue;
        }
        let recurse = def.options().recurse;
        let follow = def.options().follow_links;
        let mut stack = vec![def.root().to_string()];
        lister.begin_walk();
        if follow {
            lister.first_visit(def.root());
        }
        // 開始位置（根）は、上で記録した。 リンクへ着いたときに、そこまでの祖先を記録する（全体レビュー WATCH-10）。
        let mut recorded: HashSet<String> = HashSet::from([def.root().to_ascii_lowercase()]);
        while let Some(dir) = stack.pop() {
            sink.ready(&mut *probe);
            if cancel.load(Ordering::Relaxed) {
                stats.cancelled = true;
                return stats;
            }
            raw.clear();
            match lister.list(&dir, &mut raw) {
                Ok(()) => stats.dirs += 1,
                Err(ListError::AccessDenied) => {
                    stats.denied += 1;
                    continue;
                }
                Err(ListError::NotFound) => {
                    stats.vanished += 1;
                    continue;
                }
                Err(ListError::Other(_)) => {
                    stats.failed += 1;
                    continue;
                }
            }
            let children = set.children_of(index, &dir).unwrap_or_default();
            // 登録済みの項目の印（種類と属性）。 列挙の結果と違えば、登録し直す（`index/9.4`）。
            let idx_flags: HashMap<String, ItemFlags> = children
                .files
                .iter()
                .zip(&children.file_flags)
                .map(|(n, f)| (n.to_ascii_lowercase(), *f))
                .collect();
            let mut idx_files: HashSet<String> = children
                .files
                .iter()
                .map(|n| n.to_ascii_lowercase())
                .collect();
            let mut idx_dirs: HashSet<String> = children
                .dirs
                .iter()
                .map(|n| n.to_ascii_lowercase())
                .collect();
            for e in raw.drain(..) {
                let lower = e.name.to_ascii_lowercase();
                let path = join(&dir, &e.name);
                if path.encode_utf16().count() > EXPANDED_PATH_MAX_UNITS {
                    continue;
                }
                let in_files = idx_files.remove(&lower);
                let in_dirs = idx_dirs.remove(&lower);
                // 登録済みの項目の印が、列挙の結果と違う（ファイルとディレクトリの置き換え、属性の変化）。
                let flags_changed = idx_flags
                    .get(&lower)
                    .is_some_and(|f| *f != ItemFlags::from_entry(e.kind, e.attrs));
                // 複数の定義の和で判定する（この定義だけでは、他の定義が含める項目を、削除してしまう）。 判定は、作成
                // （`build.rs`）と同じく `registers` と `descends` で行う。 辿らないリンクのディレクトリ（ジャンクション）は、
                // 登録するが、配下を辿らない（`IncludeNoDescend`。 `path-rules` の設計の judge の 2）。
                let wanted = defs.iter().any(|d| {
                    d.covers(&path)
                        && !d.is_pruned(&path)
                        && d.judge(&path, e.kind, e.attrs).registers()
                });
                match e.kind {
                    EntryKind::File => {
                        if in_dirs {
                            // ディレクトリだった名前が、ファイルになった: 節を、配下ごと削除してから、登録し直す。
                            emit_removed(sink, &path, &mut emitted);
                            if wanted {
                                emit_added(sink, probe, &path, &e, &mut emitted);
                            }
                        } else if wanted && !in_files {
                            emit_added(sink, probe, &path, &e, &mut emitted);
                        } else if !wanted && in_files {
                            emit_removed(sink, &path, &mut emitted);
                        } else if wanted && flags_changed {
                            // 登録済みの項目は、イベントでは印を変えない（`index/4.8`）。 削除して、登録し直す。
                            emit_removed(sink, &path, &mut emitted);
                            emit_added(sink, probe, &path, &e, &mut emitted);
                        }
                    }
                    EntryKind::Dir => {
                        // 登録も、配下を辿りもしないディレクトリは、配下ごと削除する。
                        let any_keeps = defs.iter().any(|d| {
                            d.covers(&path) && !d.is_pruned(&path) && {
                                let j = d.judge(&path, e.kind, e.attrs);
                                j.registers() || j.descends()
                            }
                        });
                        if !any_keeps {
                            if in_files || in_dirs {
                                emit_removed(sink, &path, &mut emitted);
                            }
                            continue;
                        }
                        // どの定義も配下を辿らない（辿らないジャンクションなど）のに、配下の節が残っている。
                        let any_descends = defs.iter().any(|d| {
                            d.covers(&path)
                                && !d.is_pruned(&path)
                                && d.judge(&path, e.kind, e.attrs).descends()
                        });
                        let stale_children = in_dirs && !any_descends;
                        if wanted && !in_files {
                            emit_added(sink, probe, &path, &e, &mut emitted);
                        } else if !wanted && in_files {
                            // ファイルだった名前が、ディレクトリになった（登録済みの項目は、ファイルのもの）。
                            emit_removed(sink, &path, &mut emitted);
                        } else if wanted && (flags_changed || stale_children) {
                            // 印が変わった、または、旧配下が残っている: 配下ごと削除して、登録し直す。
                            emit_removed(sink, &path, &mut emitted);
                            emit_added(sink, probe, &path, &e, &mut emitted);
                        }
                        // この定義が辿るか。
                        let this_traverses = recurse
                            && !def.is_pruned(&path)
                            && def.judge(&path, e.kind, e.attrs).descends();
                        if !this_traverses {
                            continue;
                        }
                        if e.attrs.reparse && follow {
                            record_ancestors(lister, def.root(), &path, &mut recorded);
                            let fresh = lister.first_visit(&path);
                            if !fresh {
                                stats.cycles += 1;
                                continue;
                            }
                        }
                        stack.push(path);
                    }
                }
            }
            // 索引にあり、列挙にない名前: 削除（実在しないことを、出す直前に確認する）。
            // 元の綴りは、小文字の名前から 1 回の作成で引く（候補ごとの線形探索は、候補の数の 2 乗になる。 全体レビュー W13）。
            let originals: HashMap<String, &String> = if idx_files.is_empty() && idx_dirs.is_empty()
            {
                HashMap::new()
            } else {
                children
                    .files
                    .iter()
                    .chain(children.dirs.iter())
                    .map(|n| (n.to_ascii_lowercase(), n))
                    .collect()
            };
            for name in idx_files.iter().chain(idx_dirs.iter()) {
                let original = originals.get(name).map_or(name.as_str(), |n| n.as_str());
                let path = join(&dir, original);
                if probe.probe(&path).is_none() {
                    emit_removed(sink, &path, &mut emitted);
                }
            }
        }
    }
    stats
}

fn emit_added(
    sink: &mut dyn DiffSink,
    probe: &mut dyn Probe,
    path: &str,
    e: &RawEntry,
    seen: &mut HashSet<String>,
) {
    if !seen.insert(format!("+{}", path.to_ascii_lowercase())) {
        return;
    }
    let checked = match &e.exact {
        Some(units) => probe.probe_exact(path, units),
        None => probe.probe(path),
    };
    // 並行する監視の通知で、すでに消えた項目は、出さない。
    if checked.is_none() {
        return;
    }
    sink.push(ChangeEvent::Added {
        path: EventPath {
            text: path.to_string(),
            exact: e.exact.clone(),
        },
        kind: Some(e.kind),
        attrs: e.attrs,
    });
}

fn emit_removed(sink: &mut dyn DiffSink, path: &str, seen: &mut HashSet<String>) {
    if seen.insert(format!("-{}", path.to_ascii_lowercase())) {
        sink.push(ChangeEvent::Removed {
            path: EventPath::new(path),
        });
    }
}
