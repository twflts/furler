//! 走査の要求の管理（`watcher-scanner/1.6`、`2.1`）。
//!
//! 重複の排除、配下の要求の吸収、溢れによる再走査の間隔（10 秒）の制限を行う。

use crate::index::build::is_same_or_ancestor;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// 溢れによる再走査の、同じ対象への間隔。
pub const OVERFLOW_RESCAN_INTERVAL: Duration = Duration::from_secs(10);

/// 走査の要求。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanRequest {
    /// 差分走査（スナップショットから復元した後の、検証）。
    DiffScan {
        /// インデックスの番号。
        index: usize,
    },
    /// 全体の作成（スナップショットがない場合）。
    FullBuild {
        /// インデックスの番号。
        index: usize,
    },
    /// 作り直し（利用者の操作と、再読み込みで定義が変わったとき）。 作成の間は、前の項目から検索結果を返す。
    Rebuild {
        /// インデックスの番号。
        index: usize,
    },
    /// 範囲の列挙（再走査と、追加されたフォルダーの取り込み）。
    Enumerate {
        /// インデックスの番号。
        index: usize,
        /// 範囲。
        scope: String,
        /// 真なら、結果にない既存の項目を削除する。 偽なら、追加だけを行う（新しく作られたフォルダーの取り込み）。
        replace: bool,
    },
}

#[derive(Debug)]
struct Pending {
    req: ScanRequest,
    due: Instant,
    /// 溢れによる要求（間隔の制限の対象）。
    throttled: bool,
}

/// 走査の要求の待ち行列。
#[derive(Debug, Default)]
pub struct ScanQueue {
    pending: Vec<Pending>,
    /// 溢れによる列挙の、最後の開始時刻。 キーは (インデックス、範囲を ASCII の小文字にしたもの)。
    last_started: HashMap<(usize, String), Instant>,
}

/// 範囲 `outer` の要求が、範囲 `inner` の要求を吸収できるか。
/// 範囲が同じか祖先であり、かつ、`outer` が置き換えを伴うか、`inner` が追加のみであること
/// （置き換えを要する要求を、追加のみの要求に吸収させない）。
fn absorbs(outer: &str, outer_replace: bool, inner: &str, inner_replace: bool) -> bool {
    is_same_or_ancestor(outer, inner) && (outer_replace || !inner_replace)
}

fn key_of(index: usize, scope: &str) -> (usize, String) {
    (index, scope.trim_end_matches('\\').to_ascii_lowercase())
}

impl ScanQueue {
    /// 空の待ち行列。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 要求を加える。 同じ要求は 1 つにまとめる。 `Enumerate` は、待機中の祖先の範囲に吸収され、
    /// 配下の待機中の要求を吸収する。
    pub fn push(&mut self, req: ScanRequest, now: Instant) {
        self.insert(req, now, false);
    }

    /// 溢れによる再走査を加える。 同じ対象への前回の開始から、10 秒の間隔を空ける。
    /// 間隔の間に重なった溢れは、間隔の後の 1 回だけの実行になる。
    pub fn push_overflow(&mut self, index: usize, scope: &str, now: Instant) {
        let due = self
            .last_started
            .get(&key_of(index, scope))
            .map_or(now, |&t| (t + OVERFLOW_RESCAN_INTERVAL).max(now));
        self.insert(
            ScanRequest::Enumerate {
                index,
                scope: scope.to_string(),
                replace: true,
            },
            due,
            true,
        );
    }

    fn insert(&mut self, req: ScanRequest, due: Instant, throttled: bool) {
        if let ScanRequest::Enumerate {
            index,
            scope,
            replace,
        } = &req
        {
            // 待機中の祖先（同じ範囲を含む）があれば、吸収される。
            let covers_new = |p: &Pending| {
                matches!(&p.req, ScanRequest::Enumerate { index: i, scope: s, replace: r }
                    if i == index && absorbs(s, *r, scope, *replace))
            };
            if self.pending.iter().any(covers_new) {
                // 既存の要求の間隔の制限は、溢れでない要求が重なった場合は外す（すぐに実行してよい）。
                if !throttled {
                    for p in &mut self.pending {
                        if covers_new(p) {
                            p.throttled = false;
                            p.due = p.due.min(due);
                        }
                    }
                }
                return;
            }
            // 配下の待機中の要求を、吸収する。 間隔の制限は、早い方の期限を引き継ぐ。
            let mut inherited_due = due;
            let mut inherited_throttle = throttled;
            self.pending.retain(|p| {
                let inside = matches!(&p.req, ScanRequest::Enumerate { index: i, scope: s, replace: r }
                    if i == index && absorbs(scope, *replace, s, *r));
                if inside {
                    inherited_due = inherited_due.min(p.due);
                    inherited_throttle &= p.throttled;
                }
                !inside
            });
            self.pending.push(Pending {
                req,
                due: inherited_due,
                throttled: inherited_throttle,
            });
            return;
        }
        if self.pending.iter().any(|p| p.req == req) {
            return;
        }
        self.pending.push(Pending {
            req,
            due,
            throttled,
        });
    }

    /// 期限に達した要求を 1 件取り出す。 溢れによる列挙は、開始時刻を記録する。
    pub fn pop_due(&mut self, now: Instant) -> Option<ScanRequest> {
        let pos = self.pending.iter().position(|p| p.due <= now)?;
        let p = self.pending.remove(pos);
        if p.throttled
            && let ScanRequest::Enumerate { index, scope, .. } = &p.req
        {
            self.last_started.insert(key_of(*index, scope), now);
        }
        Some(p.req)
    }

    /// 次に取り出せる時刻。 待機中の要求がなければ `None`。
    #[must_use]
    pub fn next_due(&self) -> Option<Instant> {
        self.pending.iter().map(|p| p.due).min()
    }

    /// 待機中の要求の数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    /// 待機中の要求がないか。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en(index: usize, scope: &str) -> ScanRequest {
        ScanRequest::Enumerate {
            index,
            scope: scope.to_string(),
            replace: true,
        }
    }

    fn en_merge(index: usize, scope: &str) -> ScanRequest {
        ScanRequest::Enumerate {
            index,
            scope: scope.to_string(),
            replace: false,
        }
    }

    #[test]
    fn watcher_scanner_2_1_identical_requests_are_deduplicated() {
        let now = Instant::now();
        let mut q = ScanQueue::new();
        q.push(ScanRequest::DiffScan { index: 0 }, now);
        q.push(ScanRequest::DiffScan { index: 0 }, now);
        q.push(ScanRequest::DiffScan { index: 1 }, now);
        q.push(ScanRequest::FullBuild { index: 0 }, now);
        q.push(en(0, "C:\\a"), now);
        q.push(en(0, "c:\\A\\"), now);
        assert_eq!(q.len(), 4);
        assert_eq!(q.pop_due(now), Some(ScanRequest::DiffScan { index: 0 }));
    }

    #[test]
    fn watcher_scanner_2_1_a_request_inside_a_waiting_scope_is_absorbed_and_the_outer_absorbs_inner_ones()
     {
        let now = Instant::now();
        let mut q = ScanQueue::new();
        q.push(en(0, "C:\\a\\b"), now);
        q.push(en(0, "C:\\a\\b\\c"), now);
        q.push(en(1, "C:\\a\\b\\c"), now);
        assert_eq!(
            q.len(),
            2,
            "同じインデックスの配下は吸収され、別のインデックスは別"
        );
        q.push(en(0, "C:\\a"), now);
        assert_eq!(q.len(), 2);
        let mut got = Vec::new();
        while let Some(r) = q.pop_due(now) {
            got.push(r);
        }
        assert!(got.contains(&en(0, "C:\\a")) && got.contains(&en(1, "C:\\a\\b\\c")));
        // 前方一致だけの別のパスは、吸収しない。
        q.push(en(0, "C:\\ab"), now);
        q.push(en(0, "C:\\a"), now);
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn watcher_scanner_2_1_a_merge_only_request_never_absorbs_a_replacing_one() {
        let now = Instant::now();
        let mut q = ScanQueue::new();
        // 追加のみの外側は、置き換えを伴う内側を吸収しない（内側の削除が失われるため）。
        q.push(en_merge(0, "C:\\a"), now);
        q.push(en(0, "C:\\a\\b"), now);
        assert_eq!(q.len(), 2);
        // 追加のみの内側は、置き換えを伴う外側に吸収される。
        q.push(en(0, "C:\\x"), now);
        q.push(en_merge(0, "C:\\x\\y"), now);
        assert_eq!(q.len(), 3);
        // 置き換えを伴う外側は、追加のみの内側を吸収する。
        q.push(en(0, "C:\\a"), now);
        assert_eq!(
            q.len(),
            2,
            "置き換えの C:\\a が、追加のみの C:\\a と、置き換えの C:\\a\\b を吸収する"
        );
    }

    #[test]
    fn watcher_scanner_2_1_overflow_rescans_keep_a_10_second_gap_and_merge_while_waiting() {
        let t0 = Instant::now();
        let mut q = ScanQueue::new();
        q.push_overflow(0, "C:\\a", t0);
        assert_eq!(q.pop_due(t0), Some(en(0, "C:\\a")));
        // 実行の直後に、溢れが重なって届く。
        let t1 = t0 + Duration::from_secs(1);
        q.push_overflow(0, "C:\\a", t1);
        q.push_overflow(0, "C:\\a", t1 + Duration::from_secs(2));
        assert_eq!(q.len(), 1, "間隔の間に重なった溢れは、1 つにまとまる");
        assert_eq!(q.pop_due(t1 + Duration::from_secs(8)), None);
        assert_eq!(q.next_due(), Some(t0 + OVERFLOW_RESCAN_INTERVAL));
        assert_eq!(
            q.pop_due(t0 + OVERFLOW_RESCAN_INTERVAL),
            Some(en(0, "C:\\a"))
        );
        // 別の範囲、別のインデックスは、制限されない。
        q.push_overflow(0, "C:\\b", t1);
        q.push_overflow(1, "C:\\a", t1);
        assert!(q.pop_due(t1).is_some());
        assert!(q.pop_due(t1).is_some());
    }

    #[test]
    fn watcher_scanner_2_1_an_ordinary_request_is_not_delayed_by_the_overflow_gap() {
        let t0 = Instant::now();
        let mut q = ScanQueue::new();
        q.push_overflow(0, "C:\\a", t0);
        let _ = q.pop_due(t0);
        q.push_overflow(0, "C:\\a", t0 + Duration::from_secs(1));
        // 間隔の待機中に、同じ範囲の通常の要求（追加されたフォルダーの取り込みなど）が届く。
        q.push(en(0, "C:\\a"), t0 + Duration::from_secs(2));
        assert_eq!(q.len(), 1);
        assert!(
            q.pop_due(t0 + Duration::from_secs(2)).is_some(),
            "通常の要求で、期限が早まる"
        );
    }

    #[test]
    fn watcher_scanner_2_1_next_due_and_empty_queue() {
        let now = Instant::now();
        let mut q = ScanQueue::new();
        assert!(q.is_empty() && q.next_due().is_none() && q.pop_due(now).is_none());
        q.push(ScanRequest::FullBuild { index: 2 }, now);
        assert!(!q.is_empty());
        assert_eq!(q.next_due(), Some(now));
    }

    /// 通常の要求が、待機中の溢れの要求を吸収したときは、間隔の制限を引き継がない（次の溢れを遅らせない）。
    #[test]
    fn watcher_scanner_2_1_an_ordinary_request_absorbing_an_overflow_one_is_not_throttled() {
        let t0 = Instant::now();
        let mut q = ScanQueue::new();
        q.push_overflow(0, "C:\\a\\b", t0);
        q.push(en(0, "C:\\a"), t0);
        assert_eq!(q.pop_due(t0), Some(en(0, "C:\\a")));
        let t1 = t0 + Duration::from_secs(1);
        q.push_overflow(0, "C:\\a", t1);
        assert_eq!(q.pop_due(t1), Some(en(0, "C:\\a")));
    }
}
