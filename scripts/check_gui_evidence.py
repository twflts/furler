#!/usr/bin/env python3
"""実機の確認（tests/gui）の記録を、決まった規則で判定して集計する。

目的: 確認する人（Claude の Haiku でも）が、判断せずに、同じ結果を得る。
使い方:
    python3 scripts/check_gui_evidence.py dist/verify/keybindings/<日時>
        [--expected FILE]
入力（記録のフォルダー）:
    checks.csv        スクリプトが判定した項目（PASS、FAIL、MANUAL）。
    image_checks.csv  画像で確かめる項目。 このスクリプトが判定する。
    PNG               image_checks.csv の shot_a、shot_b が指す撮影。
    --expected        期待する項目の ID の一覧（1 行に 1 つ）。 省略時は
                      tests/gui/expected/<記録の親フォルダーの名前>.txt。
                      一覧にあって記録にない項目は、MISSING（FAIL）になる。
画像の規則（固定。 変えるときは、tests/gui/README.md も直す）:
    画素の値（位置、長さ、個数）は、96 DPI の値を、撮影ごとの DPI（shots.csv の
    dpi 列。 Furler のウィンドウの DPI）で換算する。 長さは DPI / 96 倍、
    個数（面積）は、その 2 乗倍。 以下は、96 DPI の値と、120 DPI の換算。
    row_delta  一覧の選択行の上端の位置の差が、期待の行数ぶん。
               選択行は、撮影の上から 63 画素（120 DPI で 79）より下、88 % より
               上の範囲を、横の 5 か所で縦に走査し、背景以外で最も多い色の、
               最も長い連続の先頭とする。
               1 行の高さは、期待が 1 または -1 の最初の項目の差から求める。
    same       上から 63 画素（120 DPI で 79）より下で、ウィンドウの周りの余白
               （16 画素）と、ウィンドウの端（3 画素）を除いた領域で、違う画素が
               19.2 個（120 DPI で 30 個）以下。 余白と端には、背景のウィンドウ
               （コンソールの文字など）が写り、撮影のたびに変わるため、除く。
    diff       同じ領域で、違う画素が 64 個（120 DPI で 100 個）以上。
    same_list  same と同じ。 ただし、下端の状態の行（26 画素。 120 DPI で 32）も
               除く。 状態の行には、一時的な警告が、表示と自動消去の時刻で、
               出入りするため。
    diff_list  diff と同じ。 ただし、状態の行を除く。
    same_input、diff_input
               入力欄（上から 63 画素。 120 DPI で 79）までの領域で、違う画素の数を
               同じしきい値で判定する。 ウィンドウの周りの余白と端は除く。 入力欄の下の
               線と、その直下の行は除く（一覧の最初の行が、直下にあるため）。 ラベルの
               装飾（`Run:` など）のように、入力欄の中の違いを見る。 タイトル バーは、
               同じ設定の 2 枚で同じ。 入力のカーソルの点滅で、15 個ほど変わるため、
               same_input は、カーソルの有無が揃う撮影に使う。
    mark_status
               状態の行の一時の文の出現と消去。 試験用の設定で、`[ui.status.colors]
               mark` を #FF00FF にする。 下端の状態の行（26 画素）の左側（240 画素。
               右側の警告も同じ色のため、含めない）の、この色に近い画素を数える。
               expect が appear なら、shot_a は 20 個未満、shot_b は 20 個以上
               （120 DPI で 32）。 disappear は、その逆。
    same_status、diff_status
               mark_status と同じ左側の範囲で、違う画素の数を判定する（しきい値は
               same、diff と同じ）。 目印の色でない文（`Starting...`）の有無に使う。
    pitch      一覧の 1 行の高さ。 shot_a で最初の行を選び、shot_b で 1 行下を選んだ
               2 枚の、選択行の上端の位置の差。 expect は `eq:V`（V の 96 DPI の
               画素。 許容は row_delta と同じ）か `ge:V`（V 以上。 許容は最小の
               許容だけ）か、`gt:STEP`（STEP と STEP_down の 2 枚で測った 1 行の
               高さより、最小の許容を超えて大きい）。
    比べる 2 枚の DPI が違えば、FAIL。 shots.csv に DPI がなければ、96 として判定する。
出力: 項目ごとの判定、集計、最後の行 `RESULT: PASS` か `RESULT: FAIL`。
終了コード: FAIL がなければ 0（MANUAL は FAIL にしない）、あれば 1、
    入力が読めなければ 2。
依存: Python 3 の標準ライブラリと、同じフォルダーの image_sheet.py。
"""

import csv
import statistics
import sys
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from image_sheet import Image, read_image  # noqa: E402

# 画素の値は、96 DPI の値で持ち、撮影の DPI で換算する（Furler は、寸法を DPI / 96 倍にする）。
# 入力欄を除くため、画像の上からこの位置より下を比べる。 実機の撮影（120 DPI）の測定で、入力欄は
# 33〜75 画素、一覧の最初の行は 83 画素から始まる。 96 DPI に直すと 60 と 66.4 で、その中間を取る。
# 120 DPI だけで測定した。 ほかの DPI は、寸法が DPI に比例する前提（行の高さは、文字の高さに依存し、
# 完全には比例しない）。 画像の高さの割合にしない理由: 一覧の行数（ui.rows）で、窓の高さが変わるため。
INPUT_BOTTOM_96 = 63.0
# 入力欄の帯（`_input`）の下端を、INPUT_BOTTOM_96 より上げる長さ（96 DPI の画素）。 入力欄の下の線と、その直下の一覧を、
# 入力欄の中の違いとして数えないため（120 DPI で 2 画素）。
INPUT_BAND_GUARD_96 = 1.6
# 状態の行と余白を除くため、選択行を探す範囲の下端（画像の高さの割合。 ui.rows = 10 の前提）。
BAND_BOTTOM_RATIO = 0.88
# 選択行を探す横の位置（画像の幅の割合）。 文字を避けた、行の中ほど。
BAND_COLUMNS = (0.40, 0.45, 0.50, 0.55, 0.60)
# 撮影の、ウィンドウの周りの余白（96 DPI の画素。 tests/gui/verify_ui_lib.ps1 の Save-Shot）。
CAPTURE_MARGIN_96 = 16.0
# ウィンドウの端（余白の内側。 96 DPI の画素）。 端の画素は、背景のデスクトップと混ざる。
WINDOW_EDGE_96 = 3.0
# 下端の状態の行の高さ（96 DPI の画素）。 実機の撮影で、一覧の最後の行の下から、ウィンドウの下端まで、約 27。
STATUS_HEIGHT_96 = 26.0
# 状態の行に一時の文が出たとみなす、目印の色の画素の最小の数（96 DPI の画素の面積）。
MARK_MIN_AREA_96 = 20.0
# 目印の色を数える、状態の行の左側の幅（96 DPI の画素）。 一時の文は左端から描き、警告（36 桁まで）は右端に寄る。
# ウィンドウの幅の下限（640）で、警告はこの幅に届かない。
MARK_BAND_WIDTH_96 = 240.0
# 選択行とみなす連続の最小の長さ（96 DPI の画素）。
MIN_BAND_RUN_96 = 9.6
# 1 行の高さとして認める最小の値（96 DPI の画素）。
MIN_PITCH_96 = 8.0
# 位置の差の許容（96 DPI の画素。 1 行の高さの 10 % と、この値の大きい方）。
MIN_TOLERANCE_96 = 2.4
# 同じとみなす、違う画素の最大数と、異なるとみなす最小数（96 DPI の面積）。
SAME_MAX_AREA_96 = 19.2
DIFF_MIN_AREA_96 = 64.0
# shots.csv に DPI がないときの値。
DEFAULT_DPI = 96


def scaled(value_96: float, dpi: int) -> int:
    """96 DPI の長さ（画素）を、dpi の画素に換算する（四捨五入）。"""
    return round(value_96 * dpi / 96)


def scaled_area(value_96: float, dpi: int) -> int:
    """96 DPI の面積（画素数）を、dpi の画素数に換算する（四捨五入）。"""
    return round(value_96 * (dpi / 96) ** 2)


@dataclass(frozen=True)
class Verdict:
    """項目 1 つの判定。

    Attributes:
        id: 項目の ID。
        result: PASS、FAIL、MANUAL のいずれか。
        what: 確かめる内容。
        expect: 期待。
        actual: 実際。
    """

    id: str
    result: str
    what: str
    expect: str
    actual: str


def runs_of(colors: list[bytes]) -> list[tuple[bytes, int, int]]:
    """同じ色の連続を、（色、開始位置、長さ）の列にする。"""
    out: list[tuple[bytes, int, int]] = []
    for i, color in enumerate(colors):
        if out and out[-1][0] == color:
            prev = out[-1]
            out[-1] = (color, prev[1], prev[2] + 1)
        else:
            out.append((color, i, 1))
    return out


def selected_band_top(img: Image, dpi: int = DEFAULT_DPI) -> int | None:
    """一覧の選択行の上端の位置（画素）を求める。

    Args:
        img: 撮影の画像。
        dpi: 撮影のウィンドウの DPI（しきい値の換算に使う）。

    Returns:
        選択行の上端の y 座標。 見つからなければ None。
    """
    width, height, bpp, rows = img
    y0 = scaled(INPUT_BOTTOM_96, dpi)
    y1 = int(height * BAND_BOTTOM_RATIO)
    min_run = scaled(MIN_BAND_RUN_96, dpi)
    columns = []
    for ratio in BAND_COLUMNS:
        x = int(width * ratio)
        columns.append([rows[y][x * bpp : x * bpp + 3] for y in range(y0, y1)])
    background = Counter(c for col in columns for c in col).most_common(1)
    if not background:
        return None
    bg = background[0][0]
    all_runs = [runs_of(col) for col in columns]
    pixels: Counter[bytes] = Counter()
    for col_runs in all_runs:
        for color, _, length in col_runs:
            if color != bg and length >= min_run:
                pixels[color] += length
    if not pixels:
        return None
    band_color = pixels.most_common(1)[0][0]
    tops = []
    for col_runs in all_runs:
        found = [
            (length, start)
            for color, start, length in col_runs
            if color == band_color and length >= min_run
        ]
        if found:
            tops.append(y0 + max(found)[1])
    return int(statistics.median(tops)) if tops else None


def region_diff_pixels(
    a: Image,
    b: Image,
    dpi: int = DEFAULT_DPI,
    exclude_status: bool = False,
    input_band: bool = False,
) -> int | None:
    """入力欄より下（input_band が真なら入力欄まで）で、余白と端を除いた領域の、違う画素の数を数える。

    Args:
        a: 1 枚目の画像。
        b: 2 枚目の画像。
        dpi: 撮影のウィンドウの DPI（入力欄の下端、余白、端の換算に使う）。
        exclude_status: 真なら、下端の状態の行も除く。
        input_band: 真なら、入力欄より下でなく、上端から入力欄の下端までを
            数える（exclude_status は使わない）。

    Returns:
        違う画素の数。 大きさが違えば None（入力欄の帯だけを比べるときは、高さの違いを許す）。
    """
    # 入力欄の帯だけを比べるときは、下に行（エラーなど）が増えて、高さが違う 2 枚も比べられる（幅と画素の形式は、同じ）。
    if (a[0], a[2]) != (b[0], b[2]) or (not input_band and a[1] != b[1]):
        return None
    width, bpp, rows_a = a[0], a[2], a[3]
    height = min(a[1], b[1])
    rows_b = b[3]
    count = 0
    inset = scaled(CAPTURE_MARGIN_96 + WINDOW_EDGE_96, dpi)
    bottom = height - inset
    if exclude_status:
        bottom -= scaled(STATUS_HEIGHT_96, dpi)
    first = scaled(INPUT_BOTTOM_96, dpi)
    if input_band:
        first = inset
        bottom = min(scaled(INPUT_BOTTOM_96 - INPUT_BAND_GUARD_96, dpi), bottom)
    for y in range(first, bottom):
        ra, rb = rows_a[y], rows_b[y]
        if ra == rb:
            continue
        for x in range(inset, width - inset):
            if ra[x * bpp : x * bpp + 3] != rb[x * bpp : x * bpp + 3]:
                count += 1
    return count


def status_left_area(width: int, height: int, dpi: int) -> tuple[range, range]:
    """下端の状態の行の左側の範囲を、(行の範囲, 列の範囲) で返す（余白と端は除く）。"""
    inset = scaled(CAPTURE_MARGIN_96 + WINDOW_EDGE_96, dpi)
    bottom = height - inset
    top = max(inset, bottom - scaled(STATUS_HEIGHT_96, dpi))
    right = min(width - inset, inset + scaled(MARK_BAND_WIDTH_96, dpi))
    return range(top, bottom), range(inset, right)


def mark_pixels(img: Image, dpi: int = DEFAULT_DPI) -> int:
    """下端の状態の行の左側の、目印の色（#FF00FF に近い色）の画素の数を数える。

    Args:
        img: 撮影の画像。
        dpi: 撮影のウィンドウの DPI。

    Returns:
        画素の数。 文字の縁の中間色は、赤と青が 200 以上、緑が 90 以下の画素だけを数える。
    """
    width, height, bpp, rows = img
    lines, columns = status_left_area(width, height, dpi)
    count = 0
    for y in lines:
        row = rows[y]
        for x in columns:
            red, green, blue = row[x * bpp : x * bpp + 3]
            if red >= 200 and green <= 90 and blue >= 200:
                count += 1
    return count


def judge_mark(
    item: dict[str, str],
    shots: dict[str, Image],
    dpis: dict[str, int] | None = None,
) -> Verdict:
    """mark_status の項目を判定する（expect が appear なら出現、disappear なら消去）。

    Args:
        item: image_checks.csv の 1 行。
        shots: 撮影の名前から、画像への対応。
        dpis: 撮影の名前から、DPI への対応。 ない撮影は 96 とする。

    Returns:
        判定。
    """
    dpis = dpis or {}
    a, b = item["shot_a"], item["shot_b"]
    dpi = pair_dpi(a, b, dpis)
    if dpi is None:
        actual = f"DPI が違う（{a}: {dpis.get(a)}、{b}: {dpis.get(b)}）"
        return _verdict(item, False, "同じ DPI の撮影", actual)
    need = scaled_area(MARK_MIN_AREA_96, dpi)
    before, after = mark_pixels(shots[a], dpi), mark_pixels(shots[b], dpi)
    if item["expect"] == "appear":
        ok = before < need <= after
        expect = f"目印の色の画素が、前は {need} 個未満、後は {need} 個以上"
    elif item["expect"] == "disappear":
        ok = after < need <= before
        expect = f"目印の色の画素が、前は {need} 個以上、後は {need} 個未満"
    else:
        return _verdict(item, False, "appear か disappear", f"未知の expect: {item['expect']}")
    return _verdict(item, ok, expect, f"前 {before} 個、後 {after} 個（{dpi} DPI）")


def judge_status(
    item: dict[str, str],
    shots: dict[str, Image],
    dpis: dict[str, int] | None = None,
) -> Verdict:
    """same_status と diff_status の項目を判定する（状態の行の左側の、違う画素の数）。

    Args:
        item: image_checks.csv の 1 行。
        shots: 撮影の名前から、画像への対応。
        dpis: 撮影の名前から、DPI への対応。 ない撮影は 96 とする。

    Returns:
        判定。
    """
    dpis = dpis or {}
    a, b = item["shot_a"], item["shot_b"]
    dpi = pair_dpi(a, b, dpis)
    if dpi is None:
        actual = f"DPI が違う（{a}: {dpis.get(a)}、{b}: {dpis.get(b)}）"
        return _verdict(item, False, "同じ DPI の撮影", actual)
    same = item["kind"].startswith("same")
    limit = scaled_area(SAME_MAX_AREA_96 if same else DIFF_MIN_AREA_96, dpi)
    expect = f"違う画素が {limit} 個以下" if same else f"違う画素が {limit} 個以上"
    width, height, bpp, rows_a = shots[a]
    if (width, height, bpp) != shots[b][:3]:
        return _verdict(item, False, expect, "画像の大きさが違う")
    rows_b = shots[b][3]
    lines, columns = status_left_area(width, height, dpi)
    count = sum(
        rows_a[y][x * bpp : x * bpp + 3] != rows_b[y][x * bpp : x * bpp + 3]
        for y in lines
        for x in columns
    )
    ok = count <= limit if same else count >= limit
    return _verdict(item, ok, expect, f"違う画素 {count} 個（{dpi} DPI）")


def read_table(path: Path) -> list[dict[str, str]]:
    """CSV（UTF-8、BOM 付きでもよい）を、行の辞書の列として読む。"""
    with path.open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def pair_dpi(a: str, b: str, dpis: dict[str, int]) -> int | None:
    """比べる 2 枚の撮影の DPI を返す。 違えば None。"""
    dpi_a = dpis.get(a, DEFAULT_DPI)
    return dpi_a if dpi_a == dpis.get(b, DEFAULT_DPI) else None


def judge_row_deltas(
    items: list[dict[str, str]],
    shots: dict[str, Image],
    dpis: dict[str, int] | None = None,
) -> list[Verdict]:
    """row_delta の項目を判定する。

    Args:
        items: image_checks.csv の、kind が row_delta の行（順序を保つ）。
        shots: 撮影の名前から、画像への対応。
        dpis: 撮影の名前から、DPI への対応。 ない撮影は 96 とする。

    Returns:
        項目ごとの判定。
    """
    dpis = dpis or {}
    tops = {
        n: selected_band_top(img, dpis.get(n, DEFAULT_DPI))
        for n, img in shots.items()
    }
    verdicts: list[Verdict] = []
    pitch: float | None = None
    for item in items:
        a, b, k = item["shot_a"], item["shot_b"], int(item["expect"])
        ta, tb = tops.get(a), tops.get(b)
        expect = f"選択行が {k:+d} 行動く"
        dpi = pair_dpi(a, b, dpis)
        if dpi is None:
            actual = f"DPI が違う（{a}: {dpis.get(a)}、{b}: {dpis.get(b)}）"
            verdicts.append(_verdict(item, False, expect, actual))
            continue
        if ta is None or tb is None:
            actual = f"選択行を検出できない（{a}: {ta}、{b}: {tb}）"
            verdicts.append(_verdict(item, False, expect, actual))
            continue
        delta = tb - ta
        if pitch is None and abs(k) == 1:
            ok = abs(delta) >= scaled(MIN_PITCH_96, dpi) and (delta > 0) == (k > 0)
            if ok:
                pitch = float(abs(delta))
            actual = f"位置の差 {delta} 画素（{dpi} DPI）"
            verdicts.append(_verdict(item, ok, expect, actual))
            continue
        if pitch is None:
            actual = "1 行の高さを求められない（先の項目が FAIL）"
            verdicts.append(_verdict(item, False, expect, actual))
            continue
        tolerance = max(scaled(MIN_TOLERANCE_96, dpi), pitch * 0.1)
        ok = abs(delta - k * pitch) <= tolerance
        actual = f"位置の差 {delta} 画素（1 行 {pitch:.0f} 画素、{dpi} DPI）"
        verdicts.append(_verdict(item, ok, expect, actual))
    return verdicts


def _verdict(
    item: dict[str, str], ok: bool, expect: str, actual: str
) -> Verdict:
    """image_checks.csv の行と結果から、判定を作る。"""
    return Verdict(
        item["id"], "PASS" if ok else "FAIL", item["what"], expect, actual
    )


def measure_pitch(
    shots: dict[str, Image], a: str, b: str, dpi: int
) -> int | None:
    """2 枚の撮影の、選択行の上端の位置の差（1 行の高さ）。 検出できなければ None。"""
    ta = selected_band_top(shots[a], dpi)
    tb = selected_band_top(shots[b], dpi)
    return None if ta is None or tb is None else tb - ta


def judge_pitch(
    item: dict[str, str],
    shots: dict[str, Image],
    dpis: dict[str, int] | None = None,
) -> Verdict:
    """pitch の項目（1 行の高さ）を判定する。

    Args:
        item: image_checks.csv の 1 行。 expect は `eq:V` か `ge:V`。
        shots: 撮影の名前から、画像への対応。
        dpis: 撮影の名前から、DPI への対応。 ない撮影は 96 とする。

    Returns:
        判定。
    """
    dpis = dpis or {}
    a, b = item["shot_a"], item["shot_b"]
    mode, _, raw = item["expect"].partition(":")
    dpi = pair_dpi(a, b, dpis)
    if dpi is None:
        actual = f"DPI が違う（{a}: {dpis.get(a)}、{b}: {dpis.get(b)}）"
        return _verdict(item, False, "同じ DPI の撮影", actual)
    slack = scaled(MIN_TOLERANCE_96, dpi)
    pitch = measure_pitch(shots, a, b, dpi)
    if mode == "gt":
        ref_a, ref_b = raw, f"{raw}_down"
        if ref_a not in shots or ref_b not in shots:
            return _verdict(item, False, f"{raw} より高い", "比べる撮影がない")
        ref = measure_pitch(shots, ref_a, ref_b, dpi)
        expect = f"1 行の高さが、{raw} の 1 行（{ref} 画素）より高い"
        if pitch is None or ref is None:
            return _verdict(item, False, expect, "選択行を検出できない")
        return _verdict(
            item, pitch - ref > slack, expect, f"1 行 {pitch} 画素（{dpi} DPI）"
        )
    target = scaled(float(raw), dpi)
    expect = f"1 行の高さが {target} 画素{'' if mode == 'eq' else '以上'}"
    if pitch is None:
        return _verdict(item, False, expect, "選択行を検出できない")
    if mode == "eq":
        ok = abs(pitch - target) <= max(slack, target * 0.1)
    else:
        ok = pitch >= target - slack
    return _verdict(item, ok, expect, f"1 行 {pitch} 画素（{dpi} DPI）")


def judge_region(
    item: dict[str, str],
    shots: dict[str, Image],
    dpis: dict[str, int] | None = None,
) -> Verdict:
    """same と diff の項目を判定する。

    Args:
        item: image_checks.csv の 1 行。
        shots: 撮影の名前から、画像への対応。
        dpis: 撮影の名前から、DPI への対応。 ない撮影は 96 とする。

    Returns:
        判定。
    """
    dpis = dpis or {}
    a, b = item["shot_a"], item["shot_b"]
    dpi = pair_dpi(a, b, dpis)
    if dpi is None:
        actual = f"DPI が違う（{a}: {dpis.get(a)}、{b}: {dpis.get(b)}）"
        return _verdict(item, False, "同じ DPI の撮影", actual)
    same = item["kind"].startswith("same")
    exclude_status = item["kind"].endswith("_list")
    input_band = item["kind"].endswith("_input")
    limit = scaled_area(SAME_MAX_AREA_96 if same else DIFF_MIN_AREA_96, dpi)
    expect = (
        f"違う画素が {limit} 個以下"
        if same
        else f"違う画素が {limit} 個以上"
    )
    count = region_diff_pixels(
        shots[a], shots[b], dpi, exclude_status, input_band
    )
    if count is None:
        return _verdict(item, False, expect, "画像の大きさが違う")
    ok = count <= limit if same else count >= limit
    return _verdict(item, ok, expect, f"違う画素 {count} 個（{dpi} DPI）")


def load_dpis(folder: Path) -> dict[str, int]:
    """shots.csv から、撮影の名前ごとの DPI を読む。 なければ空。"""
    path = folder / "shots.csv"
    if not path.exists():
        return {}
    return {
        r["file"]: int(r["dpi"])
        for r in read_table(path)
        if r.get("dpi", "").isdigit()
    }


def judge_images(folder: Path) -> list[Verdict]:
    """image_checks.csv の項目を、撮影から判定する。

    Args:
        folder: 記録のフォルダー。

    Returns:
        項目ごとの判定。 image_checks.csv がなければ空。
    """
    path = folder / "image_checks.csv"
    if not path.exists():
        return []
    items = read_table(path)
    dpis = load_dpis(folder)
    shots: dict[str, Image] = {}
    verdicts: dict[str, Verdict] = {}
    for item in items:
        names = [item["shot_a"], item["shot_b"]]
        if item["kind"] == "pitch" and item["expect"].startswith("gt:"):
            # 比べる先の撮影（`<名前>` と `<名前>_down`）も、読み込む。
            ref = item["expect"].partition(":")[2]
            names += [ref, f"{ref}_down"]
        for name in names:
            file = folder / f"{name}.png"
            if name not in shots and file.exists():
                shots[name] = read_image(str(file))
    runnable = []
    for item in items:
        missing = [
            n for n in (item["shot_a"], item["shot_b"]) if n not in shots
        ]
        if missing:
            actual = f"撮影がない: {', '.join(missing)}"
            verdicts[item["id"]] = _verdict(item, False, "撮影がある", actual)
        else:
            runnable.append(item)
    deltas = [i for i in runnable if i["kind"] == "row_delta"]
    for v in judge_row_deltas(deltas, shots, dpis):
        verdicts[v.id] = v
    for item in runnable:
        if item["kind"] in (
            "same",
            "diff",
            "same_list",
            "diff_list",
            "same_input",
            "diff_input",
        ):
            verdicts[item["id"]] = judge_region(item, shots, dpis)
        elif item["kind"] in ("same_status", "diff_status"):
            verdicts[item["id"]] = judge_status(item, shots, dpis)
        elif item["kind"] == "mark_status":
            verdicts[item["id"]] = judge_mark(item, shots, dpis)
        elif item["kind"] == "pitch":
            verdicts[item["id"]] = judge_pitch(item, shots, dpis)
        elif item["kind"] != "row_delta":
            verdicts[item["id"]] = _verdict(
                item, False, "既知の kind", f"未知の kind: {item['kind']}"
            )
    return [verdicts[i["id"]] for i in items if i["id"] in verdicts]


def load_checks(folder: Path) -> list[Verdict]:
    """checks.csv を読む。 なければ空。"""
    path = folder / "checks.csv"
    if not path.exists():
        return []
    return [
        Verdict(r["id"], r["result"], r["what"], r["expect"], r["actual"])
        for r in read_table(path)
    ]


def load_expected(path: Path) -> list[str]:
    """期待する項目の ID の一覧を読む（空行と # の行を除く）。"""
    lines = path.read_text(encoding="utf-8").splitlines()
    return [x.strip() for x in lines if x.strip() and not x.startswith("#")]


def collect(folder: Path, expected_ids: list[str]) -> list[Verdict]:
    """スクリプトの判定と画像の判定を集め、期待の一覧と照合する。

    Args:
        folder: 記録のフォルダー。
        expected_ids: 期待する項目の ID。 空なら照合しない。

    Returns:
        ID の順（期待の一覧があれば、その順）の判定。 記録にない項目は、
        FAIL（actual が MISSING）。
    """
    found = {v.id: v for v in load_checks(folder) + judge_images(folder)}
    if not expected_ids:
        return list(found.values())
    out = [
        found.get(i, Verdict(i, "FAIL", "(記録にない)", "-", "MISSING"))
        for i in expected_ids
    ]
    extra = [v for i, v in found.items() if i not in expected_ids]
    return out + extra


def format_report(verdicts: list[Verdict]) -> tuple[str, bool]:
    """判定の一覧を、表と集計の文字列にする。

    Args:
        verdicts: 項目ごとの判定。

    Returns:
        （出力の文字列、FAIL がなければ True）。
    """
    lines = []
    for v in verdicts:
        lines.append(f"{v.result:6} {v.id}  {v.what}")
        lines.append(f"       期待: {v.expect}")
        lines.append(f"       実際: {v.actual}")
    counts = Counter(v.result for v in verdicts)
    ok = counts["FAIL"] == 0
    lines.append("")
    lines.append(
        f"集計: PASS {counts['PASS']}、FAIL {counts['FAIL']}、"
        f"MANUAL {counts['MANUAL']}（全 {len(verdicts)} 項目）"
    )
    manual = [v.id for v in verdicts if v.result == "MANUAL"]
    if manual:
        lines.append("MANUAL（利用者の手作業で確かめる）: " + ", ".join(manual))
    lines.append("RESULT: PASS" if ok else "RESULT: FAIL")
    return "\n".join(lines), ok


def main(argv: list[str]) -> int:
    """コマンドラインから実行する。 終了コードを返す。"""
    args = argv[1:]
    expected_path: Path | None = None
    if "--expected" in args:
        i = args.index("--expected")
        expected_path = Path(args[i + 1])
        del args[i : i + 2]
    if len(args) != 1:
        print(__doc__)
        return 2
    folder = Path(args[0])
    if not (folder / "checks.csv").exists():
        print(f"checks.csv がない: {folder}（スクリプトが途中で止まった）")
        return 2
    if expected_path is None:
        root = Path(__file__).resolve().parent.parent
        expected_path = (
            root / "tests" / "gui" / "expected" / f"{folder.parent.name}.txt"
        )
    expected = load_expected(expected_path) if expected_path.exists() else []
    report, ok = format_report(collect(folder, expected))
    print(report)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
