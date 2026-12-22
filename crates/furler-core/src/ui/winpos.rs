//! ウィンドウの位置の保存（`ui/10.4`〜`10.9`）。
//!
//! 位置は、モニターごとに、そのモニターの作業領域の左上からの距離（96 DPI の画素）で持つ。 表示するとき、そのモニターの
//! DPI に拡大し、作業領域に収まるよう補正する。 保存先は、ローカル用フォルダーの `window_pos.toml` である
//! （モニターの識別子は、この PC に固有であり、PC 間で共有する設定用フォルダーに置かない）。
//! モニターの識別子は、`furler-win` が表示デバイスから求める（このモジュールは、文字列として扱う）。

use super::layout::{Placement, Rect};
use crate::common::diag::{CommonDiag, Detail, Diag, DiagBag, StoreKind};
use crate::common::store::{Dir, Storage, StoreError};

/// 保存先のファイル名（ローカル用フォルダー）。
pub const FILE_NAME: &str = "window_pos.toml";
/// 読めなかったファイルの退避先。
pub const BAD_FILE_NAME: &str = "window_pos.toml.bad";
/// ファイルの大きさの上限（バイト）。
pub const MAX_FILE_BYTES: u64 = 64 * 1024;
/// 保持するモニターの数の上限。
pub const MAX_ENTRIES: usize = 32;
/// 保存する距離の絶対値の上限（96 DPI の画素）。
pub const OFFSET_LIMIT: i64 = 16_384;
/// モニターの識別子の長さの上限（UTF-8 のバイト数）。
const MAX_ID_BYTES: usize = 256;

/// モニターの識別子。 表示デバイスの識別子。 TOML のリテラル文字列に、そのまま書ける文字だけを持つ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorId(String);

impl MonitorId {
    /// 空、長すぎる、制御文字または `'` を含む文字列は、識別子にしない（書き出す形式を壊さないため）。
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let ok = !text.is_empty()
            && text.len() <= MAX_ID_BYTES
            && text.chars().all(|c| !c.is_control() && c != '\'');
        ok.then(|| Self(text.to_string()))
    }

    /// 文字列。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 保存した位置。 そのモニターの作業領域の左上からの距離（96 DPI の画素）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedPos {
    /// 左端までの距離。
    pub dx: i32,
    /// 上端までの距離。
    pub dy: i32,
}

/// モニターごとの位置の表。 末尾が、最後に保存した項目。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PositionTable {
    entries: Vec<(MonitorId, SavedPos)>,
}

impl PositionTable {
    /// そのモニターの保存した位置。 接続されていないモニターの項目は、触れずに保持する（`ui/10.8`）。
    #[must_use]
    pub fn get(&self, id: &MonitorId) -> Option<SavedPos> {
        self.entries.iter().find(|(k, _)| k == id).map(|(_, v)| *v)
    }

    /// 位置を保存する。 同じモニターの項目は置き換え、末尾にする。 上限を超えるとき、最後に保存していない項目から捨てる。
    pub fn set(&mut self, id: MonitorId, pos: SavedPos) {
        self.entries.retain(|(k, _)| *k != id);
        self.entries.push((id, pos));
        if self.entries.len() > MAX_ENTRIES {
            let extra = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..extra);
        }
    }

    /// 項目の数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 項目がないか。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// ファイルの内容にする。 識別子は、`'` と制御文字を含まないため、リテラル文字列で、そのまま書ける。
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::from(
            "# Furler remembers where you moved the window, for each monitor.\n# Furler rewrites this file. Distances are pixels at 96 DPI from the top left of the monitor's work area.\n",
        );
        for (id, pos) in &self.entries {
            out.push_str(&format!(
                "\n[[monitor]]\nid = '{}'\nx = {}\ny = {}\n",
                id.as_str(),
                pos.dx,
                pos.dy
            ));
        }
        out
    }
}

/// 読み取りの結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// 読めた項目。
    pub table: PositionTable,
    /// 読めずに捨てた項目の数。
    pub skipped: u64,
}

fn parse_entry(item: &toml::Value) -> Option<(MonitorId, SavedPos)> {
    let t = item.as_table()?;
    let id = MonitorId::new(t.get("id")?.as_str()?)?;
    let coordinate = |key: &str| -> Option<i32> {
        let v = t.get(key)?.as_integer()?;
        (-OFFSET_LIMIT..=OFFSET_LIMIT)
            .contains(&v)
            .then(|| i32::try_from(v).ok())
            .flatten()
    };
    Some((
        id,
        SavedPos {
            dx: coordinate("x")?,
            dy: coordinate("y")?,
        },
    ))
}

/// ファイルの内容を、項目単位で読む（`ui/10.9`）。 読めない項目は捨てて数える。 未知の項目は、版の違いのため、数えずに無視する。
/// 構文として読めないとき（全体が読めない）は `None`。
#[must_use]
pub fn parse(text: &str) -> Option<Parsed> {
    let root = toml::from_str::<toml::Table>(text).ok()?;
    let mut table = PositionTable::default();
    let mut skipped = 0;
    match root.get("monitor") {
        None => {}
        Some(toml::Value::Array(items)) => {
            for item in items {
                match parse_entry(item) {
                    Some((id, pos)) => table.set(id, pos),
                    None => skipped += 1,
                }
            }
        }
        Some(_) => skipped += 1,
    }
    Some(Parsed { table, skipped })
}

/// 保存先から読む。 ファイルがなければ空。 読めない項目、ファイル全体が読めない場合は、警告して、空（または読めた項目）にする。
/// 全体が構文として読めないときは、元のファイルを `window_pos.toml.bad` に退避する。 上限を超えるファイルは、読まず、
/// 退避もしない（次の保存で置き換わる）。 読み込みだけでは、`window_pos.toml` を書き換えない。
pub fn load(storage: &mut Storage, bag: &mut DiagBag) -> PositionTable {
    let corrupt = || {
        Diag::new(
            CommonDiag::StoreCorrupt,
            Detail::Store(StoreKind::WindowPos),
        )
    };
    let bytes = match storage.read_limited(Dir::Local, FILE_NAME, MAX_FILE_BYTES) {
        Ok(None) => return PositionTable::default(),
        Ok(Some(bytes)) => bytes,
        // 入出力の失敗（他のプロセスのロクなど）は、破損でない。 警告して、空で始める（ファイルは、そのままにする）。
        Err(StoreError::Io { .. }) => {
            bag.push(Diag::new(
                CommonDiag::StoreUnreadable,
                Detail::Store(StoreKind::WindowPos),
            ));
            return PositionTable::default();
        }
        Err(_) => {
            bag.push(corrupt());
            return PositionTable::default();
        }
    };
    let text = std::str::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes));
    match text.ok().and_then(parse) {
        Some(parsed) => {
            if parsed.skipped > 0 {
                bag.push(corrupt());
            }
            parsed.table
        }
        None => {
            bag.push(corrupt());
            // 退避の失敗は、警告のまま続ける（読み込みを止めない）。
            let _ = storage.write_atomic(Dir::Local, BAD_FILE_NAME, &bytes, bag);
            PositionTable::default()
        }
    }
}

/// 表を原子的に保存する。 失敗は、`Storage` の規則で警告する。 成功したとき真。
pub fn save(storage: &mut Storage, table: &PositionTable, bag: &mut DiagBag) -> bool {
    storage
        .write_atomic(Dir::Local, FILE_NAME, table.to_text().as_bytes(), bag)
        .is_ok()
}

/// 換算に使う DPI（0 は 96 とみなす）。
fn effective_dpi(dpi: u32) -> i64 {
    if dpi == 0 { 96 } else { i64::from(dpi) }
}

/// 四捨五入して整数にする（`num / den`。 `den` は正）。
fn round_div(num: i64, den: i64) -> i64 {
    (num * 2 + den).div_euclid(den * 2)
}

fn clamp_i32(v: i64) -> i32 {
    i32::try_from(v.clamp(-OFFSET_LIMIT, OFFSET_LIMIT)).unwrap_or(0)
}

/// ウィンドウの左上（画素）から、保存する距離（96 DPI の画素）を求める。
#[must_use]
pub fn to_saved(window_left: i32, window_top: i32, work: Rect, dpi: u32) -> SavedPos {
    let dpi = effective_dpi(dpi);
    let to_96 = |v: i32| clamp_i32(round_div((i64::from(v)) * 96, dpi));
    SavedPos {
        dx: to_96(window_left.saturating_sub(work.left)),
        dy: to_96(window_top.saturating_sub(work.top)),
    }
}

/// 保存した距離から、表示する位置を求める（`ui/10.7`）。 そのモニターの DPI に拡大し、ウィンドウが作業領域に
/// 収まるように補正する（右と下にはみ出すときは、はみ出さない位置まで戻し、左と上にはみ出すときは、端に揃える。
/// 作業領域より大きいときは、作業領域に縮める）。
#[must_use]
pub fn to_placement(saved: SavedPos, work: Rect, dpi: u32, size: (i32, i32)) -> Placement {
    let dpi = effective_dpi(dpi);
    let scale = |v: i32| i32::try_from(round_div(i64::from(v) * dpi, 96)).unwrap_or(0);
    clamp_to_work(
        work.left.saturating_add(scale(saved.dx)),
        work.top.saturating_add(scale(saved.dy)),
        work,
        size,
    )
}

/// 画素の位置（`left`、`top`）に置くウィンドウを、作業領域に収める（`to_placement` と同じ補正。 DPI の換算は通さない）。
/// 同じモニターのまま位置を保つとき、96 DPI への往復の丸めで、1 画素ずれるのを避ける。
#[must_use]
pub fn clamp_to_work(left: i32, top: i32, work: Rect, size: (i32, i32)) -> Placement {
    let width = size.0.clamp(1, work.width().max(1));
    let height = size.1.clamp(1, work.height().max(1));
    Placement {
        x: left.clamp(work.left, (work.right - width).max(work.left)),
        y: top.clamp(work.top, (work.bottom - height).max(work.top)),
        width,
        height,
    }
}

/// 表示中に高さが変わるときの、上端と高さを求める（`ui/10.7` の「収まるように補正する」を、表示中にも適用する）。
/// `top` と `old_bottom` は変更前のウィンドウの上端と下端、`height` は変更後の高さ（すべてスクリーン座標の画素）。
/// 高さは、作業領域の高さを超えない。 上端は、変更前は下端が作業領域の内で、変更後にはみ出すときだけ、上へ動かす
/// （利用者が、下端の外へ出して置いたウィンドウは、動かさない）。
#[must_use]
pub fn refit_height(work: Rect, top: i32, old_bottom: i32, height: i32) -> (i32, i32) {
    let height = height.clamp(1, work.height().max(1));
    // 高さが作業領域以下なので、`work.bottom - height` は、作業領域の上端より上にならない。
    let top = if old_bottom <= work.bottom {
        top.min(work.bottom.saturating_sub(height))
    } else {
        top
    };
    (top, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::store::StorageLayout;

    #[test]
    fn ui_10_7_refit_keeps_a_window_that_still_fits() {
        let w = work(0, 0, 1000, 800);
        assert_eq!(refit_height(w, 100, 400, 330), (100, 330));
        // 下端が、作業領域の下端とちょうど一致する場合は、動かさない。
        assert_eq!(refit_height(w, 500, 780, 300), (500, 300));
    }

    #[test]
    fn ui_10_7_refit_moves_up_when_the_new_height_passes_the_bottom() {
        let w = work(0, 0, 1000, 800);
        // 変更前の下端が、作業領域の下端と一致していても、はみ出すなら上へ動かす。
        assert_eq!(refit_height(w, 500, 800, 330), (470, 330));
        assert_eq!(refit_height(w, 500, 780, 301), (499, 301));
    }

    #[test]
    fn ui_10_7_refit_keeps_a_window_the_user_placed_below_the_bottom() {
        let w = work(0, 0, 1000, 800);
        assert_eq!(refit_height(w, 700, 801, 330), (700, 330));
    }

    #[test]
    fn ui_10_7_refit_limits_the_height_to_the_work_area() {
        // 作業領域の上端が 0 でないモニター。 収まらない高さは、作業領域の高さにし、上端に揃える。
        let w = work(0, -1080, 1920, -40);
        assert_eq!(refit_height(w, -900, -600, 2000), (-1080, 1040));
        // 高さは 1 以上にする。
        assert_eq!(refit_height(w, -900, -600, 0), (-900, 1));
        // 作業領域の高さが 0 以下でも、高さは 1 になる。
        assert_eq!(refit_height(work(0, 10, 100, 10), 0, 5, 50), (0, 1));
    }

    fn id(s: &str) -> MonitorId {
        MonitorId::new(s).expect("valid id")
    }

    fn work(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn ui_10_7_a_saved_distance_round_trips_within_one_pixel_at_every_dpi() {
        for dpi in [96, 120, 144, 168, 192] {
            for w in [
                work(0, 0, 1920, 1040),
                work(-1920, 0, 0, 1040),
                work(1920, -200, 3840, 880),
            ] {
                for (dx, dy) in [(0, 0), (101, 7), (333, 250), (1, 1)] {
                    let (left, top) = (w.left + dx, w.top + dy);
                    let saved = to_saved(left, top, w, dpi);
                    let placed = to_placement(saved, w, dpi, (100, 100));
                    assert!(
                        (placed.x - left).abs() <= 1,
                        "dpi {dpi} x {left} -> {}",
                        placed.x
                    );
                    assert!(
                        (placed.y - top).abs() <= 1,
                        "dpi {dpi} y {top} -> {}",
                        placed.y
                    );
                }
            }
        }
    }

    #[test]
    fn ui_10_7_the_saved_distance_is_in_96_dpi_pixels_and_scales_with_the_dpi() {
        let w = work(0, 0, 3000, 2000);
        // 150%（144 DPI）の 300 画素は、96 DPI の 200
        assert_eq!(to_saved(300, 150, w, 144), SavedPos { dx: 200, dy: 100 });
        // 同じ保存した距離を、200%（192 DPI）で表示すると、400 画素
        let p = to_placement(SavedPos { dx: 200, dy: 100 }, w, 192, (100, 100));
        assert_eq!((p.x, p.y), (400, 200));
        // DPI 0 は 96 とみなす
        assert_eq!(to_saved(10, 20, w, 0), SavedPos { dx: 10, dy: 20 });
    }

    #[test]
    fn ui_10_7_a_position_outside_the_work_area_is_moved_inside() {
        let w = work(100, 50, 1100, 850);
        let size = (400, 300);
        // 右と下にはみ出す
        let p = to_placement(SavedPos { dx: 900, dy: 700 }, w, 96, size);
        assert_eq!((p.x, p.y), (700, 550));
        // 左と上にはみ出す（負の距離）
        let p = to_placement(SavedPos { dx: -50, dy: -20 }, w, 96, size);
        assert_eq!((p.x, p.y), (100, 50));
        // 収まる位置は、そのまま
        let p = to_placement(SavedPos { dx: 10, dy: 20 }, w, 96, size);
        assert_eq!((p.x, p.y, p.width, p.height), (110, 70, 400, 300));
        // 作業領域より大きいウィンドウは、作業領域に縮める
        let p = to_placement(SavedPos { dx: 10, dy: 10 }, w, 96, (5000, 4000));
        assert_eq!((p.x, p.y, p.width, p.height), (100, 50, 1000, 800));
        // 解像度が下がって、保存した位置が作業領域の外（右下の遠く）になった場合
        let small = work(0, 0, 800, 600);
        let p = to_placement(SavedPos { dx: 3000, dy: 2000 }, small, 96, size);
        assert_eq!((p.x, p.y), (400, 300));
    }

    #[test]
    fn ui_10_8_a_table_keeps_entries_of_monitors_that_are_not_connected() {
        let mut t = PositionTable::default();
        t.set(id("A"), SavedPos { dx: 1, dy: 2 });
        t.set(id("B"), SavedPos { dx: 3, dy: 4 });
        // B だけを更新しても、A の項目は残る
        t.set(id("B"), SavedPos { dx: 5, dy: 6 });
        assert_eq!(t.get(&id("A")), Some(SavedPos { dx: 1, dy: 2 }));
        assert_eq!(t.get(&id("B")), Some(SavedPos { dx: 5, dy: 6 }));
        assert_eq!(t.get(&id("C")), None);
        assert_eq!(t.len(), 2);
        assert!(!t.is_empty());
    }

    #[test]
    fn ui_10_8_the_oldest_saved_entry_is_dropped_above_the_limit() {
        let mut t = PositionTable::default();
        for i in 0..MAX_ENTRIES {
            t.set(id(&format!("M{i}")), SavedPos { dx: 0, dy: 0 });
        }
        // 最初の項目を保存し直すと、最後に保存した項目になる
        t.set(id("M0"), SavedPos { dx: 9, dy: 9 });
        t.set(id("NEW"), SavedPos { dx: 1, dy: 1 });
        assert_eq!(t.len(), MAX_ENTRIES);
        assert!(t.get(&id("M0")).is_some(), "保存し直した項目は残る");
        assert!(t.get(&id("NEW")).is_some());
        assert!(
            t.get(&id("M1")).is_none(),
            "最後に保存していない項目から捨てる"
        );
        assert!(t.get(&id("M2")).is_some());
    }

    #[test]
    fn ui_10_9_items_are_read_one_by_one_and_unreadable_ones_are_counted() {
        let text = "version = 2\nfuture = true\n\n\
            [[monitor]]\nid = 'MONITOR\\DEL\\{1}\\0004'\nx = 10\ny = -20\nextra = 1\n\n\
            [[monitor]]\nx = 1\ny = 2\n\n\
            [[monitor]]\nid = 'B'\nx = 'one'\ny = 2\n\n\
            [[monitor]]\nid = 'C'\nx = 16384\ny = -16384\n\n\
            [[monitor]]\nid = 'D'\nx = 16385\ny = 0\n\n\
            [[monitor]]\nid = 'E'\nx = 1\n";
        let parsed = parse(text).expect("syntax is valid");
        assert_eq!(parsed.skipped, 4, "識別子なし、整数でない、範囲外、y なし");
        assert_eq!(parsed.table.len(), 2);
        assert_eq!(
            parsed.table.get(&id("MONITOR\\DEL\\{1}\\0004")),
            Some(SavedPos { dx: 10, dy: -20 })
        );
        assert_eq!(
            parsed.table.get(&id("C")),
            Some(SavedPos {
                dx: 16384,
                dy: -16384
            })
        );
        // 未知の項目だけのファイル、空のファイルは、警告なし
        assert_eq!(parse("a = 1\n").map(|p| p.skipped), Some(0));
        assert_eq!(parse("").map(|p| (p.skipped, p.table.len())), Some((0, 0)));
        // `monitor` が配列でない
        assert_eq!(parse("monitor = 3\n").map(|p| p.skipped), Some(1));
        // 構文の誤り
        assert_eq!(parse("[[monitor\nid = 'A'"), None);
    }

    #[test]
    fn ui_10_9_the_text_round_trips_and_ids_that_break_the_format_are_refused() {
        let mut t = PositionTable::default();
        t.set(
            id("MONITOR\\GSM5B09\\{4d36e96e-e325-11ce-bfc1-08002be10318}\\0004"),
            SavedPos { dx: 12, dy: 34 },
        );
        t.set(id("\\\\.\\DISPLAY2"), SavedPos { dx: -5, dy: 6 });
        let parsed = parse(&t.to_text()).unwrap();
        assert_eq!(parsed.skipped, 0);
        assert_eq!(parsed.table, t);
        for bad in ["", "a'b", "a\nb", "a\tb", &"x".repeat(MAX_ID_BYTES + 1)] {
            assert!(MonitorId::new(bad).is_none(), "{bad:?}");
        }
        assert!(MonitorId::new(&"x".repeat(MAX_ID_BYTES)).is_some());
    }

    fn storage(tag: &str) -> (Storage, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("furler-winpos-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut s = Storage::new(StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        });
        let mut bag = DiagBag::new();
        s.ensure_dirs(&mut bag);
        (s, root)
    }

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    #[test]
    fn ui_10_9_load_and_save_use_the_local_folder_and_a_missing_file_is_not_an_error() {
        let (mut s, root) = storage("rt");
        let mut bag = DiagBag::new();
        assert!(load(&mut s, &mut bag).is_empty());
        assert!(bag.all().is_empty());
        let mut t = PositionTable::default();
        t.set(id("A"), SavedPos { dx: 7, dy: 8 });
        assert!(save(&mut s, &t, &mut bag));
        assert!(root.join("l").join(FILE_NAME).exists());
        assert!(
            !root.join("c").join(FILE_NAME).exists(),
            "設定用フォルダーには置かない"
        );
        assert_eq!(load(&mut s, &mut bag), t);
        assert!(bag.all().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ui_10_9_a_file_that_cannot_be_read_as_a_whole_is_kept_as_bad_and_the_rest_is_ignored() {
        let (mut s, root) = storage("bad");
        let path = root.join("l").join(FILE_NAME);
        std::fs::write(&path, b"[[monitor\nid = 'A'").unwrap();
        let mut bag = DiagBag::new();
        assert!(load(&mut s, &mut bag).is_empty());
        assert_eq!(ids(&bag), vec!["store.corrupt"]);
        assert_eq!(
            std::fs::read(root.join("l").join(BAD_FILE_NAME)).unwrap(),
            b"[[monitor\nid = 'A'"
        );
        // 読み込みだけでは、元のファイルを書き換えない
        assert_eq!(std::fs::read(&path).unwrap(), b"[[monitor\nid = 'A'");
        // UTF-8 でない
        std::fs::write(&path, [0xFF, 0xFE, 0x00]).unwrap();
        let mut bag = DiagBag::new();
        assert!(load(&mut s, &mut bag).is_empty());
        assert_eq!(ids(&bag), vec!["store.corrupt"]);
        let _ = std::fs::remove_dir_all(root);
    }

    /// 上限（64 KiB）ちょうどのファイルは、読む。
    #[test]
    fn ui_10_9_a_file_of_exactly_64_kib_is_read() {
        let (mut s, root) = storage("limit");
        let mut text = b"[[monitor]]\nid = 'A'\nx = 1\ny = 2\n#".to_vec();
        text.resize(65_535, b'#');
        text.push(b'\n');
        std::fs::write(root.join("l").join(FILE_NAME), text).unwrap();
        let mut bag = DiagBag::new();
        assert_eq!(
            load(&mut s, &mut bag).get(&id("A")),
            Some(SavedPos { dx: 1, dy: 2 })
        );
        assert!(bag.all().is_empty(), "{:?}", ids(&bag));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ui_10_9_an_oversized_file_is_not_read_and_not_copied_and_a_bom_is_accepted() {
        let (mut s, root) = storage("big");
        let path = root.join("l").join(FILE_NAME);
        let big = vec![b'#'; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
        std::fs::write(&path, big).unwrap();
        let mut bag = DiagBag::new();
        assert!(load(&mut s, &mut bag).is_empty());
        assert_eq!(ids(&bag), vec!["store.corrupt"]);
        assert!(!root.join("l").join(BAD_FILE_NAME).exists());
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"[[monitor]]\nid = 'A'\nx = 1\ny = 2\n");
        std::fs::write(&path, bytes).unwrap();
        let mut bag = DiagBag::new();
        assert_eq!(
            load(&mut s, &mut bag).get(&id("A")),
            Some(SavedPos { dx: 1, dy: 2 })
        );
        assert!(bag.all().is_empty());
        // 読めない項目があると、読めた項目は使い、警告する
        std::fs::write(
            &path,
            b"[[monitor]]\nid = 'A'\nx = 1\ny = 2\n[[monitor]]\nid = 'B'\n",
        )
        .unwrap();
        let mut bag = DiagBag::new();
        let t = load(&mut s, &mut bag);
        assert_eq!((t.len(), ids(&bag)), (1, vec!["store.corrupt"]));
        let _ = std::fs::remove_dir_all(root);
    }

    /// 読み込みの入出力の失敗（他のプロセスのロクなど）は、破損と区別する（全体レビュー UIC-09）。 退避もしない。
    #[test]
    fn ui_10_9_an_io_failure_while_reading_is_not_reported_as_corrupt() {
        let (mut s, root) = storage("io");
        // ファイルの代わりにフォルダーがあると、読み込みが入出力の失敗になる。
        std::fs::create_dir(root.join("l").join(FILE_NAME)).unwrap();
        let mut bag = DiagBag::new();
        assert!(load(&mut s, &mut bag).is_empty());
        assert_eq!(ids(&bag), vec!["store.unreadable"]);
        assert!(!root.join("l").join(BAD_FILE_NAME).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    /// 同じモニターで、収まる位置は、そのまま保つ（96 DPI への往復の丸めで、1 画素ずれない。 全体レビュー UIC-09）。
    #[test]
    fn ui_10_7_clamp_to_work_keeps_a_fitting_position_exactly_at_a_fractional_scale() {
        let w = work(0, 0, 1920, 1080);
        for x in 0..400 {
            let p = clamp_to_work(x, 7 + x, w, (300, 200));
            assert_eq!((p.x, p.y), (x, 7 + x));
        }
        // 往復の換算では、ずれる位置がある（この試験が、ずれを検出できる）。
        let drifts = (0..400).any(|x| {
            let p = to_placement(to_saved(x, 0, w, 144), w, 144, (300, 200));
            p.x != x
        });
        assert!(drifts);
    }

    #[test]
    fn ui_10_7_clamp_to_work_pulls_a_window_back_into_the_work_area() {
        let w = work(100, 50, 1100, 850);
        // 右と下にはみ出す: はみ出さない位置まで戻す。
        let p = clamp_to_work(1000, 800, w, (300, 200));
        assert_eq!((p.x, p.y, p.width, p.height), (800, 650, 300, 200));
        // 左と上にはみ出す: 端に揃える。
        let p = clamp_to_work(-500, -500, w, (300, 200));
        assert_eq!((p.x, p.y), (100, 50));
        // 作業領域より大きい: 作業領域に縮める。
        let p = clamp_to_work(0, 0, w, (5000, 5000));
        assert_eq!((p.x, p.y, p.width, p.height), (100, 50, 1000, 800));
    }
}
