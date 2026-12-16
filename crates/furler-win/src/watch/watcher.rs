//! 監視のスレッド（`watcher-scanner/1.1`〜`1.6`、`2.1`〜`2.6`）。
//!
//! 1 本のスレッドが、完了ポートと重複 I/O で、すべての対象ディレクトリを `ReadDirectoryChangesW` で監視する。
//! 待機の時間切れは、状態遷移の期限（再試行、存在の確認）で、期限がなければ、無期限に待つ（待機中に起きる要因を持たない）。
//! 完了のたびに、次の読み取りを、復号の前に再発行する（通知の隙間を作らない）。

use super::probe::{WinProbe, dir_exists};
use crate::fs_path::{to_extended, wide};
use furler_core::common::diag::{Detail, Diag};
use furler_core::index::event::ChangeEvent;
use furler_core::index::event::EventPath;
use furler_core::watch::health::{HealthAction, HealthInput, RootState, step};
use furler_core::watch::notify::{NotifyDecoder, next_pending_since, parse_notify_buffer};
use furler_core::watch::plan::WatchSpec;
use furler_core::watch::{WatchDiag, WatchMessage};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NOTIFY_ENUM_DIR, ERROR_OPERATION_ABORTED, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows_sys::Win32::System::IO::{
    CancelIoEx, CreateIoCompletionPort, GetOverlappedResult, GetQueuedCompletionStatusEx,
    OVERLAPPED, OVERLAPPED_ENTRY, PostQueuedCompletionStatus,
};
use windows_sys::Win32::System::Threading::INFINITE;

/// 監視 1 つのバッファの大きさ（バイト）。 20,000 件の作成でも欠落がなかった値（PoC-07）。
pub const BUFFER_BYTES: usize = 64 * 1024;
/// 通知のフィルター: ファイル名とディレクトリ名だけ。 索引は名前しか使わず、内容や属性の変更は何もしないため、
/// 受け取らない（ログへの書き込みのたびに監視のスレッドが起きることと、バッファの溢れを減らす。 全体レビュー W12）。
const FILTER: u32 = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
/// 停止を知らせる、完了のキー。
const STOP_KEY: usize = usize::MAX;
/// 停止のとき、取り消した読み取りの完了を待つ上限。
const DRAIN_LIMIT: Duration = Duration::from_secs(2);

/// 監視の外部との接点。
#[derive(Clone)]
pub struct WatchContext {
    /// 索引のワーカーへの送信口。
    pub tx: Sender<WatchMessage>,
    /// 除外されたフォルダーの配下か。 真のパスの通知は捨てる。
    pub is_pruned: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// 自動反映が止まっている（再試行の待ち、対象の消失、停止）監視の数。 呼び出し側が読む（WATCH-13）。
    pub degraded: Arc<std::sync::atomic::AtomicUsize>,
}

impl std::fmt::Debug for WatchContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatchContext").finish_non_exhaustive()
    }
}

/// 監視の 1 つ。 `Box` に入れ、`OVERLAPPED` とバッファの位置を、読み取りの間、動かさない。
struct Watch {
    spec: WatchSpec,
    state: RootState,
    decoder: NotifyDecoder,
    handle: HANDLE,
    ov: OVERLAPPED,
    /// 4 バイト境界に置くため、`u32` の列で持つ。
    buf: Vec<u32>,
    /// 読み取りが、OS に出されたまま、完了していない。
    io_pending: bool,
    /// 持ち越した旧い名前（名前の変更の前半）を、持ち越し始めた時刻。 一定の時間、後半が来ないときは、削除にする。
    pending_since: Option<Instant>,
    /// `pending_since` を決めた時点の、デコーダーの持ち越しの世代。
    pending_generation: u64,
}

/// 持ち越した旧い名前を、削除にするまでの時間（全体レビュー W20）。
const PENDING_RENAME_LIMIT: Duration = Duration::from_secs(1);

/// 監視のサービス。 停止は `stop`（または破棄）。
#[derive(Debug)]
pub struct WatchService {
    thread: Option<JoinHandle<()>>,
    iocp: usize,
}

/// 直前の呼び出しのエラー番号。
fn last_error() -> u32 {
    // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
    unsafe { GetLastError() }
}

fn root_exists(spec: &WatchSpec) -> bool {
    dir_exists(&spec.open_path)
}

impl Watch {
    fn new(spec: WatchSpec) -> Box<Self> {
        Box::new(Self {
            spec,
            state: RootState::initial(),
            decoder: NotifyDecoder::new(),
            handle: std::ptr::null_mut(),
            ov: OVERLAPPED::default(),
            buf: vec![0u32; BUFFER_BYTES / 4],
            io_pending: false,
            pending_since: None,
            pending_generation: 0,
        })
    }

    fn is_open(&self) -> bool {
        !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE
    }

    /// 読み取りを出す。 失敗したら、エラー番号。
    fn issue_read(&mut self) -> Result<(), u32> {
        self.ov = OVERLAPPED::default();
        // SAFETY: `handle` は、完了ポートに関連づけた有効なディレクトリのハンドル。 `buf` は、`BUFFER_BYTES` の
        // 書き込み可能な領域で、`ov` とともに、この `Watch`（`Box`）の寿命の間、動かない。 読み取りが完了するまで、
        // 解放しない（停止のとき、取り消して、完了を回収してから、解放する）。
        let ok = unsafe {
            ReadDirectoryChangesW(
                self.handle,
                self.buf.as_mut_ptr().cast(),
                BUFFER_BYTES as u32,
                i32::from(self.spec.subtree),
                FILTER,
                std::ptr::null_mut(),
                &raw mut self.ov,
                None,
            )
        };
        if ok == 0 {
            return Err(last_error());
        }
        self.io_pending = true;
        Ok(())
    }

    /// ディレクトリを開き、完了ポートに関連づけ、最初の読み取りを出す。
    fn open(&mut self, iocp: HANDLE, key: usize) -> Result<(), u32> {
        // 取り消しの完了を待っているハンドルが残っている場合は、先に閉じる（`CancelIoEx` の後に、完了が届いている）。
        if self.is_open() && !self.io_pending {
            self.close_now();
        }
        // 読み取りの保留中に開き直すと、ハンドルを上書きして漏らす。 状態遷移（`CloseWatch` を保留中に出さない）が保つ不変条件（全体レビュー W26）。
        debug_assert!(!self.io_pending, "読み取りの保留中に open を呼んだ");
        let path = wide(&to_extended(&self.spec.open_path));
        // SAFETY: `path` は NUL で終わる UTF-16 の列。 セキュリティ属性とテンプレートは使わない。
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(last_error());
        }
        self.handle = handle;
        // SAFETY: `handle` は開いたばかりの有効なハンドル。 `iocp` は有効な完了ポート。
        let port = unsafe { CreateIoCompletionPort(handle, iocp, key, 0) };
        if port.is_null() {
            let code = last_error();
            self.close_now();
            return Err(code);
        }
        if let Err(code) = self.issue_read() {
            self.close_now();
            return Err(code);
        }
        Ok(())
    }

    /// 読み取りを取り消す。 ハンドルは、取り消しの完了の後に閉じる（`finish_close`）。
    fn close(&mut self) {
        if !self.is_open() {
            return;
        }
        if self.io_pending {
            // SAFETY: `handle` は有効。 `ov` は、出した読み取りのもの。 NULL を渡すと、このハンドルのすべての未完了の I/O を取り消す。
            unsafe { CancelIoEx(self.handle, std::ptr::null()) };
        } else {
            self.close_now();
        }
    }

    fn close_now(&mut self) {
        if self.is_open() {
            // SAFETY: `handle` は有効で、ここで 1 回だけ閉じる。 未完了の I/O がない状態で呼ぶ。
            unsafe { CloseHandle(self.handle) };
        }
        self.handle = std::ptr::null_mut();
        self.io_pending = false;
    }
}

/// 状態遷移の動作を実行する。 入力が新しく生じる動作（開く、存在の確認）の結果は、`queue` に積む。
struct Runner<'a> {
    iocp: HANDLE,
    ctx: &'a WatchContext,
}

impl Runner<'_> {
    fn send(&self, m: WatchMessage) {
        let _ = self.ctx.tx.send(m);
    }

    /// 状態の遷移で、自動反映が止まっている監視の数を更新する。
    fn count_degraded(&self, from: RootState, to: RootState) {
        use std::sync::atomic::Ordering;
        match (from.is_degraded(), to.is_degraded()) {
            (false, true) => {
                self.ctx.degraded.fetch_add(1, Ordering::Release);
            }
            (true, false) => {
                self.ctx.degraded.fetch_sub(1, Ordering::Release);
            }
            _ => {}
        }
    }

    fn drive(&self, w: &mut Watch, key: usize, first: HealthInput) {
        let mut queue = std::collections::VecDeque::from([first]);
        while let Some(input) = queue.pop_front() {
            let (next, actions) = step(w.state, input, Instant::now());
            self.count_degraded(w.state, next);
            w.state = next;
            for a in actions {
                match a {
                    HealthAction::OpenWatch => {
                        let result = w.open(self.iocp, key);
                        queue.push_back(match result {
                            Ok(()) => HealthInput::Opened,
                            Err(code) => HealthInput::OpenFailed {
                                code,
                                root_exists: root_exists(&w.spec),
                            },
                        });
                    }
                    HealthAction::CloseWatch => w.close(),
                    HealthAction::StartRescan => {
                        self.send(WatchMessage::Rescan {
                            scope: w.spec.report_path.clone(),
                        });
                    }
                    HealthAction::WarnDisabled(code) => {
                        self.send(WatchMessage::Diag(Diag::new(
                            WatchDiag::Disabled,
                            Detail::OsError(code),
                        )));
                    }
                    HealthAction::WarnGone => self.send(WatchMessage::Diag(Diag::new(
                        WatchDiag::RootGone,
                        Detail::None,
                    ))),
                    HealthAction::NoteBack => self.send(WatchMessage::Diag(Diag::new(
                        WatchDiag::RootBack,
                        Detail::None,
                    ))),
                    HealthAction::RemoveRoot => {
                        self.send(WatchMessage::Events(vec![ChangeEvent::Removed {
                            path: EventPath::new(w.spec.report_path.clone()),
                        }]));
                    }
                    HealthAction::CheckRoot => {
                        queue.push_back(HealthInput::RootExists(root_exists(&w.spec)))
                    }
                    HealthAction::ArmTimer(_) => {}
                }
            }
        }
    }

    /// 完了した読み取りを処理する。
    fn on_completion(&self, w: &mut Watch, key: usize) {
        let mut bytes = 0u32;
        // SAFETY: `handle` は有効。 `ov` は完了した読み取りのもの。 待たない（完了済み）。
        let ok = unsafe { GetOverlappedResult(w.handle, &raw const w.ov, &mut bytes, 0) };
        let code = if ok == 0 { last_error() } else { 0 };
        w.io_pending = false;
        if ok == 0 && code == ERROR_OPERATION_ABORTED {
            // 取り消した読み取りの完了。 閉じる途中なら、ハンドルを閉じる。
            if !matches!(w.state, RootState::Watching { .. }) {
                w.close_now();
            } else {
                // 自分で取り消したのは、監視を止める途中だけ（状態は、すでに `Watching` ではない）。 `Watching` のまま
                // 取り消されたのは、OS（媒体の取り外し、フィルタードライバー）による失敗である。 読み取りを黙って
                // 出し直すと、失敗のたびに繰り返して終わらないため、再試行の回数と、フォルダーの存在の確認に回す（WATCH-12）。
                self.drive(
                    w,
                    key,
                    HealthInput::ReadFailed {
                        code,
                        root_exists: root_exists(&w.spec),
                    },
                );
            }
            return;
        }
        if matches!(w.state, RootState::Watching { .. }) {
            if ok != 0 && bytes > 0 {
                if matches!(w.state, RootState::Watching { retries } if retries > 0) {
                    self.drive(w, key, HealthInput::DataReceived);
                }
                // 次の読み取りを先に出し、その前に、使うバイトだけを複製する（バッファを再利用するため）。
                let used = (bytes as usize).min(BUFFER_BYTES);
                let copy: Vec<u8> = w
                    .buf
                    .iter()
                    .flat_map(|u| u.to_le_bytes())
                    .take(used)
                    .collect();
                if let Err(c) = w.issue_read() {
                    self.drive(
                        w,
                        key,
                        HealthInput::ReadFailed {
                            code: c,
                            root_exists: root_exists(&w.spec),
                        },
                    );
                }
                self.decode_and_send(w, &copy);
            } else if ok != 0 || code == ERROR_NOTIFY_ENUM_DIR {
                // 0 バイトの成功、または `ERROR_NOTIFY_ENUM_DIR`: 溢れ。 読み取りを再発行して、再走査を要求する。
                let reissue = w.issue_read();
                let mut flushed = Vec::new();
                let pruned = Arc::clone(&self.ctx.is_pruned);
                w.decoder.flush_pending(&*pruned, &mut flushed);
                if !flushed.is_empty() {
                    self.send(WatchMessage::Events(flushed));
                }
                // 持ち越しは、ここで送った。 時刻の記録も消す（残すと、次の持ち越しが、古い時刻で時間切れになる）。
                w.pending_since = None;
                self.drive(w, key, HealthInput::Overflow);
                if let Err(c) = reissue {
                    self.drive(
                        w,
                        key,
                        HealthInput::ReadFailed {
                            code: c,
                            root_exists: root_exists(&w.spec),
                        },
                    );
                }
            } else {
                self.drive(
                    w,
                    key,
                    HealthInput::ReadFailed {
                        code,
                        root_exists: root_exists(&w.spec),
                    },
                );
            }
        } else {
            w.close_now();
        }
    }

    /// 持ち越した旧い名前が、一定の時間たったとき、削除として送る（後半の通知が来ない場合に、旧い項目が残り続けない）。
    fn flush_stale_pending(&self, w: &mut Watch) {
        let expired = w
            .pending_since
            .is_some_and(|t| t.elapsed() >= PENDING_RENAME_LIMIT);
        if !expired {
            return;
        }
        w.pending_since = None;
        let pruned = Arc::clone(&self.ctx.is_pruned);
        let mut flushed = Vec::new();
        w.decoder.flush_pending(&*pruned, &mut flushed);
        if !flushed.is_empty() {
            self.send(WatchMessage::Events(flushed));
        }
    }

    fn decode_and_send(&self, w: &mut Watch, bytes: &[u8]) {
        match parse_notify_buffer(bytes) {
            Ok(batch) => {
                let mut out = Vec::new();
                let pruned = Arc::clone(&self.ctx.is_pruned);
                w.decoder.feed(
                    &w.spec.report_path,
                    &batch,
                    &mut WinProbe,
                    &*pruned,
                    &mut out,
                );
                if !out.is_empty() {
                    self.send(WatchMessage::Events(out));
                }
                // 持ち越しの開始の時刻を記録する（持ち越しがなくなれば、消す）。
                let generation = w.decoder.pending_generation();
                w.pending_since = next_pending_since(
                    w.decoder.has_pending(),
                    generation != w.pending_generation,
                    w.pending_since,
                    Instant::now(),
                );
                w.pending_generation = generation;
            }
            // バッファの不整合: 残りを捨て、その監視に再走査を要求する。 異常終了しない。
            // 持ち越した旧い名前は、削除として先に送る（残すと、後の通知の対と誤って組む）。
            Err(_) => {
                let pruned = Arc::clone(&self.ctx.is_pruned);
                let mut flushed = Vec::new();
                w.decoder.flush_pending(&*pruned, &mut flushed);
                w.pending_since = None;
                if !flushed.is_empty() {
                    self.send(WatchMessage::Events(flushed));
                }
                self.send(WatchMessage::Rescan {
                    scope: w.spec.report_path.clone(),
                });
            }
        }
    }
}

/// 監視の最初の読み取りの発行を、`WatchService::start` が待つ上限。
const OPEN_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

fn thread_main(
    iocp_raw: usize,
    specs: Vec<WatchSpec>,
    ctx: WatchContext,
    ready: std::sync::mpsc::SyncSender<()>,
) {
    let iocp = iocp_raw as HANDLE;
    let runner = Runner { iocp, ctx: &ctx };
    let mut watches: Vec<Box<Watch>> = specs.into_iter().map(Watch::new).collect();
    for (i, w) in watches.iter_mut().enumerate() {
        let result = w.open(iocp, i);
        let input = match result {
            Ok(()) => HealthInput::Opened,
            Err(code) => HealthInput::OpenFailed {
                code,
                root_exists: root_exists(&w.spec),
            },
        };
        runner.drive(w, i, input);
    }
    // すべての監視の最初の読み取りを発行した（開けなかった対象は、状態遷移に従う）。 `start` の呼び出し元は、これを待って、
    // 走査を始める。 待たないと、走査が通り過ぎた後に変更が起き、監視にも走査にも拾われない（全体レビュー WATCH-01）。
    let _ = ready.send(());
    let mut entries = [OVERLAPPED_ENTRY::default(); 16];
    loop {
        let timeout = next_timeout(&watches);
        let mut removed = 0u32;
        // SAFETY: `iocp` は有効な完了ポート。 `entries` は 16 個の書き込み可能な領域。 待機は、アラート可能にしない。
        let ok = unsafe {
            GetQueuedCompletionStatusEx(
                iocp,
                entries.as_mut_ptr(),
                entries.len() as u32,
                &mut removed,
                timeout,
                0,
            )
        };
        if ok == 0 {
            let code = last_error();
            if code == WAIT_TIMEOUT {
                for (i, w) in watches.iter_mut().enumerate() {
                    runner.flush_stale_pending(w);
                    runner.drive(w, i, HealthInput::TimerDue);
                }
                continue;
            }
            // 待機の失敗: 監視を続けられない。 黙って終わらず、自動反映を止めたことを警告する（全体レビュー W25）。
            runner.send(WatchMessage::Diag(Diag::new(
                WatchDiag::Disabled,
                Detail::OsError(code),
            )));
            break;
        }
        let mut stop = false;
        for e in entries.iter().take(removed as usize) {
            if e.lpCompletionKey == STOP_KEY {
                stop = true;
            } else if let Some(w) = watches.get_mut(e.lpCompletionKey) {
                runner.on_completion(w, e.lpCompletionKey);
            }
        }
        // ほかの監視の通知が 1 秒未満の間隔で続くと、待機が時間切れにならない。 完了のたびに、期限を過ぎた持ち越しを送る
        // （全体レビュー WATCH-05）。
        for w in &mut watches {
            runner.flush_stale_pending(w);
        }
        if stop {
            break;
        }
        // 期限に達した監視があれば、時間切れの入力を渡す（他の完了と同時に届いた場合）。
        let now = Instant::now();
        for (i, w) in watches.iter_mut().enumerate() {
            if w.state.due().is_some_and(|d| d <= now) {
                runner.drive(w, i, HealthInput::TimerDue);
            }
        }
    }
    // 完了ポートは、ここで閉じない。 `WatchService` が、スレッドの終了（`join`）の後に閉じる。
    // 待機の失敗でスレッドが先に終わっても、`stop` が、閉じた（再利用されうる）ハンドルへ送らないため。
    shutdown(watches, iocp);
}

/// 待機の時間切れ（ミリ秒）。 期限がなければ、無期限。
fn next_timeout(watches: &[Box<Watch>]) -> u32 {
    let due = watches
        .iter()
        .flat_map(|w| {
            [
                w.state.due(),
                w.pending_since.map(|t| t + PENDING_RENAME_LIMIT),
            ]
        })
        .flatten()
        .min();
    match due {
        None => INFINITE,
        Some(d) => {
            let ms = d.saturating_duration_since(Instant::now()).as_millis();
            // 切り上げて、期限より早く起きて空回りしないようにする。 INFINITE と区別するため、上限を設ける。
            u32::try_from(ms.saturating_add(1))
                .unwrap_or(u32::MAX - 1)
                .min(u32::MAX - 1)
        }
    }
}

/// すべての読み取りを取り消し、完了を回収してから、ハンドルを閉じる。 回収できなかった監視は、解放せずに残す
/// （OS が、バッファと `OVERLAPPED` を、まだ使う可能性があるため）。
// 回収できなかった監視を、個別に解放せずに残す（`mem::forget`）ため、要素を `Box` で持つ。
#[allow(clippy::vec_box)]
fn shutdown(mut watches: Vec<Box<Watch>>, iocp: HANDLE) {
    for w in &mut watches {
        if w.is_open() && w.io_pending {
            // SAFETY: `handle` は有効。 すべての未完了の I/O を取り消す。
            unsafe { CancelIoEx(w.handle, std::ptr::null()) };
        }
    }
    let deadline = Instant::now() + DRAIN_LIMIT;
    let mut entries = [OVERLAPPED_ENTRY::default(); 16];
    while watches.iter().any(|w| w.io_pending) && Instant::now() < deadline {
        let mut removed = 0u32;
        // SAFETY: `iocp` は有効な完了ポート。 `entries` は 16 個の書き込み可能な領域。
        let ok = unsafe {
            GetQueuedCompletionStatusEx(
                iocp,
                entries.as_mut_ptr(),
                entries.len() as u32,
                &mut removed,
                100,
                0,
            )
        };
        if ok == 0 {
            continue;
        }
        for e in entries.iter().take(removed as usize) {
            if let Some(w) = watches.get_mut(e.lpCompletionKey) {
                w.io_pending = false;
            }
        }
    }
    for mut w in watches {
        if w.io_pending {
            std::mem::forget(w);
        } else {
            w.close_now();
        }
    }
}

impl WatchService {
    /// 監視を始める。 完了ポートを作り、スレッドを起動する。 開けなかった対象は、スレッドの中で、状態遷移に従う。
    ///
    /// # Errors
    /// 完了ポートを作れなかったとき、OS のエラー番号。
    pub fn start(specs: Vec<WatchSpec>, ctx: WatchContext) -> Result<Self, u32> {
        // SAFETY: 新しい完了ポートを作る呼び出し（既存のハンドルは渡さない）。
        let iocp =
            unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, std::ptr::null_mut(), 0, 1) };
        if iocp.is_null() {
            return Err(last_error());
        }
        let raw = iocp as usize;
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let thread = std::thread::Builder::new()
            .name("furler-watch".to_string())
            .spawn(move || thread_main(raw, specs, ctx, ready_tx))
            .map_err(|e| {
                // スレッドを起動できなければ、完了ポートを閉じる（漏らさない）。
                // SAFETY: 直前に作った有効な完了ポートで、どこにも渡していない。 ここで 1 回だけ閉じる。
                unsafe { CloseHandle(iocp) };
                e.raw_os_error()
                    .and_then(|c| u32::try_from(c).ok())
                    .unwrap_or(0)
            })?;
        // 最初の読み取りの発行を待つ（`thread_main`）。 遅いネットワーク ドライブでも、起動を止め続けないよう、上限を設ける。
        // 上限を過ぎたら、待たずに続ける（走査が先に進むが、従来と同じ状態）。
        let _ = ready_rx.recv_timeout(OPEN_WAIT);
        Ok(Self {
            thread: Some(thread),
            iocp: raw,
        })
    }

    /// 監視を止める。 取り消した読み取りの完了を回収してから、スレッドが終わる。
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        if let Some(t) = self.thread.take() {
            // SAFETY: `iocp` は、まだ閉じていない有効な完了ポート（スレッドは閉じない。 `join` の後に、ここで閉じる）。 停止のキーだけを送る。
            unsafe {
                PostQueuedCompletionStatus(self.iocp as HANDLE, 0, STOP_KEY, std::ptr::null())
            };
            let _ = t.join();
            // SAFETY: スレッドが終わり、完了ポートを使う者はいない。 `thread` を取り出したときだけ通るため、閉じるのは 1 回だけ。
            unsafe { CloseHandle(self.iocp as HANDLE) };
        }
    }
}

impl Drop for WatchService {
    fn drop(&mut self) {
        self.stop_inner();
    }
}
