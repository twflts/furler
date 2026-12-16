//! DWM の属性（ダーク モード、角、背景の素材）とフレームの拡張（`ui/10.15`、`13.5`、`13.6`、`13.9`、`13.11`、`13.13`）。
//!
//! 角と背景の素材は、使うとき、または前回使っていて今回やめるときだけ、Windows に指定する。 背景の素材に対応しない
//! Windows でも、使わない利用者に警告を出さないため。 Windows の呼び出しは、`App` を借りていない間に行う。

use super::app::with_app;
use super::effects;
use super::gdi::{high_contrast, os_apps_use_dark};
use crate::sysdll::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use furler_core::common::diag::{Detail, Diag};
use furler_core::ui::decor::WarnOnce;
use furler_core::ui::settings::UiDiag;
use furler_core::ui::style::{
    Backdrop, Corner, EditPlan, Opacities, UserOpacity, backdrop_hidden, backdrop_in_use,
    edit_plan, opacity_alpha, opacity_ignored, resolve_opacity,
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, IsWindowVisible, LWA_ALPHA, SetLayeredWindowAttributes,
    SetWindowLongPtrW, WS_EX_LAYERED,
};

/// Windows に指定した外観の状態。 `App` が持つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookState {
    /// 前回 Windows に求めた角。 `System` は、求めていない（または既定に戻した）。
    pub applied_corner: Corner,
    /// 前回 Windows に指定した背景の素材。 `None` は、指定していない（または戻した）。
    pub applied_backdrop: Backdrop,
    /// 前回の背景の素材の指定が成功したか。
    pub backdrop_attribute_ok: bool,
    /// フレームをクライアント領域に広げているか。
    pub extended: bool,
    /// レイヤード ウィンドウとして、全体のアルファ（%）を指定している値（`backdrop = "layered"`。 `ui/17.3`）。 `None` は、
    /// レイヤードにしていない。
    pub layered_alpha: Option<u8>,
    /// 実際に使っている背景の素材（描画が参照する）。
    pub in_use: Backdrop,
    /// 部分ごとの背景の不透明度（描画が参照する。 `ui/13.14`）。
    pub opacities: Opacities,
    /// 入力欄の描き方（`ui/13.7`、`13.15`、`13.18`）。
    pub edit: EditPlan,
    /// 入力欄のサブクラス化に成功したか。 失敗したら、入力欄の描画を横取りできないため、背景の素材を使わない（起動時に
    /// 1 回だけ決まり、再読み込みで解除しない）。
    pub edit_subclass_ok: bool,
    /// 背景の素材の失敗で、再読み込みまで使わない。
    pub backdrop_disabled: bool,
    /// 角の失敗を警告した（再読み込みまで、重ねない）。
    pub corner_warned: bool,
    /// 背景の素材が見えないことを警告した（再読み込みまで、重ねない）。
    pub hidden_warned: bool,
    /// 不透明度が使われないことを警告した（再読み込みまで、重ねない。 `ui/13.19`）。
    pub opacity_warned: bool,
    /// バッファの画素を得られず、その回の面を不透明に描いた（描画の後に、ログに 1 回だけ残す）。
    pub bits_failed: bool,
    /// 画素の失敗をログに残した（再読み込みまで、重ねない）。
    pub bits_logged: bool,
    /// 背景の素材の描画で失敗した呼び出しの名前（描画の後に、1 回だけ警告する。 `WM_PAINT` の中では報告できないため）。
    pub paint_failure: Option<&'static str>,
    /// 描画の失敗を警告した（再読み込みまで、重ねない）。
    pub paint_warned: bool,
    /// 飾りの組のフォントを作れなかった警告（設定の読み込みごとに 1 回。 `ui/14.13`）。
    pub font_warn: WarnOnce,
    /// 拡張子の補いの警告（設定の読み込みごとに 1 回。 `ui/14.10`）。
    pub ext_warn: WarnOnce,
    /// 補いの警告を、描画の後に出す（`WM_PAINT` の中では報告できないため）。
    pub ext_restored_pending: bool,
}

impl Default for LookState {
    fn default() -> Self {
        Self {
            applied_corner: Corner::System,
            applied_backdrop: Backdrop::None,
            backdrop_attribute_ok: true,
            extended: false,
            layered_alpha: None,
            in_use: Backdrop::None,
            opacities: resolve_opacity(Backdrop::None, &UserOpacity::default(), false, false),
            edit: EditPlan::default(),
            edit_subclass_ok: true,
            backdrop_disabled: false,
            corner_warned: false,
            hidden_warned: false,
            opacity_warned: false,
            bits_failed: false,
            bits_logged: false,
            paint_failure: None,
            paint_warned: false,
            font_warn: WarnOnce::default(),
            ext_warn: WarnOnce::default(),
            ext_restored_pending: false,
        }
    }
}

impl LookState {
    /// 設定の再読み込みで、1 回だけの警告と、失敗による無効を解除する（`ui/13.9`）。
    pub fn reset_warnings(&mut self) {
        self.backdrop_disabled = false;
        self.corner_warned = false;
        self.hidden_warned = false;
        self.opacity_warned = false;
        self.bits_logged = false;
        self.paint_warned = false;
        self.font_warn.reset();
        self.ext_warn.reset();
        self.ext_restored_pending = false;
    }
}

fn corner_value(c: Corner) -> i32 {
    match c {
        Corner::System => DWMWCP_DEFAULT,
        Corner::Round => DWMWCP_ROUND,
        Corner::Small => DWMWCP_ROUNDSMALL,
        Corner::Square => DWMWCP_DONOTROUND,
    }
}

fn backdrop_value(b: Backdrop) -> i32 {
    match b {
        Backdrop::None => DWMSBT_NONE,
        Backdrop::Mica => DWMSBT_MAINWINDOW,
        Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
        Backdrop::MicaAlt => DWMSBT_TABBEDWINDOW,
        // 素材を使わない（`transparent` は、フレームの拡張だけで透かす。 `layered` は、全体のアルファ）。
        Backdrop::Transparent | Backdrop::Layered => DWMSBT_NONE,
    }
}

/// 4 バイトの整数の属性を指定する。 HRESULT を返す。
fn set_attribute(hwnd: HWND, attribute: i32, value: i32) -> i32 {
    // SAFETY: このスレッドのウィンドウ。 値は 4 バイトのローカル変数で、大きさを渡す。
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            (&raw const value).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    }
}

/// フレームを、クライアント領域の全体に広げる（`whole` が真）か、戻す。 HRESULT を返す。 全体に広げるのは、区画ごとの
/// 不透明度（`ui/13.14`）で、どの部分も素材の上に描くため。
fn extend_frame(hwnd: HWND, whole: bool) -> i32 {
    // すべての辺が -1 の余白は、クライアント領域の全体を表す（`DwmExtendFrameIntoClientArea` の仕様）。
    let edge = if whole { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: edge,
        cxRightWidth: edge,
        cyTopHeight: edge,
        cyBottomHeight: edge,
    };
    // SAFETY: このスレッドのウィンドウ。 余白は、ローカル変数への参照。
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }
}

/// 画面には固定の文、ログには HRESULT つきで、警告する。
fn warn(kind: UiDiag, hr: i32) {
    effects::report_with_log_detail(
        Diag::new(kind, Detail::None),
        Diag::new(kind, Detail::OsError(hr as u32)),
    );
}

/// ダーク モード、角、背景の素材の属性を、設定に合わせる。 タイトルバーの切り替えの後、再読み込み、
/// `WM_SETTINGCHANGE` で呼ぶ（`placement::sync_title_bar` から）。 続けて、フレームの拡張も合わせる。
pub fn sync_attributes() {
    let Some((hwnd, dark, corner, prev_corner, backdrop, prev_backdrop, corner_warned)) =
        with_app(|a| {
            let hc = high_contrast();
            let ui = &a.settings.ui;
            // 入力欄の描画を横取りできないときは、アルファのバッファを使う方式をやめる（`layered` は、横取りが要らない）。
            let wanted = ui.backdrop(hc);
            let backdrop = if a.look.backdrop_disabled
                || (!a.look.edit_subclass_ok && wanted.alpha_buffer())
            {
                Backdrop::None
            } else {
                wanted
            };
            (
                a.hwnd,
                ui.theme.is_dark(os_apps_use_dark()) && !hc,
                ui.corner(),
                a.look.applied_corner,
                backdrop,
                a.look.applied_backdrop,
                a.look.corner_warned,
            )
        })
    else {
        return;
    };
    // ダーク モード（`ui/13.11`）。 失敗しても、ライトのタイトルバーのままで、動作に影響しないため、警告しない。
    let _ = set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
    let corner_hr = if corner != Corner::System || prev_corner != Corner::System {
        set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, corner_value(corner))
    } else {
        0
    };
    // 素材（Mica など）を使う方式の指定と、そこから戻す指定だけ行う。 `transparent` と `layered` は素材を使わず、
    // build 22621 未満の OS（この属性がない）でも、動くようにする（全体レビュー UIC-05）。
    let backdrop_hr = if backdrop.uses_material() || prev_backdrop.uses_material() {
        set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, backdrop_value(backdrop))
    } else {
        0
    };
    let backdrop_failed = backdrop.uses_material() && backdrop_hr < 0;
    with_app(|a| {
        if corner_hr >= 0 {
            a.look.applied_corner = corner;
        } else {
            a.look.corner_warned = true;
        }
        a.look.applied_backdrop = if backdrop_hr >= 0 {
            backdrop
        } else {
            prev_backdrop
        };
        a.look.backdrop_attribute_ok = !backdrop_failed;
        if backdrop_failed {
            a.look.backdrop_disabled = true;
        }
    });
    if corner_hr < 0 && !corner_warned {
        warn(UiDiag::CornerUnsupported, corner_hr);
    }
    if backdrop_failed {
        warn(UiDiag::BackdropUnsupported, backdrop_hr);
    }
    // タイトルバーの切り替え（`SWP_FRAMECHANGED`）で拡張が外れるかは未確認のため、属性の指定の後は、拡張を渡し直す。
    sync_backdrop(true);
    refresh_backdrop_while_shown();
}

/// ウィンドウの表示中に、背景の素材を指定し直す（`ui/13.6`）。 表示の後と、属性の指定の後に呼ぶ。 表示していない間と、
/// 素材を使わない間は、何もしない。
///
/// Windows 11（build 26300）の実機で、Mica の見え方（壁紙の色合いか、単色か）は、素材の指定や、ダーク モードなどの
/// 外観の属性の変更を受けた時点で決まり、アクティブかどうかでは切り替わらなかった。 表示の前に指定した場合と、隠して
/// 表示し直した後は、単色のままだった。 表示中に値が変わると、色合いが出た（2026-12-01 の撮影
/// `dist/verify/ui_opacity/20261201_234624_light_150` と `20261201_235722_light_150`。 仕組みは推定）。 そこで、表示の
/// たびに、いったん `DWMSBT_NONE` にしてから、指定し直す。
pub fn refresh_backdrop_while_shown() {
    let Some((hwnd, applied)) = with_app(|a| (a.hwnd, a.look.applied_backdrop)) else {
        return;
    };
    // SAFETY: このスレッドのウィンドウ。
    let visible = unsafe { IsWindowVisible(hwnd) } != 0;
    if !visible || !applied.uses_material() {
        return;
    }
    // 失敗しても、見え方が単色のままで、動作に影響しないため、警告しない（指定の失敗は、`sync_attributes` が扱う）。
    let _ = set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
    let _ = set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, backdrop_value(applied));
}

/// レイヤード ウィンドウの属性を、指定に合わせる（`ui/17.3`、`17.10`）。 `Some(%)` は、`WS_EX_LAYERED` を足して、全体の
/// アルファを指定する。 `None` は、`WS_EX_LAYERED` を外す（外さないと、全体が透けたままになる）。 失敗したら、`Err`（OS の
/// エラー番号）を返し、レイヤードを外した状態にする。
fn apply_layered(hwnd: HWND, alpha_percent: Option<u8>) -> Result<(), i32> {
    // SAFETY: このスレッドのウィンドウ。 拡張スタイルの読み書きと、属性の指定だけで、ほかの状態を持たない。
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let Some(percent) = alpha_percent else {
            if ex & WS_EX_LAYERED as isize != 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
                InvalidateRect(hwnd, std::ptr::null(), 1);
            }
            return Ok(());
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        let alpha = opacity_alpha(percent);
        if SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) == 0 {
            let error = std::io::Error::last_os_error().raw_os_error().unwrap_or(-1);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
            return Err(error);
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
        Ok(())
    }
}

/// `backdrop = "layered"` を、ウィンドウに反映する。 前回と同じなら、何もしない。 失敗したら、警告し、再読み込みまで
/// 背景の素材を使わない（`ui/17.9`）。 `App` を借りていない間に呼ぶ。
fn sync_layered() {
    let Some((hwnd, want, applied)) = with_app(|a| {
        let backdrop = a.look.applied_backdrop;
        (
            a.hwnd,
            a.settings.ui.window_alpha(backdrop),
            a.look.layered_alpha,
        )
    }) else {
        return;
    };
    if want == applied {
        return;
    }
    match apply_layered(hwnd, want) {
        Ok(()) => {
            with_app(|a| a.look.layered_alpha = want);
        }
        Err(error) => {
            with_app(|a| {
                a.look.layered_alpha = None;
                a.look.applied_backdrop = Backdrop::None;
                a.look.backdrop_disabled = true;
            });
            warn(UiDiag::BackdropUnsupported, error);
        }
    }
}

/// 背景の素材の描画の状態（フレームの拡張、実際に使う素材、不透明度、入力欄の描き方と色の写し、警告）を、設定に
/// 合わせる（`ui/13.6`、`13.13`、`13.14`、`13.19`）。 配置を求め直した後と、属性の指定の後に呼ぶ（入力欄の描き方の写し
/// が、色とブラシを持つため）。 `reextend` が偽なら、フレームの拡張は、使うかどうかが変わるときだけ渡す（全体に広げる
/// ため、配置が変わっても、渡し直す必要がない）。
pub fn sync_backdrop(reextend: bool) {
    let Some((hwnd, edit, requested, attribute_ok, extended, user, warned, before, look)) =
        with_app(|a| {
            let ui = &a.settings.ui;
            (
                a.hwnd,
                a.edit,
                a.look.applied_backdrop,
                a.look.backdrop_attribute_ok,
                a.look.extended,
                ui.user_opacity(),
                (a.look.hidden_warned, a.look.opacity_warned),
                (a.look.in_use, a.look.opacities),
                (
                    ui.input.colors.has_caret(),
                    a.style.input,
                    a.input_brush,
                    a.dpi,
                ),
            )
        })
    else {
        return;
    };
    // 全体のアルファ（`layered`）は、フレームを広げず、アルファのバッファも使わない。 `none` として扱う（`ui/17.3`）。
    sync_layered();
    let requested = if requested.alpha_buffer() {
        requested
    } else {
        Backdrop::None
    };
    let want = requested != Backdrop::None && attribute_ok;
    let extend_hr = if want && (reextend || !extended) {
        extend_frame(hwnd, true)
    } else if want {
        0
    } else if extended {
        extend_frame(hwnd, false)
    } else {
        0
    };
    let extend_ok = extend_hr >= 0;
    let in_use = backdrop_in_use(requested, attribute_ok, extend_ok);
    if want && !extend_ok {
        // 拡張のないまま透かして描くと、背景が黒くなるため、背景の素材をやめる（設計の異常系 M1）。
        let _ = set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
        warn(UiDiag::BackdropUnsupported, extend_hr);
    }
    let hc = high_contrast();
    // 素材の上の層は、スタイルによらず、配色で選ぶ（`ui/16.7`、`config-redesign/10.3`）。 選択した行が一覧の不透明度に
    // 追従するのは、`modern` または `transparent` のときだけ。
    let (layer_dark, selected_follows_list) = with_app(|a| {
        (
            a.settings.ui.layer_dark(os_apps_use_dark()),
            a.settings.ui.selected_follows_list(in_use),
        )
    })
    .unwrap_or((false, false));
    let opacities = resolve_opacity(in_use, &user, layer_dark, selected_follows_list);
    let status_visible = with_app(|a| a.settings.ui.status.visible).unwrap_or(true);
    let hidden = backdrop_hidden(in_use, &opacities, status_visible);
    let ignored = opacity_ignored(in_use, hc, &user);
    let (caret_set, input, brush, dpi) = look;
    let plan = edit_plan(in_use, opacities.input.inner, caret_set, hc);
    with_app(|a| {
        a.look.extended = want && extend_ok;
        a.look.in_use = in_use;
        a.look.opacities = opacities;
        a.look.edit = plan;
        if want && !extend_ok {
            a.look.applied_backdrop = Backdrop::None;
            a.look.backdrop_disabled = true;
        }
        a.look.hidden_warned |= hidden;
        a.look.opacity_warned |= ignored;
    });
    let (hidden_warned, opacity_warned) = warned;
    if hidden && !hidden_warned {
        effects::report_diags(vec![Diag::new(UiDiag::BackdropHidden, Detail::None)]);
    }
    if ignored && !opacity_warned {
        effects::report_diags(vec![Diag::new(UiDiag::OpacityIgnored, Detail::None)]);
    }
    super::edit_paint::set_look(
        edit,
        super::edit_paint::EditLook {
            plan,
            fill: input.bg,
            caret: input.caret,
            brush,
            dpi,
        },
    );
    if (in_use, opacities) != before {
        // SAFETY: このスレッドのウィンドウ。 描き方が変わるため、全体を描き直す。
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
}

/// 描画の後に、背景の素材の描画の失敗を報告する（設計の異常系）。 バッファとテーマの失敗は、画面に 1 回だけ警告する。
/// テーマの文字の描画の失敗は、描画のたびに起き得るため、ログにだけ 1 回残す。 `App` を借りていない間に呼ぶ。
pub fn report_paint_failures() {
    let failure = with_app(|a| {
        let f = a.look.paint_failure.take();
        if f.is_some() && !a.look.paint_warned {
            a.look.paint_warned = true;
            f
        } else {
            None
        }
    })
    .flatten();
    if let Some(call) = failure {
        effects::report_with_log_detail(
            Diag::new(UiDiag::ResourceFailed, Detail::None),
            Diag::new(
                UiDiag::ResourceFailed,
                Detail::Name(furler_core::common::diag::SafeText::from_config(call)),
            ),
        );
    }
    let bits = with_app(|a| {
        let first = a.look.bits_failed && !a.look.bits_logged;
        a.look.bits_failed = false;
        a.look.bits_logged |= first;
        first
    });
    if bits == Some(true) {
        // 描画のたびに起き得るため、画面には出さず、ログにだけ 1 回残す（設計の異常系）。
        effects::log_only(Diag::new(
            UiDiag::ResourceFailed,
            Detail::Name(furler_core::common::diag::SafeText::from_config(
                "GetBufferedPaintBits",
            )),
        ));
    }
    // 飾りの組のフォントを作れなかった（通常のフォントで描いた）。 設定の読み込みごとに 1 回だけ、画面に警告する。
    let font_failed = with_app(|a| {
        let failed = a.fonts.as_ref().is_some_and(super::gdi::Fonts::take_failed);
        failed && a.look.font_warn.fire()
    });
    if font_failed == Some(true) {
        effects::report_diags(vec![Diag::new(UiDiag::ResourceFailed, Detail::None)]);
    }
    let ext_restored = with_app(|a| std::mem::take(&mut a.look.ext_restored_pending));
    if ext_restored == Some(true) {
        effects::report_diags(vec![Diag::new(UiDiag::ExtPlainRestored, Detail::None)]);
    }
    if let Some(hr) = super::gdi::take_composited_failure() {
        effects::log_only(Diag::new(
            UiDiag::ResourceFailed,
            Detail::OsError(hr as u32),
        ));
    }
}
