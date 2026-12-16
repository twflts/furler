//! 索引、監視、検索、履歴の組み立て（起動と、設定の再読み込みの両方で使う）。
//!
//! 再読み込みでは、現在のスナップショットを保存してから、新しい設定で組み立て直す。 定義が変わらないインデックスは、
//! 保存したスナップショットを復元して維持し（指紋が同じ）、変わったものは、復元されずに作り直される（`index/6.4`）。

use crate::watch::runtime::{DiagSender, ScanActivity, WatchRuntime};
use furler_core::appconfig::AppSettings;
use furler_core::common::diag::{Detail, Diag, DiagBag};
use furler_core::common::log::LogWriter;
use furler_core::common::store::Storage;
use furler_core::history::store::HistoryStore;
use furler_core::index::set::IndexSet;
use furler_core::index::snapshot_mgr::{cleanup_orphans, restore_index, save_all, save_due};
use furler_core::search::config::SearchDiag;
use furler_core::search::engine::{SearchEngine, SearchOutcome};
use furler_core::search::rank::HistoryRanks;
use furler_core::watch::scan::ScanRequest;
use furler_core::watch::worker::StartMode;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// 検索の結果を受け取ったことを、メイン ウィンドウに知らせるメッセージ。
pub const WM_APP_RESULT: u32 = WM_APP + 1;
/// 実行が完了したことを、メイン ウィンドウに知らせるメッセージ。
pub const WM_APP_LAUNCHED: u32 = WM_APP + 5;
/// 背景のスレッドが診断を送ったことを、メイン ウィンドウに知らせるメッセージ（すぐ取り出して、警告に示す）。
pub const WM_APP_DIAG: u32 = WM_APP + 6;
/// 設定の再読み込みの要求（`effects::request_reload` が投稿する）。
pub const WM_APP_RELOAD: u32 = WM_APP + 7;

/// 動作中のサービスの一式。
pub struct Services {
    /// インデックス。
    pub set: Arc<IndexSet>,
    /// 検索のワーカー。
    pub engine: Option<SearchEngine>,
    /// 監視と走査。
    pub watch: Option<WatchRuntime>,
    /// 履歴。
    pub history: Arc<HistoryStore>,
    /// 保存先。
    pub storage: Arc<Mutex<Storage>>,
    /// ログ。
    pub log: Arc<LogWriter>,
    /// 背景のスレッドが送る診断。
    pub diag_rx: Receiver<Diag>,
    /// 検索の最新の結果の置き場。
    pub outcome: Arc<Mutex<Option<SearchOutcome>>>,
    _diag_tx: Sender<Diag>,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services").finish_non_exhaustive()
    }
}

/// 保存先のロックを得る（失敗した保持者があっても、続行する）。
pub fn lock_storage(s: &Mutex<Storage>) -> MutexGuard<'_, Storage> {
    s.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Services {
    /// 組み立てて、開始する。 スナップショットを復元できたインデックスは、差分走査、できなかったものは、全体の作成を始める。
    #[must_use]
    pub fn start(
        settings: &AppSettings,
        history: Arc<HistoryStore>,
        storage: Arc<Mutex<Storage>>,
        log: Arc<LogWriter>,
        hwnd: HWND,
        bag: &mut DiagBag,
    ) -> Self {
        Self::start_carrying(settings, history, storage, log, hwnd, None, bag)
    }

    /// `start` に加えて、前のインデックスの集まりから、データを引き継ぐ。 `carry` は、前の集まりと、そのまま維持する
    /// インデックスの名前（`ReloadPlan::keep`）。 引き継げたインデックスは、保存と復元、走査を行わない（`StartMode::Keep`）。
    /// `carry` の `bool` は、前の走査が動いていないとき真。 動いていたなら、データが不完全な可能性があるため、差分走査にする。
    #[must_use]
    fn start_carrying(
        settings: &AppSettings,
        history: Arc<HistoryStore>,
        storage: Arc<Mutex<Storage>>,
        log: Arc<LogWriter>,
        hwnd: HWND,
        carry: Option<(&IndexSet, &[String], bool)>,
        bag: &mut DiagBag,
    ) -> Self {
        let set = Arc::new(IndexSet::new(&settings.indexes));
        let modes: Vec<StartMode> = {
            let st = lock_storage(&storage);
            (0..set.len())
                .map(|i| start_mode(&st, &set, i, carry, bag))
                .collect()
        };
        let (diag_tx, diag_rx) = channel::<Diag>();
        let diag_sender = DiagSender::new(diag_tx.clone(), hwnd as isize, WM_APP_DIAG);
        let watch = WatchRuntime::start(Arc::clone(&set), &modes, diag_sender);
        // 監視の開始より後に回す（再読み込みで、監視が止まっている時間を、ディスクの操作の分だけ短くする。 WATCH-13）。
        cleanup_orphans(&lock_storage(&storage), &settings.indexes);
        let outcome: Arc<Mutex<Option<SearchOutcome>>> = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&outcome);
        let target = hwnd as isize;
        let ranks: Arc<dyn HistoryRanks + Send + Sync> = history.clone();
        let engine = SearchEngine::start(
            Arc::clone(&set),
            ranks,
            settings.search.clone(),
            Box::new(move |o| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(o);
                }
                // SAFETY: ウィンドウが破棄済みなら、失敗するだけ。
                unsafe { PostMessageW(target as HWND, WM_APP_RESULT, 0, 0) };
            }),
        );
        if !engine.is_running() {
            bag.push(Diag::new(SearchDiag::EngineNotStarted, Detail::None));
        }
        Self {
            set,
            engine: Some(engine),
            watch: Some(watch),
            history,
            storage,
            log,
            diag_rx,
            outcome,
            _diag_tx: diag_tx,
        }
    }

    /// 停止する。 `save` が真なら、スナップショットを保存する。
    pub fn stop(mut self, save: bool, bag: &mut DiagBag) {
        if let Some(e) = self.engine.take() {
            e.stop();
        }
        if let Some(w) = self.watch.take() {
            w.stop();
        }
        if save {
            save_all(&mut lock_storage(&self.storage), &self.set, bag);
        }
        // 終了時の診断（保存の失敗、停止の直前に背景が送った診断）を、ログに残す。 画面は、もうない（WIN-17）。
        let mut last = self.drain_diags();
        last.extend(bag.take());
        self.write_log(&last);
    }

    /// 診断を、ログに追記する。
    pub fn write_log(&self, diags: &[Diag]) {
        self.log.append_all(SystemTime::now(), diags);
    }

    /// 設定の再読み込みで、サービスを作り直す。 定義が変わらないインデックス（`keep`）のデータは、保存も復元もせず、
    /// メモリのまま引き継ぐ（`keybindings-modes/4.3`）。 スナップショットの保存と復元、差分走査は、変わった、または新しい
    /// インデックスだけが行う。 履歴と保存先は、引き継ぐ。
    #[must_use]
    pub fn restart(
        mut self,
        settings: &AppSettings,
        keep: &[String],
        hwnd: HWND,
        bag: &mut DiagBag,
    ) -> Self {
        // 走査が動いていたなら、データは不完全な可能性がある（中断した作成は、置き換えに使わない）。 その場合は、引き継いでも、差分走査をする。
        // 監視が止まっていた間（再試行の待ち、対象の消失、停止）の変更は、データに入っていない。 その場合も、差分走査をする（WATCH-13）。
        let idle = self
            .watch
            .as_ref()
            .is_some_and(|w| w.activity() == ScanActivity::Idle && !w.is_degraded());
        if let Some(e) = self.engine.take() {
            e.stop();
        }
        if let Some(w) = self.watch.take() {
            w.stop();
        }
        // 停止の直前に、背景が送った診断を取り出す（作り直すと、受け口ごと失われる。 WIN-17）。
        for d in self.drain_diags() {
            bag.push(d);
        }
        Self::start_carrying(
            settings,
            Arc::clone(&self.history),
            Arc::clone(&self.storage),
            Arc::clone(&self.log),
            hwnd,
            Some((&self.set, keep, idle)),
            bag,
        )
    }

    /// 期限に達したスナップショットを保存する。
    pub fn save_due_snapshots(&self, bag: &mut DiagBag) {
        save_due(
            &mut lock_storage(&self.storage),
            &self.set,
            Instant::now(),
            bag,
        );
    }

    /// インデックス 1 つの作り直しを要求する。
    pub fn request_rebuild(&self, index: usize) {
        if let Some(w) = &self.watch {
            w.request(ScanRequest::Rebuild { index });
        }
    }

    /// 取りためた背景の診断を、取り出す。
    #[must_use]
    pub fn drain_diags(&self) -> Vec<Diag> {
        self.diag_rx.try_iter().collect()
    }
}

/// インデックス 1 つの開始の状態を決める。 引き継げるなら引き継ぎ、できなければ、スナップショットから復元する。
fn start_mode(
    storage: &Storage,
    set: &IndexSet,
    index: usize,
    carry: Option<(&IndexSet, &[String], bool)>,
    bag: &mut DiagBag,
) -> StartMode {
    if let Some((old, keep, idle)) = carry
        && let Some(name) = set.name(index)
        && keep.iter().any(|k| k == name)
        && let Some(from) = (0..old.len()).find(|i| old.name(*i) == Some(name))
        && set.adopt(index, old, from)
    {
        return if idle {
            StartMode::Keep
        } else {
            StartMode::Diff
        };
    }
    if restore_index(storage, set, index, bag) {
        StartMode::Diff
    } else {
        StartMode::Build
    }
}
