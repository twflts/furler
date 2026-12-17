//! 候補の一覧のスクロールバーの計算（`list-scrollbar`）。 OS に依存しない純粋な関数だけを持つ。
//!
//! `classic`（OS の標準のバー）と `modern`（自前のバー）が、バーを出すかの判定、領域の分割、つまみの長さと位置、
//! つまみの位置から先頭の行への逆算を共有する。 画素の計算は `u128` で行い、結果を `i32` に収める
//! （件数が極端に大きくても、あふれない）。

use super::layout::{Rect, scale};

/// `modern` のバーの幅（96 DPI の画素。 `list-scrollbar/4.3`）。
pub const MODERN_BAR_WIDTH: i32 = 8;
/// `modern` のつまみの幅（静止時。 96 DPI の画素）。
pub const MODERN_THUMB_WIDTH: i32 = 4;
/// `modern` のつまみの幅（ホバーとドラッグの間。 96 DPI の画素）。
pub const MODERN_THUMB_WIDTH_ACTIVE: i32 = 6;
/// つまみの長さの下限（96 DPI の画素。 `list-scrollbar/2.4`）。
pub const MIN_THUMB_LEN: i32 = 16;
/// `modern` のつまみの色を、一覧の背景に文字の色を混ぜて作る割合（静止時。 %。 `list-scrollbar/4.4`）。
pub const THUMB_MIX_REST_PERCENT: u8 = 35;
/// 同じ割合（ホバーとドラッグの間。 %）。
pub const THUMB_MIX_ACTIVE_PERCENT: u8 = 60;

/// スクロールの状態。 `rows` は 1 以上（表示の行数）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scroll {
    /// 一覧の項目の件数。
    pub count: usize,
    /// 表示の行数。
    pub rows: usize,
    /// 先頭に表示している行の添字。
    pub top: usize,
}

impl Scroll {
    /// 先頭の行の最大値（件数が行数以下なら 0）。
    fn max_top(self) -> usize {
        self.count.saturating_sub(self.rows)
    }
}

/// つまみの位置（トラックの上端から）と長さ（画素）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thumb {
    pub offset: i32,
    pub len: i32,
}

/// トラック上の位置が指す部分。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarPart {
    /// つまみ。
    Thumb,
    /// つまみより上の空き部分。
    Before,
    /// つまみより下の空き部分。
    After,
}

/// 件数が表示の行数を超えるとき、バーを出す（`list-scrollbar/2.1`、`2.2`）。
#[must_use]
pub fn bar_needed(count: usize, rows: usize) -> bool {
    count > rows
}

/// バーの幅（画素）。 `modern` は 96 DPI の定数を DPI 倍、`classic` は呼び出し側が DPI で得た OS の幅（`system_px`）。
/// DPI が 0 のときは 96 として扱う。
#[must_use]
pub fn bar_width(modern: bool, system_px: i32, dpi: u32) -> i32 {
    if modern {
        scale(MODERN_BAR_WIDTH, normalize_dpi(dpi))
    } else {
        system_px.max(0)
    }
}

/// つまみの長さの下限（画素。 96 DPI で 16 画素の DPI 倍）。
#[must_use]
pub fn min_thumb_len(dpi: u32) -> i32 {
    scale(MIN_THUMB_LEN, normalize_dpi(dpi))
}

fn normalize_dpi(dpi: u32) -> u32 {
    if dpi == 0 { 96 } else { dpi }
}

/// 一覧の矩形を、行の領域とバーの矩形に分ける（バーは右端）。 `needed` が偽、または `width` が 0 以下のとき、
/// バーの矩形は幅 0 で、行の領域は一覧の矩形と同じである（`list-scrollbar/1.2`、`2.3`）。 `width` は、一覧の幅に収める。
#[must_use]
pub fn split_list(list: Rect, width: i32, needed: bool) -> (Rect, Rect) {
    let width = if needed {
        width.clamp(0, list.width().max(0))
    } else {
        0
    };
    let bar = Rect {
        left: list.right - width,
        top: list.top,
        right: list.right,
        bottom: list.bottom,
    };
    let rows_area = Rect {
        left: list.left,
        top: list.top,
        right: bar.left,
        bottom: list.bottom,
    };
    (rows_area, bar)
}

fn to_i32(value: u128) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// トラックの長さに対する、つまみの長さと位置（`list-scrollbar/2.4`）。 長さは、表示の行数を件数で割った割合に比例し、
/// `min_len` 以上、トラックの長さ以下。 件数が行数以下のときは、トラック全体を覆う。
#[must_use]
pub fn thumb(track_len: i32, s: Scroll, min_len: i32) -> Thumb {
    let track = track_len.max(0);
    if !bar_needed(s.count, s.rows) || track == 0 {
        return Thumb {
            offset: 0,
            len: track,
        };
    }
    let proportional = to_i32(u128::from(track.unsigned_abs()) * s.rows as u128 / s.count as u128);
    let len = proportional.max(min_len).min(track);
    let travel = u128::from((track - len).unsigned_abs());
    let max_top = s.max_top() as u128;
    let top = (s.top as u128).min(max_top);
    Thumb {
        offset: to_i32(travel * top / max_top),
        len,
    }
}

/// つまみの位置（トラックの上端から）から、先頭の行を求める（`thumb` の逆算。 `list-scrollbar/2.7`）。
/// 0 で先頭、つまみが下端のとき最大（件数 - 行数）。 範囲外の位置は、端に収める。
#[must_use]
pub fn top_from_thumb_offset(track_len: i32, s: Scroll, min_len: i32, offset: i32) -> usize {
    let len = thumb(track_len, s, min_len).len;
    let travel = u128::from((track_len.max(0) - len).unsigned_abs());
    let max_top = s.max_top() as u128;
    if travel == 0 || max_top == 0 {
        return 0;
    }
    let offset = u128::from(offset.clamp(0, to_i32(travel)).unsigned_abs());
    // 四捨五入して、最寄りの行にする。 両端は、厳密に先頭と最大になる。
    let top = (offset * max_top + travel / 2) / travel;
    usize::try_from(top.min(max_top)).unwrap_or(s.max_top())
}

/// トラック上の位置（上端から）が、つまみか、その上か、その下か。 トラックの外は `None`。
#[must_use]
pub fn hit(track_len: i32, s: Scroll, min_len: i32, y: i32) -> Option<BarPart> {
    if track_len <= 0 || y < 0 || y >= track_len {
        return None;
    }
    let t = thumb(track_len, s, min_len);
    Some(if y < t.offset {
        BarPart::Before
    } else if y < t.offset + t.len {
        BarPart::Thumb
    } else {
        BarPart::After
    })
}

/// 空き部分のクリックの移動先（表示の行数ぶん、その向きへ。 範囲に収める。 `list-scrollbar/3.2`）。
#[must_use]
pub fn page_top(s: Scroll, forward: bool) -> usize {
    if forward {
        s.top.saturating_add(s.rows).min(s.max_top())
    } else {
        s.top.saturating_sub(s.rows).min(s.max_top())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(count: usize, rows: usize, top: usize) -> Scroll {
        Scroll { count, rows, top }
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// list-scrollbar/2.1、2.2: 件数が表示の行数を超えるときだけ、バーが要る。
    #[test]
    fn list_scrollbar_2_1_bar_is_needed_only_when_count_exceeds_rows() {
        assert!(!bar_needed(0, 10));
        assert!(!bar_needed(9, 10));
        assert!(!bar_needed(10, 10));
        assert!(bar_needed(11, 10));
        assert!(bar_needed(1, 0), "行数 0 は、前提の外。 件数が上回るので真");
    }

    /// list-scrollbar/4.3、4.7: `modern` の幅は 96 DPI で 8 画素の DPI 倍。 `classic` は、OS の幅をそのまま使う。
    #[test]
    fn list_scrollbar_4_7_bar_width_and_min_thumb_scale_with_dpi() {
        for (dpi, width, min_len) in [(96, 8, 16), (120, 10, 20), (144, 12, 24), (192, 16, 32)] {
            assert_eq!(bar_width(true, 99, dpi), width, "modern @ {dpi}");
            assert_eq!(min_thumb_len(dpi), min_len, "min @ {dpi}");
        }
        assert_eq!(bar_width(true, 0, 0), 8, "DPI 0 は 96 として扱う");
        assert_eq!(min_thumb_len(0), 16);
        assert_eq!(bar_width(false, 17, 96), 17);
        assert_eq!(
            bar_width(false, 25, 144),
            25,
            "classic の値は、呼び出し側が DPI で得た値"
        );
        assert_eq!(bar_width(false, -3, 96), 0);
    }

    /// list-scrollbar/1.2、2.3: バーを出さないとき、行の領域は一覧の矩形と同じ。 出すとき、右端にバーを置く。
    #[test]
    fn list_scrollbar_2_3_split_list_reserves_the_right_edge_only_when_needed() {
        let list = rect(10, 20, 210, 120);
        let (rows, bar) = split_list(list, 8, true);
        assert_eq!(rows, rect(10, 20, 202, 120));
        assert_eq!(bar, rect(202, 20, 210, 120));
        for (width, needed) in [(8, false), (0, true), (-5, true)] {
            let (rows, bar) = split_list(list, width, needed);
            assert_eq!(rows, list, "{width} {needed}");
            assert_eq!(
                (bar.width(), bar.right, bar.top, bar.bottom),
                (0, 210, 20, 120)
            );
        }
        let (rows, bar) = split_list(list, 500, true);
        assert_eq!(bar, rect(10, 20, 210, 120), "一覧の幅に収める");
        assert_eq!(rows.width(), 0);
    }

    /// list-scrollbar/2.4: つまみの長さは、行数 / 件数に比例し、下限とトラックの長さに収める。 位置は、先頭の行に比例する。
    #[test]
    fn list_scrollbar_2_4_thumb_length_and_offset() {
        // 20 件、10 行、トラック 100: 長さ 50。 移動できる距離 50、先頭の行は 0〜10。
        assert_eq!(thumb(100, s(20, 10, 0), 16), Thumb { offset: 0, len: 50 });
        assert_eq!(
            thumb(100, s(20, 10, 5), 16),
            Thumb {
                offset: 25,
                len: 50
            }
        );
        assert_eq!(
            thumb(100, s(20, 10, 10), 16),
            Thumb {
                offset: 50,
                len: 50
            }
        );
        // 先頭の行が最大を超えても、最大に収める。
        assert_eq!(
            thumb(100, s(20, 10, 99), 16),
            Thumb {
                offset: 50,
                len: 50
            }
        );
        // 長さの下限: 1000 件で、比例の長さは 1。 下限 16 に引き上げる。 移動できる距離 84。
        assert_eq!(thumb(100, s(1000, 10, 0), 16), Thumb { offset: 0, len: 16 });
        assert_eq!(
            thumb(100, s(1000, 10, 495), 16),
            Thumb {
                offset: 42,
                len: 16
            }
        );
        assert_eq!(
            thumb(100, s(1000, 10, 990), 16),
            Thumb {
                offset: 84,
                len: 16
            }
        );
        // 下限は、DPI 倍した値を渡す。 トラックが下限より短いときは、トラック全体。
        assert_eq!(thumb(10, s(100, 10, 30), 16), Thumb { offset: 0, len: 10 });
        // 件数が行数以下、または 0 件: トラック全体。 トラックが 0 以下: 長さ 0。
        assert_eq!(
            thumb(100, s(10, 10, 0), 16),
            Thumb {
                offset: 0,
                len: 100
            }
        );
        assert_eq!(
            thumb(100, s(0, 10, 0), 16),
            Thumb {
                offset: 0,
                len: 100
            }
        );
        assert_eq!(thumb(0, s(50, 10, 0), 16), Thumb { offset: 0, len: 0 });
        assert_eq!(thumb(-4, s(50, 10, 0), 16), Thumb { offset: 0, len: 0 });
    }

    /// list-scrollbar/2.4: 巨大な件数でも、あふれず、長さは下限で止まる。
    #[test]
    fn list_scrollbar_2_4_huge_counts_do_not_overflow() {
        let huge = s(usize::MAX, 10, usize::MAX);
        assert_eq!(thumb(i32::MAX, huge, 16).len, 16);
        let t = thumb(1000, s(usize::MAX, 10, usize::MAX - 10), 16);
        assert_eq!(
            t,
            Thumb {
                offset: 984,
                len: 16
            }
        );
        assert_eq!(
            top_from_thumb_offset(1000, huge, 16, i32::MAX),
            usize::MAX - 10
        );
        assert_eq!(top_from_thumb_offset(1000, huge, 16, 0), 0);
    }

    /// list-scrollbar/2.7: つまみを端まで動かすと、先頭と最後。 範囲外の位置は端に収める。 四捨五入で最寄りの行にする。
    #[test]
    fn list_scrollbar_2_7_top_from_thumb_offset() {
        let sc = s(20, 10, 0); // トラック 100: 長さ 50、移動できる距離 50、最大 10
        assert_eq!(top_from_thumb_offset(100, sc, 16, 0), 0);
        assert_eq!(top_from_thumb_offset(100, sc, 16, 25), 5);
        assert_eq!(top_from_thumb_offset(100, sc, 16, 50), 10);
        assert_eq!(top_from_thumb_offset(100, sc, 16, 51), 10);
        assert_eq!(top_from_thumb_offset(100, sc, 16, i32::MAX), 10);
        assert_eq!(top_from_thumb_offset(100, sc, 16, -3), 0);
        assert_eq!(
            top_from_thumb_offset(100, sc, 16, 12),
            2,
            "2.4 を切り捨てる"
        );
        assert_eq!(
            top_from_thumb_offset(100, sc, 16, 13),
            3,
            "2.6 を切り上げる"
        );
        // 動かせないとき: 件数が行数以下、トラックが短い。
        assert_eq!(top_from_thumb_offset(100, s(5, 10, 0), 16, 40), 0);
        assert_eq!(top_from_thumb_offset(10, s(100, 10, 0), 16, 5), 0);
        assert_eq!(top_from_thumb_offset(0, sc, 16, 5), 0);
    }

    /// list-scrollbar/2.4、2.7: つまみの位置と、先頭の行の往復が、1 行以内で一致する。 両端は厳密に一致する。
    #[test]
    fn list_scrollbar_2_7_round_trip_is_within_one_row() {
        for (count, rows, track) in [
            (20, 10, 100),
            (1000, 10, 100),
            (37, 5, 83),
            (11, 10, 240),
            (100_000, 30, 500),
        ] {
            let max_top = count - rows;
            let probe = [0, 1, max_top / 3, max_top / 2, max_top - 1, max_top];
            for top in probe {
                let sc = s(count, rows, top);
                let t = thumb(track, sc, 16);
                let back = top_from_thumb_offset(track, sc, 16, t.offset);
                if top == 0 || top == max_top {
                    assert_eq!(back, top, "端: {count} {rows} {track}");
                }
                // トラックの 1 画素が、複数の行に当たる（1000 件で 84 画素）ときは、1 画素ぶんの行数以内。
                let per_pixel = max_top.div_ceil((track - t.len).max(1) as usize);
                assert!(
                    back.abs_diff(top) <= per_pixel.max(1),
                    "{count} {rows} {track} {top} -> {back}"
                );
            }
        }
    }

    /// list-scrollbar/3.1、3.2: トラック上の位置が、つまみ、上、下のどれか。 外は `None`。
    #[test]
    fn list_scrollbar_3_1_hit_finds_the_part_under_the_pointer() {
        let sc = s(20, 10, 5); // つまみ: 25 以上 75 未満
        for (y, want) in [
            (0, Some(BarPart::Before)),
            (24, Some(BarPart::Before)),
            (25, Some(BarPart::Thumb)),
            (74, Some(BarPart::Thumb)),
            (75, Some(BarPart::After)),
            (99, Some(BarPart::After)),
            (100, None),
            (-1, None),
        ] {
            assert_eq!(hit(100, sc, 16, y), want, "y = {y}");
        }
        assert_eq!(hit(0, sc, 16, 0), None);
    }

    /// list-scrollbar/3.2: 空き部分のクリックは、表示の行数ぶん動かし、範囲に収める。
    #[test]
    fn list_scrollbar_3_2_page_top_moves_by_rows_within_range() {
        assert_eq!(page_top(s(25, 10, 0), true), 10);
        assert_eq!(page_top(s(25, 10, 10), true), 15, "最大に収める");
        assert_eq!(page_top(s(25, 10, 15), true), 15);
        assert_eq!(page_top(s(25, 10, 15), false), 5);
        assert_eq!(page_top(s(25, 10, 3), false), 0);
        assert_eq!(page_top(s(25, 10, 0), false), 0);
        assert_eq!(page_top(s(5, 10, 0), true), 0, "件数が行数以下");
        assert_eq!(page_top(s(25, 10, usize::MAX), true), 15, "あふれない");
    }
}
