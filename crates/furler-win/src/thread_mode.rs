//! 走査と保存のスレッドを、低優先度（バックグラウンド モード）にする（`nfr/3.7`）。
//!
//! バックグラウンド モードは、現在のスレッドに限って設定でき、CPU と I/O の優先度を下げる。
//! 設定に失敗しても、動作を続ける。

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};

/// 生きている間、現在のスレッドをバックグラウンド モードにする。 破棄で戻す。
#[derive(Debug)]
pub struct BackgroundGuard {
    active: bool,
    /// スレッドをまたいで送れない（別のスレッドで破棄すると、元のスレッドのモードを戻せないため。 全体レビュー A21）。
    _not_send: std::marker::PhantomData<*const ()>,
}

impl BackgroundGuard {
    /// 現在のスレッドを、バックグラウンド モードにする。 失敗したときは、何もしない（`is_active` が偽）。
    #[must_use]
    pub fn enter() -> Self {
        // SAFETY: `GetCurrentThread` は、現在のスレッドの擬似ハンドルを返す（閉じなくてよい）。
        let ok =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) } != 0;
        Self {
            active: ok,
            _not_send: std::marker::PhantomData,
        }
    }

    /// バックグラウンド モードになっているか。
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }
}

impl Drop for BackgroundGuard {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: 同じスレッドで、`enter` が `BEGIN` に成功している。 擬似ハンドルは、閉じなくてよい。
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
        }
    }
}
