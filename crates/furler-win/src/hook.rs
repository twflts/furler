//! フックで受け取る呼び出しキーの設置と解除（`keybindings-modes/6.4`〜`6.7`、`6.9`〜`6.11`）。
//!
//! `RegisterHotKey` で登録できないキー（`Win+A` など）を、低レベル キーボード フックで受け取る。
//! 設置と解除は [`HookApi`] を介して行う（Windows では専用のスレッド。 試験では模擬を使う）。
//! 判定は、OS に依存しない `furler_core::keys::hookmatch` が行う。

use crate::hotkey::{HotkeyResult, HotkeyStatus};
use crate::key_input::vk_of;
use furler_core::keys::chord::KeyChord;
use furler_core::keys::hookmatch::HookKey;

/// 設置の結果。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HookResult {
    /// フックで受け取るキーがなく、フックを設置していない（要件 6.4）。
    #[default]
    NotNeeded,
    /// 設置している。
    Installed,
    /// 設置に失敗した（`GetLastError` の値）。
    Failed(u32),
}

/// 設置と解除の実装。
pub trait HookApi {
    /// フックを設置する。 設置済みなら、受け取るキーの表だけを替える。
    ///
    /// # Errors
    /// 設置に失敗した場合、OS のエラー番号。
    fn install(&mut self, keys: &[HookKey]) -> Result<(), u32>;
    /// フックを解除する。 設置していなければ、何もしない。
    fn uninstall(&mut self);
}

/// フックの設置の管理。
#[derive(Debug)]
pub struct HookService<A: HookApi> {
    api: A,
    installed: Vec<KeyChord>,
}

impl<A: HookApi> HookService<A> {
    /// 設置していない状態で作る。
    #[must_use]
    pub fn new(api: A) -> Self {
        Self {
            api,
            installed: Vec::new(),
        }
    }

    /// 望むキーに合わせる。 空なら解除する。 設置済みで、キーが同じなら、何もしない。
    pub fn apply(&mut self, desired: &[KeyChord]) -> HookResult {
        if desired.is_empty() {
            self.reset();
            return HookResult::NotNeeded;
        }
        if self.installed == desired {
            return HookResult::Installed;
        }
        let keys: Vec<HookKey> = desired
            .iter()
            .map(|c| HookKey {
                vk: vk_of(c.key),
                mods: c.mods,
            })
            .collect();
        match self.api.install(&keys) {
            Ok(()) => {
                self.installed = desired.to_vec();
                HookResult::Installed
            }
            Err(code) => {
                self.installed.clear();
                HookResult::Failed(code)
            }
        }
    }

    /// 解除する。 システムが時間切れでフックを外した場合に備え、再読み込みは、解除してから `apply` する。
    pub fn reset(&mut self) {
        if !self.installed.is_empty() {
            self.api.uninstall();
            self.installed.clear();
        }
    }
}

/// 呼び出せるキーが 1 つもないか（要件 1.5: 警告に加えて、ウィンドウを表示して設定の変更を促す）。
/// フックを設置できたときは、登録できたものとして扱う（要件 6.11）。
/// 呼び出しキーの指定が 1 つもない場合（`results` が空で、フックも不要）は、偽。
#[must_use]
pub fn no_call_key(results: &[HotkeyResult], hook: HookResult) -> bool {
    let wanted = !results.is_empty() || hook != HookResult::NotNeeded;
    let registered = results.iter().any(|r| r.status == HotkeyStatus::Registered)
        || hook == HookResult::Installed;
    wanted && !registered
}

#[cfg(windows)]
pub use native::{WM_APP_HOOK_KEY, WinHookApi, set_win_tap};

#[cfg(windows)]
mod native {
    use super::HookApi;
    use furler_core::keys::chord::Mods;
    use furler_core::keys::hookmatch::{
        EXTRA_MASK, HookKey, HookMatcher, KeyEvent, ModTracker, ResendDetector,
    };
    use furler_core::keys::wintap::{GuardAction, WinTapGuard, WinTapMode};
    use std::sync::Mutex;
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PeekMessageW, PostMessageW,
        PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP,
        WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    /// 呼び出しキーの成立を、画面のウィンドウへ知らせるメッセージ。 `wparam` は、受け取るキーの番号。
    pub const WM_APP_HOOK_KEY: u32 = WM_APP + 8;
    /// `KBDLLHOOKSTRUCT::flags` の、プログラムが注入した入力の印（`LLKHF_INJECTED`）。
    const LLKHF_INJECTED: u32 = 0x10;
    /// 割り当てのない仮想キー。 Win を離したとき、スタート メニューを開かせないためのマスク キー。
    const VK_MASK: u16 = 0xE8;
    const VK_SHIFT: i32 = 0x10;
    const VK_CONTROL: i32 = 0x11;
    const VK_MENU: i32 = 0x12;
    const VK_LWIN: i32 = 0x5B;
    const VK_RWIN: i32 = 0x5C;
    /// フックの手続きの `code` が、入力を処理する値（`HC_ACTION`）。
    const HC_ACTION: i32 = 0;

    /// フックの手続きが読む状態。 手続きは、設置したスレッドで動き、画面のスレッドの状態（`App`）には触れない。
    struct HookState {
        matcher: HookMatcher,
        /// 通知の宛先のウィンドウ（`HWND` を数値にしたもの。 スレッド間で渡すため）。
        target: isize,
    }

    static STATE: Mutex<Option<HookState>> = Mutex::new(None);
    /// フックが受け取った修飾キーの記録（`keybindings-modes/6.12`）。 `STATE` とは別に持ち、修飾キーの入力のたびに、更新する。
    static TRACKER: Mutex<ModTracker> = Mutex::new(ModTracker::new());
    /// Emacs などが注入し直した Win と呼び出しキー（再送）の検出器（`keybindings-modes/6.14`）。 フックの設置と解除で、捨てる。
    static RESEND: Mutex<ResendDetector> = Mutex::new(ResendDetector::new());
    /// Win の単独押しの再送の検出器（`keybindings-modes/6.13`）。 設定の方式で動く。
    static GUARD: Mutex<WinTapGuard> = Mutex::new(WinTapGuard::new(WinTapMode::Off));

    /// Win の単独押しの再送への対処の方式と、再送とみなす時間（ミリ秒）を設定する（起動時と、設定の再読み込みのとき）。
    pub fn set_win_tap(mode: WinTapMode, window_ms: u32) {
        if let Ok(mut guard) = GUARD.lock() {
            guard.configure(mode, window_ms);
        }
    }

    struct Running {
        thread_id: u32,
        handle: JoinHandle<()>,
    }

    /// 専用のスレッドで、低レベル キーボード フックを動かす実装。
    #[derive(Debug)]
    pub struct WinHookApi {
        hwnd: isize,
        running: Option<Running>,
    }

    impl std::fmt::Debug for Running {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Running")
                .field("thread_id", &self.thread_id)
                .finish_non_exhaustive()
        }
    }

    impl WinHookApi {
        /// 通知の宛先のウィンドウで作る。
        #[must_use]
        pub fn new(hwnd: HWND) -> Self {
            Self {
                hwnd: hwnd as isize,
                running: None,
            }
        }
    }

    impl Drop for WinHookApi {
        fn drop(&mut self) {
            self.uninstall();
        }
    }

    fn set_state(state: Option<HookState>) {
        if let Ok(mut guard) = STATE.lock() {
            *guard = state;
        }
        // 設置と解除のたびに、修飾キーの記録を捨てる（古い押下を持ち越さない）。
        if let Ok(mut tracker) = TRACKER.lock() {
            tracker.clear();
        }
        if let Ok(mut resend) = RESEND.lock() {
            resend.clear();
        }
    }

    impl HookApi for WinHookApi {
        fn install(&mut self, keys: &[HookKey]) -> Result<(), u32> {
            // フックのスレッドが、異常終了していたら、設置し直す（生きているふりをして、何も判定しない状態にしない）。
            if self
                .running
                .as_ref()
                .is_some_and(|r| r.handle.is_finished())
            {
                self.running = None;
            }
            if self.running.is_some() {
                if let Ok(mut guard) = STATE.lock()
                    && let Some(state) = guard.as_mut()
                {
                    state.matcher.set_keys(keys);
                }
                return Ok(());
            }
            set_state(Some(HookState {
                matcher: HookMatcher::new(keys),
                target: self.hwnd,
            }));
            let (tx, rx) = mpsc::channel::<Result<u32, u32>>();
            let spawned = std::thread::Builder::new()
                .name("furler-hook".to_string())
                .spawn(move || hook_thread(&tx));
            let handle = match spawned {
                Ok(h) => h,
                Err(e) => {
                    set_state(None);
                    return Err(e.raw_os_error().map_or(0, i32::cast_unsigned));
                }
            };
            match rx.recv() {
                Ok(Ok(thread_id)) => {
                    self.running = Some(Running { thread_id, handle });
                    Ok(())
                }
                Ok(Err(code)) => {
                    let _ = handle.join();
                    set_state(None);
                    Err(code)
                }
                Err(_) => {
                    let _ = handle.join();
                    set_state(None);
                    Err(0)
                }
            }
        }

        fn uninstall(&mut self) {
            if let Some(r) = self.running.take() {
                stop_hook_thread(r);
            }
            set_state(None);
        }
    }

    /// `WM_QUIT` の投稿を、再試行する回数と間隔。
    const QUIT_POST_ATTEMPTS: u32 = 50;
    const QUIT_POST_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);

    /// フックのスレッドに `WM_QUIT` を投稿し、終了を待つ。 投稿が失敗し続けると、スレッドは `GetMessageW` で待ち続けるため、
    /// 終了の待ち（`join`）で、画面のスレッドが止まる。 上限を超えたら、待たずに、スレッドを切り離す
    /// （状態は、呼び出し側が空にするため、フックは何も判定せず、入力を渡す）。 KEY-11。
    fn stop_hook_thread(r: Running) {
        for _ in 0..QUIT_POST_ATTEMPTS {
            // SAFETY: スレッド番号は、`hook_thread` が、メッセージ キューを作った後に返したもの。 値だけを渡す。
            let posted = unsafe { PostThreadMessageW(r.thread_id, WM_QUIT, 0, 0) };
            if posted != 0 || r.handle.is_finished() {
                let _ = r.handle.join();
                return;
            }
            std::thread::sleep(QUIT_POST_INTERVAL);
        }
        // 切り離す（`JoinHandle` を捨てる）。
    }

    /// フックを設置し、メッセージ ループを回す。 低レベル フックの手続きは、設置したスレッドのメッセージ ループで呼ばれる。
    fn hook_thread(tx: &mpsc::Sender<Result<u32, u32>>) {
        // 診断ビルド: 書き込みのスレッドを、フックの手続きが呼ばれる前に、始める。
        #[cfg(feature = "hook-trace")]
        crate::hooktrace::init();
        // フックのスレッドの優先度を、最高にする。 手続きの呼び出しが遅れると、OS が時間切れで、フックを黙って外す
        // （Windows 7 以降。 通知はない）。 スレッドは、メッセージを待つだけで、手続きも短く、他の処理を妨げない
        // （AutoHotkey も、同じ優先度にしている）。 失敗しても、続行できる。
        // SAFETY: 現在のスレッドの擬似ハンドルと、優先度の定数を渡す。
        let _priority =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        #[cfg(feature = "hook-trace")]
        crate::hooktrace::trace(format_args!("hook thread priority set: {_priority}"));
        // SAFETY: `hook_proc` は、この crate の関数で、スレッドの終了まで有効。 モジュールのハンドルは、
        // 現在のプロセスのもの。 スレッド番号は 0（全体のフック。 低レベルのキーボード フックの指定）。
        let hook = unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(hook_proc),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        if hook.is_null() {
            // SAFETY: 引数なし。 直前の呼び出しのエラーを、同じスレッドで読む。
            let code = unsafe { GetLastError() };
            #[cfg(feature = "hook-trace")]
            crate::hooktrace::trace(format_args!("hook install failed (error {code})"));
            let _ = tx.send(Err(code));
            return;
        }
        // SAFETY: 構造体は 0 で初期化する。 `PM_NOREMOVE` の呼び出しは、このスレッドのメッセージ キューを作る
        // （解除の `WM_QUIT` を投稿できるようにする）。
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: 上の `msg` を渡す。 ウィンドウの指定なし、メッセージの範囲 0、取り除かない。
        unsafe { PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE) };
        // SAFETY: 引数なし。 現在のスレッドの番号。
        let thread_id = unsafe { GetCurrentThreadId() };
        #[cfg(feature = "hook-trace")]
        crate::hooktrace::trace(format_args!("hook installed (thread {thread_id})"));
        let _ = tx.send(Ok(thread_id));
        // SAFETY: 上の `msg` を渡す。 `WM_QUIT`（0 を返す）まで、メッセージを待つ。
        while unsafe { GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) } > 0 {}
        // SAFETY: 上で設置したフックのハンドル。 解除は 1 回だけ。
        unsafe { UnhookWindowsHookEx(hook) };
        #[cfg(feature = "hook-trace")]
        crate::hooktrace::trace(format_args!("hook removed"));
    }

    /// 押されている修飾キー。 呼び出しキーの仮想キーが届いたときだけ、問い合わせる。
    fn current_mods() -> Mods {
        let down = |vk: i32| {
            // SAFETY: 仮想キー コードを値で渡す。
            (unsafe { GetAsyncKeyState(vk) }) < 0
        };
        let mut m = Mods::NONE;
        if down(VK_CONTROL) {
            m = m.with(Mods::CTRL);
        }
        if down(VK_MENU) {
            m = m.with(Mods::ALT);
        }
        if down(VK_SHIFT) {
            m = m.with(Mods::SHIFT);
        }
        if down(VK_LWIN) || down(VK_RWIN) {
            m = m.with(Mods::WIN);
        }
        m
    }

    /// マスク キー（割り当てのない仮想キー）の押下と離しを注入する。 Win を押している間に、別のキーが押されたことにして、
    /// Win を離したときのスタート メニューを抑える。 注入した入力は、フックが、`LLKHF_INJECTED` で無視する。
    fn send_mask_key() {
        let key = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_MASK,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    // Furler の注入の印。 再送の検出器が、自分の入力を、再送と取り違えないため（全体レビュー KEY-01）。
                    dwExtraInfo: EXTRA_MASK,
                },
            },
        };
        let inputs = [key(0), key(KEYEVENTF_KEYUP)];
        // SAFETY: 2 つの `INPUT` の配列と、その要素の大きさを渡す。
        let _sent = unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
        #[cfg(feature = "hook-trace")]
        crate::hooktrace::trace(format_args!("mask key sent={_sent} of 2"));
    }

    /// 診断ビルド: 記録する、修飾キーの仮想キー コードか（Shift、Ctrl、Alt、左右、Win、マスク キー `0xE8`）。
    /// マスク キーは、Furler と、他のプログラム（AutoHotkey の `~LWin::Send("{Blind}{vkE8}")` など）が、注入する。
    #[cfg(feature = "hook-trace")]
    fn is_modifier_vk(vk: u32) -> bool {
        matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C | 0xE8)
    }

    /// 入力 1 つを判定し、飲み込むなら真。 パニックしない（フックの手続きから、パニックを外へ出さない）。
    /// 判定の後に、修飾キーの記録を更新する（判定は、この入力より前の記録で行う。 `keybindings-modes/6.12`）。
    fn handle_key(info: &KBDLLHOOKSTRUCT, message: u32) -> bool {
        let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
        let injected = info.flags & LLKHF_INJECTED != 0;
        // 他のフックが注入し直した Win と呼び出しキーは、実際の入力として判定する（`6.14`）。
        let resent = (down || matches!(message, WM_KEYUP | WM_SYSKEYUP))
            && RESEND.try_lock().is_ok_and(|mut d| {
                d.observe_input(info.vkCode, down, injected, info.dwExtraInfo, info.time)
            });
        let (mut swallow, fired) = judge_key(info, message, resent);
        // Win の単独押しの再送（Emacs など）を、方式に従って、飲み込む、または、マスク キーで打ち消す。
        if matches!(info.vkCode, 0x5B | 0x5C)
            && (down || matches!(message, WM_KEYUP | WM_SYSKEYUP))
            && let Ok(mut guard) = GUARD.try_lock()
        {
            let action = guard.on_win_event(info.vkCode, down, injected, info.time);
            // 診断ビルド: すべての Win の入力で、判定と、検出器の状態（成立の有無、待ち始めの時刻、飲み込み中か）を記録する。
            // 再送が時間窓を外れたか、検出器が待っていなかったかを、ログから区別するため。
            #[cfg(feature = "hook-trace")]
            crate::hooktrace::trace(format_args!(
                "win tap guard: vk={:#x} down={down} injected={injected} time={} -> {action:?} state={:?}",
                info.vkCode, info.time, *guard
            ));
            match action {
                GuardAction::Pass => {}
                GuardAction::Swallow => swallow = true,
                GuardAction::Mask => send_mask_key(),
            }
        }
        if (down || matches!(message, WM_KEYUP | WM_SYSKEYUP))
            && let Ok(mut tracker) = TRACKER.try_lock()
        {
            tracker.on_input(info.vkCode, down, injected, fired, info.time);
        }
        swallow
    }

    /// 入力 1 つを、呼び出しキーとして判定する。 戻り値は、（飲み込むか、呼び出しキーとして成立したか）。
    fn judge_key(info: &KBDLLHOOKSTRUCT, message: u32, resent: bool) -> (bool, bool) {
        let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
        let up = matches!(message, WM_KEYUP | WM_SYSKEYUP);
        if !down && !up {
            return (false, false);
        }
        // 診断ビルド: 修飾キーの押下と離しを記録する（呼び出しキーの前に、Win が届いているかを調べるため）。
        #[cfg(feature = "hook-trace")]
        if is_modifier_vk(info.vkCode) {
            // `extra` は、注入したプログラムが付けた値（AutoHotkey は、自分の入力に固定の値を付ける）。 出どころの区別に使う。
            crate::hooktrace::trace(format_args!(
                "mod vk={:#x} down={down} injected={} flags={:#x} sc={:#x} extra={:#x}",
                info.vkCode,
                info.flags & LLKHF_INJECTED != 0,
                info.flags,
                info.scanCode,
                info.dwExtraInfo
            ));
        }
        // 他のスレッドが状態を更新している間は、待たずに渡す（フックの手続きを遅らせない）。
        let Ok(mut guard) = STATE.try_lock() else {
            #[cfg(feature = "hook-trace")]
            if is_modifier_vk(info.vkCode) || down {
                crate::hooktrace::trace(format_args!(
                    "state busy: vk={:#x} down={down} (passed on)",
                    info.vkCode
                ));
            }
            return (false, false);
        };
        let Some(state) = guard.as_mut() else {
            return (false, false);
        };
        if !state.matcher.watches(info.vkCode) {
            return (false, false);
        }
        let event = KeyEvent {
            vk: info.vkCode,
            down,
            // 再送された入力は、注入されていない入力として扱う。 Furler のマスク キーなどの注入は、従来どおり、判定しない。
            injected: info.flags & LLKHF_INJECTED != 0 && !resent,
        };
        // OS の状態に、フックが覚えている修飾キーを、呼び出しキーが必要とする分だけ補う。 他のフックが、修飾キーの押下を
        // 飲み込んでいると、OS の状態は空になる（`keybindings-modes/6.12`）。
        let os_mods = current_mods();
        let tracked = TRACKER.try_lock().map_or(Mods::NONE, |t| t.mods(info.time));
        let mods = state.matcher.complete(info.vkCode, os_mods, tracked);
        let decision = state.matcher.on_event(event, mods);
        let target = state.target;
        drop(guard);
        #[cfg(feature = "hook-trace")]
        crate::hooktrace::trace(format_args!(
            "key vk={:#x} down={down} resent={resent} injected={} sc={:#x} extra={:#x} mods={mods:?} (os={os_mods:?} tracked={tracked:?}) -> fire={:?} mask={} swallow={}",
            info.vkCode,
            event.injected,
            info.scanCode,
            info.dwExtraInfo,
            decision.fire,
            decision.mask,
            decision.swallow
        ));
        if let Some(index) = decision.fire {
            // Win を押している間の成立を、検出器に知らせる（実際の Win の離しの後の再送を、見分けるため）。
            if mods.contains(Mods::WIN)
                && let Ok(mut guard) = GUARD.try_lock()
            {
                guard.on_fire_with_win();
            }
            // SAFETY: 宛先は、画面のスレッドのウィンドウ。 投稿は、どのスレッドからも呼べる。 失敗しても続行できる。
            let _posted = unsafe { PostMessageW(target as HWND, WM_APP_HOOK_KEY, index, 0) };
            #[cfg(feature = "hook-trace")]
            crate::hooktrace::trace(format_args!(
                "posted WM_APP_HOOK_KEY index={index} result={_posted}"
            ));
        }
        if decision.mask {
            send_mask_key();
        }
        (decision.swallow, decision.fire.is_some())
    }

    /// 低レベル キーボード フックの手続き。 判定と通知だけを行い、すぐに返す。
    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION && lparam != 0 {
            // SAFETY: `code` が `HC_ACTION` のとき、`lparam` は、呼び出しの間、有効な `KBDLLHOOKSTRUCT` を指す。
            let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            if handle_key(info, wparam as u32) {
                return 1;
            }
        }
        // SAFETY: 受け取った引数を、そのまま次のフックへ渡す。 フックのハンドルは、省略できる（null）。
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use furler_core::keys::chord::parse_chord;

    fn c(s: &str) -> KeyChord {
        parse_chord(s).unwrap()
    }

    #[derive(Default)]
    struct Fake {
        installs: Vec<Vec<HookKey>>,
        uninstalls: usize,
        fail: Option<u32>,
    }

    impl HookApi for Fake {
        fn install(&mut self, keys: &[HookKey]) -> Result<(), u32> {
            if let Some(code) = self.fail {
                return Err(code);
            }
            self.installs.push(keys.to_vec());
            Ok(())
        }
        fn uninstall(&mut self) {
            self.uninstalls += 1;
        }
    }

    fn service(fail: Option<u32>) -> HookService<Fake> {
        HookService::new(Fake {
            fail,
            ..Fake::default()
        })
    }

    #[test]
    fn keybindings_modes_6_4_no_keys_means_no_hook() {
        let mut s = service(None);
        assert_eq!(s.apply(&[]), HookResult::NotNeeded);
        assert!(s.api.installs.is_empty());
        assert_eq!(s.api.uninstalls, 0);
    }

    #[test]
    fn keybindings_modes_6_10_apply_installs_updates_and_removes_by_difference() {
        let mut s = service(None);
        assert_eq!(s.apply(&[c("W-a")]), HookResult::Installed);
        assert_eq!(
            s.api.installs,
            vec![vec![HookKey {
                vk: 0x41,
                mods: furler_core::keys::chord::Mods::WIN
            }]]
        );
        // 同じキーは、何もしない
        assert_eq!(s.apply(&[c("W-a")]), HookResult::Installed);
        assert_eq!(s.api.installs.len(), 1);
        // キーの変更は、表を替える（解除しない）
        assert_eq!(s.apply(&[c("W-a"), c("C-A-b")]), HookResult::Installed);
        assert_eq!(s.api.installs.len(), 2);
        assert_eq!(s.api.uninstalls, 0);
        // 空は、解除する
        assert_eq!(s.apply(&[]), HookResult::NotNeeded);
        assert_eq!(s.api.uninstalls, 1);
        // 解除の後の空は、もう一度解除しない
        assert_eq!(s.apply(&[]), HookResult::NotNeeded);
        assert_eq!(s.api.uninstalls, 1);
    }

    #[test]
    fn keybindings_modes_6_10_reset_forces_a_fresh_install_on_the_next_apply() {
        let mut s = service(None);
        s.apply(&[c("W-a")]);
        s.reset();
        assert_eq!(s.api.uninstalls, 1);
        assert_eq!(s.apply(&[c("W-a")]), HookResult::Installed);
        assert_eq!(s.api.installs.len(), 2);
    }

    #[test]
    fn keybindings_modes_6_9_a_failed_install_is_reported_and_retried_on_the_next_apply() {
        let mut s = service(Some(5));
        assert_eq!(s.apply(&[c("W-a")]), HookResult::Failed(5));
        s.api.fail = None;
        assert_eq!(s.apply(&[c("W-a")]), HookResult::Installed);
        assert_eq!(s.api.installs.len(), 1);
        // 設置済みの状態で、キーの変更に失敗したとき、設置済みとみなさず、次の `apply` で、もう一度試す
        s.api.fail = Some(6);
        assert_eq!(s.apply(&[c("W-b")]), HookResult::Failed(6));
        s.api.fail = None;
        assert_eq!(s.apply(&[c("W-a")]), HookResult::Installed);
        assert_eq!(s.api.installs.len(), 2);
    }

    fn registered(chord: &str) -> HotkeyResult {
        HotkeyResult {
            chord: c(chord),
            status: HotkeyStatus::Registered,
        }
    }

    fn failed(chord: &str) -> HotkeyResult {
        HotkeyResult {
            chord: c(chord),
            status: HotkeyStatus::Failed(1409),
        }
    }

    #[test]
    fn keybindings_modes_6_11_an_installed_hook_counts_as_a_registered_hotkey() {
        // 従来（フックなし）
        assert!(no_call_key(&[failed("W-C-i")], HookResult::NotNeeded));
        assert!(!no_call_key(
            &[failed("W-C-i"), registered("C-A-k")],
            HookResult::NotNeeded
        ));
        assert!(!no_call_key(&[], HookResult::NotNeeded));
        // フックが設置できたとき、`keys` がすべて失敗しても、表示しない
        assert!(!no_call_key(&[failed("W-C-i")], HookResult::Installed));
        assert!(!no_call_key(&[], HookResult::Installed));
        // フックの設置に失敗し、`keys` が 1 つもない（`Win+A` だけを指定した）とき、表示する
        assert!(no_call_key(&[], HookResult::Failed(5)));
        assert!(no_call_key(&[failed("W-C-i")], HookResult::Failed(5)));
        assert!(!no_call_key(&[registered("W-C-i")], HookResult::Failed(5)));
    }
}
