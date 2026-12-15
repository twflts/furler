//! ウィンドウの位置（`ui/1.3`）と、寸法と配置の計算（`ui/9.7`、`9.8`、`9.12`、`9.13`、`11.2`〜`11.10`）。
//!
//! 位置は、作業領域とウィンドウの大きさから求める。 寸法と配置は、余白、枠の太さ、領域ごとの文字の高さ、行数、
//! アイコンの大きさ、行と入力欄の高さの指定、DPI から求める。

/// 矩形（画素）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    /// 左端。
    pub left: i32,
    /// 上端。
    pub top: i32,
    /// 右端（含まない）。
    pub right: i32,
    /// 下端（含まない）。
    pub bottom: i32,
}

impl Rect {
    /// 幅。
    #[must_use]
    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    /// 高さ。
    #[must_use]
    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
}

/// 幅の下限（96 DPI の画素）。
pub const MIN_WIDTH_96DPI: i32 = 640;
/// 幅の上限（96 DPI の画素）。
pub const MAX_WIDTH_96DPI: i32 = 1_100;

/// ウィンドウの幅。 作業領域の幅の 50% を、DPI 換算の 640〜1,100 画素に収める。 作業領域より広くしない。
#[must_use]
pub fn window_width(work_width: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { 96 } else { i64::from(dpi) };
    let scale = |v: i32| i32::try_from(i64::from(v) * dpi / 96).unwrap_or(i32::MAX);
    let wanted = (work_width / 2).clamp(scale(MIN_WIDTH_96DPI), scale(MAX_WIDTH_96DPI));
    wanted.min(work_width.max(1))
}

/// 配置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// 左端。
    pub x: i32,
    /// 上端。
    pub y: i32,
    /// 幅。
    pub width: i32,
    /// 高さ。
    pub height: i32,
}

/// 位置を求める。 水平方向は中央、上端は作業領域の上端から高さの 20%。 作業領域をはみ出す場合は、収まるように補正する
/// （下にはみ出すときは上へ、それでも収まらなければ上端に揃える。 作業領域より大きいときは、作業領域に縮める）。
#[must_use]
pub fn place_window(work: Rect, width: i32, height: i32) -> Placement {
    let width = width.clamp(1, work.width().max(1));
    let height = height.clamp(1, work.height().max(1));
    let x = (work.left + (work.width() - width) / 2)
        .clamp(work.left, (work.right - width).max(work.left));
    let wanted_y = work.top + work.height() / 5;
    let y = wanted_y.min(work.bottom - height).max(work.top);
    Placement {
        x,
        y,
        width,
        height,
    }
}

/// 大きさの指定（`ui/11.1`、`11.6`、`11.7`）。 値は 96 DPI の画素。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeSpec {
    /// 書体（とアイコン）から求める。
    #[default]
    Auto,
    /// 画素の値。
    Px(i32),
}

/// アイコンの標準の大きさ（96 DPI の画素。 `ui/11.2`）。 昇順。
pub const ICON_STANDARD_SIZES: [i32; 7] = [16, 20, 24, 32, 40, 48, 64];

/// アイコンを描く大きさ（画素。 `ui/11.2`、`11.3`）。 表示しないときは 0。
///
/// 自動では、DPI で拡大した標準の大きさのうち、候補の一覧の文字の高さ `text_h` 以下で最も大きいものと、
/// DPI で拡大した最小の大きさ `min_px` の、大きい方にする。 値の指定は、DPI で拡大するだけで、最小の大きさをかけない。
#[must_use]
pub fn icon_px(shown: bool, spec: SizeSpec, min_px: i32, text_h: i32, dpi: u32) -> i32 {
    if !shown {
        return 0;
    }
    match spec {
        SizeSpec::Px(v) => scale(v, dpi),
        SizeSpec::Auto => ICON_STANDARD_SIZES
            .iter()
            .map(|&v| scale(v, dpi))
            .filter(|&v| v <= text_h)
            .max()
            .unwrap_or(0)
            .max(scale(min_px, dpi)),
    }
}

/// 余白と枠の太さ（96 DPI の画素）。 表示するモニターの DPI に合わせて拡大する（`ui/9.7`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spacing {
    /// ウィンドウの縁から中身まで。 枠の太さを含む。
    pub window_padding: i32,
    /// ウィンドウの枠の太さ。 0 は枠なし。
    pub border_width: i32,
    /// 入力ボックスの枠の太さ（`ui/13`。 `modern` は、ウィンドウの枠を描かず、入力ボックスの枠を描く）。
    pub input_border_width: i32,
    /// 入力ボックス、一覧、状態の間。
    pub gap: i32,
    /// 入力ボックスの内側の左右。 枠から文字まで。
    pub input_padding_x: i32,
    /// 入力ボックスの内側の上下。
    pub input_padding_y: i32,
    /// 候補 1 件の上下の余白。
    pub list_row_padding: i32,
    /// 一覧の 1 行の、文字の高さに足す高さ。
    pub list_line_spacing: i32,
    /// 状態の上下の余白。
    pub status_row_padding: i32,
    /// 状態の 1 行の、文字の高さに足す高さ。
    pub status_line_spacing: i32,
    /// ラベルと入力欄の文字の間隔（`ui/9.16`）。
    pub input_label_gap: i32,
    /// 状態の領域を表示するか（`ui/9.17`）。
    pub status_visible: bool,
    /// 候補 1 件の高さ（`ui/11.5`、`11.6`）。
    pub list_row_height: SizeSpec,
    /// 入力ボックスの高さ（枠を含む。 `ui/11.7`）。
    pub input_height: SizeSpec,
}

impl Default for Spacing {
    /// 従来の固定の寸法（`ui/9.12`）。
    fn default() -> Self {
        Self {
            window_padding: 8,
            border_width: 1,
            input_border_width: 1,
            gap: 4,
            input_padding_x: 6,
            input_padding_y: 6,
            list_row_padding: 3,
            list_line_spacing: 6,
            status_row_padding: 3,
            status_line_spacing: 6,
            input_label_gap: 8,
            status_visible: true,
            list_row_height: SizeSpec::Auto,
            input_height: SizeSpec::Auto,
        }
    }
}

/// 領域ごとの文字の高さ（画素）。 領域の書体の組の、上端から基線までの最大と、基線から下端までの最大の和
/// （2 つの書体を使う行で、基線を揃えても、字を切らない。 `ui/9.13`）。 測定は `furler-win` が行う。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextHeights {
    /// 入力欄。
    pub input: i32,
    /// 候補の一覧。
    pub list: i32,
    /// 状態。
    pub status: i32,
}

/// 寸法（画素）。 DPI を掛けた後の値。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    /// 中身の左端と上端の、ウィンドウの縁からの距離。 下端と右端も同じ。
    pub pad: i32,
    /// ウィンドウの枠の太さ。 0 は枠なし。
    pub border: i32,
    /// 入力ボックスの枠の太さ。 0 は枠なし。
    pub input_border: i32,
    /// 部品の間隔。
    pub gap: i32,
    /// 入力ボックスの高さ（枠を含む）。
    pub input_box_h: i32,
    /// 入力ボックスの左右の、枠の外側から文字までの距離（枠と余白）。
    pub input_inset_x: i32,
    /// ラベルと入力欄の文字の間隔。 ラベルがあるときだけ、入力欄の左端に足す。
    pub input_label_gap: i32,
    /// 入力欄の文字の高さ。
    pub input_text_h: i32,
    /// 一覧の 1 行の高さ。 文字とアイコンは、この中で上下の中央に置く（`ui/11.9`）。
    pub list_line_h: i32,
    /// 一覧の候補の上下の余白。
    pub list_vpad: i32,
    /// 候補 1 件の高さ。
    pub row_h: i32,
    /// 状態の 1 行の高さ。
    pub status_line_h: i32,
    /// 状態の上下の余白。
    pub status_vpad: i32,
    /// 状態の領域の高さ。 非表示のとき 0。
    pub status_h: i32,
    /// 一覧と状態の間隔。 状態が非表示のとき 0（間隔も除く。 `ui/9.17`）。
    pub status_gap: i32,
    /// アイコンの領域の幅（アイコンと、後ろの余白）。 アイコンを表示しないときは 0。
    pub icon_cell: i32,
    /// アイコンを描く大きさ。 表示しないときは 0。
    pub icon_px: i32,
    /// 入力欄の下の 1 行（エラー、実行の表示）の高さ。 アイコンを置かないため、行の高さの指定の影響を受けない。
    pub message_line_h: i32,
    /// 行の高さの指定が、要る高さより小さく、切り上げた（`ui/11.8`）。
    pub row_height_raised: bool,
    /// 入力欄の高さの指定が、要る高さより小さく、切り上げた（`ui/11.8`）。
    pub input_height_raised: bool,
}

/// 書体の字形（通常、太字、斜体を使うなら斜体と太字の斜体）ごとの、上端から基線までと基線から下端まで（`tmAscent`、`tmDescent`）から、
/// 行の高さのもとになる、上の高さと下の高さを求める（`ui/9.13`、`14.13`）。 それぞれの最大にし、指定した文字の高さ
/// （`text_height`）と最小の高さ（8 画素）に足りないときは、下に足す。 下線と取り消し線は、寸法を変えないため、含めない。
#[must_use]
pub fn face_cell_extent(cells: &[(i32, i32)], text_height: i32) -> (i32, i32) {
    let ascent = cells.iter().map(|c| c.0).max().unwrap_or(0);
    let descent = cells.iter().map(|c| c.1).max().unwrap_or(0);
    (ascent, descent.max(text_height.abs().max(8) - ascent))
}

/// 96 DPI の画素を、DPI に合わせて拡大する（小数点以下は切り捨てる）。
/// 96 DPI の画素を、モニターの DPI に合わせて拡大する（切り捨て）。
#[must_use]
pub fn scale(px: i32, dpi: u32) -> i32 {
    let v = i64::from(px) * i64::from(dpi.max(1)) / 96;
    i32::try_from(v).unwrap_or(i32::MAX)
}

/// 選択した行の、左端の指標の棒の矩形（`ui/15.7`）。
///
/// 幅は、`width_px`（96 DPI の画素）を DPI に合わせて拡大し、1 以上、行の幅の 1/4 以下にする。 高さは、行の高さの 2/3（四捨五入）で、
/// 行の上下の中央に置く。 左端は、行の左端である。 行が空（幅または高さが 0 以下）のときは、空の矩形を返す。
#[must_use]
pub fn selection_indicator_rect(row: Rect, width_px: u8, dpi: u32) -> Rect {
    let (row_w, row_h) = (row.width(), row.height());
    if row_w <= 0 || row_h <= 0 {
        return Rect {
            left: row.left,
            top: row.top,
            right: row.left,
            bottom: row.top,
        };
    }
    let width = scale(i32::from(width_px), dpi)
        .max(1)
        .min((row_w / 4).max(1));
    let height = ((row_h * 2 + 1) / 3).max(1);
    let top = row.top + (row_h - height) / 2;
    Rect {
        left: row.left,
        top,
        right: row.left + width,
        bottom: top + height,
    }
}

/// 一覧の中の点 `(x, y)` が、一覧の上から何行目（0 から）かを求める。 一覧の外、または行の高さが 0 以下のとき `None`
/// （クリックとポインタの下の行の判定。 `ui/16.4`）。 行が実際にあるかは、呼び出し側が調べる。
#[must_use]
pub fn row_at(list: Rect, row_h: i32, x: i32, y: i32) -> Option<usize> {
    if row_h <= 0 || x < list.left || x >= list.right || y < list.top || y >= list.bottom {
        return None;
    }
    usize::try_from((y - list.top) / row_h).ok()
}

/// 入力ボックスの下端のフォーカスの線の矩形（`ui/16.6`）。 太さは、2（96 DPI の画素）を DPI に合わせて拡大し（1 以上）、
/// 入力ボックスの高さの半分以下にする。 左右は、角の半径の分だけ内側にする（角の弧に重ねない）。 下端は、入力ボックスの下端である。
/// 入力ボックスが空、または線を置く幅がないとき、空の矩形を返す。
#[must_use]
pub fn focus_line_rect(input_box: Rect, corner_radius: i32, dpi: u32) -> Rect {
    let empty = Rect {
        left: input_box.left,
        top: input_box.bottom,
        right: input_box.left,
        bottom: input_box.bottom,
    };
    let (w, h) = (input_box.width(), input_box.height());
    let inset = corner_radius.max(0);
    if w <= 2 * inset || h <= 0 {
        return empty;
    }
    let thickness = scale(2, dpi).max(1).min((h / 2).max(1));
    Rect {
        left: input_box.left + inset,
        top: input_box.bottom - thickness,
        right: input_box.right - inset,
        bottom: input_box.bottom,
    }
}

fn lines_height(lines: u32, line_h: i32, vpad: i32) -> i32 {
    i32::try_from(lines)
        .unwrap_or(i32::MAX)
        .saturating_mul(line_h)
        .saturating_add(vpad.saturating_mul(2))
}

/// 候補の一覧の、1 行分の高さ、上下の余白、候補 1 件の高さ、切り上げの有無（`ui/11.5`、`11.6`、`11.8`）。
struct ListRows {
    line_h: i32,
    vpad: i32,
    row_h: i32,
    raised: bool,
}

/// 候補の一覧の行の寸法を求める。 `lines` は、候補 1 件の行数（1 以上）。
fn list_rows(sp: &Spacing, text_h: i32, icon_px: i32, lines: u32, dpi: u32) -> ListRows {
    match sp.list_row_height {
        SizeSpec::Auto => {
            // アイコンが文字より大きくても、行間の範囲に収まるなら、従来の行の高さのまま（`ui/11.10`）。
            let line_h = text_h
                .saturating_add(scale(sp.list_line_spacing, dpi))
                .max(icon_px);
            let vpad = scale(sp.list_row_padding, dpi);
            ListRows {
                line_h,
                vpad,
                row_h: lines_height(lines, line_h, vpad),
                raised: false,
            }
        }
        SizeSpec::Px(v) => {
            let n = i32::try_from(lines).unwrap_or(i32::MAX).max(1);
            let need = n.saturating_mul(text_h.max(icon_px));
            let wanted = scale(v, dpi);
            let row_h = wanted.max(need);
            let line_h = row_h / n;
            ListRows {
                line_h,
                vpad: (row_h - n.saturating_mul(line_h)) / 2,
                row_h,
                raised: wanted < need,
            }
        }
    }
}

/// 寸法を求める（`ui/9.7`、`9.8`、`9.12`、`11.5`〜`11.8`）。 `icon_px` は、アイコンを描く大きさ（表示しないときは 0。
/// [`icon_px`] で求める）。
#[must_use]
pub fn metrics(
    sp: &Spacing,
    heights: &TextHeights,
    dpi: u32,
    row_lines: u32,
    status_lines: u32,
    icon_px: i32,
) -> Metrics {
    let s = |v: i32| scale(v, dpi);
    let list = list_rows(sp, heights.list, icon_px, row_lines.max(1), dpi);
    let (input_box_h, input_height_raised) = match sp.input_height {
        // 上下の余白と枠は、合計を拡大する（個別に切り捨てると、従来の寸法と 1 画素ずれる）。
        SizeSpec::Auto => (
            heights.input.saturating_add(s(sp
                .input_border_width
                .saturating_add(sp.input_padding_y)
                .saturating_mul(2))),
            false,
        ),
        // 上下の余白は、指定の高さから文字と枠を除いた残り。 入力欄は、配置で上下の中央に置く（`ui/11.7`）。
        SizeSpec::Px(v) => {
            let need = heights
                .input
                .saturating_add(s(sp.input_border_width.saturating_mul(2)));
            let wanted = s(v);
            (wanted.max(need), wanted < need)
        }
    };
    let status_line_h = heights.status.saturating_add(s(sp.status_line_spacing));
    let status_vpad = s(sp.status_row_padding);
    let pad = s(sp.window_padding).max(s(sp.border_width));
    let border = s(sp.border_width);
    Metrics {
        pad,
        border,
        input_border: s(sp.input_border_width),
        gap: s(sp.gap),
        input_box_h,
        input_inset_x: s(sp.input_border_width.saturating_add(sp.input_padding_x)),
        input_label_gap: s(sp.input_label_gap),
        input_text_h: heights.input,
        list_line_h: list.line_h,
        list_vpad: list.vpad,
        row_h: list.row_h,
        status_line_h,
        status_vpad,
        status_h: if sp.status_visible {
            lines_height(status_lines.max(1), status_line_h, status_vpad)
        } else {
            0
        },
        status_gap: if sp.status_visible { s(sp.gap) } else { 0 },
        icon_cell: if icon_px > 0 {
            icon_px.saturating_add(s(6))
        } else {
            0
        },
        icon_px,
        message_line_h: heights.list.saturating_add(s(sp.list_line_spacing)),
        row_height_raised: list.raised,
        input_height_raised,
    }
}

/// 子の領域の配置（画素。 ウィンドウの左上が原点）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// ウィンドウの幅。
    pub width: i32,
    /// ウィンドウの高さ。
    pub height: i32,
    /// 入力ボックス（枠と背景の領域）。
    pub input_box: Rect,
    /// ラベル（`Run:`、`Args:`）の領域。 入力ボックスの内側の左。
    pub label: Rect,
    /// 入力欄。 入力ボックスの内側で、上下の中央。
    pub edit: Rect,
    /// 入力欄の下の 1 行（エラー、実行の表示。 ないときは高さ 0）。
    pub err: Rect,
    /// 候補の一覧。
    pub list: Rect,
    /// 状態の領域。
    pub status: Rect,
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x.saturating_add(w),
        bottom: y.saturating_add(h),
    }
}

impl Layout {
    /// クライアント座標の点が、ウィンドウの移動のためにつかめる領域か（`ui/10.2`、`10.3`）。 入力ボックス、入力欄の下の 1 行
    /// （あるとき）、候補の一覧、状態の領域は、つかめない。 それ以外（枠、余白、部品の間）は、つかめる。
    #[must_use]
    pub fn is_drag_area(&self, x: i32, y: i32) -> bool {
        let inside = |r: &Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        !(inside(&self.input_box)
            || inside(&self.err)
            || inside(&self.list)
            || inside(&self.status))
    }
}

/// 配置を求める（`ui/9.8`）。 `label_w` は、ラベルの幅（ないときは 0。 内幅の半分を超える分は、切り詰める）、`rows` は一覧の行数、
/// `message_line` は、入力欄の下の 1 行を出すか。
#[must_use]
pub fn compute_layout(
    m: &Metrics,
    width: i32,
    label_w: i32,
    rows: u32,
    message_line: bool,
) -> Layout {
    let inner = width.saturating_sub(m.pad.saturating_mul(2)).max(1);
    // ラベルの幅は、内幅の半分までにする。 超えると、入力欄がウィンドウの外へ押し出され、幅 1 画素になる（全体レビュー
    // UIR-03）。 描画は、ラベルの領域で切り取る。
    let label_w = label_w.min(inner / 2);
    let mut y = m.pad;
    let input_box = rect(m.pad, y, inner, m.input_box_h);
    let label_left = input_box.left.saturating_add(m.input_inset_x);
    let label = rect(label_left, y, label_w, m.input_box_h);
    // 入力欄の文字と、ラベルの間隔（`ui/9.16`）。 ラベルがないとき（幅 0）は、従来と同じ。
    let label_gap = if label_w > 0 { m.input_label_gap } else { 0 };
    let edit_left = label_left.saturating_add(label_w).saturating_add(label_gap);
    let edit_w = input_box
        .right
        .saturating_sub(m.input_inset_x)
        .saturating_sub(edit_left)
        .max(1);
    let edit_top = y.saturating_add(m.input_box_h.saturating_sub(m.input_text_h) / 2);
    let edit = rect(edit_left, edit_top, edit_w, m.input_text_h);
    y = input_box.bottom.saturating_add(m.gap);
    let err_h = if message_line { m.message_line_h } else { 0 };
    let err = rect(m.pad, y, inner, err_h);
    y = y.saturating_add(err_h);
    let list_h = i32::try_from(rows)
        .unwrap_or(i32::MAX)
        .saturating_mul(m.row_h);
    let list = rect(m.pad, y, inner, list_h);
    y = y.saturating_add(list_h).saturating_add(m.status_gap);
    let status = rect(m.pad, y, inner, m.status_h);
    y = y.saturating_add(m.status_h).saturating_add(m.pad);
    Layout {
        width,
        height: y,
        input_box,
        label,
        edit,
        err,
        list,
        status,
    }
}

/// 背景の塗り分けの区画（`ui/13.14`）。 クライアント領域を、上から 3 つに、幅いっぱいで分ける。 区画は、領域と、
/// そのまわりのマージン（外周の余白と、部品の間隔の半分）を含む。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sections {
    /// 入力欄の区画（上端から、入力ボックスの下の間隔の上半分まで）。
    pub input: Rect,
    /// 一覧の区画（入力欄の下の 1 行を含む）。 状態の行がないときは、下端まで。
    pub list: Rect,
    /// 状態の行の区画。 状態の行がないときは、下端の高さ 0 の矩形。
    pub status: Rect,
}

/// 配置から、塗り分けの区画を求める（`ui/13.14`）。 部品の間隔は、上の区画が上半分（切り捨て）を、下の区画が残りを
/// 受け持つ。 配置は変えない（`ui/13.16`）。
#[must_use]
pub fn sections(l: &Layout) -> Sections {
    let full = |top: i32, bottom: i32| Rect {
        left: 0,
        top,
        right: l.width,
        bottom,
    };
    // 一覧の区画の上端は、入力欄の下の 1 行（ないときは高さ 0 で、一覧の上端と同じ位置）の上端。
    let list_top = l.err.top;
    let input_end = l
        .input_box
        .bottom
        .saturating_add(list_top.saturating_sub(l.input_box.bottom) / 2);
    let status_shown = l.status.bottom > l.status.top;
    let list_end = if status_shown {
        l.list
            .bottom
            .saturating_add(l.status.top.saturating_sub(l.list.bottom) / 2)
    } else {
        l.height
    };
    Sections {
        input: full(0, input_end),
        list: full(input_end, list_end),
        status: full(list_end, l.height),
    }
}

#[cfg(test)]
mod tests {
    /// 字形ごとの高さは、上と下のそれぞれの最大にする。 斜体を使わない（通常と太字だけ）なら、従来（通常、太字、下線）と同じ値。
    #[test]
    fn ui_14_13_face_cell_extent_takes_the_maximum_of_each_side() {
        // 従来: 通常、太字、下線の 3 つ。 下線のフォントは、通常と寸法が同じ。
        let normal = (12, 4);
        let bold = (13, 3);
        assert_eq!(face_cell_extent(&[normal, bold, normal], 16), (13, 4));
        assert_eq!(face_cell_extent(&[normal, bold], 16), (13, 4));
        // 斜体を足すと、その字形の寸法も含める（上の最大、下の最大が、別の字形から来てもよい）。
        let italic = (12, 6);
        let bold_italic = (14, 5);
        assert_eq!(
            face_cell_extent(&[normal, bold, italic, bold_italic], 16),
            (14, 6)
        );
        assert_eq!(face_cell_extent(&[normal, bold, italic], 16), (13, 6));
    }

    /// 指定した文字の高さと最小の高さ（8 画素）に足りないときは、下に足す。
    #[test]
    fn ui_14_13_face_cell_extent_pads_the_descent_to_the_text_height() {
        assert_eq!(face_cell_extent(&[(10, 2)], 20), (10, 10));
        assert_eq!(
            face_cell_extent(&[(10, 2)], -20),
            (10, 10),
            "height is a magnitude"
        );
        assert_eq!(face_cell_extent(&[(3, 1)], 4), (3, 5), "the minimum is 8");
        assert_eq!(
            face_cell_extent(&[(10, 5)], 12),
            (10, 5),
            "no padding when it already fits"
        );
        assert_eq!(face_cell_extent(&[], 0), (0, 8), "no cells");
    }

    use super::*;

    #[test]
    fn ui_10_2_only_the_frame_padding_and_gaps_can_be_grabbed() {
        let m = metrics(
            &Spacing::default(),
            &TextHeights {
                input: 30,
                list: 30,
                status: 30,
            },
            96,
            1,
            1,
            16,
        );
        let l = compute_layout(&m, 640, 0, 10, true);
        // 部品の領域は、つかめない（四隅と中央、端の 1 画素内側）
        for r in [l.input_box, l.err, l.list, l.status] {
            for (x, y) in [
                (r.left, r.top),
                (r.right - 1, r.bottom - 1),
                ((r.left + r.right) / 2, (r.top + r.bottom) / 2),
            ] {
                assert!(!l.is_drag_area(x, y), "{r:?} {x},{y}");
            }
            // 領域の 1 画素外側は、つかめる（左右）
            assert!(l.is_drag_area(r.left - 1, (r.top + r.bottom) / 2), "{r:?}");
            assert!(l.is_drag_area(r.right, (r.top + r.bottom) / 2), "{r:?}");
        }
        // ウィンドウの枠、余白、部品の間
        assert!(l.is_drag_area(0, 0));
        assert!(l.is_drag_area(l.width - 1, l.height - 1));
        assert!(l.is_drag_area(l.width / 2, l.input_box.bottom));
        assert!(l.is_drag_area(l.width / 2, l.list.bottom));
    }

    /// 全体レビュー UIR-03: ラベルが長くても、入力欄は、ウィンドウの内側に残る（ラベルの幅は、内幅の半分まで）。
    #[test]
    fn ui_9_16_a_long_label_cannot_push_the_edit_out_of_the_window() {
        let m = metrics(
            &Spacing::default(),
            &TextHeights {
                input: 30,
                list: 30,
                status: 30,
            },
            96,
            1,
            1,
            16,
        );
        for label_w in [0, 100, 300, 700, 5_000] {
            let l = compute_layout(&m, 640, label_w, 10, true);
            assert!(
                l.edit.left < l.input_box.right && l.edit.right <= l.input_box.right,
                "label_w={label_w}: edit={:?} box={:?}",
                l.edit,
                l.input_box
            );
            assert!(l.edit.width() >= 100, "label_w={label_w}: 入力欄の幅が狭い");
            assert!(l.label.right <= l.input_box.right, "label_w={label_w}");
        }
        // 収まるラベルは、そのまま（従来と同じ）。
        let l = compute_layout(&m, 640, 100, 10, true);
        assert_eq!(l.label.width(), 100);
    }

    #[test]
    fn ui_10_2_an_empty_message_line_takes_no_area_and_the_gap_stays_grabbable() {
        let m = metrics(
            &Spacing::default(),
            &TextHeights {
                input: 30,
                list: 30,
                status: 30,
            },
            96,
            1,
            1,
            16,
        );
        let l = compute_layout(&m, 640, 0, 10, false);
        assert_eq!(l.err.height(), 0);
        // 入力ボックスと一覧の間（gap）は、つかめる。 高さ 0 の `err` が、一覧の上端の行を、つかめる領域にしない
        assert!(l.is_drag_area(l.width / 2, l.input_box.bottom));
        assert!(!l.is_drag_area(l.width / 2, l.list.top));
    }

    fn r(l: i32, t: i32, rr: i32, b: i32) -> Rect {
        Rect {
            left: l,
            top: t,
            right: rr,
            bottom: b,
        }
    }

    #[test]
    fn ui_1_3_width_is_half_the_work_area_within_the_dpi_scaled_limits() {
        assert_eq!(window_width(1_920, 96), 960);
        assert_eq!(window_width(3_840, 96), 1_100);
        assert_eq!(window_width(1_000, 96), 640);
        assert_eq!(
            window_width(3_840, 192),
            1_920,
            "上限の 1,100 は 192 DPI で 2,200。 50% が優先"
        );
        assert_eq!(window_width(6_000, 192), 2_200);
        assert_eq!(
            window_width(1_000, 192),
            1_000,
            "下限の 640 は 192 DPI で 1,280。 作業領域の 1,000 に収める"
        );
        assert_eq!(window_width(500, 96), 500, "作業領域より広くしない");
        assert_eq!(window_width(0, 96), 1);
        assert_eq!(window_width(1_920, 0), 960, "DPI が 0 でも異常終了しない");
    }

    #[test]
    fn ui_1_3_centered_horizontally_and_a_fifth_down_from_the_top() {
        let p = place_window(r(0, 0, 1_920, 1_040), 960, 400);
        assert_eq!(
            p,
            Placement {
                x: 480,
                y: 208,
                width: 960,
                height: 400
            }
        );
    }

    #[test]
    fn ui_1_3_a_secondary_monitor_with_a_negative_origin_is_handled() {
        let p = place_window(r(-1_920, 0, 0, 1_080), 960, 400);
        assert_eq!((p.x, p.y), (-1_440, 216));
        let p = place_window(r(1_920, 100, 3_840, 1_180), 960, 400);
        assert_eq!((p.x, p.y), (2_400, 316));
    }

    #[test]
    fn ui_1_3_a_window_that_would_overflow_the_bottom_is_moved_up() {
        let p = place_window(r(0, 0, 1_920, 600), 960, 450);
        assert_eq!(p.y, 120, "収まる場合は、20% の位置");
        let p = place_window(r(0, 0, 1_920, 600), 960, 550);
        assert_eq!(p.y, 50, "20% は 120 だが、下にはみ出すため、収まる位置へ");
        let p = place_window(r(0, 0, 1_920, 400), 960, 400);
        assert_eq!(p.y, 0);
    }

    #[test]
    fn ui_1_3_a_window_larger_than_the_work_area_is_shrunk_to_it() {
        let p = place_window(r(0, 0, 800, 500), 1_000, 700);
        assert_eq!(
            p,
            Placement {
                x: 0,
                y: 0,
                width: 800,
                height: 500
            }
        );
        let p = place_window(r(10, 20, 10, 20), 100, 100);
        assert_eq!(
            (p.width, p.height),
            (1, 1),
            "空の作業領域でも異常終了しない"
        );
    }

    /// 従来の寸法と配置の計算（`furler-win` の `compute_metrics` と `compute_layout`）。 既定の設定で一致することの基準。
    struct Old {
        pad: i32,
        edit_h: i32,
        line_h: i32,
        vpad: i32,
        row_h: i32,
        status_h: i32,
        icon_cell: i32,
    }

    fn old_metrics(text_h: i32, dpi: u32, row_lines: i32, status_lines: i32, icon_px: i32) -> Old {
        let line_h = text_h + scale(6, dpi);
        let vpad = scale(3, dpi);
        Old {
            pad: scale(8, dpi),
            edit_h: text_h + scale(14, dpi),
            line_h,
            vpad,
            row_h: row_lines * line_h + 2 * vpad,
            status_h: status_lines * line_h + 2 * vpad,
            icon_cell: if icon_px > 0 {
                icon_px + scale(6, dpi)
            } else {
                0
            },
        }
    }

    const DPIS: [u32; 9] = [96, 120, 144, 168, 192, 216, 240, 288, 384];

    /// 既定の設定（外観、行と入力欄の高さ、アイコンの大きさ）で、従来の寸法と配置になる（`ui/9.12`、`11.10`）。
    /// 文字の高さは、書体と同じく DPI で拡大した値にする。
    #[test]
    fn ui_9_12_ui_11_10_default_spacing_reproduces_the_previous_fixed_metrics_and_layout() {
        for dpi in DPIS {
            for text_96 in [13, 16, 20, 31] {
                let text_h = scale(text_96, dpi);
                for (row_lines, status_lines, icons_shown, rows, msg) in [
                    (1, 1, true, 10, false),
                    (2, 1, false, 30, true),
                    (3, 2, true, 1, true),
                ] {
                    let icon_px = icon_px(icons_shown, SizeSpec::Auto, 16, text_h, dpi);
                    let o = old_metrics(text_h, dpi, row_lines, status_lines, icon_px);
                    let h = TextHeights {
                        input: text_h,
                        list: text_h,
                        status: text_h,
                    };
                    let m = metrics(
                        &Spacing::default(),
                        &h,
                        dpi,
                        row_lines as u32,
                        status_lines as u32,
                        icon_px,
                    );
                    let label =
                        format!("dpi={dpi} text_h={text_h} lines={row_lines}/{status_lines}");
                    assert_eq!(m.pad, o.pad, "{label}");
                    assert_eq!(m.input_box_h, o.edit_h, "{label}");
                    assert_eq!(
                        (m.list_line_h, m.status_line_h),
                        (o.line_h, o.line_h),
                        "{label}"
                    );
                    assert_eq!((m.list_vpad, m.status_vpad), (o.vpad, o.vpad), "{label}");
                    assert_eq!(
                        (m.row_h, m.status_h, m.icon_cell),
                        (o.row_h, o.status_h, o.icon_cell),
                        "{label}"
                    );
                    assert_eq!(m.gap, o.pad / 2, "{label}");
                    // 従来の配置（入力欄、エラーの行、一覧、状態、全体の高さ）。
                    let width = 900;
                    let l = compute_layout(&m, width, 0, rows, msg);
                    let inner = width - 2 * o.pad;
                    let mut y = o.pad + o.edit_h + o.pad / 2;
                    let err_h = if msg { o.line_h } else { 0 };
                    assert_eq!(l.input_box, rect(o.pad, o.pad, inner, o.edit_h), "{label}");
                    assert_eq!(l.err, rect(o.pad, y, inner, err_h), "{label}");
                    y += err_h;
                    assert_eq!(
                        l.list,
                        rect(o.pad, y, inner, rows as i32 * o.row_h),
                        "{label}"
                    );
                    y += rows as i32 * o.row_h + o.pad / 2;
                    assert_eq!(l.status, rect(o.pad, y, inner, o.status_h), "{label}");
                    y += o.status_h + o.pad;
                    assert_eq!(l.height, y, "{label}");
                    assert_eq!(l.width, width);
                }
            }
        }
    }

    #[test]
    fn ui_9_7_each_spacing_changes_only_its_own_dimension_and_scales_with_dpi() {
        let h = TextHeights {
            input: 20,
            list: 18,
            status: 14,
        };
        let base = metrics(&Spacing::default(), &h, 96, 1, 1, 0);
        let sp = Spacing {
            window_padding: 12,
            gap: 10,
            input_padding_x: 9,
            input_padding_y: 8,
            list_row_padding: 5,
            list_line_spacing: 8,
            status_row_padding: 1,
            status_line_spacing: 2,
            ..Spacing::default()
        };
        let m = metrics(&sp, &h, 96, 2, 3, 16);
        assert_eq!(m.pad, 12);
        assert_eq!(m.border, 1);
        assert_eq!(m.gap, 10);
        assert_eq!(m.input_box_h, 20 + 2 * (1 + 8));
        assert_eq!(m.input_inset_x, 1 + 9);
        assert_eq!(m.list_line_h, 18 + 8);
        assert_eq!(m.row_h, 2 * (18 + 8) + 2 * 5);
        assert_eq!(m.status_line_h, 14 + 2);
        assert_eq!(m.status_h, 3 * (14 + 2) + 2);
        assert_eq!(m.icon_cell, 16 + 6);
        // 入力欄と行の高さは、他の項目の影響を受けない。
        assert_eq!(base.input_text_h, 20);
        // DPI に合わせて拡大する。
        let m2 = metrics(&sp, &h, 192, 2, 3, 16);
        assert_eq!((m2.pad, m2.border, m2.gap), (24, 2, 20));
        assert_eq!(m2.input_box_h, 20 + 36);
        assert_eq!(m2.input_inset_x, 20);
    }

    /// 配置は、背景の素材と不透明度によらず、既存の設定だけで決まる（`ui/13.16`）。 入力ボックスの下は、部品の間隔だけ。
    #[test]
    fn ui_13_16_the_input_box_is_followed_only_by_the_gap() {
        let h = TextHeights {
            input: 20,
            list: 18,
            status: 14,
        };
        let sp = Spacing {
            window_padding: 10,
            border_width: 0,
            gap: 6,
            ..Spacing::default()
        };
        for message_line in [false, true] {
            let l = compute_layout(&metrics(&sp, &h, 96, 1, 1, 0), 400, 0, 3, message_line);
            assert_eq!(l.input_box.top, 10, "{message_line}");
            assert_eq!(l.err.top, l.input_box.bottom + 6, "{message_line}");
            assert_eq!(l.status.top, l.list.bottom + 6, "{message_line}");
            assert_eq!(l.height, l.status.bottom + 10, "{message_line}");
        }
    }

    #[test]
    fn ui_13_2_the_input_box_border_is_separate_from_the_window_border() {
        let h = TextHeights {
            input: 20,
            list: 18,
            status: 14,
        };
        let sp = Spacing {
            window_padding: 3,
            border_width: 0,
            input_border_width: 2,
            input_padding_x: 5,
            input_padding_y: 4,
            ..Spacing::default()
        };
        let m = metrics(&sp, &h, 96, 1, 1, 0);
        assert_eq!((m.border, m.input_border, m.pad), (0, 2, 3));
        assert_eq!(m.input_box_h, 20 + 2 * (2 + 4));
        assert_eq!(m.input_inset_x, 2 + 5);
        // ウィンドウの枠が入力ボックスの枠より太くても、入力ボックスの寸法は、入力ボックスの枠だけで決まる。
        let thick = Spacing {
            border_width: 6,
            ..sp
        };
        let m = metrics(&thick, &h, 96, 1, 1, 0);
        assert_eq!((m.border, m.input_border, m.pad), (6, 2, 6));
        assert_eq!(m.input_box_h, 20 + 2 * (2 + 4));
        assert_eq!(m.input_inset_x, 2 + 5);
    }

    #[test]
    fn ui_9_8_a_border_thicker_than_the_padding_pushes_the_content_in() {
        let sp = Spacing {
            window_padding: 2,
            border_width: 8,
            ..Spacing::default()
        };
        let h = TextHeights {
            input: 16,
            list: 16,
            status: 16,
        };
        let m = metrics(&sp, &h, 96, 1, 1, 0);
        assert_eq!(m.pad, 8);
        let nb = Spacing {
            border_width: 0,
            window_padding: 0,
            ..Spacing::default()
        };
        assert_eq!(metrics(&nb, &h, 96, 1, 1, 0).pad, 0);
    }

    #[test]
    fn ui_9_8_the_input_box_holds_the_label_and_the_edit_centered_vertically() {
        let h = TextHeights {
            input: 20,
            list: 16,
            status: 16,
        };
        let m = metrics(&Spacing::default(), &h, 96, 1, 1, 0);
        let l = compute_layout(&m, 800, 40, 5, false);
        let b = l.input_box;
        // 枠（1）と余白（6）の内側に、ラベル、入力欄の順に並ぶ。
        assert_eq!(l.label.left, b.left + 7);
        assert_eq!(l.label.width(), 40);
        // ラベルと入力欄の文字の間に、既定の間隔（8）が空く（`ui/9.16`）。
        assert_eq!(l.edit.left, l.label.right + 8);
        assert_eq!(l.edit.right, b.right - 7);
        assert_eq!(l.edit.height(), 20);
        assert_eq!(l.edit.top - b.top, b.bottom - l.edit.bottom, "上下の中央");
        assert!(l.edit.top > b.top && l.edit.bottom < b.bottom);
        // ラベルがないとき、入力欄は左の余白から始まる。
        let l0 = compute_layout(&m, 800, 0, 5, false);
        assert_eq!(l0.edit.left, b.left + 7);
    }

    #[test]
    fn ui_9_8_degenerate_inputs_do_not_panic_and_keep_every_width_positive() {
        let big = Spacing {
            window_padding: 64,
            border_width: 8,
            input_border_width: 8,
            gap: 32,
            input_padding_x: 32,
            input_padding_y: 32,
            list_row_padding: 16,
            list_line_spacing: 32,
            status_row_padding: 16,
            status_line_spacing: 32,
            input_label_gap: 32,
            status_visible: true,
            list_row_height: SizeSpec::Px(128),
            input_height: SizeSpec::Px(128),
        };
        let zero = Spacing {
            window_padding: 0,
            border_width: 0,
            input_border_width: 0,
            gap: 0,
            input_padding_x: 0,
            input_padding_y: 0,
            list_row_padding: 0,
            list_line_spacing: 0,
            status_row_padding: 0,
            status_line_spacing: 0,
            input_label_gap: 0,
            status_visible: true,
            list_row_height: SizeSpec::Auto,
            input_height: SizeSpec::Auto,
        };
        let hidden = Spacing {
            status_visible: false,
            ..big
        };
        for sp in [big, zero, hidden] {
            for (width, label_w) in [(0, 0), (1, 500), (100, 100), (i32::MAX, i32::MAX)] {
                for dpi in [0, 96, 384, u32::MAX] {
                    let h = TextHeights {
                        input: i32::MAX,
                        list: 0,
                        status: i32::MAX,
                    };
                    let m = metrics(&sp, &h, dpi, 0, u32::MAX, i32::MAX);
                    let l = compute_layout(&m, width, label_w, u32::MAX, true);
                    assert!(
                        l.edit.width() >= 1 || l.edit.right == i32::MAX,
                        "{width} {label_w} {dpi}"
                    );
                    assert!(l.list.width() >= 1 || l.list.right == i32::MAX);
                    assert!(l.height >= 0);
                }
            }
        }
        // 行数 0 は、1 行として扱う（従来と同じ）。
        let h = TextHeights {
            input: 16,
            list: 16,
            status: 16,
        };
        let m0 = metrics(&Spacing::default(), &h, 96, 0, 0, 0);
        let m1 = metrics(&Spacing::default(), &h, 96, 1, 1, 0);
        assert_eq!(m0, m1);
    }

    #[test]
    fn ui_9_13_the_list_and_status_rows_follow_their_own_text_heights() {
        let h = TextHeights {
            input: 24,
            list: 30,
            status: 12,
        };
        let m = metrics(&Spacing::default(), &h, 96, 1, 1, 0);
        assert_eq!(m.list_line_h, 36);
        assert_eq!(m.status_line_h, 18);
        assert_eq!(m.row_h, 36 + 6);
        assert_eq!(m.status_h, 18 + 6);
        assert_eq!(m.input_box_h, 24 + 14);
    }

    fn heights() -> TextHeights {
        TextHeights {
            input: 20,
            list: 16,
            status: 16,
        }
    }

    #[test]
    fn ui_9_16_the_label_gap_moves_the_edit_right_only_when_there_is_a_label_and_scales_with_dpi() {
        for (dpi, gap_px) in [(96, 8), (120, 10), (144, 12), (192, 16)] {
            let m = metrics(&Spacing::default(), &heights(), dpi, 1, 1, 0);
            let with = compute_layout(&m, 800, 40, 5, false);
            assert_eq!(with.label.width(), 40, "ラベルの位置と幅は変えない {dpi}");
            assert_eq!(with.edit.left, with.label.right + gap_px, "{dpi}");
            assert_eq!(
                with.edit.right,
                with.input_box.right - m.input_inset_x,
                "{dpi}"
            );
            // ラベルがないとき（通常のモード）は、従来と同じ。
            let none = compute_layout(&m, 800, 0, 5, false);
            assert_eq!(
                none.edit.left,
                none.input_box.left + m.input_inset_x,
                "{dpi}"
            );
        }
        // 0 にすると、従来どおりに続く。 指定した値が、そのまま使われる。
        for gap in [0, 1, 5, 32] {
            let sp = Spacing {
                input_label_gap: gap,
                ..Spacing::default()
            };
            let m = metrics(&sp, &heights(), 96, 1, 1, 0);
            let l = compute_layout(&m, 800, 40, 5, false);
            assert_eq!(l.edit.left - l.label.right, gap);
            assert_eq!(
                l.edit.width(),
                l.input_box.width() - 2 * m.input_inset_x - 40 - gap
            );
        }
    }

    #[test]
    fn ui_9_16_a_label_wider_than_the_window_leaves_a_positive_edit_width() {
        let m = metrics(&Spacing::default(), &heights(), 96, 1, 1, 0);
        for (width, label_w) in [(100, 100), (100, 90), (50, 1000)] {
            let l = compute_layout(&m, width, label_w, 5, false);
            assert!(l.edit.width() >= 1, "{width} {label_w}");
        }
    }

    #[test]
    fn ui_9_17_a_hidden_status_removes_the_area_and_the_gap_before_it() {
        for dpi in [96, 144, 192] {
            for message_line in [false, true] {
                let shown = metrics(&Spacing::default(), &heights(), dpi, 1, 1, 0);
                let off = Spacing {
                    status_visible: false,
                    ..Spacing::default()
                };
                let hid = metrics(&off, &heights(), dpi, 1, 1, 0);
                assert_eq!((hid.status_h, hid.status_gap), (0, 0), "{dpi}");
                assert!(shown.status_h > 0 && shown.status_gap > 0, "{dpi}");
                let a = compute_layout(&shown, 800, 0, 5, message_line);
                let b = compute_layout(&hid, 800, 0, 5, message_line);
                assert_eq!(b.status.height(), 0, "{dpi}");
                assert_eq!(
                    a.height - b.height,
                    shown.status_h + shown.status_gap,
                    "{dpi}"
                );
                // 一覧の位置と大きさは変わらない。 一覧の下に、余白だけが残る。
                assert_eq!(
                    (a.list, a.input_box, a.err),
                    (b.list, b.input_box, b.err),
                    "{dpi}"
                );
                assert_eq!(b.height, b.list.bottom + hid.pad, "{dpi}");
            }
        }
    }

    #[test]
    fn ui_9_17_the_drag_area_covers_the_place_of_a_hidden_status() {
        let off = Spacing {
            status_visible: false,
            ..Spacing::default()
        };
        let m = metrics(&off, &heights(), 96, 1, 1, 0);
        let l = compute_layout(&m, 800, 0, 5, false);
        // 一覧の下の余白は、部品でなく、移動の領域である。
        assert!(l.is_drag_area(400, l.list.bottom + 1));
        assert!(!l.is_drag_area(400, l.list.top + 1));
    }

    fn h(input: i32, list: i32) -> TextHeights {
        TextHeights {
            input,
            list,
            status: 16,
        }
    }

    #[test]
    fn ui_11_2_ui_11_3_auto_icon_is_the_largest_standard_size_within_the_text_height() {
        let auto = |min, text_h, dpi| icon_px(true, SizeSpec::Auto, min, text_h, dpi);
        // 96 DPI: 文字の高さがちょうど 24 なら 24、1 画素下なら 20。
        assert_eq!(auto(16, 24, 96), 24);
        assert_eq!(auto(16, 23, 96), 20);
        assert_eq!(auto(16, 16, 96), 16, "既定の書体の高さでは 16（ui/11.10）");
        assert_eq!(auto(16, 200, 96), 64, "標準の大きさの最大");
        // 最小の大きさを下回らない。 標準の大きさに文字の高さ以下のものがない場合も。
        assert_eq!(auto(32, 24, 96), 32);
        assert_eq!(auto(12, 13, 96), 12);
        assert_eq!(auto(16, 0, 96), 16);
        // 144 DPI: 標準の大きさと最小の大きさを、1.5 倍にして比べる。
        assert_eq!(auto(16, 30, 144), 30);
        assert_eq!(auto(16, 29, 144), 24);
        assert_eq!(auto(20, 29, 144), 30, "最小の 20 は 30");
        // 値の指定は、DPI で拡大するだけで、最小の大きさと文字の高さに関わらない。
        assert_eq!(icon_px(true, SizeSpec::Px(20), 16, 0, 96), 20);
        assert_eq!(icon_px(true, SizeSpec::Px(20), 16, 0, 144), 30);
        assert_eq!(icon_px(true, SizeSpec::Px(12), 32, 100, 96), 12);
        // 表示しない設定では 0。
        assert_eq!(icon_px(false, SizeSpec::Auto, 16, 24, 96), 0);
        assert_eq!(icon_px(false, SizeSpec::Px(32), 16, 24, 96), 0);
    }

    #[test]
    fn ui_11_5_an_auto_row_is_as_tall_as_the_icon_when_the_icon_exceeds_the_text_and_spacing() {
        let sp = Spacing::default();
        for (icon, line_h) in [(0, 22), (22, 22), (23, 23), (32, 32)] {
            let m = metrics(&sp, &h(20, 16), 96, 1, 1, icon);
            assert_eq!(m.list_line_h, line_h, "icon={icon}");
            assert_eq!((m.list_vpad, m.row_h), (3, line_h + 6), "icon={icon}");
            assert_eq!(m.icon_px, icon);
            assert!(!m.row_height_raised);
        }
        let m = metrics(&sp, &h(20, 16), 96, 2, 1, 32);
        assert_eq!(m.row_h, 2 * 32 + 6);
        // 入力欄の下の 1 行は、アイコンの影響を受けない。
        assert_eq!(m.message_line_h, 16 + 6);
    }

    #[test]
    fn ui_11_6_ui_11_8_a_row_height_is_used_and_raised_to_what_the_text_and_icon_need() {
        let with = |v| Spacing {
            list_row_height: SizeSpec::Px(v),
            ..Spacing::default()
        };
        // 1 行: 指定の高さが、そのまま 1 行分になり、上下の余白は 0。
        let m = metrics(&with(40), &h(20, 16), 96, 1, 1, 24);
        assert_eq!((m.row_h, m.list_line_h, m.list_vpad), (40, 40, 0));
        assert!(!m.row_height_raised);
        // 要る高さ（文字とアイコンの大きい方）ちょうどは、切り上げない。 1 画素下は、切り上げる。
        let m = metrics(&with(24), &h(20, 16), 96, 1, 1, 24);
        assert_eq!((m.row_h, m.row_height_raised), (24, false));
        let m = metrics(&with(23), &h(20, 16), 96, 1, 1, 24);
        assert_eq!(
            (m.row_h, m.list_line_h, m.row_height_raised),
            (24, 24, true)
        );
        let m = metrics(&with(12), &h(20, 30), 96, 1, 1, 0);
        assert_eq!((m.row_h, m.row_height_raised), (30, true), "文字が大きい");
        // 複数行: 1 行分は、指定 ÷ 行数。 余りの半分を、上下の余白にする。
        let m = metrics(&with(50), &h(20, 16), 96, 3, 1, 0);
        assert_eq!((m.row_h, m.list_line_h, m.list_vpad), (50, 16, 1));
        assert!(!m.row_height_raised);
        let m = metrics(&with(47), &h(20, 16), 96, 3, 1, 0);
        assert_eq!((m.row_h, m.list_line_h, m.list_vpad), (48, 16, 0));
        assert!(m.row_height_raised);
        // DPI で拡大する。
        let m = metrics(&with(40), &h(20, 16), 144, 1, 1, 24);
        assert_eq!(m.row_h, 60);
        // 入力欄の下の 1 行と、入力欄は、行の高さの指定の影響を受けない。
        let base = metrics(&Spacing::default(), &h(20, 16), 96, 1, 1, 24);
        let m = metrics(&with(128), &h(20, 16), 96, 1, 1, 24);
        assert_eq!(
            (m.message_line_h, m.input_box_h, m.input_height_raised),
            (base.message_line_h, base.input_box_h, false)
        );
    }

    #[test]
    fn ui_11_7_ui_11_8_an_input_height_is_used_and_the_edit_stays_centered() {
        let with = |v, border| Spacing {
            input_height: SizeSpec::Px(v),
            input_border_width: border,
            ..Spacing::default()
        };
        let m = metrics(&with(40, 1), &h(20, 16), 96, 1, 1, 0);
        assert_eq!((m.input_box_h, m.input_height_raised), (40, false));
        let l = compute_layout(&m, 800, 0, 5, false);
        assert_eq!(l.input_box.height(), 40);
        assert_eq!(
            (l.edit.top - l.input_box.top, l.edit.height()),
            (10, 20),
            "文字を上下の中央に置く"
        );
        // 要る高さは、文字と上下の枠。 ちょうどは切り上げず、1 画素下は切り上げる。
        let m = metrics(&with(22, 1), &h(20, 16), 96, 1, 1, 0);
        assert_eq!((m.input_box_h, m.input_height_raised), (22, false));
        let m = metrics(&with(21, 1), &h(20, 16), 96, 1, 1, 0);
        assert_eq!((m.input_box_h, m.input_height_raised), (22, true));
        let m = metrics(&with(19, 0), &h(20, 16), 96, 1, 1, 0);
        assert_eq!((m.input_box_h, m.input_height_raised), (20, true), "枠なし");
        // DPI で拡大する（指定と枠の両方）。
        let m = metrics(&with(40, 1), &h(20, 16), 192, 1, 1, 0);
        assert_eq!(m.input_box_h, 80);
        let m = metrics(&with(16, 4), &h(20, 16), 192, 1, 1, 0);
        assert_eq!((m.input_box_h, m.input_height_raised), (36, true));
        // 行の寸法は、入力欄の高さの指定の影響を受けない。
        let auto = metrics(&Spacing::default(), &h(20, 16), 192, 1, 1, 0);
        assert_eq!((m.row_h, m.row_height_raised), (auto.row_h, false));
    }
    fn row(width: i32, height: i32) -> Rect {
        Rect {
            left: 10,
            top: 100,
            right: 10 + width,
            bottom: 100 + height,
        }
    }

    /// 高さは行の 2/3（四捨五入）で、上下の中央。 左端は行の左端。 幅は DPI に比例する。
    /// 一覧の中の点の行: 上端、行の境、下端の外、左右の外、行の高さ 0（`ui/16.4`）。
    #[test]
    fn ui_16_4_row_at_maps_points_in_the_list_to_rows() {
        let list = Rect {
            left: 10,
            top: 100,
            right: 110,
            bottom: 160,
        };
        assert_eq!(row_at(list, 20, 10, 100), Some(0), "左上");
        assert_eq!(row_at(list, 20, 109, 119), Some(0));
        assert_eq!(row_at(list, 20, 50, 120), Some(1), "行の境");
        assert_eq!(row_at(list, 20, 50, 159), Some(2), "最後の画素");
        assert_eq!(row_at(list, 20, 50, 160), None, "下端は含まない");
        assert_eq!(row_at(list, 20, 50, 99), None);
        assert_eq!(row_at(list, 20, 9, 110), None);
        assert_eq!(row_at(list, 20, 110, 110), None, "右端は含まない");
        assert_eq!(row_at(list, 0, 50, 110), None);
        assert_eq!(row_at(list, -5, 50, 110), None);
        assert_eq!(row_at(list, 25, 50, 159), Some(2), "余りの行（一部）");
    }

    /// フォーカスの線: 太さ 2（DPI で拡大）、下端、角の半径の分だけ内側。 幅がなければ空（`ui/16.6`）。
    #[test]
    fn ui_16_6_the_focus_line_sits_on_the_bottom_edge_inside_the_corners() {
        let b = Rect {
            left: 10,
            top: 20,
            right: 210,
            bottom: 60,
        };
        let r = focus_line_rect(b, 4, 96);
        assert_eq!(
            r,
            Rect {
                left: 14,
                top: 58,
                right: 206,
                bottom: 60
            }
        );
        assert_eq!(focus_line_rect(b, 4, 192).height(), 4, "DPI で拡大");
        assert_eq!(focus_line_rect(b, 0, 96).width(), 200, "角なしは全幅");
        assert_eq!(focus_line_rect(b, -3, 96).width(), 200, "負の半径は 0");
        assert_eq!(focus_line_rect(b, 100, 96).width(), 0, "幅がない");
        assert_eq!(focus_line_rect(b, 100, 96).height(), 0);
        let thin = Rect { bottom: 21, ..b };
        assert_eq!(
            focus_line_rect(thin, 0, 96).height(),
            1,
            "高さの半分以下（最小 1）"
        );
        let tall = Rect { bottom: 120, ..b };
        assert_eq!(
            focus_line_rect(tall, 0, 24).height(),
            1,
            "縮小しても 1 以上"
        );
        let empty = Rect { bottom: 20, ..b };
        assert_eq!(focus_line_rect(empty, 0, 96).height(), 0);
    }

    #[test]
    fn ui_15_7_the_indicator_is_two_thirds_tall_centered_and_scaled_by_dpi() {
        let r = selection_indicator_rect(row(600, 30), 3, 96);
        assert_eq!((r.left, r.right), (10, 13));
        assert_eq!(
            (r.top, r.bottom),
            (105, 125),
            "高さ 20 を、30 の中央（余白 5）に"
        );
        let r = selection_indicator_rect(row(600, 30), 3, 192);
        assert_eq!(r.width(), 6, "幅は DPI に比例する");
        assert_eq!(r.height(), 20, "高さは DPI と無関係（行の高さで決まる）");
        // 2/3 の四捨五入: 31 × 2 / 3 = 20.67 → 21。 32 × 2 / 3 = 21.33 → 21。
        assert_eq!(selection_indicator_rect(row(600, 31), 3, 96).height(), 21);
        assert_eq!(selection_indicator_rect(row(600, 32), 3, 96).height(), 21);
    }

    /// 幅は、1 以上、行の幅の 1/4 以下。
    #[test]
    fn ui_15_7_the_indicator_width_is_at_least_one_and_at_most_a_quarter_of_the_row() {
        assert_eq!(
            selection_indicator_rect(row(600, 30), 1, 24).width(),
            1,
            "切り捨てて 0 になる幅は 1 にする"
        );
        assert_eq!(
            selection_indicator_rect(row(40, 30), 8, 96).width(),
            8,
            "上限ちょうど（40 / 4 = 10）の内側"
        );
        assert_eq!(
            selection_indicator_rect(row(40, 30), 8, 192).width(),
            10,
            "16 は上限 10 に切り詰める"
        );
        assert_eq!(
            selection_indicator_rect(row(3, 30), 8, 96).width(),
            1,
            "極端に狭い行でも 1"
        );
    }

    /// 空の行は、空の矩形。 高さ 1 の行は、高さ 1 の棒。
    #[test]
    fn ui_15_7_the_indicator_of_a_degenerate_row_is_empty_or_one_pixel_tall() {
        for r in [row(0, 30), row(600, 0), row(-5, 30), row(600, -1)] {
            let i = selection_indicator_rect(r, 3, 96);
            assert_eq!((i.width(), i.height()), (0, 0), "{r:?}");
        }
        let i = selection_indicator_rect(row(600, 1), 3, 96);
        assert_eq!((i.top, i.height()), (100, 1));
    }
    fn layout_for_sections(status: Rect) -> Layout {
        let r = |top: i32, bottom: i32| Rect {
            left: 8,
            top,
            right: 792,
            bottom,
        };
        Layout {
            width: 800,
            height: 400,
            input_box: r(10, 50),
            label: r(12, 48),
            edit: r(12, 48),
            err: r(55, 55),
            list: r(60, 300),
            status,
        }
    }

    /// 区画の境界は、部品の間隔の上半分（切り捨て）を上の区画に、残りを下の区画に渡す（`ui/13.14`）。
    #[test]
    fn ui_13_14_sections_split_each_gap_with_the_upper_half_rounded_down() {
        let rect = |top: i32, bottom: i32| Rect {
            left: 0,
            top,
            right: 800,
            bottom,
        };
        let l = layout_for_sections(Rect {
            left: 8,
            top: 305,
            right: 792,
            bottom: 340,
        });
        let s = sections(&l);
        // 入力ボックスの下端 50 と、入力欄の下の 1 行の上端 55 の間隔 5 は、上に 2、下に 3。
        assert_eq!(s.input, rect(0, 52));
        // 一覧の下端 300 と、状態の上端 305 の間隔 5 も、同じ。 状態は、ウィンドウの下端まで。
        assert_eq!(s.list, rect(52, 302));
        assert_eq!(s.status, rect(302, 400));
    }

    /// 状態の領域がないとき、一覧は、ウィンドウの下端まで。
    #[test]
    fn ui_13_14_sections_extend_the_list_to_the_bottom_without_a_status_area() {
        let l = layout_for_sections(Rect {
            left: 8,
            top: 310,
            right: 792,
            bottom: 310,
        });
        let s = sections(&l);
        assert_eq!((s.list.top, s.list.bottom), (52, 400));
        assert_eq!((s.status.top, s.status.bottom), (400, 400));
    }
}
