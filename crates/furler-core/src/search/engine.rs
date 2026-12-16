//! 検索の実行と、検索のワーカー（`search/1.7`、`2.8`、`3.5`、`4.4`、`5.1`、`5.2`）。
//!
//! `Searcher` は、1 件の要求を実行する（絞り込みの状態を持つ）。 `SearchEngine` は、1 本のスレッドで、最新の要求だけを実行し、
//! 実行中に新しい要求が来たら、走査を中断する。 結果は、要求の番号を持ち、受け取る側は、最新の番号だけを表示する。

use super::config::{RegexAnd, SearchConfig};
use super::matcher::Matcher;
use super::mode::{KindFilter, Mode};
use super::query::{Query, QueryError, parse_query};
use super::rank::{HistoryRanks, RESULT_LIMIT, ResolvedHistory, select_top};
use super::scan::{scan_all, scan_candidates};
use crate::index::data::Version;
use crate::index::set::IndexSet;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

/// 検索の要求。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRequest {
    /// 要求の番号。
    pub seq: u64,
    /// インデックスの番号。
    pub index: usize,
    /// モード。
    pub mode: Mode,
    /// 検索語。
    pub raw: String,
    /// 種類の絞り込み（`search/6.1`）。
    pub kind: KindFilter,
}

/// 検索の結果。 項目の番号と版だけを持つ（表示する行の名前とパスは、`describe` が作る）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultSet {
    /// 要求の番号。
    pub seq: u64,
    /// インデックスの番号。
    pub index: usize,
    /// 走査した時点の、インデックスの版。
    pub version: Version,
    /// 一致した項目の総数。
    pub total: u64,
    /// 順位の上位の項目の番号（最大 1,000 件）。
    pub ids: Vec<u32>,
}

/// 要求の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchOutcome {
    /// 完了。
    Done(ResultSet),
    /// 不正な検索語（前回の結果を維持する。 表示は `ui`）。
    Invalid {
        /// 要求の番号。
        seq: u64,
        /// 理由。
        error: QueryError,
    },
}

/// 表示用の項目の情報。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemInfo {
    /// 項目の番号。
    pub id: u32,
    /// 名前（元の綴り）。
    pub name: String,
    /// 絶対パス（元の綴り）。
    pub path: String,
    /// 項目の種類と属性の印（`index/9.5`）。
    pub flags: crate::index::flags::ItemFlags,
    /// 孤立したサロゲートを含む名前の、元の UTF-16。
    pub exact: Option<Vec<u16>>,
}

/// 直前の検索の全一致（絞り込み用）。
#[derive(Debug)]
struct LastScan {
    index: usize,
    mode: Mode,
    kind: KindFilter,
    epoch: u64,
    dir_gen: u64,
    len: u32,
    terms: Vec<String>,
    regex_and: RegexAnd,
    matches: Vec<u32>,
}

/// 絞り込める条件か（要件 5.1）。 前回の一致の集合が、今回の一致の集合を含む場合に限る。
fn can_refine(prev: &LastScan, q: &Query, cfg: &SearchConfig) -> bool {
    if prev.mode != q.mode || prev.regex_and != cfg.regex_and {
        return false;
    }
    match q.mode {
        // 前回のすべての語が、今回のいずれかの語の部分文字列である。
        Mode::Substring => prev.terms.iter().all(|p| {
            let p = p.to_ascii_lowercase();
            q.terms.iter().any(|t| t.to_ascii_lowercase().contains(&p))
        }),
        // 前回の語の集合が、今回の語の集合に含まれる。
        Mode::Wildcard => prev.terms.iter().all(|p| q.terms.contains(p)),
        Mode::Regex if cfg.regex_and != RegexAnd::Off => {
            prev.terms.iter().all(|p| q.terms.contains(p))
        }
        // AND なしの正規表現は、検索語の全体が 1 つのパターンのため、絞り込めない。
        Mode::Regex => false,
    }
}

/// 1 件の要求を実行する。 絞り込みの状態と、履歴の解決を、持つ。
#[derive(Debug)]
pub struct Searcher {
    cfg: SearchConfig,
    last: Option<LastScan>,
    history: ResolvedHistory,
    /// 絞り込みで実行した回数（試験で、絞り込みの経路を通ったことを確かめる）。
    refined_runs: u64,
}

impl Searcher {
    /// 作る。
    #[must_use]
    pub fn new(cfg: SearchConfig) -> Self {
        Self {
            cfg,
            last: None,
            history: ResolvedHistory::empty(),
            refined_runs: 0,
        }
    }

    /// 絞り込みで実行した回数。
    #[must_use]
    pub fn refined_runs(&self) -> u64 {
        self.refined_runs
    }

    /// 設定を差し替える（設定の再読み込み）。 絞り込みの状態は、捨てる。
    pub fn set_config(&mut self, cfg: SearchConfig) {
        self.cfg = cfg;
        self.last = None;
    }

    /// 要求を実行する。 中断されたら `None`（結果を返さない）。
    pub fn run(
        &mut self,
        set: &IndexSet,
        history: &dyn HistoryRanks,
        req: &SearchRequest,
        cancel: &AtomicBool,
    ) -> Option<SearchOutcome> {
        let query = match parse_query(&req.raw, req.mode, &self.cfg) {
            Ok(q) => q,
            Err(error) => {
                return Some(SearchOutcome::Invalid {
                    seq: req.seq,
                    error,
                });
            }
        };
        let matcher = match Matcher::build(&query) {
            Ok(m) => m,
            Err(error) => {
                return Some(SearchOutcome::Invalid {
                    seq: req.seq,
                    error,
                });
            }
        };
        let (Some(guard), Some(target)) = (set.read(req.index), set.search_target(req.index))
        else {
            return Some(SearchOutcome::Done(ResultSet {
                seq: req.seq,
                index: req.index,
                version: Version {
                    epoch: 0,
                    len: 0,
                    dir_gen: 0,
                },
                total: 0,
                ids: Vec::new(),
            }));
        };
        let view = guard.view();
        let version = view.version();
        let len = view.names().len() as u32;
        let now = Instant::now();
        if self
            .history
            .is_stale(req.index, history.generation(), version, now)
        {
            self.history = ResolvedHistory::resolve(req.index, &view, history, now);
        }
        let refine = self.last.as_ref().filter(|p| {
            p.index == req.index
                // 種類が異なれば、前回の結果は今回の一致を含まない（`search/6.4`）。
                && p.kind == req.kind
                && p.epoch == version.epoch
                && p.dir_gen == version.dir_gen
                && p.len <= len
                // 前回が空の検索語なら、候補は全項目である。 全体の走査（領域の走査、並列の走査）のほうが速い。
                && !p.terms.is_empty()
                && can_refine(p, &query, &self.cfg)
        });
        let matches = match refine {
            Some(prev) => {
                self.refined_runs += 1;
                let candidates = prev.matches.iter().copied().chain(prev.len..len);
                scan_candidates(&view, &matcher, target, req.kind, cancel, candidates)?
            }
            None => scan_all(&view, &matcher, target, req.kind, cancel)?,
        };
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let ids = select_top(
            &view,
            &matches,
            &self.history,
            RESULT_LIMIT,
            self.cfg.kind_order,
        );
        let total = matches.len() as u64;
        self.last = Some(LastScan {
            index: req.index,
            mode: req.mode,
            kind: req.kind,
            epoch: version.epoch,
            dir_gen: version.dir_gen,
            len,
            terms: query.terms,
            regex_and: self.cfg.regex_and,
            matches,
        });
        Some(SearchOutcome::Done(ResultSet {
            seq: req.seq,
            index: req.index,
            version,
            total,
            ids,
        }))
    }
}

/// 表示する行の名前とパスを作る。 結果の版が、現在のインデックスと異なる（圧縮、差し替え、ディレクトリの名前変更）、
/// または項目が削除された場合は、その項目を `None` にする（呼び出し側は、`refresh` を求める）。
#[must_use]
pub fn describe(set: &IndexSet, rs: &ResultSet, rows: Range<usize>) -> Vec<Option<ItemInfo>> {
    let Some(guard) = set.read(rs.index) else {
        return rows.map(|_| None).collect();
    };
    let view = guard.view();
    let current = view.version();
    let same_epoch = current.epoch == rs.version.epoch && current.dir_gen == rs.version.dir_gen;
    rows.map(|row| {
        let id = *rs.ids.get(row)?;
        if !same_epoch || !view.alive().get(id as usize) {
            return None;
        }
        Some(ItemInfo {
            id,
            name: view.name_of(id),
            path: view.full_path(id),
            flags: view.item_flags(id),
            exact: view.exact_utf16(id).map(<[u16]>::to_vec),
        })
    })
    .collect()
}

struct Shared {
    state: Mutex<EngineState>,
    wake: Condvar,
    cancel: AtomicBool,
}

#[derive(Default)]
struct EngineState {
    pending: Option<SearchRequest>,
    last_request: Option<SearchRequest>,
    stop: bool,
}

/// 検索のワーカー。
pub struct SearchEngine {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for SearchEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchEngine").finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 結果の受け取り先。
pub type OutcomeSink = Box<dyn Fn(SearchOutcome) + Send>;

impl SearchEngine {
    /// ワーカーを起動する。 `on_outcome` は、ワーカーのスレッドから呼ばれる。
    #[must_use]
    pub fn start(
        set: Arc<IndexSet>,
        history: Arc<dyn HistoryRanks + Send + Sync>,
        cfg: SearchConfig,
        on_outcome: OutcomeSink,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(EngineState::default()),
            wake: Condvar::new(),
            cancel: AtomicBool::new(false),
        });
        let s = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("furler-search".to_string())
            .spawn(move || worker_main(&s, &set, history.as_ref(), cfg, &on_outcome))
            .ok();
        Self { shared, thread }
    }

    /// 検索のスレッドが起動しているか。 偽なら、要求を出しても実行されない（全体レビュー S21）。
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.thread.is_some()
    }

    /// 要求を出す。 待機中の古い要求は捨て、実行中の走査は中断する。
    pub fn submit(&self, req: SearchRequest) {
        {
            let mut st = lock(&self.shared.state);
            st.last_request = Some(req.clone());
            st.pending = Some(req);
            self.shared.cancel.store(true, Ordering::Relaxed);
        }
        self.shared.wake.notify_one();
    }

    /// 直前の要求を、同じ番号で再実行する（表示する行を、結果の版で組み立てられないとき）。 要求がなければ、何もしない。
    /// 直前の要求の読み取りと、待機中の要求の設定を、1 回のロックで行う（分けると、その間に別のスレッドが出した新しい要求を、
    /// 古い要求が上書きする。 全体レビュー SRCH-09）。
    pub fn refresh(&self) {
        {
            let mut st = lock(&self.shared.state);
            let Some(req) = st.last_request.clone() else {
                return;
            };
            st.pending = Some(req);
            self.shared.cancel.store(true, Ordering::Relaxed);
        }
        self.shared.wake.notify_one();
    }

    /// 停止する。
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        lock(&self.shared.state).stop = true;
        self.shared.cancel.store(true, Ordering::Relaxed);
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for SearchEngine {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn worker_main(
    shared: &Shared,
    set: &IndexSet,
    history: &dyn HistoryRanks,
    cfg: SearchConfig,
    on_outcome: &OutcomeSink,
) {
    let mut searcher = Searcher::new(cfg);
    loop {
        let req = {
            let mut st = lock(&shared.state);
            loop {
                if st.stop {
                    return;
                }
                if let Some(r) = st.pending.take() {
                    // 取り出しと、中断の印の解除は、同じロックの下で行う（新しい要求の印を、消さないため）。
                    shared.cancel.store(false, Ordering::Relaxed);
                    break r;
                }
                st = shared
                    .wake
                    .wait(st)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        if let Some(outcome) = searcher.run(set, history, &req, &shared.cancel) {
            on_outcome(outcome);
        }
    }
}
