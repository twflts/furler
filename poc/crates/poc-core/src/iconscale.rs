//! PoC-13: アイコンの縮小（案 A）。 OS に依存しない面積平均の縮小と、アルファの事前乗算。
//!
//! 画素は `u32` の `0xAARRGGBB`（Windows の 32 bpp の DIB の BGRA を、リトル エンディアンで読んだ値）。
//! 縮小は、事前乗算したアルファの画像に対して行う（事前乗算しないで平均すると、透明な画素の色が縁ににじむ）。

/// 1 軸の重みの表。 縮小後の画素ごとに、（元の画素の番号、重なりの長さ）の並び。
///
/// 元の画素 `i` は区間 `[i * dst, (i + 1) * dst)`、縮小後の画素 `d` は区間 `[d * src, (d + 1) * src)` に当たる
/// （両方を `src * dst` の目盛りで表し、整数で重なりを求める）。 1 つの縮小後の画素の重みの和は、`src` である。
fn axis_weights(src: usize, dst: usize) -> Vec<Vec<(usize, u64)>> {
    (0..dst)
        .map(|d| {
            let (lo, hi) = (d * src, (d + 1) * src);
            let first = lo / dst;
            let last = (hi - 1) / dst;
            (first..=last)
                .map(|i| {
                    let (a, b) = (i * dst, (i + 1) * dst);
                    let overlap = hi.min(b) - lo.max(a);
                    (i, overlap as u64)
                })
                .collect()
        })
        .collect()
}

/// 事前乗算した画像を、面積平均（ボックス フィルター）で `dw` × `dh` に縮小する。
///
/// `src` は `sw` × `sh` の行優先の画素。 縮小後の各画素は、元の画像で重なる範囲の、面積で重み付けした平均（四捨五入）。
/// 拡大（`dw > sw` など）にも使えるが、その場合は最近傍と同じ結果になる。 大きさが 0 の場合は、空を返す。
///
/// # Panics
/// `src.len() != sw * sh` のとき。
#[must_use]
pub fn downscale_area(src: &[u32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u32> {
    assert_eq!(src.len(), sw * sh, "画素の数が大きさと一致しない");
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return Vec::new();
    }
    let wx = axis_weights(sw, dw);
    let wy = axis_weights(sh, dh);
    let total = (sw as u64) * (sh as u64);
    let mut out = Vec::with_capacity(dw * dh);
    for row in &wy {
        for col in &wx {
            let mut acc = [0u64; 4];
            for &(y, ky) in row {
                let line = &src[y * sw..(y + 1) * sw];
                for &(x, kx) in col {
                    let p = line[x];
                    let k = ky * kx;
                    for (c, a) in acc.iter_mut().enumerate() {
                        *a += u64::from((p >> (c * 8)) & 0xFF) * k;
                    }
                }
            }
            let mut px = 0u32;
            for (c, a) in acc.iter().enumerate() {
                let v = (a + total / 2) / total;
                px |= (v.min(255) as u32) << (c * 8);
            }
            out.push(px);
        }
    }
    out
}

/// 事前乗算していない画素（アイコンの DIB）を、事前乗算する（`AlphaBlend` の `AC_SRC_ALPHA` が前提とする形）。
#[must_use]
pub fn premultiply(px: u32) -> u32 {
    let a = px >> 24;
    let mul = |shift: u32| ((((px >> shift) & 0xFF) * a + 127) / 255) << shift;
    (a << 24) | mul(16) | mul(8) | mul(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_size_is_identity() {
        let src: Vec<u32> = (0..12).map(|i| 0xFF00_0000 | i * 0x0001_0203).collect();
        assert_eq!(downscale_area(&src, 4, 3, 4, 3), src);
    }

    #[test]
    fn halving_averages_each_two_by_two_block() {
        // 左上の 2×2 は白と黒が半分ずつ、右上は不透明な赤と透明が半分ずつ。
        let w = 0xFFFF_FFFF;
        let k = 0xFF00_0000;
        let r = 0xFFFF_0000;
        let t = 0x0000_0000;
        let src = vec![w, k, r, t, k, w, t, r];
        let out = downscale_area(&src, 4, 2, 2, 1);
        assert_eq!(out, vec![0xFF80_8080, 0x8080_0000]);
    }

    #[test]
    fn a_non_integer_ratio_weights_by_overlap() {
        // 3 画素を 2 画素に: 縮小後の 0 は元の 0（重み 2）と 1（重み 1）、1 は元の 1（重み 1）と 2（重み 2）。
        let src = vec![0xFF00_0000, 0xFF00_00FF, 0xFF00_00C0];
        let out = downscale_area(&src, 3, 1, 2, 1);
        // (0*2 + 255*1) / 3 = 85、(255*1 + 192*2) / 3 = 213
        assert_eq!(out, vec![0xFF00_0055, 0xFF00_00D5]);
    }

    #[test]
    fn the_weights_of_each_output_pixel_sum_to_the_source_size() {
        for (s, d) in [(48, 36), (48, 30), (72, 54), (256, 80), (32, 24), (7, 3)] {
            for row in axis_weights(s, d) {
                assert_eq!(row.iter().map(|(_, k)| k).sum::<u64>(), s as u64, "{s}->{d}");
            }
        }
    }

    #[test]
    fn a_uniform_image_stays_uniform_at_any_size() {
        let src = vec![0x80_40_20_10u32; 48 * 48];
        for d in [36, 30, 24, 20, 17] {
            assert!(downscale_area(&src, 48, 48, d, d).iter().all(|&p| p == 0x80_40_20_10), "{d}");
        }
    }

    #[test]
    fn zero_sizes_give_an_empty_image() {
        assert!(downscale_area(&[], 0, 0, 4, 4).is_empty());
        assert!(downscale_area(&[1], 1, 1, 0, 1).is_empty());
    }

    #[test]
    fn premultiply_scales_color_by_alpha() {
        assert_eq!(premultiply(0xFFFF_8000), 0xFFFF_8000);
        assert_eq!(premultiply(0x00FF_FFFF), 0x0000_0000);
        assert_eq!(premultiply(0x80FF_0000), 0x8080_0000);
    }
}
