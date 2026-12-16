//! 監視と走査の実行基盤（`watcher-scanner/2.5`、`3.1`、`3.5`、`3.7`）。
//!
//! 走査のスレッド（低優先度）、索引のワーカーのスレッド、監視のスレッドを起動し、停止する。
//! 起動の順序は、監視を先に開始し、その後で、差分走査（スナップショットがあるとき）または全体の作成（ないとき）を始める。

use super::lister::WinLister;
use super::probe::WinProbe;
use super::watcher::{WatchContext, WatchService};
use crate::thread_mode::BackgroundGuard;
use furler_core::common::diag::{Detail, Diag, DiagBag};
use furler_core::index::set::IndexSet;
use furler_core::watch::runner::run_request;
use furler_core::watch::scan::{ScanQueue, ScanRequest};
use furler_core::watch::worker::{
    ScanEnqueue, StartMode, build_watch_plan, handle_message, startup_requests,
};
use furler_core::watch::{WatchDiag, WatchMessage, is_pruned_by_all};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

/// 診断の送り先。 送ったら、画面に取り出しを知らせる（ウィンドウの次の表示や、60 秒ごとの保守を待たずに、警告を示す）。
#[derive(Clone, Debug)]
pub struct DiagSender {
    tx: Sender<Diag>,
    hwnd: isize,
    msg: u32,
}

impl DiagSender {
    /// 送り先のチャネルと、知らせるウィンドウ、メッセージで作る。
    #[must_use]
    pub fn new(tx: Sender<Diag>, hwnd: isize, msg: u32) -> Self {
        Self { tx, hwnd, msg }
    }

    /// 診断を送り、画面に知らせる。 画面が終了済みなら、何もしない。
    pub fn send(&self, d: Diag) {
        if self.tx.send(d).is_ok() {
            // SAFETY: ウィンドウが破棄済みなら、失敗するだけ。
            unsafe { PostMessageW(self.hwnd as HWND, self.msg, 0, 0) };
        }
    }
}

/// 走査の作業の状態（画面の状態の表示用）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanActivity {
    /// 作業なし。
    Idle,
    /// 全体を作成している。
    Indexing,
    /// 差分または範囲を走査している。
    Scanning,
    /// 作り直している。
    Rebuilding,
}

const ACT_IDLE: u8 = 0;
const ACT_INDEXING: u8 = 1;
const ACT_SCANNING: u8 = 2;
const ACT_REBUILDING: u8 = 3;

fn activity_code(req: &ScanRequest) -> u8 {
    match req {
        ScanRequest::FullBuild { .. } => ACT_INDEXING,
        ScanRequest::Rebuild { .. } => ACT_REBUILDING,
        ScanRequest::DiffScan { .. } | ScanRequest::Enumerate { .. } => ACT_SCANNING,
    }
}

struct ScanShared {
    queue: Mutex<ScanQueue>,
    wake: Condvar,
    stop: AtomicBool,
    cancel: AtomicBool,
    /// 実行中の要求の作業の種類。
    activity: AtomicU8,
}

/// 走査のサービス。 1 本の低優先度のスレッドが、要求を 1 件ずつ実行する。
pub struct ScanService {
    shared: Arc<ScanShared>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for ScanService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanService").finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl ScanService {
    /// スレッドを起動する。 診断は、`diag` に送る。
    #[must_use]
    pub fn start(set: Arc<IndexSet>, diag: DiagSender) -> Self {
        let shared = Arc::new(ScanShared {
            queue: Mutex::new(ScanQueue::new()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            activity: AtomicU8::new(ACT_IDLE),
        });
        let s = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("furler-scan".to_string())
            .spawn(move || scan_main(&s, &set, &diag))
            .ok();
        Self { shared, thread }
    }

    /// 要求を加える。
    pub fn enqueue(&self, e: ScanEnqueue) {
        let now = Instant::now();
        {
            let mut q = lock(&self.shared.queue);
            match e {
                ScanEnqueue::Request(r) => q.push(r, now),
                ScanEnqueue::Overflow { index, scope } => q.push_overflow(index, &scope, now),
            }
        }
        self.shared.wake.notify_one();
    }

    /// 走査の作業の状態。 実行中の要求の種類。 実行中でなく、待機中の要求があれば `Scanning`。
    #[must_use]
    pub fn activity(&self) -> ScanActivity {
        match self.shared.activity.load(Ordering::Relaxed) {
            ACT_INDEXING => ScanActivity::Indexing,
            ACT_SCANNING => ScanActivity::Scanning,
            ACT_REBUILDING => ScanActivity::Rebuilding,
            _ if !lock(&self.shared.queue).is_empty() => ScanActivity::Scanning,
            _ => ScanActivity::Idle,
        }
    }

    /// 停止を要求する。 スレッドの終了は待たない（`stop` が待つ）。 実行中の走査は、すぐに中断される。
    /// 監視の停止（最大 2 秒の待ち）より前に呼び、走査の中断が遅れないようにする。
    fn request_stop(&self) {
        {
            // 走査スレッドは、キューのロックを持ったまま `stop` を読み、そのまま待機に入る。
            // ロックなしで書くと、「読んだ後・待機に入る前」の通知が失われ、`join` が返らない。
            // 走査スレッドは、`cancel` の取り下げも同じロックの下で行うため、この書き込みを打ち消せない。
            let _queue = lock(&self.shared.queue);
            self.shared.stop.store(true, Ordering::Release);
            self.shared.cancel.store(true, Ordering::Release);
        }
        self.shared.wake.notify_all();
    }

    /// 停止する。 実行中の走査を中断してから、スレッドが終わる。
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.request_stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for ScanService {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn scan_main(shared: &ScanShared, set: &IndexSet, diag: &DiagSender) {
    // 走査と保存の優先度を下げる（入力欄の応答を妨げない。 `nfr/3.7`）。 失敗しても、続ける。
    let _background = BackgroundGuard::enter();
    let mut lister = WinLister::with_cancel(&shared.cancel);
    let mut probe = WinProbe;
    // 読めなかったフォルダーの数は、インデックスの状態として追跡し、変わったときだけ警告する（全体レビュー A6 の確認）。
    let mut skipped = furler_core::watch::skipped::SkipTracker::new();
    loop {
        let next = {
            let mut q = lock(&shared.queue);
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                let now = Instant::now();
                if let Some(req) = q.pop_due(now) {
                    // 取り出しと同じロックの下で、前の要求の中断の印を戻す。 停止の要求（`request_stop`）は
                    // このロックの下で書かれるため、ここで読んだ `stop` が偽なら、その `cancel` は、戻した後に書かれる。
                    shared.cancel.store(false, Ordering::Release);
                    break req;
                }
                q = match q.next_due() {
                    Some(due) => {
                        let wait = due.saturating_duration_since(now);
                        shared
                            .wake
                            .wait_timeout(q, wait)
                            .map_or_else(|e| e.into_inner().0, |r| r.0)
                    }
                    None => shared
                        .wake
                        .wait(q)
                        .unwrap_or_else(std::sync::PoisonError::into_inner),
                };
            }
        };
        // 取り出しの後に停止が要求されたときは、実行を続けない（走査は、`cancel` が立っているため、すぐに戻る）。
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        shared
            .activity
            .store(activity_code(&next), Ordering::Relaxed);
        let mut bag = DiagBag::new();
        let report = run_request(
            set,
            &next,
            &mut lister,
            &mut probe,
            &shared.cancel,
            &mut bag,
        );
        for d in bag.take() {
            diag.send(d);
        }
        for d in skipped.record_with_paths(
            &next,
            report.skipped_dirs,
            report.cancelled,
            &report.skipped_paths,
        ) {
            diag.send(d);
        }
        {
            // 後続の要求を加えてから、作業なしにする（間に、作業なしの状態が見えないようにする）。
            let mut q = lock(&shared.queue);
            if !report.cancelled {
                let now = Instant::now();
                for f in report.followups {
                    q.push(f, now);
                }
            }
            shared.activity.store(ACT_IDLE, Ordering::Relaxed);
        }
    }
}

/// 索引のワーカー。 監視のメッセージを、索引に適用し、走査の要求にする。
fn worker_main(set: &IndexSet, rx: &Receiver<WatchMessage>, scan: &ScanService, diag: &DiagSender) {
    let mut probe = WinProbe;
    while let Ok(msg) = rx.recv() {
        let mut bag = DiagBag::new();
        let enqueue = handle_message(set, msg, &mut probe, &mut bag);
        for d in bag.take() {
            diag.send(d);
        }
        for e in enqueue {
            scan.enqueue(e);
        }
    }
}

/// 監視と走査の全体。
#[derive(Debug)]
pub struct WatchRuntime {
    watch: Option<WatchService>,
    watch_error: Option<u32>,
    degraded: Arc<AtomicUsize>,
    worker: Option<JoinHandle<()>>,
    scan: Option<Arc<ScanService>>,
}

impl WatchRuntime {
    /// 起動する。 監視を先に開始し、その後で、走査の要求を出す。
    /// `modes[i]` が `Diff` のインデックスは差分走査を、`Build` は全体の作成を、要求する。 `Keep` は、要求しない。
    /// 監視を始められなかった場合も、走査は動作する（`watch_error` で、OS のエラー番号を返す）。
    #[must_use]
    pub fn start(set: Arc<IndexSet>, modes: &[StartMode], diag: DiagSender) -> Self {
        let scan = Arc::new(ScanService::start(Arc::clone(&set), diag.clone()));
        let (tx, rx) = channel::<WatchMessage>();
        let worker = {
            let (set, scan, diag) = (Arc::clone(&set), Arc::clone(&scan), diag.clone());
            std::thread::Builder::new()
                .name("furler-index".to_string())
                .spawn(move || worker_main(&set, &rx, &scan, &diag))
                .ok()
        };
        let pruned_set = Arc::clone(&set);
        let degraded = Arc::new(AtomicUsize::new(0));
        let ctx = WatchContext {
            tx,
            is_pruned: Arc::new(move |p: &str| is_pruned_by_all(&pruned_set, p)),
            degraded: Arc::clone(&degraded),
        };
        let (watch, watch_error) = match WatchService::start(build_watch_plan(&set), ctx) {
            Ok(w) => (Some(w), None),
            Err(code) => {
                // 自動反映が止まっていることを、利用者に示す（`watcher-scanner/2.2`）。
                diag.send(Diag::new(WatchDiag::Disabled, Detail::OsError(code)));
                (None, Some(code))
            }
        };
        // 監視の開始の後で、走査を始める（走査の間の変更は、監視が拾い、冪等に反映される）。
        for r in startup_requests(modes) {
            scan.enqueue(ScanEnqueue::Request(r));
        }
        Self {
            watch,
            watch_error,
            degraded,
            worker,
            scan: Some(scan),
        }
    }

    /// 走査の要求を加える（利用者の操作による作り直しなど）。
    pub fn request(&self, req: ScanRequest) {
        if let Some(s) = &self.scan {
            s.enqueue(ScanEnqueue::Request(req));
        }
    }

    /// 走査の作業の状態。
    #[must_use]
    pub fn activity(&self) -> ScanActivity {
        self.scan
            .as_ref()
            .map_or(ScanActivity::Idle, |s| s.activity())
    }

    /// 自動反映が止まっている対象があるか（監視を始められなかった、再試行の待ち、対象の消失、停止）。
    /// 真の間は、メモリのデータが、実際のファイルと食い違っている可能性がある。
    #[must_use]
    pub fn is_degraded(&self) -> bool {
        self.watch_error.is_some() || self.degraded.load(Ordering::Acquire) > 0
    }

    /// 監視を始められなかったときの、OS のエラー番号。
    #[must_use]
    pub fn watch_error(&self) -> Option<u32> {
        self.watch_error
    }

    /// 停止する。 監視を止め、ワーカーの入力を閉じ、走査を中断する。
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        // 最初に走査を中断する。 監視の停止（最大 2 秒）とワーカーの終了を待つ間も、走査が進み続けないようにする。
        if let Some(s) = &self.scan {
            s.request_stop();
        }
        if let Some(w) = self.watch.take() {
            w.stop();
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        // 最後の `Arc` を手放すと、`ScanService` の `Drop` が、スレッドの終了を待つ。
        drop(self.scan.take());
    }
}

impl Drop for WatchRuntime {
    fn drop(&mut self) {
        self.stop_inner();
    }
}
