//! アイコンの描き方の計画と、面積平均の縮小（`ui/11.4`、`12.2`、`12.3`、`12.5`、`12.12`）。
//!
//! 描き方は、設定の読み込みと DPI の変更のときに 1 回だけ決める（描画のたびには決めない。 12.3）。
//! 画素は `u32` の `0xAARRGGBB`（Windows の 32 bpp の DIB の BGRA を、リトル エンディアンで読んだ値）である。
//! 縮小は、事前乗算した画像に対して行う（事前乗算しないで平均すると、透明な画素の色が縁ににじむ）。
//! PoC-13 で、`DrawIconEx` と `ILD_SCALE` の縮小は縁が階段状になり、面積平均は WIC の Fant と同等だった。

/// アイコンの縮小の方式（`[ui] icon_scaling`。 12.1）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconScaling {
    /// OS の描画の機能で、画素を間引いて縮小する（`ILD_SCALE`）。
    Fast,
    /// 面積平均で縮小し、縮小した画像を保持しない。
    Smooth,
    /// 面積平均で縮小し、縮小した画像を保持する（既定）。
    #[default]
    SmoothCached,
    /// 縮小しない。 描く大きさ以下で最も大きい画像を、中央に描く。
    None,
}

/// ジャンボの画像を使う、描く大きさの下限（これを超えるときだけ使う）。 ジャンボは、一部の種類で、画像の中央に小さい
/// アイコンを置いた形になり得るため、ほかの画像で足りる大きさでは使わない。
pub const JUMBO_ONLY_ABOVE: i32 = 64;

/// システムのイメージ リストの 1 つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageListSize {
    /// 画像の一辺（画素）。
    pub size: i32,
    /// ジャンボのリストか。
    pub jumbo: bool,
}

/// 描き方。 `list` は、渡したリストの一覧の添字である。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconPlan {
    /// 描く大きさと同じ大きさの画像を、そのまま描く（12.2）。
    Native {
        /// 使うリスト。
        list: usize,
    },
    /// 描く大きさより小さい画像を、元の大きさで、描く領域の中央に描く（引き伸ばさない。 11.4、12.12）。
    Center {
        /// 使うリスト。
        list: usize,
    },
    /// 描く大きさより大きい画像を、方式で縮小して描く。 方式は `None` にならない。
    Scale {
        /// 元にするリスト。
        list: usize,
        /// 縮小の方式。
        scaling: IconScaling,
    },
}

/// 描く大きさ `target` の描き方を決める。 リストがなければ `None`。
///
/// 同じ大きさのリストがあれば、方式によらずそのまま描く。 方式が `None` なら、`target` 以下で最も大きいリストを中央に
/// 描き、ない場合は `Fast` で縮小する。 それ以外の方式は、`target` より大きく最も小さいリストを縮小し、ない場合は、
/// 最も大きいリストを中央に描く。 ジャンボは、`target` が [`JUMBO_ONLY_ABOVE`] を超えるときだけ使う
/// （ジャンボしかない場合を除く）。
#[must_use]
pub fn plan_icon_draw(
    target: i32,
    lists: &[ImageListSize],
    scaling: IconScaling,
) -> Option<IconPlan> {
    // 大きさが 0 以下の指定は、描けない（アイコンを取得しない）。
    if target <= 0 {
        return None;
    }
    let allow_jumbo = target > JUMBO_ONLY_ABOVE || lists.iter().all(|l| l.jumbo);
    let usable = || {
        lists
            .iter()
            .enumerate()
            .filter(move |(_, l)| allow_jumbo || !l.jumbo)
            .map(|(i, l)| (i, l.size))
    };
    if let Some((list, _)) = usable().find(|&(_, s)| s == target) {
        return Some(IconPlan::Native { list });
    }
    let largest_smaller = usable()
        .filter(|&(_, s)| s < target)
        .max_by_key(|&(_, s)| s);
    let smallest_larger = usable()
        .filter(|&(_, s)| s > target)
        .min_by_key(|&(_, s)| s);
    match (scaling, largest_smaller, smallest_larger) {
        (IconScaling::None, Some((list, _)), _) => Some(IconPlan::Center { list }),
        (IconScaling::None, None, Some((list, _))) => Some(IconPlan::Scale {
            list,
            scaling: IconScaling::Fast,
        }),
        (_, _, Some((list, _))) => Some(IconPlan::Scale { list, scaling }),
        (_, Some((list, _)), None) => Some(IconPlan::Center { list }),
        (_, None, None) => None,
    }
}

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
                    (i, (hi.min(b) - lo.max(a)) as u64)
                })
                .collect()
        })
        .collect()
}

/// 事前乗算した画像を、面積平均（ボックス フィルター）で `dw` × `dh` に縮小する。
///
/// `src` は `sw` × `sh` の行優先の画素。 縮小後の各画素は、元の画像で重なる範囲の、面積で重み付けした平均（四捨五入）
/// である。 大きさが 0 の場合と、画素の数が大きさと一致しない場合は、空を返す（呼び出し側は、縮小なしの描き方にする）。
#[must_use]
pub fn downscale_area(src: &[u32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u32> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || sw.checked_mul(sh) != Some(src.len()) {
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
                for &(x, kx) in col {
                    // 重みの表の番号は、元の大きさの範囲内である（`axis_weights` の作り方による）。
                    let p = src.get(y * sw + x).copied().unwrap_or(0);
                    let k = ky * kx;
                    for (c, a) in acc.iter_mut().enumerate() {
                        *a += u64::from((p >> (c * 8)) & 0xFF) * k;
                    }
                }
            }
            let mut px = 0u32;
            for (c, a) in acc.iter().enumerate() {
                // 重みの和が total なので、平均は 255 を超えない。
                let v = (a + total / 2) / total;
                px |= (v as u32) << (c * 8);
            }
            out.push(px);
        }
    }
    out
}

/// 事前乗算していない画素（アイコンの DIB）を、事前乗算する（`AlphaBlend` の `AC_SRC_ALPHA` が前提とする形）。
#[must_use]
pub fn premultiply(px: u32) -> u32 {
    let [a, r, g, b] = px.to_be_bytes();
    let mul = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
    u32::from_be_bytes([a, mul(r), mul(g), mul(b)])
}

/// 1 bpp のマスク（上から下、行は 4 バイト境界）から、画素ごとの透明（ビットが 1）を読む。
/// マスクが短い場合は、足りない画素を不透明とする。
#[must_use]
pub fn mask_transparency(bits: &[u8], width: usize, height: usize) -> Vec<bool> {
    let stride = width.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let byte = bits.get(y * stride + x / 8).copied().unwrap_or(0);
            out.push(byte & (0x80 >> (x % 8)) != 0);
        }
    }
    out
}

/// アルファがすべて 0 の画像（マスクで透過を表すアイコン）に、マスクから不透明度を付ける。
/// アルファを 1 つでも持つ画像は、変えない。 `transparent` が短い場合は、足りない画素を不透明とする。
pub fn apply_mask_alpha(px: &mut [u32], transparent: &[bool]) {
    if px.iter().any(|p| p >> 24 != 0) {
        return;
    }
    for (i, p) in px.iter_mut().enumerate() {
        *p = if transparent.get(i).copied().unwrap_or(false) {
            0
        } else {
            // ここでは、アルファは 0 である。
            *p + 0xFF00_0000
        };
    }
}

#[cfg(test)]
mod tests {
    use super::{
        IconPlan, IconScaling, ImageListSize, apply_mask_alpha, axis_weights, downscale_area,
        mask_transparency, plan_icon_draw, premultiply,
    };

    const ALL: [IconScaling; 4] = [
        IconScaling::Fast,
        IconScaling::Smooth,
        IconScaling::SmoothCached,
        IconScaling::None,
    ];

    /// 150 % の環境の一覧（PoC-13 の実機の値）。
    fn lists_150() -> Vec<ImageListSize> {
        let l = |size, jumbo| ImageListSize { size, jumbo };
        vec![l(24, false), l(48, false), l(72, false), l(256, true)]
    }

    #[test]
    fn ui_12_2_a_list_of_the_same_size_is_drawn_natively_for_every_method() {
        for s in ALL {
            assert_eq!(
                plan_icon_draw(48, &lists_150(), s),
                Some(IconPlan::Native { list: 1 })
            );
            assert_eq!(
                plan_icon_draw(24, &lists_150(), s),
                Some(IconPlan::Native { list: 0 })
            );
        }
    }

    #[test]
    fn ui_12_3_scaling_methods_shrink_the_smallest_larger_list() {
        for s in [
            IconScaling::Fast,
            IconScaling::Smooth,
            IconScaling::SmoothCached,
        ] {
            assert_eq!(
                plan_icon_draw(36, &lists_150(), s),
                Some(IconPlan::Scale {
                    list: 1,
                    scaling: s
                })
            );
            assert_eq!(
                plan_icon_draw(49, &lists_150(), s),
                Some(IconPlan::Scale {
                    list: 2,
                    scaling: s
                })
            );
        }
    }

    #[test]
    fn ui_12_12_none_centers_the_largest_smaller_list_or_falls_back_to_fast() {
        let none = IconScaling::None;
        assert_eq!(
            plan_icon_draw(36, &lists_150(), none),
            Some(IconPlan::Center { list: 0 })
        );
        assert_eq!(
            plan_icon_draw(71, &lists_150(), none),
            Some(IconPlan::Center { list: 1 })
        );
        assert_eq!(
            plan_icon_draw(20, &lists_150(), none),
            Some(IconPlan::Scale {
                list: 0,
                scaling: IconScaling::Fast
            })
        );
    }

    #[test]
    fn ui_11_4_jumbo_is_used_only_above_64_and_lists_are_never_stretched() {
        let s = IconScaling::Smooth;
        let l = |size, jumbo| ImageListSize { size, jumbo };
        let small = vec![l(16, false), l(32, false), l(48, false), l(256, true)];
        assert_eq!(
            plan_icon_draw(64, &small, s),
            Some(IconPlan::Center { list: 2 })
        );
        assert_eq!(
            plan_icon_draw(65, &small, s),
            Some(IconPlan::Scale {
                list: 3,
                scaling: s
            })
        );
        let tiny = vec![l(16, false), l(32, false)];
        for m in ALL {
            assert_eq!(
                plan_icon_draw(40, &tiny, m),
                Some(IconPlan::Center { list: 1 })
            );
        }
        let only_jumbo = vec![l(256, true)];
        assert_eq!(
            plan_icon_draw(32, &only_jumbo, s),
            Some(IconPlan::Scale {
                list: 0,
                scaling: s
            })
        );
        assert_eq!(plan_icon_draw(32, &[], s), None);
    }

    #[test]
    fn ui_12_5_same_size_is_identity_and_halving_averages_two_by_two() {
        let src: Vec<u32> = (0..12).map(|i| 0xFF00_0000 | (i * 0x0001_0203)).collect();
        assert_eq!(downscale_area(&src, 4, 3, 4, 3), src);
        let (w, k, r, t) = (0xFFFF_FFFF, 0xFF00_0000, 0xFFFF_0000, 0x0000_0000);
        let src = vec![w, k, r, t, k, w, t, r];
        assert_eq!(
            downscale_area(&src, 4, 2, 2, 1),
            vec![0xFF80_8080, 0x8080_0000]
        );
    }

    #[test]
    fn ui_12_5_a_non_integer_ratio_weights_by_overlap() {
        // 3 画素を 2 画素に: 縮小後の 0 は元の 0（重み 2）と 1（重み 1）、1 は元の 1（重み 1）と 2（重み 2）。
        let src = vec![0xFF00_0000, 0xFF00_00FF, 0xFF00_00C0];
        // (0*2 + 255*1) / 3 = 85、(255*1 + 192*2) / 3 = 213
        assert_eq!(
            downscale_area(&src, 3, 1, 2, 1),
            vec![0xFF00_0055, 0xFF00_00D5]
        );
        // 縦も同じ重みになる。
        assert_eq!(
            downscale_area(&src, 1, 3, 1, 2),
            vec![0xFF00_0055, 0xFF00_00D5]
        );
    }

    #[test]
    fn ui_12_5_weights_sum_to_the_source_size_and_uniform_images_stay_uniform() {
        for (s, d) in [(48, 36), (48, 30), (72, 54), (256, 80), (32, 24), (7, 3)] {
            for row in axis_weights(s, d) {
                assert_eq!(
                    row.iter().map(|(_, k)| k).sum::<u64>(),
                    s as u64,
                    "{s}->{d}"
                );
                assert!(
                    row.iter().all(|&(i, k)| k > 0 && i < s),
                    "{s}->{d}: {row:?}"
                );
            }
        }
        let src = vec![0x80_40_20_10u32; 48 * 48];
        for d in [36, 30, 24, 20, 17] {
            let out = downscale_area(&src, 48, 48, d, d);
            assert_eq!(out.len(), d * d);
            assert!(out.iter().all(|&p| p == 0x80_40_20_10), "{d}");
        }
    }

    #[test]
    fn ui_12_5_zero_sizes_and_a_wrong_pixel_count_give_an_empty_image() {
        assert!(downscale_area(&[], 0, 0, 4, 4).is_empty());
        assert!(downscale_area(&[], 0, 1, 1, 1).is_empty());
        assert!(downscale_area(&[], 1, 0, 1, 1).is_empty());
        assert!(downscale_area(&[1], 1, 1, 0, 1).is_empty());
        assert!(downscale_area(&[1], 1, 1, 1, 0).is_empty());
        assert!(downscale_area(&[1, 2], 1, 1, 1, 1).is_empty());
        assert!(downscale_area(&[1], 2, 1, 1, 1).is_empty());
        assert_eq!(downscale_area(&[7], 1, 1, 1, 1), vec![7]);
    }

    #[test]
    fn ui_12_5_premultiply_scales_color_by_alpha() {
        assert_eq!(premultiply(0xFFFF_8000), 0xFFFF_8000);
        assert_eq!(premultiply(0x00FF_FFFF), 0x0000_0000);
        assert_eq!(premultiply(0x80FF_0000), 0x8080_0000);
        assert_eq!(premultiply(0x8000_FF00), 0x8000_8000);
        assert_eq!(premultiply(0x8000_00FF), 0x8000_0080);
        // 四捨五入: 1 * 128 / 255 = 0.50 → 1、1 * 127 / 255 = 0.498 → 0
        assert_eq!(premultiply(0x8000_0001), 0x8000_0001);
        assert_eq!(premultiply(0x7F00_0001), 0x7F00_0000);
    }

    #[test]
    fn ui_12_5_the_mask_is_read_per_bit_with_four_byte_rows() {
        // 幅 9（1 行 4 バイト）、高さ 2。 1 行目は x=0 と x=8、2 行目は x=1 が透明。
        let bits = [0x80, 0x80, 0, 0, 0x40, 0x00, 0, 0];
        let t = mask_transparency(&bits, 9, 2);
        let expect: Vec<bool> = (0..18).map(|i| [0, 8, 10].contains(&i)).collect();
        assert_eq!(t, expect);
        assert_eq!(
            mask_transparency(&[0xFF], 2, 2),
            vec![true, true, false, false]
        );
        assert!(mask_transparency(&[], 0, 3).is_empty());
    }

    #[test]
    fn ui_12_5_mask_alpha_is_applied_only_to_images_without_alpha() {
        let mut px = vec![0x0011_2233, 0x0044_5566, 0x0077_8899];
        apply_mask_alpha(&mut px, &[false, true]);
        assert_eq!(px, vec![0xFF11_2233, 0, 0xFF77_8899]);
        let mut with_alpha = vec![0x0011_2233, 0x0144_5566];
        apply_mask_alpha(&mut with_alpha, &[true, true]);
        assert_eq!(with_alpha, vec![0x0011_2233, 0x0144_5566]);
    }

    /// 全体レビュー UIR-13: 大きさが 0 以下の描画の指定と、出力の幅か高さが 0 の縮小は、何もしない。
    #[test]
    fn ui_12_13_non_positive_targets_and_empty_outputs_are_rejected() {
        let lists = [ImageListSize {
            size: 16,
            jumbo: false,
        }];
        for target in [0, -1, i32::MIN] {
            assert_eq!(
                plan_icon_draw(target, &lists, IconScaling::Fast),
                None,
                "{target}"
            );
        }
        assert!(plan_icon_draw(16, &lists, IconScaling::Fast).is_some());
        let src = vec![0u32; 16];
        assert!(downscale_area(&src, 4, 4, 0, 2).is_empty());
        assert!(downscale_area(&src, 4, 4, 2, 0).is_empty());
        assert!(downscale_area(&src, 4, 4, 2, 2).len() == 4);
        // 画素の数が合わない、乗算があふれる大きさは、空。
        assert!(downscale_area(&src, 4, 3, 2, 2).is_empty());
        assert!(downscale_area(&src, usize::MAX, 2, 2, 2).is_empty());
    }
}
