//! 選択した対象の実行（`actions` の Win32 層）。
//!
//! 実行は、操作ごとに短命のスレッドを作り、COM を初期化して、計画の各段階を順に実行し、結果を返す。

pub mod clipboard;
pub mod fs_probe;
pub mod shell;

pub use fs_probe::WinFs;

use furler_core::actions::plan::LaunchPlan;
use furler_core::actions::report::{HistorySink, LaunchReport, finish, wants_shell_ui};
use std::sync::Arc;
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};

/// 完了の通知を、実行のスレッドと、呼び出し側（スレッドを作れなかったとき）で、1 回だけ使えるように共有する。
type DoneSlot = Arc<std::sync::Mutex<Option<Box<dyn FnOnce(LaunchReport) + Send>>>>;

/// 実行のサービス。
#[derive(Clone, Copy, Debug, Default)]
pub struct ActionService;

impl ActionService {
    /// 計画を、別のスレッドで実行する。 完了したら、成功した対象を履歴に通知し、`on_done` に結果を渡す。
    /// 1 件の失敗が、残りの実行を止めない。 昇格の確認の取り消しは、エラーにしない。
    pub fn run(
        plan: LaunchPlan,
        history: Arc<dyn HistorySink + Send + Sync>,
        on_done: Box<dyn FnOnce(LaunchReport) + Send>,
    ) {
        // スレッドを作れなかったとき、`on_done` を呼び出し側で呼べるよう、取り出せる形で共有する（全体レビュー A19）。
        let slot: DoneSlot = Arc::new(std::sync::Mutex::new(Some(on_done)));
        let thread_slot = Arc::clone(&slot);
        let spawned = std::thread::Builder::new()
            .name("furler-launch".to_string())
            .spawn(move || {
                // SAFETY: このスレッドで 1 回だけ初期化し、終わりに `CoUninitialize` を呼ぶ。 シェル拡張（COM）を使うため、STA にする。
                let com = unsafe {
                    CoInitializeEx(
                        std::ptr::null(),
                        (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
                    )
                } >= 0;
                let fs = WinFs;
                let mut report = LaunchReport::default();
                for step in &plan.steps {
                    if report.precheck(step, &fs) {
                        // リンク先のない `.lnk` は、OS の画面を許して実行する（OS が、追跡と、見つからないときの表示を行う）。
                        let result = shell::execute_step(step, wants_shell_ui(step, &fs));
                        report.record(step, result, &fs);
                    }
                }
                if com {
                    // SAFETY: `CoInitializeEx` に成功した、同じスレッド。
                    unsafe { CoUninitialize() };
                }
                finish(&report, history.as_ref());
                if let Some(done) = thread_slot.lock().ok().and_then(|mut s| s.take()) {
                    done(report);
                }
            });
        if spawned.is_err() {
            // 何も実行されなかった。 失敗として、利用者に示す。
            let mut report = LaunchReport::default();
            report
                .failed
                .push(furler_core::actions::report::FailedItem {
                    path: None,
                    error: furler_core::actions::report::LaunchError::Other(0),
                });
            if let Some(done) = slot.lock().ok().and_then(|mut s| s.take()) {
                done(report);
            }
        }
    }
}
