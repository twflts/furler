"""scripts/check_gui_evidence.py の試験（合成画像で、判定の規則を確かめる）。

実行: python3 -m unittest discover -s tests/scripts -v
"""

import csv
import io
import re
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
sys.path.insert(0, str(ROOT / "scripts"))

import check_gui_evidence as c  # noqa: E402
from image_sheet import write_png  # noqa: E402

W = 400
BG = (240, 240, 240)
BAND = (204, 232, 255)
INPUT = (255, 255, 255)
STATUS = (30, 30, 30)
DPIS = (96, 120, 144, 192)


class Layout:
    """DPI ごとの合成画像の配置。 実機の測定（120 DPI）を、96 DPI の値に直して持つ。

    入力欄は 60 画素（96 DPI）まで、最初の行は 66.4 画素から、行の高さは 36 画素、
    一覧は 10 行。 jitter は、行の高さの丸めの誤差（画素）。
    """

    def __init__(self, dpi: int, jitter: int = 0, input_extra: int = 0) -> None:
        s = dpi / 96
        self.dpi = dpi
        self.input_end = round(60 * s) + input_extra
        self.first_row = round(66.4 * s) + jitter
        self.pitch = round(36 * s) + jitter
        self.height = round(487 * s)
        self.status_top = self.first_row + 10 * self.pitch + round(4 * s)

    def top_of(self, row: int) -> int:
        """row 行目（0 始まり）の上端の位置。"""
        return self.first_row + row * self.pitch

    def rows(
        self,
        band_row: int | None = 0,
        extra: dict[tuple[int, int], tuple[int, int, int]] | None = None,
        band_height: int | None = None,
    ) -> list[bytes]:
        """入力欄、一覧、状態の行を持つ画像の行（RGB）を作る。"""
        band = self.pitch if band_height is None else band_height
        top = None if band_row is None else self.top_of(band_row)
        out = []
        for y in range(self.height):
            if y < self.input_end:
                color = INPUT
            elif y >= self.status_top:
                color = STATUS
            else:
                color = BG
            if top is not None and top <= y < top + band:
                color = BAND
            out.append(bytes(color) * W)
        for (x, y), color in (extra or {}).items():
            row = bytearray(out[y])
            row[x * 3 : x * 3 + 3] = bytes(color)
            out[y] = bytes(row)
        return out

    def image(self, *args, **kwargs):
        """Image（幅、高さ、1 画素のバイト数、行）を作る。"""
        rows = self.rows(*args, **kwargs)
        return (W, self.height, 3, rows)


def every_layout():
    """すべての DPI と、丸めの誤差（行 -1、0、+1。 入力欄 0、+2）の配置。"""
    return [
        Layout(d, j, e) for d in DPIS for j in (-1, 0, 1) for e in (0, 2)
    ]


class ScaleTests(unittest.TestCase):
    def test_lengths_and_areas_scale_with_dpi(self):
        self.assertEqual(c.scaled(63.0, 96), 63)
        self.assertEqual(c.scaled(63.0, 120), 79)
        self.assertEqual(c.scaled(9.6, 120), 12)
        self.assertEqual(c.scaled_area(19.2, 120), 30)
        self.assertEqual(c.scaled_area(64.0, 120), 100)
        self.assertEqual(c.scaled_area(64.0, 192), 256)

    def test_the_input_boundary_lies_between_the_input_and_the_first_row(self):
        # 入力欄の下端と、最初の行の上端の間に、境界が入る（DPI と丸めの誤差によらず）。
        for lay in every_layout():
            boundary = c.scaled(c.INPUT_BOTTOM_96, lay.dpi)
            self.assertGreaterEqual(boundary, lay.input_end, lay.dpi)
            self.assertLessEqual(boundary, lay.first_row, lay.dpi)


class MeasuredGeometryTests(unittest.TestCase):
    """実機の撮影（120 DPI、2026-12-02）の測定値と、定数の対応。"""

    def test_the_constants_match_the_measured_geometry_at_120_dpi(self):
        # 余白 20 画素。 ウィンドウの端の列は x=20 で、背景と混ざる。 一覧の左端は、約 28 から。
        self.assertEqual(c.scaled(c.CAPTURE_MARGIN_96, 120), 20)
        inset = c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, 120)
        self.assertIn(inset, range(23, 27))
        # 状態の行（一覧の最後の行の下から、ウィンドウの下端まで）は、約 34 画素。
        self.assertIn(c.scaled(c.STATUS_HEIGHT_96, 120), range(30, 34))
        # 入力欄は 75 画素まで、最初の行は 83 画素から。
        self.assertIn(c.scaled(c.INPUT_BOTTOM_96, 120), range(75, 84))


class GreaterThanBoundaryTests(unittest.TestCase):
    def verdict(self, ref_pitch: int, pitch: int) -> str:
        lay = Layout(96)

        def at(top: int, height: int):
            rows = lay.rows(None)
            for y in range(top, top + height):
                rows[y] = bytes(BAND) * W
            return (W, lay.height, 3, rows)

        shots = {
            "A1": at(70, ref_pitch), "A1_down": at(70 + ref_pitch, ref_pitch),
            "G1": at(70, pitch), "G1_down": at(70 + pitch, pitch),
        }
        item = {
            "id": "T", "what": "w", "kind": "pitch",
            "shot_a": "G1", "shot_b": "G1_down", "expect": "gt:A1",
        }
        dpis = {n: 96 for n in shots}
        return c.judge_pitch(item, shots, dpis).result

    def test_greater_than_needs_more_than_the_minimum_slack(self):
        # 96 DPI の許容は 2 画素。 差 2 は、許容の内で、「高い」と認めない。 差 3 から認める。
        self.assertEqual(self.verdict(36, 38), "FAIL")
        self.assertEqual(self.verdict(36, 39), "PASS")
        self.assertEqual(self.verdict(36, 36), "FAIL")
        self.assertEqual(self.verdict(36, 30), "FAIL")

    def test_a_missing_reference_fails(self):
        lay = Layout(96)
        shots = {"G1": lay.image(0), "G1_down": lay.image(1)}
        item = {
            "id": "T", "what": "w", "kind": "pitch",
            "shot_a": "G1", "shot_b": "G1_down", "expect": "gt:A1",
        }
        got = c.judge_pitch(item, shots, {"G1": 96, "G1_down": 96})
        self.assertEqual(got.result, "FAIL")


class BandTests(unittest.TestCase):
    def test_finds_the_top_of_every_row_at_every_dpi(self):
        for lay in every_layout():
            for row in (0, 1, 3, 8):
                got = c.selected_band_top(lay.image(row), lay.dpi)
                self.assertEqual(got, lay.top_of(row), (lay.dpi, row))

    def test_no_band_gives_none(self):
        for lay in every_layout():
            self.assertIsNone(
                c.selected_band_top(lay.image(None), lay.dpi), lay.dpi
            )

    def test_text_pixels_inside_the_band_do_not_move_the_top(self):
        # 走査する 5 か所のうち、2 か所に文字（暗い画素）が入る。
        for lay in every_layout():
            y = lay.top_of(2) + 5
            dark = {(int(W * r), y + i): (0, 0, 0) for i, r in ((0, 0.40), (1, 0.45))}
            got = c.selected_band_top(lay.image(2, dark), lay.dpi)
            self.assertEqual(got, lay.top_of(2), lay.dpi)

    def test_a_band_in_the_status_area_is_ignored(self):
        for lay in every_layout():
            rows = lay.rows(2)
            for y in range(lay.status_top + 2, lay.height - 2):
                rows[y] = bytes((10, 200, 10)) * W
            got = c.selected_band_top((W, lay.height, 3, rows), lay.dpi)
            self.assertEqual(got, lay.top_of(2), lay.dpi)

    def test_the_longest_run_of_the_band_color_is_the_selected_row(self):
        # 同じ色の短い連続が、ほかにあっても、長い連続を選ぶ。
        for lay in every_layout():
            rows = lay.rows(2)
            short = c.scaled(c.MIN_BAND_RUN_96, lay.dpi) + 2
            start = lay.top_of(6) + 3
            for y in range(start, start + short):
                rows[y] = bytes(BAND) * W
            got = c.selected_band_top((W, lay.height, 3, rows), lay.dpi)
            self.assertEqual(got, lay.top_of(2), lay.dpi)

    def test_a_run_shorter_than_the_minimum_is_not_a_band(self):
        for lay in every_layout():
            short = c.scaled(c.MIN_BAND_RUN_96, lay.dpi) - 1
            got = c.selected_band_top(
                lay.image(2, band_height=short), lay.dpi
            )
            self.assertIsNone(got, lay.dpi)

    def test_the_dpi_changes_the_minimum_run(self):
        # 96 DPI で 10 画素の連続は帯だが、192 DPI では、短すぎて帯でない。
        lay = Layout(96)
        self.assertIsNotNone(c.selected_band_top(lay.image(2, band_height=10), 96))
        self.assertIsNone(c.selected_band_top(lay.image(2, band_height=10), 192))


class RegionTests(unittest.TestCase):
    def test_identical_images_have_no_difference(self):
        for lay in every_layout():
            self.assertEqual(
                c.region_diff_pixels(lay.image(1), lay.image(1), lay.dpi), 0
            )

    def test_difference_is_counted_below_the_input_area_only(self):
        for lay in every_layout():
            a = lay.image(1)
            caret = {(50, y): (0, 0, 0) for y in range(2, lay.input_end - 1)}
            self.assertEqual(
                c.region_diff_pixels(a, lay.image(1, caret), lay.dpi), 0, lay.dpi
            )
            y0 = lay.first_row + 2
            below = {(50, y): (0, 0, 0) for y in range(y0, y0 + 8)}
            self.assertEqual(
                c.region_diff_pixels(a, lay.image(1, below), lay.dpi), 8, lay.dpi
            )

    def test_a_difference_in_the_first_row_is_counted(self):
        # 最初の行の上端から 2 画素の位置は、DPI によらず、比べる領域に入る。
        for lay in every_layout():
            a = lay.image(None)
            edge = {(50, lay.first_row + 1): (0, 0, 0)}
            self.assertEqual(
                c.region_diff_pixels(a, lay.image(None, edge), lay.dpi), 1, lay.dpi
            )

    def inset(self, lay: Layout) -> int:
        return c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, lay.dpi)

    def test_the_margin_and_the_window_edge_are_ignored(self):
        # 余白と端には、背景のウィンドウが写り、撮影のたびに変わる。
        for lay in every_layout():
            inset = self.inset(lay)
            ys = range(lay.first_row, lay.height - inset)
            left = {(x, y): (0, 0, 0) for x in range(inset) for y in ys}
            right = {(x, y): (0, 0, 0) for x in range(W - inset, W) for y in ys}
            bottom = {
                (x, y): (0, 0, 0)
                for x in range(inset, W - inset)
                for y in range(lay.height - inset, lay.height)
            }
            a = lay.image(1)
            for extra in (left, right, bottom):
                got = c.region_diff_pixels(a, lay.image(1, extra), lay.dpi)
                self.assertEqual(got, 0, lay.dpi)

    def test_the_pixels_just_inside_the_edge_are_counted(self):
        for lay in every_layout():
            inset = self.inset(lay)
            a = lay.image(1)
            for pos in ((inset, lay.first_row + 5),
                        (W - inset - 1, lay.first_row + 5),
                        (100, lay.height - inset - 1)):
                got = c.region_diff_pixels(a, lay.image(1, {pos: (0, 0, 0)}), lay.dpi)
                self.assertEqual(got, 1, (lay.dpi, pos))

    def test_the_input_band_is_compared_even_when_the_window_height_differs(self):
        """下に行（エラーなど）が増えて、高さが違う 2 枚でも、入力欄の帯は比べられる（全体は、比べられない）。"""
        lay = Layout(120)
        a = lay.image(1)
        taller = (a[0], a[1] + 40, a[2], a[3] + [a[3][-1]] * 40)
        self.assertIsNone(c.region_diff_pixels(a, taller, lay.dpi))
        self.assertEqual(
            c.region_diff_pixels(a, taller, lay.dpi, False, True), 0
        )
        # 帯の中の違いは、高さが違っても、数える。 幅が違えば、比べられない。
        inset = self.inset(lay)
        changed = lay.image(1, {(100, inset + 2): (0, 0, 0)})
        taller_changed = (
            changed[0], changed[1] + 40, changed[2], changed[3] + [changed[3][-1]] * 40
        )
        self.assertEqual(
            c.region_diff_pixels(a, taller_changed, lay.dpi, False, True), 1
        )
        narrower = (a[0] - 10, a[1], a[2], a[3])
        self.assertIsNone(
            c.region_diff_pixels(a, narrower, lay.dpi, False, True)
        )

    def test_the_status_line_is_excluded_only_for_the_list_kinds(self):
        for lay in every_layout():
            inset = self.inset(lay)
            status = c.scaled(c.STATUS_HEIGHT_96, lay.dpi)
            a = lay.image(1)
            in_status = {(100, lay.height - inset - 1): (0, 0, 0)}
            above = {(100, lay.height - inset - status - 1): (0, 0, 0)}
            b1, b2 = lay.image(1, in_status), lay.image(1, above)
            self.assertEqual(c.region_diff_pixels(a, b1, lay.dpi), 1, lay.dpi)
            self.assertEqual(c.region_diff_pixels(a, b1, lay.dpi, True), 0, lay.dpi)
            self.assertEqual(c.region_diff_pixels(a, b2, lay.dpi, True), 1, lay.dpi)

    def test_list_kinds_judge_without_the_status_line(self):
        lay = Layout(120)
        inset = self.inset(lay)
        warn = {(x, lay.height - inset - 3): (200, 0, 0) for x in range(60, 300)}
        shots = {"a": lay.image(1), "b": lay.image(1, warn)}
        dpis = {"a": 120, "b": 120}

        def judge(kind: str) -> str:
            item = {"id": "T", "what": "w", "kind": kind,
                    "shot_a": "a", "shot_b": "b", "expect": kind}
            return c.judge_region(item, shots, dpis).result

        self.assertEqual(judge("same"), "FAIL")
        self.assertEqual(judge("same_list"), "PASS")
        self.assertEqual(judge("diff"), "PASS")
        self.assertEqual(judge("diff_list"), "FAIL")

    def test_input_kinds_judge_only_the_input_band(self):
        lay = Layout(120)
        inset = self.inset(lay)
        label = {(x, inset + 8): (200, 0, 0) for x in range(60, 300)}
        below = {(x, lay.first_row + 20): (200, 0, 0) for x in range(60, 300)}

        def judge(kind: str, extra: dict) -> str:
            shots = {"a": lay.image(1), "b": lay.image(1, extra)}
            item = {"id": "T", "what": "w", "kind": kind,
                    "shot_a": "a", "shot_b": "b", "expect": kind}
            return c.judge_region(item, shots, {"a": 120, "b": 120}).result

        # 入力欄の中の違いは、diff_input だけが見つける（diff は入力欄を除く）。
        self.assertEqual(judge("diff_input", label), "PASS")
        self.assertEqual(judge("same_input", label), "FAIL")
        self.assertEqual(judge("diff", label), "FAIL")
        # 入力欄より下の違いは、_input では見ない。
        self.assertEqual(judge("diff_input", below), "FAIL")
        self.assertEqual(judge("same_input", below), "PASS")
        # 余白の画素は、入力欄の中でも数えない。
        margin = {(x, inset - 1): (200, 0, 0) for x in range(60, 300)}
        self.assertEqual(judge("same_input", margin), "PASS")

    def test_the_input_band_excludes_the_line_under_the_input_and_the_row_below_it(self):
        """入力欄の下の線と、その直下の行（理由の行）の違いは、入力欄の帯に数えない。 その上の行は数える。"""
        lay = Layout(120)
        guard = c.scaled(c.INPUT_BOTTOM_96 - c.INPUT_BAND_GUARD_96, lay.dpi)
        a = lay.image(1)

        def count(row: int) -> int | None:
            b = lay.image(1, {(100, row): (0, 0, 0)})
            return c.region_diff_pixels(a, b, lay.dpi, False, True)

        self.assertEqual(count(guard - 1), 1)
        self.assertEqual(count(guard), 0)
        self.assertEqual(count(lay.first_row - 1), 0)

    def test_different_sizes_give_none(self):
        a = Layout(96).image(1)
        b = (W, a[1] - 1, 3, a[3][:-1])
        self.assertIsNone(c.region_diff_pixels(a, b))

    def verdict(self, kind: str, count: int, dpi: int) -> c.Verdict:
        lay = Layout(dpi)
        # 250 個を超える個数は、次の行へ続ける。
        extra = {
            (60 + i % 250, lay.first_row + 20 + i // 250): (0, 0, 0)
            for i in range(count)
        }
        shots = {"a": lay.image(1), "b": lay.image(1, extra)}
        item = {
            "id": "T", "what": "w", "kind": kind,
            "shot_a": "a", "shot_b": "b", "expect": kind,
        }
        return c.judge_region(item, shots, {"a": dpi, "b": dpi})

    def test_same_allows_the_scaled_limit(self):
        for dpi in DPIS:
            limit = c.scaled_area(c.SAME_MAX_AREA_96, dpi)
            self.assertEqual(self.verdict("same", limit, dpi).result, "PASS", dpi)
            self.assertEqual(
                self.verdict("same", limit + 1, dpi).result, "FAIL", dpi
            )

    def test_diff_needs_the_scaled_minimum(self):
        for dpi in DPIS:
            least = c.scaled_area(c.DIFF_MIN_AREA_96, dpi)
            self.assertEqual(
                self.verdict("diff", least - 1, dpi).result, "FAIL", dpi
            )
            self.assertEqual(self.verdict("diff", least, dpi).result, "PASS", dpi)

    def test_the_limits_at_120_dpi_are_30_and_100(self):
        self.assertEqual(self.verdict("same", 30, 120).result, "PASS")
        self.assertEqual(self.verdict("same", 31, 120).result, "FAIL")
        self.assertEqual(self.verdict("diff", 99, 120).result, "FAIL")
        self.assertEqual(self.verdict("diff", 100, 120).result, "PASS")

    def test_judge_region_ignores_the_input_area_at_every_dpi(self):
        for lay in every_layout():
            # 入力欄の全体が違う（文字、選択）。 許容の個数を超える広さにする。
            caret = {
                (x, y): (0, 0, 0)
                for x in range(40, 80)
                for y in range(2, lay.input_end - 1)
            }
            shots = {"a": lay.image(1), "b": lay.image(1, caret)}
            item = {
                "id": "T", "what": "w", "kind": "same",
                "shot_a": "a", "shot_b": "b", "expect": "same",
            }
            got = c.judge_region(item, shots, {"a": lay.dpi, "b": lay.dpi})
            self.assertEqual(got.result, "PASS", (lay.dpi, got.actual))

    def test_shots_with_different_dpi_fail(self):
        lay = Layout(96)
        shots = {"a": lay.image(1), "b": lay.image(1)}
        item = {
            "id": "T", "what": "w", "kind": "same",
            "shot_a": "a", "shot_b": "b", "expect": "same",
        }
        got = c.judge_region(item, shots, {"a": 96, "b": 120})
        self.assertEqual(got.result, "FAIL")
        self.assertIn("DPI が違う", got.actual)


class MarkStatusTests(unittest.TestCase):
    """状態の行の一時の文（`mark` の色を、試験用の設定で固有の色にする）の有無の判定。"""

    MAGENTA = (255, 40, 255)

    def marked(self, lay: Layout, y: int, count: int, color=MAGENTA):
        inset = c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, lay.dpi)
        return lay.image(1, {(inset + i, y): color for i in range(count)})

    def judge(self, a, b, dpi: int, expect: str = "appear") -> str:
        item = {"id": "T", "what": "w", "kind": "mark_status",
                "shot_a": "a", "shot_b": "b", "expect": expect}
        return c.judge_mark(item, {"a": a, "b": b}, {"a": dpi, "b": dpi}).result

    def test_the_marker_must_be_absent_before_and_present_after(self):
        for dpi in DPIS:
            lay = Layout(dpi)
            inset = c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, dpi)
            y = lay.height - inset - 2
            need = c.scaled_area(c.MARK_MIN_AREA_96, dpi)
            plain, marked = lay.image(1), self.marked(lay, y, need)
            self.assertEqual(self.judge(plain, marked, dpi), "PASS", dpi)
            self.assertEqual(self.judge(plain, plain, dpi), "FAIL", dpi)
            self.assertEqual(self.judge(marked, marked, dpi), "FAIL", dpi)
            short = self.marked(lay, y, need - 1)
            self.assertEqual(self.judge(plain, short, dpi), "FAIL", dpi)

    def test_disappear_needs_the_marker_before_and_not_after(self):
        lay = Layout(96)
        inset = c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, 96)
        need = c.scaled_area(c.MARK_MIN_AREA_96, 96)
        plain = lay.image(1)
        marked = self.marked(lay, lay.height - inset - 2, need)
        self.assertEqual(self.judge(marked, plain, 96, "disappear"), "PASS")
        self.assertEqual(self.judge(marked, marked, 96, "disappear"), "FAIL")
        self.assertEqual(self.judge(plain, plain, 96, "disappear"), "FAIL")
        self.assertEqual(self.judge(plain, marked, 96, "unknown"), "FAIL")

    def test_a_warning_at_the_right_of_the_status_line_is_not_counted(self):
        # 実機の撮影では、右端の警告（notice）も mark の色で描かれる。 一時の文は、左端から始まる。
        for dpi in DPIS:
            lay = Layout(dpi)
            inset = c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, dpi)
            left = c.scaled(c.MARK_BAND_WIDTH_96, dpi)
            y = lay.height - inset - 2
            need = c.scaled_area(c.MARK_MIN_AREA_96, dpi)
            width = inset + left + need + 5
            rows = [bytes((255, 255, 255)) * width for _ in range(lay.height)]

            def image(x0: int):
                row = bytearray(rows[y])
                for x in range(x0, x0 + need):
                    row[x * 3 : x * 3 + 3] = bytes(self.MAGENTA)
                return (width, lay.height, 3, rows[:y] + [bytes(row)] + rows[y + 1 :])

            self.assertEqual(c.mark_pixels(image(inset + left), dpi), 0, dpi)
            self.assertEqual(c.mark_pixels(image(inset + left - need), dpi), need, dpi)

    def test_status_kinds_compare_only_the_left_of_the_status_line(self):
        # 文字の色が目印でない一時の文（`Starting...`）は、状態の行の左側の画素の違いで判定する。
        for dpi in DPIS:
            lay = Layout(dpi)
            inset = c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, dpi)
            y = lay.height - inset - 2
            need = c.scaled_area(c.DIFF_MIN_AREA_96, dpi)
            allow = c.scaled_area(c.SAME_MAX_AREA_96, dpi)
            left = c.scaled(c.MARK_BAND_WIDTH_96, dpi)
            width = inset + left + need + 10
            plain = [bytes((255, 255, 255)) * width for _ in range(lay.height)]

            def image(x0: int, count: int, row_y: int = y):
                row = bytearray(plain[row_y])
                for x in range(x0, x0 + count):
                    row[x * 3 : x * 3 + 3] = b"\x00\x00\x00"
                return (width, lay.height, 3, plain[:row_y] + [bytes(row)] + plain[row_y + 1 :])

            base = image(0, 0)
            status = c.scaled(c.STATUS_HEIGHT_96, dpi)

            def judge(kind: str, other) -> str:
                item = {"id": "T", "what": "w", "kind": kind,
                        "shot_a": "a", "shot_b": "b", "expect": kind}
                return c.judge_status(item, {"a": base, "b": other}, {"a": dpi, "b": dpi}).result

            self.assertEqual(judge("diff_status", image(inset, need)), "PASS", dpi)
            self.assertEqual(judge("diff_status", image(inset, need - 1)), "FAIL", dpi)
            self.assertEqual(judge("same_status", image(inset, allow)), "PASS", dpi)
            self.assertEqual(judge("same_status", image(inset, allow + 1)), "FAIL", dpi)
            # 右側の違い（警告の出入り）と、状態の行より上の違いは、数えない。
            self.assertEqual(judge("same_status", image(inset + left, need)), "PASS", dpi)
            above = image(inset, need, lay.height - inset - status - 1)
            self.assertEqual(judge("same_status", above), "PASS", dpi)

    def test_status_kinds_need_shots_of_the_same_size(self):
        small, tall = Layout(96).image(1), Layout(120).image(1)
        item = {"id": "T", "what": "w", "kind": "same_status",
                "shot_a": "a", "shot_b": "b", "expect": "same_status"}
        self.assertEqual(
            c.judge_status(item, {"a": small, "b": tall}, {"a": 96, "b": 96}).result, "FAIL")

    def test_only_the_marker_color_in_the_status_band_counts(self):
        lay = Layout(96)
        inset = c.scaled(c.CAPTURE_MARGIN_96 + c.WINDOW_EDGE_96, 96)
        status = c.scaled(c.STATUS_HEIGHT_96, 96)
        inside = lay.height - inset - status
        above = inside - 1
        need = c.scaled_area(c.MARK_MIN_AREA_96, 96)
        self.assertEqual(c.mark_pixels(self.marked(lay, inside, need), 96), need)
        self.assertEqual(c.mark_pixels(self.marked(lay, above, need), 96), 0)
        for other in [(255, 0, 0), (0, 0, 255), (255, 255, 255), (199, 0, 255),
                      (255, 91, 255), (255, 0, 199)]:
            self.assertEqual(
                c.mark_pixels(self.marked(lay, inside, need, other), 96), 0, other)
        for edge in [(200, 0, 255), (255, 90, 255), (255, 0, 200)]:
            self.assertEqual(
                c.mark_pixels(self.marked(lay, inside, need, edge), 96), need, edge)


class PitchTests(unittest.TestCase):
    def verdict(self, lay: Layout, expect: str, rows: tuple[int, int] = (0, 1)):
        shots = {"a": lay.image(rows[0]), "b": lay.image(rows[1])}
        item = {
            "id": "T", "what": "w", "kind": "pitch",
            "shot_a": "a", "shot_b": "b", "expect": expect,
        }
        return c.judge_pitch(item, shots, {"a": lay.dpi, "b": lay.dpi})

    def test_eq_accepts_the_row_height_at_every_dpi(self):
        for dpi in DPIS:
            lay = Layout(dpi)
            got = self.verdict(lay, "eq:36")
            self.assertEqual(got.result, "PASS", (dpi, got.actual))

    def test_eq_rejects_a_different_height(self):
        for dpi in DPIS:
            lay = Layout(dpi)
            self.assertEqual(self.verdict(lay, "eq:48").result, "FAIL", dpi)
            self.assertEqual(self.verdict(lay, "eq:24").result, "FAIL", dpi)

    def test_eq_tolerance_is_ten_percent(self):
        lay = Layout(96)  # 1 行 36 画素
        self.assertEqual(self.verdict(lay, "eq:40").result, "PASS")  # 差 4、許容 4
        self.assertEqual(self.verdict(lay, "eq:41").result, "FAIL")  # 差 5、許容 4.1

    def test_ge_accepts_equal_or_larger_and_rejects_smaller(self):
        for dpi in DPIS:
            lay = Layout(dpi)
            self.assertEqual(self.verdict(lay, "ge:36").result, "PASS", dpi)
            self.assertEqual(self.verdict(lay, "ge:24").result, "PASS", dpi)
            self.assertEqual(self.verdict(lay, "ge:48").result, "FAIL", dpi)

    def test_ge_allows_only_the_minimum_slack(self):
        lay = Layout(96)  # 1 行 36 画素。 許容 2.4 → 2 画素
        self.assertEqual(self.verdict(lay, "ge:38").result, "PASS")
        self.assertEqual(self.verdict(lay, "ge:39").result, "FAIL")

    def test_the_selection_must_move_down(self):
        lay = Layout(120)
        self.assertEqual(self.verdict(lay, "ge:10", (1, 0)).result, "FAIL")

    def test_a_missing_band_fails(self):
        lay = Layout(120)
        self.assertEqual(self.verdict(lay, "ge:10", (0, None)).result, "FAIL")

    def test_shots_with_different_dpi_fail(self):
        lay = Layout(96)
        shots = {"a": lay.image(0), "b": lay.image(1)}
        item = {
            "id": "T", "what": "w", "kind": "pitch",
            "shot_a": "a", "shot_b": "b", "expect": "ge:10",
        }
        got = c.judge_pitch(item, shots, {"a": 96, "b": 120})
        self.assertEqual(got.result, "FAIL")
        self.assertIn("DPI が違う", got.actual)


class RowDeltaTests(unittest.TestCase):
    def items(self, rows: list[tuple[str, str, str, int]]):
        return [
            {
                "id": i, "what": "w", "kind": "row_delta",
                "shot_a": a, "shot_b": b, "expect": str(k),
            }
            for i, a, b, k in rows
        ]

    def shots(self, lay: Layout, rows: dict[str, int | None]):
        shots = {n: lay.image(r) for n, r in rows.items()}
        return shots, {n: lay.dpi for n in rows}

    def test_moves_are_judged_against_the_row_height_at_every_dpi(self):
        for lay in every_layout():
            shots, dpis = self.shots(lay, {"s0": 0, "s1": 1, "s2": 2, "s3": 1, "s4": 3})
            items = self.items(
                [("d1", "s0", "s1", 1), ("d2", "s1", "s2", 1),
                 ("u1", "s2", "s3", -1), ("d3", "s0", "s2", 2),
                 ("d4", "s1", "s4", 2)]
            )
            got = [v.result for v in c.judge_row_deltas(items, shots, dpis)]
            self.assertEqual(got, ["PASS"] * 5, (lay.dpi, lay.pitch))

    def test_wrong_distance_or_direction_fails(self):
        for lay in every_layout():
            shots, dpis = self.shots(lay, {"s0": 0, "s1": 1, "s2": 3, "s3": 0})
            items = self.items(
                [("d1", "s0", "s1", 1), ("x", "s1", "s2", 1), ("y", "s2", "s3", 1)]
            )
            got = [v.result for v in c.judge_row_deltas(items, shots, dpis)]
            self.assertEqual(got, ["PASS", "FAIL", "FAIL"], lay.dpi)

    def test_the_reference_move_must_have_the_right_sign_and_size(self):
        lay = Layout(120)
        shots, dpis = self.shots(lay, {"s0": 4, "s1": 3, "s2": 4})
        wrong_sign = self.items([("a", "s0", "s1", 1)])
        self.assertEqual(c.judge_row_deltas(wrong_sign, shots, dpis)[0].result, "FAIL")
        # 1 行の最小値（120 DPI で 10 画素）より小さい動きは、1 行の動きとして認めない。
        # 9 画素は、96 DPI の値（8）をそのまま使う変異と、換算の誤りを、区別する。
        for shift in (3, 9):
            rows = lay.rows(4)
            moved = rows[-shift:] + rows[:-shift]
            shots = {"s0": lay.image(4), "s1": (W, lay.height, 3, moved)}
            small = self.items([("a", "s0", "s1", 1)])
            got = c.judge_row_deltas(small, shots, {"s0": 120, "s1": 120})
            self.assertEqual(got[0].result, "FAIL", shift)

    def test_without_a_reference_a_multi_row_move_fails(self):
        lay = Layout(120)
        shots, dpis = self.shots(lay, {"s0": 0, "s1": 2})
        got = c.judge_row_deltas(self.items([("a", "s0", "s1", 2)]), shots, dpis)
        self.assertEqual(got[0].result, "FAIL")

    def test_a_missing_band_fails(self):
        lay = Layout(120)
        shots, dpis = self.shots(lay, {"s0": 0, "s1": None})
        got = c.judge_row_deltas(self.items([("a", "s0", "s1", 1)]), shots, dpis)
        self.assertEqual(got[0].result, "FAIL")
        self.assertIn("検出できない", got[0].actual)

    def test_shots_with_different_dpi_fail(self):
        lay = Layout(96)
        shots, _ = self.shots(lay, {"s0": 0, "s1": 1})
        got = c.judge_row_deltas(
            self.items([("a", "s0", "s1", 1)]), shots, {"s0": 96, "s1": 120}
        )
        self.assertEqual(got[0].result, "FAIL")
        self.assertIn("DPI が違う", got[0].actual)

    def test_tolerance_is_ten_percent_of_the_row_height(self):
        # 1 行 40 画素なら、許容は 4 画素（3 画素より大きい）。 画素の位置を直接指定する。
        lay = Layout(120)
        lay.pitch = 40

        def at(top: int):
            rows = lay.rows(None)
            for y in range(top, top + 40):
                rows[y] = bytes(BAND) * W
            return (W, lay.height, 3, rows)

        shots = {"s0": at(100), "s1": at(140), "s2": at(184), "s3": at(185)}
        dpis = {n: 120 for n in shots}
        items = self.items(
            [("a", "s0", "s1", 1), ("b", "s1", "s2", 1), ("c", "s1", "s3", 1)]
        )
        got = [v.result for v in c.judge_row_deltas(items, shots, dpis)]
        self.assertEqual(got, ["PASS", "PASS", "FAIL"])

    def test_tolerance_is_at_least_the_scaled_minimum_for_a_small_row(self):
        # 1 行 20 画素なら、10 % は 2 画素。 120 DPI の許容の下限は 3 画素。
        lay = Layout(120)

        def at(top: int):
            rows = lay.rows(None)
            for y in range(top, top + 20):
                rows[y] = bytes(BAND) * W
            return (W, lay.height, 3, rows)

        shots = {"s0": at(100), "s1": at(120), "s2": at(143), "s3": at(144)}
        dpis = {n: 120 for n in shots}
        items = self.items(
            [("a", "s0", "s1", 1), ("b", "s1", "s2", 1), ("c", "s1", "s3", 1)]
        )
        got = [v.result for v in c.judge_row_deltas(items, shots, dpis)]
        self.assertEqual(got, ["PASS", "PASS", "FAIL"])


class ReportTests(unittest.TestCase):
    def test_manual_does_not_fail_and_missing_does(self):
        checks = [
            c.Verdict("A", "PASS", "w", "e", "a"),
            c.Verdict("B", "MANUAL", "w", "e", "a"),
        ]
        text, ok = c.format_report(checks)
        self.assertTrue(ok)
        self.assertIn("RESULT: PASS", text)
        self.assertIn("MANUAL（利用者の手作業で確かめる）: B", text)
        text, ok = c.format_report(checks + [c.Verdict("C", "FAIL", "w", "e", "a")])
        self.assertFalse(ok)
        self.assertTrue(text.endswith("RESULT: FAIL"))


class FolderTests(unittest.TestCase):
    def write_run(self, folder: Path, checks, images, shots, dpi=120, write_dpi=True):
        with (folder / "checks.csv").open("w", encoding="utf-8-sig", newline="") as f:
            w = csv.writer(f)
            w.writerow(["id", "requirement", "what", "expect", "actual", "result"])
            for row in checks:
                w.writerow(row)
        with (folder / "image_checks.csv").open("w", encoding="utf-8-sig", newline="") as f:
            w = csv.writer(f)
            w.writerow(["id", "requirement", "what", "kind", "shot_a", "shot_b", "expect"])
            for row in images:
                w.writerow(row)
        lay = Layout(dpi)
        for name, row in shots.items():
            write_png(str(folder / f"{name}.png"), W, lay.height, lay.rows(row))
        if write_dpi:
            with (folder / "shots.csv").open("w", encoding="utf-8-sig", newline="") as f:
                w = csv.writer(f)
                w.writerow(["file", "expected", "foreground", "dpi"])
                for name in shots:
                    w.writerow([name, "furler", "furler", dpi])

    def run_main(self, folder: Path, expected: Path | None = None) -> tuple[int, str]:
        argv = ["check_gui_evidence.py", str(folder)]
        if expected:
            argv += ["--expected", str(expected)]
        out = io.StringIO()
        with redirect_stdout(out):
            code = c.main(argv)
        return code, out.getvalue()

    def test_a_gt_pitch_reads_its_reference_shots_from_disk(self):
        """gt: の比べる先（A1、A1_down）は、ほかの行になくても読む（BLD-11）。"""
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "ui_style" / "run"
            folder.mkdir(parents=True)
            self.write_run(
                folder, [],
                [("P1", "r", "w", "pitch", "g1", "g1_down", "gt:a1")],
                {"g1": 0, "g1_down": 1, "a1": 0, "a1_down": 1},
            )
            got = c.judge_images(folder)
            self.assertEqual(len(got), 1)
            self.assertNotIn("比べる撮影がない", got[0].actual)

    def test_an_unknown_image_kind_fails_instead_of_vanishing(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "ui_style" / "run"
            folder.mkdir(parents=True)
            self.write_run(
                folder, [],
                [("K9", "r", "w", "smae", "s0", "s0", "same")],
                {"s0": 0},
            )
            got = c.judge_images(folder)
            self.assertEqual([(v.id, v.result) for v in got], [("K9", "FAIL")])
            self.assertIn("未知の kind", got[0].actual)

    def test_a_complete_run_passes_with_exit_code_0(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "keybindings" / "run"
            folder.mkdir(parents=True)
            self.write_run(
                folder,
                [("K1", "r", "w", "e", "a", "PASS"), ("K2", "r", "w", "e", "a", "MANUAL")],
                [("K3", "r", "w", "row_delta", "s0", "s1", "1"),
                 ("K4", "r", "w", "same", "s0", "s0", "same")],
                {"s0": 0, "s1": 1},
            )
            exp = Path(tmp) / "exp.txt"
            exp.write_text("# c\nK1\nK2\nK3\nK4\n", encoding="utf-8")
            code, out = self.run_main(folder, exp)
            self.assertEqual(code, 0, out)
            self.assertIn("RESULT: PASS", out)

    def test_a_failed_item_gives_exit_code_1(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "keybindings" / "run"
            folder.mkdir(parents=True)
            self.write_run(
                folder,
                [("K1", "r", "w", "e", "a", "FAIL")],
                [],
                {},
            )
            code, out = self.run_main(folder)
            self.assertEqual(code, 1, out)

    def test_an_expected_item_missing_from_the_run_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "keybindings" / "run"
            folder.mkdir(parents=True)
            self.write_run(folder, [("K1", "r", "w", "e", "a", "PASS")], [], {})
            exp = Path(tmp) / "exp.txt"
            exp.write_text("K1\nK9\n", encoding="utf-8")
            code, out = self.run_main(folder, exp)
            self.assertEqual(code, 1)
            self.assertIn("MISSING", out)

    def test_a_missing_shot_fails_the_item(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "keybindings" / "run"
            folder.mkdir(parents=True)
            self.write_run(
                folder, [],
                [("K3", "r", "w", "row_delta", "s0", "gone", "1")],
                {"s0": 0},
            )
            code, out = self.run_main(folder)
            self.assertEqual(code, 1)
            self.assertIn("撮影がない", out)

    def test_the_dpi_in_shots_csv_is_used(self):
        for dpi in DPIS:
            with tempfile.TemporaryDirectory() as tmp:
                folder = Path(tmp) / "dpitest" / "run"
                folder.mkdir(parents=True)
                self.write_run(
                    folder, [],
                    [("K3", "r", "w", "row_delta", "s0", "s1", "1"),
                     ("K4", "r", "w", "same", "s0", "s0", "same")],
                    {"s0": 0, "s1": 1}, dpi=dpi,
                )
                code, out = self.run_main(folder)
                self.assertEqual(code, 0, (dpi, out))
                self.assertIn(f"{dpi} DPI", out)

    def test_without_dpi_in_shots_csv_the_run_is_judged_and_reported_as_96_dpi(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "dpitest" / "run"
            folder.mkdir(parents=True)
            self.write_run(
                folder, [],
                [("K3", "r", "w", "row_delta", "s0", "s1", "1")],
                {"s0": 0, "s1": 1}, dpi=192, write_dpi=False,
            )
            _, out = self.run_main(folder)
            # 1 行の動きは、その撮影の 1 行の高さで測るため、DPI が違っても通る。 判定の DPI は、出力に残る。
            self.assertIn("（96 DPI）", out)
            self.assertNotIn("192 DPI", out)

    def test_a_blank_dpi_in_shots_csv_is_treated_as_missing(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "shots.csv").write_text(
                "file,expected,foreground,dpi\na,furler,furler,\nb,furler,furler,144\n",
                encoding="utf-8-sig",
            )
            self.assertEqual(c.load_dpis(folder), {"b": 144})

    def test_a_folder_without_checks_csv_gives_exit_code_2(self):
        with tempfile.TemporaryDirectory() as tmp:
            code, _ = self.run_main(Path(tmp))
            self.assertEqual(code, 2)

    def test_every_expected_list_matches_its_script(self):
        scripts = {
            "keybindings": "verify_keybindings.ps1",
            "ui_icon_rows": "verify_ui_icon_rows.ps1",
            "ui_reload": "verify_ui_reload.ps1",
            "ui_kind": "verify_ui_kind.ps1",
            "ui_style": "verify_ui_style.ps1",
            "ui_opacity": "verify_ui_opacity.ps1",
            "ui_decor": "verify_ui_decor.ps1",
            "ui_wincolor": "verify_ui_wincolor.ps1",
            "ui_transparency": "verify_ui_transparency.ps1",
            "actions_args": "verify_actions_args.ps1",
            "index_options": "verify_index_options.ps1",
            "watch": "verify_watch.ps1",
            "nfr": "verify_nfr.ps1",
            "actions": "verify_actions.ps1",
            "actions_manual": "manual_actions.ps1",
            "keys": "verify_keys.ps1",
            "window": "verify_window.ps1",
            "ui_icon_cache": "verify_ui_icon_cache.ps1",
            "dll_search": "verify_dll_search.ps1",
            "tools": "verify_tools.ps1",
            "review_ui": "verify_review_ui.ps1",
            "tools_dll_search": "verify_tools_dll_search.ps1",
            "review_m4": "verify_review_m4.ps1",
            "config_redesign": "verify_config_redesign.ps1",
            "window_placement": "verify_window_placement.ps1",
            "list_scrollbar": "verify_list_scrollbar.ps1",
            "status_message": "verify_status_message.ps1",
            "command_line": "verify_command_line.ps1",
        }
        listed = {p.stem for p in (ROOT / "tests/gui/expected").glob("*.txt")}
        self.assertEqual(listed, set(scripts))
        for area, name in scripts.items():
            script = (ROOT / "tests/gui" / name).read_text(encoding="utf-8-sig")
            ids = c.load_expected(ROOT / f"tests/gui/expected/{area}.txt")
            self.assertGreaterEqual(len(ids), 2, area)
            self.assertEqual(len(ids), len(set(ids)), area)
            for i in ids:
                # ID が、スクリプトの中に、引用符つきで書かれている。 ケースごとの ID は、`"OP-DRAG-$c"` の形。
                want = '"OP-DRAG-$c"' if i.startswith("OP-DRAG-") else f"'{i}'"
                self.assertIn(want, script, (area, i))
            # スクリプトに書いた項目が、一覧から漏れていない。
            prefix = {"keybindings": "K-", "ui_icon_rows": "IC-", "ui_reload": "RL-",
                      "ui_kind": "KD-", "ui_style": "ST-", "ui_opacity": "OP-",
                      "index_options": "IX-", "ui_decor": "DC-",
                      "actions_args": "AR-", "watch": "WT-", "nfr": "NF-",
                      "actions": "AX-", "actions_manual": "AM-", "keys": "KY-",
                      "window": "WN-", "ui_icon_cache": "IS-",
                      "dll_search": "DL-", "ui_wincolor": "WC-",
                      "ui_transparency": "TR-", "tools": "TL-",
                      "review_ui": "RV-", "tools_dll_search": "TD-",
                      "review_m4": "RM4-", "config_redesign": "CR-", "status_message": "AS-",
                      "command_line": "CL-",
                      "window_placement": "WP-", "list_scrollbar": "LS-"}[area]
            written = set(re.findall(rf"'({prefix}[A-Za-z0-9-]+)'", script))
            self.assertLessEqual(written - set(ids), set(), area)


if __name__ == "__main__":
    unittest.main()
