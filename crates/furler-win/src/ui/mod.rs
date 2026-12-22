//! 画面（Win32）。 ウィンドウ、描画、入力、通知領域、アイコン、サービスの組み立て。

// HDC や HWND は、OS が管理する不透明なハンドルで、この crate は参照先を読み書きしない（API に渡すだけ）。
#![allow(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "ハンドルを Win32 の API に渡すだけで、参照先を読み書きしない"
)]
pub mod app;
pub mod assoc;
pub mod edit_paint;
pub mod effects;
pub mod gdi;
pub mod icon_disk;
pub mod icon_location;
pub mod icon_pixels;
pub mod icons;
pub mod instance;
pub mod look;
pub mod paint;
pub mod placement;
pub mod scrollbar;
pub mod services;
pub mod shell_notify;
pub mod tray;
pub mod window;

pub use window::{Launch, run};
