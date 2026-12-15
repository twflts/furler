//! 背景の素材の上に描く画素の合成（`ui/13.15`、`13.17`）。
//!
//! 画素は、`iconscale` と同じく、`u32` の `0xAARRGGBB`（Windows の 32 bpp の DIB を、リトル エンディアンで読んだ値）
//! である。 DWM は、アルファを掛けた色（事前乗算）を求めるため、色の成分は、すべてアルファを掛けた値である。 OS に
//! 依存しない計算だけを置き、バッファの取得は `furler-win` が行う。

use super::iconscale::premultiply;
use super::layout::Rect;
use super::style::opacity_alpha;
use super::theme::Rgb;

const MAX: u32 = 255;

/// 色と不透明度（%）から、面の画素を求める（事前乗算。 丸めは `iconscale::premultiply` と同じ四捨五入）。
#[must_use]
pub fn surface_pixel(color: Rgb, percent: u8) -> u32 {
    premultiply(u32::from_be_bytes([
        opacity_alpha(percent),
        color.0,
        color.1,
        color.2,
    ]))
}

/// 文字の画素を、面の画素の上に重ねる（`matte`）。
///
/// `on_black` と `on_white` は、同じ文字を、黒の背景と白の背景に、GDI で描いた画素である（アルファの成分は使わない。
/// GDI はアルファを書かないため）。 2 つの差から、文字の不透明度を求める。 背景によらず同じ色の画素（文字の中心、
/// 選択の反転）は不透明、背景の色そのままの画素は透明になる。 黒の背景に描いた色は、文字の色に文字の不透明度を掛けた
/// 値で、そのまま重ねる色になる。 `under` は、先に塗った面の画素である。 差は 3 つの色の成分の平均で求める
/// （ClearType の成分ごとの差を、1 つの不透明度にまとめる）。
#[must_use]
pub fn matte_pixel(on_black: u32, on_white: u32, under: u32) -> u32 {
    let sum = |p: u32| {
        let [_, r, g, b] = p.to_be_bytes();
        u32::from(r) + u32::from(g) + u32::from(b)
    };
    let diff = sum(on_white).saturating_sub(sum(on_black)) / 3;
    let text_alpha = MAX - diff.min(MAX);
    if text_alpha == 0 {
        return under;
    }
    let rest = MAX - text_alpha;
    let over =
        |text: u8, below: u8| narrow(u32::from(text) + (u32::from(below) * rest + 127) / MAX);
    let [_, tr, tg, tb] = on_black.to_be_bytes();
    let [ua, ur, ug, ub] = under.to_be_bytes();
    let alpha = narrow(text_alpha + (u32::from(ua) * rest + 127) / MAX);
    // 事前乗算のアルファの組は、成分 ≦ アルファ。 成分ごとの差が大きい（ClearType）と、平均の不透明度より成分が大きくなり、
    // DWM の合成で色が飽和するため、アルファに収める（全体レビュー UIR-08）。
    u32::from_be_bytes([
        alpha,
        over(tr, ur).min(alpha),
        over(tg, ug).min(alpha),
        over(tb, ub).min(alpha),
    ])
}

/// 0〜255 に収まる値を `u8` にする。 合成の式は、成分とアルファの組が正しい（成分 ≦ アルファ）限り 255 を超えない。
/// 黒の背景の画素は GDI の出力で、組の前提がないため、超えた値は 255 にする。
fn narrow(v: u32) -> u8 {
    u8::try_from(v.min(MAX)).unwrap_or(u8::MAX)
}

/// バッファ（1 行 `row` 画素、上の行から順）の矩形 `area` を、画素 `pixel` で塗る。 バッファの外（負の座標、幅と高さを
/// 超える部分）は塗らない。
pub fn fill_rect(pixels: &mut [u32], row: usize, area: Rect, pixel: u32) {
    if row == 0 {
        return;
    }
    let clip = |v: i32| usize::try_from(v.max(0)).unwrap_or(0);
    let (left, right) = (clip(area.left), clip(area.right).min(row));
    if left >= right {
        return;
    }
    // 行の範囲は、行ごとの繰り返しが、バッファの終わりで止まるため、下端を高さで切り取らない。
    for line in pixels
        .chunks_mut(row)
        .take(clip(area.bottom))
        .skip(clip(area.top))
    {
        // 最後の行が短い（画素の数が `row` の倍数でない）ときも、範囲の外を塗らない。
        if let Some(span) = line.get_mut(left..right) {
            span.fill(pixel);
        }
    }
}

/// 丸い角の矩形（幅 `w`、高さ `h`、半径 `r`。 `r` は短い辺の半分以下にする）の中で、矩形の左上を原点とする画素
/// `(x, y)` を覆う割合（0〜255）。 矩形の外は 0、角の弧の内側は 255、弧にかかる画素は、1 画素を 4 × 4 に分けた点の
/// うち、弧の内側にある点の割合である（`ui/16.5`）。
#[must_use]
pub fn rounded_coverage(w: i32, h: i32, r: i32, x: i32, y: i32) -> u8 {
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0;
    }
    let r = r.clamp(0, w.min(h) / 2);
    let near_x = x < r || x >= w - r;
    let near_y = y < r || y >= h - r;
    if r == 0 || !(near_x && near_y) {
        return u8::MAX;
    }
    // 画素を 8 分割した座標で、最も近い角の円の中心からの距離を比べる（点は、画素の中の 1、3、5、7 の位置）。
    let cx = i64::from(8 * if x < r { r } else { w - r });
    let cy = i64::from(8 * if y < r { r } else { h - r });
    let limit = i64::from(8 * r) * i64::from(8 * r);
    let mut inside: u32 = 0;
    for j in 0..4_i64 {
        for i in 0..4_i64 {
            let dx = i64::from(8 * x) + 2 * i + 1 - cx;
            let dy = i64::from(8 * y) + 2 * j + 1 - cy;
            if dx * dx + dy * dy <= limit {
                inside += 1;
            }
        }
    }
    u8::try_from((inside * MAX + 8) / 16).unwrap_or(u8::MAX)
}

/// 画素 `under` と `over` を、`coverage`（0〜255。 255 で `over`）の割合で混ぜる。 成分ごとに線形で、四捨五入する。
/// 事前乗算の画素どうしを混ぜても、事前乗算の画素になる。
#[must_use]
pub fn mix_pixel(under: u32, over: u32, coverage: u8) -> u32 {
    let c = u32::from(coverage);
    let mixed = |u: u8, o: u8| narrow((u32::from(o) * c + u32::from(u) * (MAX - c) + 127) / MAX);
    let [ua, ur, ug, ub] = under.to_be_bytes();
    let [oa, or, og, ob] = over.to_be_bytes();
    u32::from_be_bytes([mixed(ua, oa), mixed(ur, or), mixed(ug, og), mixed(ub, ob)])
}

/// バッファの矩形 `area` を、丸い角（半径 `radius`）で、画素 `pixel` で塗る。 矩形の内側は、`fill_rect` と同じく置き換え、
/// 角の弧にかかる画素は、下の画素と、弧の被覆率で混ぜる。 バッファの外は塗らない。
pub fn fill_rounded_rect(pixels: &mut [u32], row: usize, area: Rect, radius: i32, pixel: u32) {
    let clip = |v: i32| usize::try_from(v.max(0)).unwrap_or(0);
    // 行の幅 0 と、空の矩形は、ここで返る（`right` が 0 以下、または `left` 以下になるため）。
    let (left, right) = (clip(area.left), clip(area.right).min(row));
    if left >= right {
        return;
    }
    let (w, h) = (area.width(), area.height());
    for (y, line) in pixels
        .chunks_mut(row)
        .enumerate()
        .take(clip(area.bottom))
        .skip(clip(area.top))
    {
        let rel_y = i32::try_from(y)
            .unwrap_or(i32::MAX)
            .saturating_sub(area.top);
        for x in left..right {
            let rel_x = i32::try_from(x)
                .unwrap_or(i32::MAX)
                .saturating_sub(area.left);
            let Some(p) = line.get_mut(x) else { break };
            match rounded_coverage(w, h, radius, rel_x, rel_y) {
                0 => {}
                u8::MAX => *p = pixel,
                c => *p = mix_pixel(*p, pixel, c),
            }
        }
    }
}

/// `matte` の合成を、バッファの全体に行う。 `on_white`（白の背景に描いた画素）を、合成の結果で置き換える。 `on_black`
/// は、同じ形のバッファの写しである。 各行の左から `width` 画素（行の画素の数を超えない）だけを合成する。
pub fn matte_rows(on_black: &[u32], on_white: &mut [u32], row: usize, width: usize, under: u32) {
    if row == 0 {
        return;
    }
    for (black, white) in on_black.chunks(row).zip(on_white.chunks_mut(row)) {
        for (b, w) in black.iter().zip(white.iter_mut()).take(width) {
            *w = matte_pixel(*b, *w, under);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: u32 = 0x0000_0000;
    const WHITE: u32 = 0x00FF_FFFF;

    /// 出力は、事前乗算のアルファの組になる（各色の成分 ≦ アルファ）。 ClearType の成分ごとの差が大きいと、3 成分の平均の
    /// 不透明度より、1 つの成分が大きくなる（全体レビュー UIR-08）。
    #[test]
    fn ui_16_2_matte_pixel_keeps_the_premultiplied_invariant() {
        // 赤の成分だけが 255 の黒背景の画素と、白背景の画素。 不透明度は 85。
        let out = matte_pixel(0x00FF_0000, WHITE, 0);
        let [a, r, g, b] = out.to_be_bytes();
        assert_eq!(a, 85);
        assert!(r <= a && g <= a && b <= a, "{out:#010X}");
        assert_eq!(r, a, "文字の色は、アルファまで");
        // 格子の入力すべてで、組の前提が保たれる。
        let steps = [0u32, 1, 64, 127, 200, 255];
        for &under in &[0u32, 0x8040_2010, 0xFFFF_FFFF] {
            for &br in &steps {
                for &bg in &steps {
                    for &bb in &steps {
                        for &w in &steps {
                            let on_black = (br << 16) | (bg << 8) | bb;
                            let on_white = (w << 16) | (w << 8) | w;
                            let [a, r, g, b] = matte_pixel(on_black, on_white, under).to_be_bytes();
                            assert!(
                                r <= a && g <= a && b <= a,
                                "{on_black:#08X} {on_white:#08X} {under:#010X}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// 角の弧の被覆率（独立に求めた値。 半径 4、20 × 20）。 矩形の外は 0、辺の途中は 255（`ui/16.5`）。
    #[test]
    fn ui_16_5_rounded_coverage_follows_the_corner_arc() {
        let c = |x, y| rounded_coverage(20, 20, 4, x, y);
        let corner = [
            [0, 48, 175, 255],
            [48, 239, 255, 255],
            [175, 255, 255, 255],
            [255, 255, 255, 255],
        ];
        for (y, row) in corner.iter().enumerate() {
            for (x, want) in row.iter().enumerate() {
                let (x, y) = (i32::try_from(x).unwrap(), i32::try_from(y).unwrap());
                assert_eq!(c(x, y), *want, "左上 ({x}, {y})");
                assert_eq!(c(19 - x, y), *want, "右上");
                assert_eq!(c(x, 19 - y), *want, "左下");
                assert_eq!(c(19 - x, 19 - y), *want, "右下");
            }
        }
        // 角の領域の境（半径の位置）の、すぐ外側は、辺の途中と同じ（弧の中心を取り違えない）。
        for (x, y) in [
            (4, 0),
            (0, 4),
            (15, 0),
            (0, 15),
            (15, 19),
            (19, 15),
            (4, 19),
            (19, 4),
        ] {
            assert_eq!(c(x, y), 255, "({x}, {y})");
        }
        assert_eq!(c(10, 10), 255);
        assert_eq!(c(0, 10), 255, "左の辺");
        assert_eq!(c(10, 0), 255, "上の辺");
        assert_eq!((c(-1, 5), c(5, -1), c(20, 5), c(5, 20)), (0, 0, 0, 0));
        assert_eq!(rounded_coverage(20, 20, 2, 0, 0), 96);
        assert_eq!(rounded_coverage(20, 20, 1, 0, 0), 207);
        assert_eq!(rounded_coverage(20, 20, 0, 0, 0), 255, "半径 0 は直角");
        assert_eq!(rounded_coverage(20, 20, -3, 0, 0), 255, "負の半径は 0");
        // 半径は、短い辺の半分に収める（6 × 6 に半径 10 は、半径 3）。
        assert_eq!(rounded_coverage(6, 6, 10, 0, 0), 0);
        assert_eq!(rounded_coverage(6, 6, 10, 3, 3), 255);
        assert_eq!(
            rounded_coverage(6, 6, 3, 1, 1),
            rounded_coverage(6, 6, 10, 1, 1)
        );
    }

    #[test]
    fn ui_16_5_mix_pixel_blends_each_channel_with_rounding() {
        assert_eq!(mix_pixel(0x1020_3040, 0xFF80_8080, 0), 0x1020_3040);
        assert_eq!(mix_pixel(0x1020_3040, 0xFF80_8080, 255), 0xFF80_8080);
        // 半分（128）: アルファ (0x10 × 127 + 0xFF × 128 + 127) / 255 = 0x88、赤 (0x20 × 127 + 0x80 × 128 + 127) / 255 = 0x50、
        // 緑 (0x30 × 127 + 0x80 × 128 + 127) / 255 = 0x58、青 (0x40 × 127 + 0x80 × 128 + 127) / 255 = 0x60。
        assert_eq!(mix_pixel(0x1020_3040, 0xFF80_8080, 128), 0x8850_5860);
        assert_eq!(mix_pixel(0, 0xFFFF_FFFF, 1), 0x0101_0101);
        assert_eq!(mix_pixel(0xFFFF_FFFF, 0, 1), 0xFEFE_FEFE);
    }

    /// 丸い矩形の塗り: 内側は置き換え、4 つの角は弧で混ぜ、バッファの外と、矩形の外は触れない（`ui/16.5`）。
    #[test]
    fn ui_16_5_fill_rounded_rect_replaces_inside_and_mixes_the_arc() {
        let mut px = vec![0x0000_00FF_u32; 10 * 8];
        let area = Rect {
            left: 1,
            top: 1,
            right: 9,
            bottom: 7,
        };
        fill_rounded_rect(&mut px, 10, area, 2, 0xFFFF_FFFF);
        let at = |x: usize, y: usize| px[y * 10 + x];
        assert_eq!(at(4, 4), 0xFFFF_FFFF, "内側");
        assert_eq!(at(1, 3), 0xFFFF_FFFF, "左の辺");
        assert_eq!(at(0, 3), 0x0000_00FF, "矩形の外");
        assert_eq!(at(9, 3), 0x0000_00FF);
        assert_eq!(at(4, 0), 0x0000_00FF);
        assert_eq!(at(4, 7), 0x0000_00FF);
        let arc = mix_pixel(0x0000_00FF, 0xFFFF_FFFF, 96);
        for (x, y) in [(1, 1), (8, 1), (1, 6), (8, 6)] {
            assert_eq!(at(x, y), arc, "角 ({x}, {y})");
        }
        // 不透明度のある画素でも、内側は置き換える。
        let mut px = vec![0xFFFF_FFFF_u32; 6 * 6];
        fill_rounded_rect(
            &mut px,
            6,
            Rect {
                left: 0,
                top: 0,
                right: 6,
                bottom: 6,
            },
            0,
            0x4010_1010,
        );
        assert!(px.iter().all(|p| *p == 0x4010_1010));
    }

    #[test]
    fn ui_16_5_fill_rounded_rect_clips_to_the_buffer_and_ignores_empty_input() {
        let blank = vec![7_u32; 4 * 4];
        let mut px = blank.clone();
        // 負の座標と、バッファより大きい矩形でも、範囲外を書かない（バッファは、矩形の内側だけ）。
        fill_rounded_rect(
            &mut px,
            4,
            Rect {
                left: -3,
                top: -3,
                right: 9,
                bottom: 9,
            },
            2,
            1,
        );
        assert!(px.iter().all(|p| *p == 1));
        // 矩形の角がバッファの中にあれば、そこは弧で混ぜる（左上の角の画素は、被覆率 96 の混合）。
        let mut corner = blank.clone();
        fill_rounded_rect(
            &mut corner,
            4,
            Rect {
                left: 2,
                top: 2,
                right: 9,
                bottom: 9,
            },
            2,
            1,
        );
        assert_eq!(corner[2 * 4 + 2], mix_pixel(7, 1, 96));
        assert_eq!(corner[3 * 4 + 3], 1);
        assert_eq!(corner[0], 7);
        // 空の矩形、行の幅 0、完全に外の矩形は、何もしない。
        for (row, area) in [
            (
                4,
                Rect {
                    left: 2,
                    top: 2,
                    right: 2,
                    bottom: 3,
                },
            ),
            (
                4,
                Rect {
                    left: 2,
                    top: 3,
                    right: 3,
                    bottom: 3,
                },
            ),
            (
                0,
                Rect {
                    left: 0,
                    top: 0,
                    right: 4,
                    bottom: 4,
                },
            ),
            (
                4,
                Rect {
                    left: 4,
                    top: 0,
                    right: 8,
                    bottom: 4,
                },
            ),
            (
                4,
                Rect {
                    left: 0,
                    top: 4,
                    right: 4,
                    bottom: 8,
                },
            ),
        ] {
            let mut p = blank.clone();
            fill_rounded_rect(&mut p, row, area, 0, 1);
            assert_eq!(p, blank, "{area:?}");
        }
    }

    #[test]
    fn ui_13_17_surface_pixel_premultiplies_the_color() {
        let c = Rgb(0xF3, 0x80, 0x20);
        assert_eq!(surface_pixel(c, 100), 0xFFF3_8020);
        assert_eq!(surface_pixel(c, 0), 0);
        // 70 % はアルファ 179。 赤 243 × 179 ÷ 255 = 170.6 → 171、緑 128 → 89.9 → 90、青 32 → 22.5 → 22（四捨五入）。
        assert_eq!(surface_pixel(c, 70), u32::from_be_bytes([179, 171, 90, 22]));
    }

    /// 背景の色そのままの画素（黒と白で差が最大）は、文字がなく、面の画素をそのまま残す。
    #[test]
    fn ui_13_15_background_pixels_keep_the_surface() {
        let under = 0x8030_2010;
        assert_eq!(matte_pixel(BLACK, WHITE, under), under);
    }

    /// 背景によらず同じ色の画素（文字の中心、選択の反転）は、不透明で、その色になる。 入力のアルファの成分は使わない。
    #[test]
    fn ui_13_15_solid_text_and_selection_become_opaque() {
        let under = 0x8030_2010;
        assert_eq!(matte_pixel(0x0000_78D7, 0x0000_78D7, under), 0xFF00_78D7);
        assert_eq!(matte_pixel(0x5500_0000, 0x5500_0000, under), 0xFF00_0000);
    }

    /// 縁の画素（差が半分）は、文字の不透明度が約半分で、面の画素を残りの割合で重ねる。
    #[test]
    fn ui_13_15_antialiased_edges_blend_over_the_surface() {
        // 黒の文字の縁: 黒の背景では黒、白の背景では灰色（128）。 差 128 → 文字の不透明度 127、残り 128。
        // 面（50、100、200、255）× 128 ÷ 255 = 25.1、50.2、100.4 → 25、50、100。 アルファ 127 + 128 = 255。
        assert_eq!(matte_pixel(BLACK, 0x0080_8080, 0xFF32_64C8), 0xFF19_3264);
        // 面が半透明（アルファ 128）: 色は 16、32、64 の 128 ÷ 255 → 8、16、32。 アルファは 127 + 64.25 → 191。
        assert_eq!(
            matte_pixel(BLACK, 0x0080_8080, 0x8010_2040),
            u32::from_be_bytes([191, 8, 16, 32])
        );
        // 面が透明（アルファ 0）: アルファは文字の不透明度だけ。 差（188 − 60）= 128 → 127。
        assert_eq!(
            matte_pixel(0x003C_3C3C, 0x00BC_BCBC, 0),
            u32::from_be_bytes([127, 60, 60, 60])
        );
    }

    /// ClearType の色の縁: 成分ごとの差を平均して、1 つの不透明度にする。
    #[test]
    fn ui_13_15_cleartype_channels_are_averaged() {
        // 差は（赤 30 + 緑 0 + 青 255）÷ 3 = 95。 文字の不透明度 160、残り 95。 白い面（255）× 95 ÷ 255 = 95。
        let out = matte_pixel(0x000A_2800, 0x0028_28FF, 0xFFFF_FFFF);
        assert_eq!(out, u32::from_be_bytes([255, 105, 135, 95]));
    }

    /// 白の背景の画素が黒の背景より暗い（GDI の出力の誤差）ときは、差 0 として扱い、不透明にする。
    #[test]
    fn ui_13_15_reversed_differences_count_as_opaque() {
        assert_eq!(
            matte_pixel(0x005A_5A5A, 0x0050_5050, 0x0403_0201),
            0xFF5A_5A5A
        );
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// 矩形を塗る: 内側だけを塗り、バッファの外は切り取る。 1 行の画素の数（4）は、塗る幅（3）より長くてよい。
    #[test]
    fn ui_13_17_fill_rect_paints_only_inside_the_buffer() {
        let mut px = vec![0u32; 4 * 3];
        fill_rect(&mut px, 4, rect(1, 1, 3, 2), 7);
        assert_eq!(px, [0, 0, 0, 0, 0, 7, 7, 0, 0, 0, 0, 0]);
        let mut px = vec![0u32; 4 * 3];
        fill_rect(&mut px, 4, rect(-5, -5, 2, 1), 7);
        assert_eq!(px, [7, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut px = vec![0u32; 4 * 3];
        fill_rect(&mut px, 4, rect(3, 2, 99, 99), 7);
        assert_eq!(px, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7]);
        // 幅か高さが 0 以下の矩形、1 行の画素の数が 0 のバッファは、何も塗らない。
        for (r, row) in [
            (rect(2, 0, 2, 3), 4),
            (rect(3, 0, 1, 3), 4),
            (rect(0, 2, 4, 1), 4),
            (rect(0, 0, 4, 3), 0),
        ] {
            let mut px = vec![0u32; 12];
            fill_rect(&mut px, row, r, 7);
            assert!(px.iter().all(|&p| p == 0), "{r:?} {row}");
        }
    }

    /// 合成は、各行の左から `width` 画素だけ。 行の余り（幅を超える画素）は、白の背景の画素のまま。
    #[test]
    fn ui_13_15_matte_rows_compose_only_the_width_of_each_row() {
        let under = 0x8010_2040;
        let on_black = vec![BLACK; 3 * 2];
        let mut on_white = vec![WHITE; 3 * 2];
        on_white[1] = BLACK; // 1 行目の 2 画素目は、文字（黒）。
        matte_rows(&on_black, &mut on_white, 3, 2, under);
        assert_eq!(on_white, [under, 0xFF00_0000, WHITE, under, under, WHITE]);
        // 1 行の画素の数が 0 なら、何もしない。
        let mut unchanged = vec![WHITE; 2];
        matte_rows(&[BLACK; 2], &mut unchanged, 0, 2, under);
        assert_eq!(unchanged, [WHITE; 2]);
    }
}
