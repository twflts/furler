//! 通知領域のアイコンとメニュー（`ui/6.1`〜`6.4`、`1.4`）。

use crate::fs_path::wide;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, IDI_APPLICATION, IDI_WARNING,
    LoadIconW, MF_STRING, PostMessageW, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_APP, WM_NULL,
};

/// 通知領域のアイコンの操作を、メイン ウィンドウに知らせるメッセージ。
pub const WM_APP_TRAY: u32 = WM_APP + 2;
const TRAY_ID: u32 = 1;

/// メニューの項目。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCommand {
    /// ウィンドウを表示する。
    Show,
    /// 設定ファイルを開く。
    OpenSettings,
    /// 設定を再読み込みする。
    Reload,
    /// データのフォルダーを開く。
    OpenData,
    /// 終了する。
    Quit,
}

const MENU: [(usize, &str, MenuCommand); 5] = [
    (1, "Show", MenuCommand::Show),
    (2, "Open settings file", MenuCommand::OpenSettings),
    (3, "Reload settings", MenuCommand::Reload),
    (4, "Open data folder", MenuCommand::OpenData),
    (5, "Quit", MenuCommand::Quit),
];

/// 通知領域のアイコン。
#[derive(Debug)]
pub struct Tray {
    hwnd: HWND,
    tip: String,
    normal: HICON,
    alert: HICON,
}

impl Tray {
    /// アイコンを読み込む（実行ファイルのリソース 1。 なければ、標準のアイコン）。
    #[must_use]
    pub fn new(hwnd: HWND, tip: String) -> Self {
        // SAFETY: 引数は、現在のモジュールと、リソースの識別子（`MAKEINTRESOURCE(1)`）、標準のアイコンの識別子。
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            let mut normal = LoadIconW(hinstance, std::ptr::without_provenance(1));
            if normal.is_null() {
                normal = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            }
            let alert = LoadIconW(std::ptr::null_mut(), IDI_WARNING);
            Self {
                hwnd,
                tip,
                normal,
                alert,
            }
        }
    }

    fn data(&self, icon: HICON) -> NOTIFYICONDATAW {
        // SAFETY: 構造体は 0 で初期化し、サイズを設定する。
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = icon;
        for (slot, unit) in nid.szTip.iter_mut().zip(self.tip.encode_utf16().take(127)) {
            *slot = unit;
        }
        nid
    }

    /// 追加する。 失敗したとき（エクスプローラーが起動前）は、`TaskbarCreated` で再び呼ぶ。
    pub fn add(&self) -> bool {
        let nid = self.data(self.normal);
        // SAFETY: 初期化済みの構造体を渡す。
        unsafe { Shell_NotifyIconW(NIM_ADD, &raw const nid) != 0 }
    }

    /// 強調（点滅の片側）と通常を切り替える。
    pub fn set_alert(&self, alert: bool) {
        let nid = self.data(if alert { self.alert } else { self.normal });
        // SAFETY: 初期化済みの構造体を渡す。
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const nid) };
    }

    /// 削除する。
    pub fn remove(&self) {
        let nid = self.data(self.normal);
        // SAFETY: 初期化済みの構造体を渡す。
        unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const nid) };
    }

    /// メニューを出し、選ばれた項目を返す。 メニューの前に前面にし、後に `WM_NULL` を送る（メニューが閉じない問題への対応）。
    #[must_use]
    pub fn show_menu(hwnd: HWND) -> Option<MenuCommand> {
        // SAFETY: メニューは、この関数の中で作り、破棄する。 文字列は、呼び出しの間、生きている。
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            for (id, label, _) in MENU {
                AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
            }
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&raw mut pt);
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            PostMessageW(hwnd, WM_NULL, 0, 0);
            MENU.iter()
                .find(|(id, _, _)| *id as i32 == cmd)
                .map(|(_, _, c)| *c)
        }
    }
}
