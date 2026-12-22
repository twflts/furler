//! 描画（`ui/3.1`〜`3.12`、`4.3`、`4.4`、`8.1`、`8.8`）。 メモリ DC に描いてから、転送する（二重バッファ）。

use super::app::App;
use super::gdi::{RunMeasure, Typeface, draw_runs, high_contrast, with_composited_text};
use crate::sysdll::{
    BeginBufferedPaint, BufferedPaintSetAlpha, CloseThemeData, EndBufferedPaint, OpenThemeData,
};
use furler_core::keys::controller::UiMode;
use furler_core::search::engine::ItemInfo;
use furler_core::ui::compose::{fill_rect, fill_rounded_rect, surface_pixel};
use furler_core::ui::decor::{DecorEnv, effective_color, label_color, should_warn_ext_restored};
use furler_core::ui::layout::{Layout, Rect};
use furler_core::ui::layout::{focus_line_rect, sections, selection_indicator_rect};
use furler_core::ui::rowfmt::{Content, Format, LineSource, Piece, RowData, layout_line, role_of};
use furler_core::ui::safe_text::Style;
use furler_core::ui::scrollbar::{THUMB_MIX_ACTIVE_PERCENT, THUMB_MIX_REST_PERCENT};
use furler_core::ui::style::{Backdrop, Opacities, text_accent};
use furler_core::ui::textstyle::Attrs;
use furler_core::ui::theme::{Palette, Rgb};
use std::cell::RefCell;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
    FillRect, GetStockObject, HDC, HGDIOBJ, IntersectClipRect, NULL_PEN, RestoreDC, RoundRect,
    SRCCOPY, SaveDC, SelectObject,
};
use windows_sys::Win32::UI::Controls::{BP_PAINTPARAMS, BPBF_TOPDOWNDIB, BPPF_ERASE};

/// 背景の素材を使う描画の状態（`ui/13.8`、`13.14`、`13.17`）。 描画の間だけ存在する。
struct Composite {
    /// テーマのハンドル。 0 は開けなかった（文字を GDI で描く）。
    theme: isize,
    /// 部分ごとの背景の不透明度。
    opacities: Opacities,
    /// バッファ描画のハンドル（面の画素を書く）。
    buffer: isize,
    /// バッファの高さ。
    height: i32,
    /// GDI で文字を描いた不透明な矩形。 GDI は、描いた画素のアルファを書かないため、描き終えた後に 255 にする。
    opaque: Vec<RECT>,
    /// 画素を得られず、面を不透明に描いた。
    bits_failed: bool,
}

thread_local! {
    static COMPOSITE: RefCell<Option<Composite>> = const { RefCell::new(None) };
}

/// 背景の素材を使う描画か。
fn compositing() -> bool {
    COMPOSITE.with(|c| c.borrow().is_some())
}

/// 部分の背景の不透明度（%）。 背景の素材を使わない描画では、常に 100（従来の描き方）。
fn opacity(pick: impl Fn(&Opacities) -> u8) -> u8 {
    COMPOSITE.with(|c| c.borrow().as_ref().map_or(100, |c| pick(&c.opacities)))
}

/// 半透明の部分か（背景の素材を使う描画で、不透明度が 100 未満）。
fn translucent(percent: u8) -> bool {
    percent < 100 && compositing()
}

/// 不透明にする矩形を記録する。 背景の素材を使わない描画では、何もしない。
fn mark_opaque(r: RECT) {
    COMPOSITE.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            c.opaque.push(r);
        }
    });
}

/// 部分の文字を描く。 半透明の部分は、テーマの描画で、塗った面の上に重ねる。 不透明の部分は、GDI で描き、描き終えた
/// 後にアルファを 255 にする矩形として記録する。
fn text_on<R>(area: RECT, percent: u8, f: impl FnOnce() -> R) -> R {
    let theme = if translucent(percent) {
        COMPOSITE.with(|c| c.borrow().as_ref().map_or(0, |c| c.theme))
    } else {
        0
    };
    let r = with_composited_text(theme, f);
    if !translucent(percent) {
        mark_opaque(area);
    }
    r
}

/// 面を塗る。 背景の素材を使う描画では、色と不透明度から、アルファを掛けた画素を直接書く（不透明度 100 は、アルファ
/// 255）。 画素を得られないときは、不透明に塗る。 背景の素材を使わない描画では、GDI で塗る。
fn surface(hdc: HDC, r: RECT, c: Rgb, percent: u8) {
    surface_rounded(hdc, r, c, percent, 0);
}

/// 丸い角（半径 `radius` 画素。 0 以下は直角）の面を塗る。 背景の素材を使う描画では、角の弧にかかる画素を、下の画素と、
/// 弧の被覆率で混ぜる（`ui/16.5`）。 使わない描画では、GDI の `RoundRect` で塗る（弧の縁は、平滑化されない）。
fn surface_rounded(hdc: HDC, r: RECT, c: Rgb, percent: u8, radius: i32) {
    let target = COMPOSITE.with(|cell| cell.borrow().as_ref().map(|x| (x.buffer, x.height)));
    let Some((buffer, height)) = target else {
        fill_rounded(hdc, r, c, radius);
        return;
    };
    // SAFETY: `buffer` は、描画中（`EndBufferedPaint` の前）のハンドルで、`height` は、その高さ。
    match unsafe { super::gdi::buffer_pixels(buffer, height) } {
        Some((px, row)) => {
            let area = Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            };
            if radius > 0 {
                fill_rounded_rect(px, row, area, radius, surface_pixel(c, percent));
            } else {
                fill_rect(px, row, area, surface_pixel(c, percent));
            }
        }
        None => {
            fill(hdc, r, c);
            mark_opaque(r);
            COMPOSITE.with(|cell| {
                if let Some(x) = cell.borrow_mut().as_mut() {
                    x.bits_failed = true;
                }
            });
        }
    }
}

/// `area` の内側だけに描く（`f` の間、切り取りの領域を `area` に狭める）。
fn clipped<R>(hdc: HDC, area: Rect, f: impl FnOnce() -> R) -> R {
    // SAFETY: 保存と復元を対にする。 `hdc` は、描画中のデバイス コンテキスト。
    let saved = unsafe {
        let s = SaveDC(hdc);
        IntersectClipRect(hdc, area.left, area.top, area.right, area.bottom);
        s
    };
    let r = f();
    // SAFETY: 直前の `SaveDC` の戻り値。
    unsafe { RestoreDC(hdc, saved) };
    r
}

fn win_rect(r: Rect) -> RECT {
    RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// GDI で、丸い角の矩形を塗る。 `radius` が 0 以下なら、直角。 縁の線は描かない（`NULL_PEN`。 このとき、`RoundRect` は
/// 右と下の辺を含まないため、1 画素ずつ広げる）。
fn fill_rounded(hdc: HDC, r: RECT, c: Rgb, radius: i32) {
    if radius <= 0 {
        fill(hdc, r, c);
        return;
    }
    // SAFETY: ブラシは、この関数の中で作り、削除する。 選んだ筆とブラシは、元に戻す。 既定の筆は、削除しない。
    unsafe {
        let brush = CreateSolidBrush(c.colorref());
        let old_brush = SelectObject(hdc, brush as HGDIOBJ);
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        RoundRect(
            hdc,
            r.left,
            r.top,
            r.right + 1,
            r.bottom + 1,
            2 * radius,
            2 * radius,
        );
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

fn fill(hdc: HDC, r: RECT, c: Rgb) {
    // SAFETY: ブラシは、この関数の中で作り、削除する。
    unsafe {
        let b = CreateSolidBrush(c.colorref());
        FillRect(hdc, &raw const r, b);
        DeleteObject(b as HGDIOBJ);
    }
}

/// 枠（外側の矩形から、内側へ `width` 画素）を `border` で不透明に、内側を `inner` で不透明度 `percent` で塗る。
/// `width` が 0 なら、枠はなく、全体を `inner` で塗る。 透けるのは面だけで、枠の線は不透明にする（`ui/13.14`）。
/// `radius` が 0 より大きいとき、外側と内側を、丸い角で塗る（内側の半径は、枠の太さの分だけ小さい。 `ui/16.5`）。
fn draw_box(hdc: HDC, outer: Rect, width: i32, border: Rgb, inner: Rgb, percent: u8, radius: i32) {
    let w = width.clamp(0, (outer.width().min(outer.height())) / 2);
    let inside = RECT {
        left: outer.left + w,
        top: outer.top + w,
        right: outer.right - w,
        bottom: outer.bottom - w,
    };
    if radius > 0 {
        if w > 0 {
            surface_rounded(hdc, win_rect(outer), border, 100, radius);
        }
        surface_rounded(hdc, inside, inner, percent, (radius - w).max(0));
        return;
    }
    draw_ring(hdc, outer, w, border);
    surface(hdc, inside, inner, percent);
}

/// 装飾の色を決める環境（`effective_color`）。 領域ごとに、その領域の既定の装飾の指定を使う（`config-redesign/9.5`）。
fn decor_env(app: &App, area: Area) -> DecorEnv {
    DecorEnv {
        opts: match area {
            Area::List => app.settings.ui.row,
            Area::Status => app.settings.ui.status_row_options(),
        },
        palette: app.palette,
        high_contrast: high_contrast(),
    }
}

/// 行を描く領域。 領域ごとに、書体、行の高さ、上下の余白が別（`ui/9.2`、`9.7`）。
#[derive(Clone, Copy)]
enum Area {
    /// 候補の一覧。
    List,
    /// 状態。
    Status,
}

/// 領域の書体の組。 資源がない（作れなかった）ときは `None`。
fn typeface_of(app: &App, area: Area) -> Option<&Typeface> {
    let fonts = app.fonts.as_ref()?;
    Some(match area {
        Area::List => &fonts.list,
        Area::Status => &fonts.status,
    })
}

/// 行の描画の指定。 一覧と状態は、行の高さと上下の余白が別（`ui/9.7`）。
struct LineStyle<'a> {
    /// 描く領域。
    area: Area,
    /// 選択中の行か。
    selected: bool,
    /// アイコンを引く項目（状態は `None`）。
    icon_item: Option<&'a ItemInfo>,
    /// 1 行の高さ。
    line_h: i32,
    /// 領域の上下の余白。
    vpad: i32,
    /// この行より前の行は描かない（状態の行の 1 行目を、一時の文に置き換えるとき）。
    first_line: usize,
}

/// 配置した部品を描く。 部品の幅で切り取る。
fn draw_pieces(
    app: &App,
    hdc: HDC,
    pieces: &[Piece],
    x0: i32,
    y: i32,
    style: &LineStyle<'_>,
    icon_index: Option<i32>,
) {
    let (line_h, selected) = (style.line_h, style.selected);
    let Some(typeface) = typeface_of(app, style.area) else {
        return;
    };
    for p in pieces {
        // 斜体の字形は、送り幅の外（右）へ張り出す。 切り取りを、行の高さの 5 分の 1 だけ右に広げ、最後の文字が欠けないようにする
        // （次の部品は、後から描くため、重なる部分は、次の部品の文字が上に描かれる。 要件 14.13）。
        let overhang = if p.ends_with_italic() { line_h / 5 } else { 0 };
        // SAFETY: 保存と復元を対にする。 切り取りの領域は、この部品の内側と、斜体の張り出しの分。
        let saved = unsafe {
            let s = SaveDC(hdc);
            IntersectClipRect(hdc, x0 + p.x, y, x0 + p.x + p.width + overhang, y + line_h);
            s
        };
        match &p.content {
            Content::Icon => {
                let size = app.metrics.icon_px;
                if let (Some(icons), Some(index)) = (&app.icons, icon_index) {
                    // 1 行分の中で、上下の中央に置く（`ui/11.9`）。
                    icons.draw(hdc, index, x0 + p.x, y + (line_h - size) / 2, size);
                }
            }
            Content::Text(r) => {
                let env = decor_env(app, style.area);
                let role = role_of(p.kind);
                let mut x = x0 + p.x;
                // 文字の高さの中央に、行の中の文字を置き、2 つの書体の基線を揃える。
                let baseline = y + (line_h - typeface.height()) / 2 + typeface.ascent();
                for seg in &r.segs {
                    // 可視化した記号は、規則を受けず、記号の色で、飾りなしに描く（要件 14.8）。 そのほかは、文字ごとの
                    // 装飾で描く。 選択した行では、色の指定を使わない（要件 14.7）。
                    let (font_attrs, color) = if seg.style == Style::Mark {
                        let mark = if selected {
                            app.palette.sel_fg
                        } else {
                            app.palette.mark
                        };
                        (Attrs::default(), mark)
                    } else {
                        (
                            seg.decor.attrs,
                            effective_color(seg.decor.color, role, selected, &env),
                        )
                    };
                    x += draw_runs(hdc, x, baseline, &seg.text, typeface, font_attrs, color);
                }
            }
        }
        // SAFETY: 直前の `SaveDC` の戻り値。
        unsafe { RestoreDC(hdc, saved) };
    }
}

fn paint_lines(
    app: &mut App,
    hdc: HDC,
    format: &Format,
    src: &dyn LineSource,
    area: Rect,
    style: &LineStyle<'_>,
) {
    let (line_h, vpad, icon_cell) = (style.line_h, style.vpad, app.metrics.icon_cell);
    let icon_index = match (style.icon_item, app.icons.as_mut()) {
        (Some(item), Some(icons)) if icon_cell > 0 => {
            Some(icons.index_for(&item.path, &item.name, item.flags))
        }
        _ => None,
    };
    let avail = (area.width() - 2 * app.metrics.pad / 2).max(1);
    for (i, line) in format.lines.iter().enumerate().skip(style.first_line) {
        let Some(typeface) = typeface_of(app, style.area) else {
            return;
        };
        let measure = RunMeasure { hdc, typeface };
        let env = decor_env(app, style.area);
        let pieces = layout_line(line, src, avail, icon_cell, &measure, &env);
        // 拡張子の補いが働いた選択していない行があれば、描画の後に、設定の読み込みごとに 1 回だけ警告する（要件 14.10）。
        for piece in &pieces {
            if should_warn_ext_restored(piece.restored, style.selected, &mut app.look.ext_warn) {
                app.look.ext_restored_pending = true;
            }
        }
        let y = area.top + vpad + i32::try_from(i).unwrap_or(0) * line_h;
        // 領域の外（右端）へ、はみ出して描かない（全体レビュー UIR-14）。
        let app: &App = app;
        clipped(hdc, area, || {
            draw_pieces(
                app,
                hdc,
                &pieces,
                area.left + app.metrics.pad / 2,
                y,
                style,
                icon_index,
            );
        });
    }
}

fn paint_rows(app: &mut App, hdc: HDC, l: &Layout) {
    let m = app.metrics;
    // 実行モードと引数入力モードは、入力欄の文字列が検索語でないため、一致した部分を持たない（要件 14.6）。
    app.hits.set_active(app.controller.mode() == UiMode::Normal);
    // 規則の `when.index` は、表示中の結果を求めたインデックスの名前で判定する。
    let index_name = app
        .current_rs
        .as_ref()
        .and_then(|rs| app.settings.indexes.indexes.get(rs.index))
        .map(|i| i.name.clone())
        .unwrap_or_default();
    // External Launcher モードの間は、検索結果でなく、方法の一覧を描く（`ui/3.16`）。
    let (visible, current) = match &app.method_choice {
        Some(choice) => (choice.list.visible(), choice.list.current_index()),
        None => (app.list.visible(), app.list.current_index()),
    };
    let rows = usize::from(app.rows_shown);
    if app.method_choice.is_none() && app.list.shows_no_matches() {
        let c = app.palette.dim;
        if let Some(tf) = typeface_of(app, Area::List) {
            let baseline = l.list.top + m.list_vpad + tf.ascent();
            text_on(win_rect(l.list), opacity(|o| o.list.inner), || {
                draw_runs(
                    hdc,
                    l.list.left + m.pad / 2,
                    baseline,
                    "No matches",
                    tf,
                    Attrs::default(),
                    c,
                )
            });
        }
        return;
    }
    let row_format = app.settings.row_format.clone();
    // バーを出している間は、行の領域を、バーの幅の分だけ狭める（`list-scrollbar/2.3`）。
    let row_area = super::scrollbar::list_areas(app).rows;
    // 内側の要素の角の半径と、ポインタの下の行（ハイ コントラストでは、選択と区別できないため塗らない。 `ui/16.4`、`16.5`）。
    let corner = app.settings.ui.item_corner_px(app.dpi);
    let hover = if app.settings.ui.hover_enabled() && !high_contrast() {
        app.hovered_row()
    } else {
        None
    };
    for r in 0..rows {
        let abs = visible.start + r;
        if abs >= visible.end {
            break;
        }
        let top = l.list.top + i32::try_from(r).unwrap_or(0) * m.row_h;
        let area = Rect {
            left: row_area.left,
            top,
            right: row_area.right,
            bottom: top + m.row_h,
        };
        let selected = current == Some(abs);
        // ポインタの下の、選択していない行は、薄く塗る（`ui/16.4`）。 選択した行が優先する。
        let hovered = !selected && hover == Some(abs);
        // 選択した行は、選択の色を、選択した行の不透明度で塗る（`ui/13.17`。 既定は不透明）。 ポインタの下の行も、同じ不透明度。
        let percent = opacity(|o| o.row(selected || hovered));
        if selected || hovered {
            let color = if selected {
                app.palette.sel_bg
            } else {
                app.style.hover
            };
            surface_rounded(hdc, win_rect(area), color, percent, corner);
        }
        if selected {
            // 指標の棒は、不透明に塗る。 文字とアイコンの位置は変えない（`ui/15.7`）。 端は、幅の半分の半径で丸める。
            if let Some(width) = app.settings.ui.indicator_width() {
                let bar = selection_indicator_rect(area, width, app.dpi);
                let bar_radius = if corner > 0 { bar.width() / 2 } else { 0 };
                surface_rounded(hdc, win_rect(bar), app.style.indicator, 100, bar_radius);
            }
        }
        let info = match &app.method_choice {
            Some(choice) => choice.rows.get(abs).cloned(),
            None => abs
                .checked_sub(app.rows_start)
                .and_then(|i| app.rows.get(i))
                .and_then(Clone::clone),
        };
        let Some(info) = info else { continue };
        let dir = info
            .path
            .rsplit_once('\\')
            .map_or(String::new(), |(d, _)| d.to_string());
        let (name_hits, dir_hits) = app.hits.hits(&info.name, &dir);
        let data = RowData {
            marked: app.selection.contains(&info.path),
            current: selected,
            index: index_name.clone(),
            name: info.name.clone(),
            dir,
            flags: info.flags,
            name_hits,
            dir_hits,
        };
        let style = LineStyle {
            area: Area::List,
            selected,
            // 実行ファイルを持たない方法（`open`、`cmd`）の行は、パスが空。 空のパスでは、実在しない項目の既定のアイコン
            // （フォルダー）が出るため、アイコンを出さない。
            icon_item: (!info.path.is_empty()).then_some(&info),
            line_h: m.list_line_h,
            vpad: m.list_vpad,
            first_line: 0,
        };
        // 不透明にする矩形は、丸い角にかからないよう、左右を、角の半径（文字の左右の余白まで）だけ狭める。 文字は、この中に収まる。
        let inset = corner.min(m.pad / 2);
        let text_area = RECT {
            left: area.left + inset,
            right: area.right - inset,
            ..win_rect(area)
        };
        text_on(text_area, percent, || {
            paint_lines(app, hdc, &row_format, &data, area, &style);
        });
    }
}

/// `modern` のバーのつまみを、丸い角で描く（トラックは描かない。 `list-scrollbar/4.3`）。 色は、一覧の背景に文字の色を混ぜた色
/// （静止時 35 %、ホバーとドラッグの間 60 %）。 ハイ コントラストの間は、システムの文字の色。 不透明に塗る（背景の素材の上でも識別できる。 `4.6`）。
fn paint_scrollbar(app: &App, hdc: HDC, list_bg: Rgb, list_fg: Rgb) {
    let Some(rect) = super::scrollbar::thumb_rect(app) else {
        return;
    };
    let color = if high_contrast() {
        super::gdi::sys_colors().window_text
    } else {
        let percent = if app.scroll_hot {
            THUMB_MIX_ACTIVE_PERCENT
        } else {
            THUMB_MIX_REST_PERCENT
        };
        furler_core::ui::wincolor::mix(list_bg, list_fg, percent)
    };
    surface_rounded(hdc, win_rect(rect), color, 100, rect.width() / 2);
}

/// ウィンドウ全体を描く。 `hdc` は、`BeginPaint` の DC。 子ウィンドウ（入力欄）の領域は、`WS_CLIPCHILDREN` により、描かれない。
/// 背景の素材を使う間は、アルファつきのバッファに描く（`ui/13.7`、`13.8`）。 使わない間と、バッファを作れなかったときは、
/// 従来のメモリ DC に描く。
pub fn paint_window(app: &mut App, hdc: HDC) {
    let l = app.layout;
    let (w, h) = (l.width, l.height);
    if w <= 0 || h <= 0 {
        return;
    }
    // SAFETY: バッファ、テーマ、メモリ DC は、それぞれの関数の中で作り、解放する。
    unsafe {
        if app.look.in_use != Backdrop::None && paint_composited(app, hdc, w, h) {
            return;
        }
        paint_opaque(app, hdc, w, h);
    }
}

/// 従来の描き方。 メモリ DC に描いてから、転送する（二重バッファ）。
///
/// # Safety
/// `hdc` は、`BeginPaint` の DC。
unsafe fn paint_opaque(app: &mut App, hdc: HDC, w: i32, h: i32) {
    // SAFETY: メモリ DC とビットマップは、この関数の中で作り、削除する。
    unsafe {
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        if mem.is_null() || bmp.is_null() {
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(mem);
            return;
        }
        let old_bmp = SelectObject(mem, bmp as HGDIOBJ);
        draw_content(app, mem, w, h);
        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
    }
}

/// 背景の素材を使う描き方。 アルファ 0 で消した 32 ビットのバッファに描き、塗った面だけを不透明にする。 バッファを
/// 作れなかったときは偽を返す（呼び出し側が、従来の描き方で描く）。 失敗は、`App` に記録し、描画の後に警告する。
///
/// # Safety
/// `hdc` は、`BeginPaint` の DC。
unsafe fn paint_composited(app: &mut App, hdc: HDC, w: i32, h: i32) -> bool {
    let whole = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    let params = BP_PAINTPARAMS {
        cbSize: std::mem::size_of::<BP_PAINTPARAMS>() as u32,
        dwFlags: BPPF_ERASE,
        ..Default::default()
    };
    let mut mem: HDC = std::ptr::null_mut();
    // SAFETY: 矩形と引数は、ローカル変数への参照。 成功したら、`EndBufferedPaint` を 1 回呼ぶ。
    let buffer = unsafe {
        BeginBufferedPaint(
            hdc,
            &raw const whole,
            BPBF_TOPDOWNDIB,
            &raw const params,
            &raw mut mem,
        )
    };
    if buffer == 0 || mem.is_null() {
        app.look.paint_failure.get_or_insert("BeginBufferedPaint");
        return false;
    }
    // テーマのハンドルは、描画のたびに開いて閉じる（Windows のテーマの変更の後に、古いハンドルで描かないため）。
    let name = crate::fs_path::wide("WINDOW");
    // SAFETY: このスレッドのウィンドウと、NUL で終わる名前。
    let theme = unsafe { OpenThemeData(app.hwnd, name.as_ptr()) };
    if theme == 0 {
        app.look.paint_failure.get_or_insert("OpenThemeData");
    }
    COMPOSITE.with(|c| {
        *c.borrow_mut() = Some(Composite {
            theme,
            opacities: app.look.opacities,
            buffer,
            height: h,
            opaque: Vec::new(),
            bits_failed: false,
        });
    });
    draw_content(app, mem, w, h);
    let done = COMPOSITE.with(|c| c.borrow_mut().take());
    if done.as_ref().is_some_and(|c| c.bits_failed) {
        app.look.bits_failed = true;
    }
    // SAFETY: `buffer` は、上で得た有効なハンドル。 矩形はローカル変数。 テーマは、開けたときだけ閉じる。
    unsafe {
        for r in done.map(|c| c.opaque).unwrap_or_default() {
            BufferedPaintSetAlpha(buffer, &raw const r, 255);
        }
        EndBufferedPaint(buffer, 1);
        if theme != 0 {
            CloseThemeData(theme);
        }
    }
    true
}

/// ウィンドウの中身を、`mem` に描く。 背景の素材を使う間は、区画ごとのマージンと、領域の中を、それぞれの不透明度で
/// 塗り、半透明の部分の文字を、テーマの描画で重ねる（`ui/13.14`、`13.17`）。
fn draw_content(app: &mut App, mem: HDC, w: i32, h: i32) {
    let l = app.layout;
    let (mut style, m) = (app.style, app.metrics);
    // Acrylic の上の、アクセント色の文字は、通常の文字の色にする（`ui/16.8`）。 一覧と状態の `accent`、入力ボックスのラベル。
    let list_palette_original = app.palette;
    let user = app.settings.ui.user_style();
    let (backdrop, o) = (app.look.in_use, app.look.opacities);
    // `classic` は、従来どおり（`accent` を、そのまま使う）。 `modern` だけが、文字の色にする。
    let classic = !app.settings.ui.avoids_accent_text_on_acrylic();
    style.list.accent = text_accent(
        style.list.accent,
        style.list.fg,
        backdrop,
        o.list.inner,
        user.list_accent_set() || classic,
    );
    style.status.accent = text_accent(
        style.status.accent,
        style.status.fg,
        backdrop,
        o.status.inner,
        user.status_accent_set() || classic,
    );
    style.input.label = text_accent(
        style.input.label,
        style.input.fg,
        backdrop,
        o.input.inner,
        user.label_set() || classic,
    );
    app.palette = Palette {
        accent: style.list.accent,
        ..app.palette
    };
    let corner = app.settings.ui.item_corner_px(app.dpi);
    let whole = Rect {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    if compositing() {
        // マージン: 区画ごとに、全体の背景の色を、その区画のマージンの不透明度で塗る。 領域は、この後に上から塗る。
        let s = sections(&l);
        surface(
            mem,
            win_rect(s.input),
            style.window_bg,
            opacity(|o| o.input.margin),
        );
        surface(
            mem,
            win_rect(s.list),
            style.window_bg,
            opacity(|o| o.list.margin),
        );
        surface(
            mem,
            win_rect(s.status),
            style.window_bg,
            opacity(|o| o.status.margin),
        );
    } else {
        fill(mem, win_rect(whole), style.window_bg);
    }
    // ウィンドウの枠と、入力ボックス（枠と背景）。 枠の線は不透明。 `EDIT` は、入力ボックスの内側に置かれ、同じ背景で、
    // 自分で描く（`edit_paint`）。
    draw_ring(mem, whole, m.border, style.border);
    let input_percent = opacity(|o| o.input.inner);
    draw_box(
        mem,
        l.input_box,
        m.input_border,
        style.input.border,
        style.input.bg,
        input_percent,
        corner,
    );
    // 入力ボックスの下端のフォーカスの線（`ui/16.6`）。 入力欄は常にフォーカスを持つため、常に描く。 ハイ コントラストでは描かない。
    if app.settings.ui.focus_line_enabled() && !high_contrast() {
        let line = focus_line_rect(l.input_box, corner, app.dpi);
        if line.width() > 0 {
            surface(mem, win_rect(line), style.input.focus, 100);
        }
    }
    // 一覧と状態は、領域ごとの背景で塗る。
    let list_percent = opacity(|o| o.list.inner);
    let status_percent = opacity(|o| o.status.inner);
    surface(mem, win_rect(l.list), style.list.bg, list_percent);
    if l.status.height() > 0 {
        surface(mem, win_rect(l.status), style.status.bg, status_percent);
    }
    if let (Some(label), Some(decor), Some(fonts)) =
        (app.label_text(), app.label_decor(), app.fonts.as_ref())
    {
        // 入力欄の文字（`EDIT`。 上端から描く）と、基線を揃える。
        let baseline = l.edit.top + fonts.input.ascent();
        let (text, face) = (safe_label(&label), &fonts.input);
        // 色の指定がなければ `[ui.input.colors] label`。 `Args:` と `Run:` は別の装飾（要件 14.12）。
        let color = label_color(
            decor.color,
            style.input.label,
            &app.palette,
            high_contrast(),
        );
        text_on(win_rect(l.label), input_percent, || {
            // 長いラベルは、ラベルの領域で切り取る（入力欄や、ウィンドウの外へ、はみ出さない）。
            clipped(mem, l.label, || {
                draw_runs(mem, l.label.left, baseline, &text, face, decor.attrs, color)
            })
        });
    }
    paint_rows(app, mem, &l);
    paint_scrollbar(app, mem, style.list.bg, style.list.fg);
    let info = app.status_info();
    let status_format = app.settings.status_format.clone();
    app.palette = style.status;
    let status_style = LineStyle {
        area: Area::Status,
        selected: false,
        icon_item: None,
        line_h: app.metrics.status_line_h,
        vpad: app.metrics.status_vpad,
        first_line: usize::from(app.status_message().is_some()),
    };
    // 状態の領域が非表示（高さ 0）のとき、描かない（`ui/9.17`）。 一時の文があるときは、非表示の設定でも、領域がある。
    if l.status.height() > 0 {
        text_on(win_rect(l.status), status_percent, || {
            // 非表示の設定で開いた領域は、一時の文の 1 行だけのため、書式の行は描かない。
            if app.metrics.status_h > 0 {
                paint_lines(app, mem, &status_format, &info, l.status, &status_style);
            }
            paint_status_message(app, mem, l.status);
        });
    }
    app.palette = list_palette_original;
}

/// 状態の行の 1 行目に、一時の文を全幅で描く（`ui/5.10`）。 文がなければ、何も描かない。
fn paint_status_message(app: &App, hdc: HDC, area: Rect) {
    let (Some(message), Some(tf)) = (app.status_message(), typeface_of(app, Area::Status)) else {
        return;
    };
    let color = if message.alert {
        app.palette.mark
    } else {
        app.palette.fg
    };
    let top = area.top + app.metrics.status_vpad;
    let baseline = top + (app.metrics.status_line_h - tf.height()) / 2 + tf.ascent();
    // 長い文は、領域で切り取る（ウィンドウの外へ、はみ出さない）。
    clipped(hdc, area, || {
        draw_runs(
            hdc,
            area.left + app.metrics.pad / 2,
            baseline,
            message.text,
            tf,
            Attrs::default(),
            color,
        )
    });
}

/// 枠だけ（外側の矩形から、内側へ `width` 画素の 4 辺）を不透明に描き、内側は塗らない。
fn draw_ring(hdc: HDC, outer: Rect, width: i32, border: Rgb) {
    let w = width.clamp(0, (outer.width().min(outer.height())) / 2);
    if w == 0 {
        return;
    }
    let edges = [
        Rect {
            bottom: outer.top + w,
            ..outer
        },
        Rect {
            top: outer.bottom - w,
            ..outer
        },
        Rect {
            right: outer.left + w,
            ..outer
        },
        Rect {
            left: outer.right - w,
            ..outer
        },
    ];
    for e in edges {
        surface(hdc, win_rect(e), border, 100);
    }
}

/// ラベルの文字列を、可視化を通した表示にする（引数入力モードの対象の名前は、ファイル名）。
#[must_use]
pub fn safe_label(label: &str) -> String {
    furler_core::ui::safe_text::render_dir(label).text()
}
