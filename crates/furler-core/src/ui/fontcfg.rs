//! フォントの選択（`ui/7.3`、`7.6`、`9.1`〜`9.4`、`9.10`、`9.15`、`13.4`）と、文字の分類（`ui/9.3`）。

use super::settings::UiDiag;
use super::style::StyleFonts;
use crate::common::diag::key_detail;
use crate::common::diag::{Detail, Diag, DiagBag};
use std::ops::Range;

/// 設定の `[ui.font]`、`[ui.input.font]`、`[ui.list.font]`、`[ui.status.font]`。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontConfig {
    /// 書体の候補。 先頭から順に、インストールされているものを使う。 空なら引き継ぎ先、なければ OS のフォント。
    pub faces: Vec<String>,
    /// CJK の文字の書体の候補（`ui/9.2`）。 空なら、英数字などの書体を使う。 入力欄は、この項目を使わない。
    pub cjk_faces: Vec<String>,
    /// 大きさ（0.1 ポイント。 60〜720）。 `None` なら引き継ぎ先、なければ OS の大きさ。
    pub size_tenths: Option<u16>,
}

/// 書体がインストールされているかの確認（Windows では `EnumFontFamiliesExW`）。
pub trait FontProbe {
    /// `face` がインストールされているか。
    fn is_installed(&self, face: &str) -> bool;
}

/// 選んだフォント。
#[derive(Clone, Debug, PartialEq)]
pub struct FontChoice {
    /// 書体。 `None` なら OS のフォント。
    pub face: Option<String>,
    /// 大きさ（0.1 ポイント）。 `None` なら OS の大きさ。
    pub size_tenths: Option<u16>,
}

/// フォントを選ぶ。 一部の書体がなくても、警告せずに次を使う。 すべてない場合は、OS のフォントにして警告する。
pub fn choose_font(cfg: &FontConfig, probe: &dyn FontProbe, bag: &mut DiagBag) -> FontChoice {
    let size_tenths = cfg.size_tenths;
    if cfg.faces.is_empty() {
        return FontChoice {
            face: None,
            size_tenths,
        };
    }
    match cfg
        .faces
        .iter()
        .find(|f| !f.trim().is_empty() && probe.is_installed(f))
    {
        Some(face) => FontChoice {
            face: Some(face.clone()),
            size_tenths,
        },
        None => {
            bag.push(Diag::new(UiDiag::FontMissing, Detail::None));
            FontChoice {
                face: None,
                size_tenths,
            }
        }
    }
}

/// 文字の分類（`ui/9.3`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    /// かな、漢字、ハングル、CJK の記号、全角と半角の形。
    Cjk,
    /// それ以外（英数字、記号、絵文字など）。
    Other,
}

/// CJK とする Unicode の範囲。 書体の字形の有無でなく、コードポイントだけで決める
/// （結果がフォントに依存せず、描画のたびに OS へ問い合わせない）。
const CJK_RANGES: [(u32, u32); 12] = [
    (0x1100, 0x11FF),   // ハングル字母
    (0x3000, 0x303F),   // CJK の記号と句読点
    (0x3040, 0x30FF),   // ひらがなとカタカナ
    (0x3100, 0x312F),   // 注音字母
    (0x3130, 0x318F),   // ハングル互換字母
    (0x3200, 0x33FF),   // 囲み CJK 文字と互換
    (0x3400, 0x4DBF),   // CJK 統合漢字拡張 A
    (0x4E00, 0x9FFF),   // CJK 統合漢字
    (0xAC00, 0xD7AF),   // ハングル音節
    (0xF900, 0xFAFF),   // CJK 互換漢字
    (0xFF00, 0xFFEF),   // 半角と全角の形
    (0x20000, 0x2FFFF), // CJK 統合漢字拡張 B 以降
];

/// 文字を分類する。
#[must_use]
pub fn script_of(c: char) -> Script {
    let v = u32::from(c);
    if CJK_RANGES.iter().any(|&(lo, hi)| (lo..=hi).contains(&v)) {
        Script::Cjk
    } else {
        Script::Other
    }
}

/// 同じ分類の文字が続く連なりに分ける。 範囲は、`s` のバイトの位置で、文字の境界にある。
#[must_use]
pub fn split_runs(s: &str) -> Vec<(Script, Range<usize>)> {
    let mut runs: Vec<(Script, Range<usize>)> = Vec::new();
    for (start, c) in s.char_indices() {
        let script = script_of(c);
        let end = start + c.len_utf8();
        match runs.last_mut() {
            Some((last, range)) if *last == script => range.end = end,
            _ => runs.push((script, start..end)),
        }
    }
    runs
}

/// 領域の書体。 `cjk` は、CJK の文字に使う。 CJK の指定がなければ `latin` と同じ。
#[derive(Clone, Debug, PartialEq)]
pub struct AreaFonts {
    /// 英数字などの書体。
    pub latin: FontChoice,
    /// CJK の文字の書体。
    pub cjk: FontChoice,
}

/// 領域ごとの書体の設定の元。
#[derive(Clone, Copy, Debug)]
pub struct FontSources<'a> {
    /// `[ui.font]`。 全領域の既定。
    pub global: &'a FontConfig,
    /// `[ui.input.font]`。
    pub input: &'a FontConfig,
    /// `[ui.list.font]`。
    pub list: &'a FontConfig,
    /// `[ui.list.font] same_as_input`。 真なら、一覧の `face` と `size` の引き継ぎ先を、入力ボックスにする。
    pub list_same_as_input: bool,
    /// `[ui.status.font]`。
    pub status: &'a FontConfig,
    /// スタイルの書体（`ui/13.4`）。 最後の引き継ぎ先で、書体がなくても警告しない。
    pub style: &'a StyleFonts,
}

/// 3 つの領域の書体。
#[derive(Clone, Debug, PartialEq)]
pub struct AreaFontSet {
    /// 入力ボックス（`latin` だけを使う。 入力欄は 1 つの書体）。
    pub input: AreaFonts,
    /// 候補の一覧。
    pub list: AreaFonts,
    /// 状態。
    pub status: AreaFonts,
}

/// スタイルの書体の出どころの印。 この出どころは、書体がなくても警告しない（利用者の設定の誤りでないため）。
const STYLE_KEY: &str = "";

/// 書体の候補の 1 つの出どころ。
struct Candidates<'a> {
    /// 設定のキー（警告の詳細）。
    key: &'static str,
    /// 書体の候補。
    faces: &'a [String],
}

/// 出どころを順に調べ、インストールされている最初の書体を返す。 すべてない出どころは、1 回だけ警告して次へ進む
/// （同じ出どころを引き継ぐ複数の領域で、警告を重ねない）。 どこにもなければ `None`（OS のフォント）。
fn pick_face(
    chain: &[Candidates<'_>],
    probe: &dyn FontProbe,
    warned: &mut Vec<&'static str>,
    bag: &mut DiagBag,
) -> Option<String> {
    for c in chain.iter().filter(|c| !c.faces.is_empty()) {
        if let Some(face) = c
            .faces
            .iter()
            .find(|f| !f.trim().is_empty() && probe.is_installed(f))
        {
            return Some(face.clone());
        }
        if !c.key.is_empty() && !warned.contains(&c.key) {
            warned.push(c.key);
            bag.push(Diag::new(UiDiag::FontMissing, key_detail(c.key)));
        }
    }
    None
}

fn pick_size(configs: &[&FontConfig]) -> Option<u16> {
    configs.iter().find_map(|c| c.size_tenths)
}

/// 3 つの領域の書体を決める（`ui/9.1`、`9.2`、`9.10`、`9.15`）。
///
/// 領域に指定がない項目は、全体の指定、OS のフォントの順に引き継ぐ。 一覧の `same_as_input` が真なら、
/// 一覧の `face` と `size` は、一覧の指定、入力ボックスの指定、全体の指定の順に決める。 `cjk_face` は、入力欄が
/// 使わないため、入力ボックスを経由せず、一覧の指定、全体の指定の順に決める。 CJK の指定がどこにもなければ、
/// CJK の文字にも英数字などの書体を使う。 指定があって、すべてインストールされていなければ、OS のフォントにして警告する。
pub fn resolve_fonts(
    src: &FontSources<'_>,
    probe: &dyn FontProbe,
    bag: &mut DiagBag,
) -> AreaFontSet {
    let mut warned = Vec::new();
    let input = area_fonts(
        &[
            (src.input, "ui.input.font.face"),
            (src.global, "ui.font.face"),
            (&src.style.input, STYLE_KEY),
        ],
        None,
        probe,
        &mut warned,
        bag,
    );
    let mut list_chain = vec![(src.list, "ui.list.font.face")];
    if src.list_same_as_input {
        list_chain.push((src.input, "ui.input.font.face"));
    }
    list_chain.push((src.global, "ui.font.face"));
    list_chain.push((&src.style.list, STYLE_KEY));
    let list = area_fonts(
        &list_chain,
        Some(&[
            (src.list, "ui.list.font.cjk_face"),
            (src.global, "ui.font.cjk_face"),
            (&src.style.list, STYLE_KEY),
        ]),
        probe,
        &mut warned,
        bag,
    );
    let status = area_fonts(
        &[
            (src.status, "ui.status.font.face"),
            (src.global, "ui.font.face"),
            (&src.style.status, STYLE_KEY),
        ],
        Some(&[
            (src.status, "ui.status.font.cjk_face"),
            (src.global, "ui.font.cjk_face"),
            (&src.style.status, STYLE_KEY),
        ]),
        probe,
        &mut warned,
        bag,
    );
    AreaFontSet {
        input,
        list,
        status,
    }
}

/// 1 つの領域の書体を決める。 `cjk_chain` が `None` の領域は、CJK の書体を、英数字などと同じにする。
fn area_fonts(
    face_chain: &[(&FontConfig, &'static str)],
    cjk_chain: Option<&[(&FontConfig, &'static str)]>,
    probe: &dyn FontProbe,
    warned: &mut Vec<&'static str>,
    bag: &mut DiagBag,
) -> AreaFonts {
    let configs: Vec<&FontConfig> = face_chain.iter().map(|(c, _)| *c).collect();
    let size_tenths = pick_size(&configs);
    let faces: Vec<Candidates<'_>> = face_chain
        .iter()
        .map(|(c, key)| Candidates {
            key,
            faces: &c.faces,
        })
        .collect();
    let latin = FontChoice {
        face: pick_face(&faces, probe, warned, bag),
        size_tenths,
    };
    let Some(cjk_chain) = cjk_chain else {
        return AreaFonts {
            cjk: latin.clone(),
            latin,
        };
    };
    // 利用者が、`face` を指定し、`cjk_face` を指定していないとき、CJK の文字も、その `face` を使う（`ui/9.2`）。 スタイルの
    // 既定の CJK の書体は、利用者の指定が、どちらもないときだけ使う。
    let user_face = face_chain
        .iter()
        .any(|(c, key)| *key != STYLE_KEY && !c.faces.is_empty());
    let user_cjk = cjk_chain
        .iter()
        .any(|(c, key)| *key != STYLE_KEY && !c.cjk_faces.is_empty());
    if user_face && !user_cjk {
        return AreaFonts {
            cjk: latin.clone(),
            latin,
        };
    }
    let cjk_faces: Vec<Candidates<'_>> = cjk_chain
        .iter()
        .map(|(c, key)| Candidates {
            key,
            faces: &c.cjk_faces,
        })
        .collect();
    if cjk_faces.iter().all(|c| c.faces.is_empty()) {
        return AreaFonts {
            cjk: latin.clone(),
            latin,
        };
    }
    let cjk = FontChoice {
        face: pick_face(&cjk_faces, probe, warned, bag),
        size_tenths,
    };
    AreaFonts { latin, cjk }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Installed(Vec<&'static str>);

    impl FontProbe for Installed {
        fn is_installed(&self, face: &str) -> bool {
            self.0.contains(&face)
        }
    }

    fn cfg(faces: &[&str], points: Option<u8>) -> FontConfig {
        FontConfig {
            faces: faces.iter().map(|s| (*s).to_string()).collect(),
            cjk_faces: Vec::new(),
            size_tenths: points.map(|p| u16::from(p) * 10),
        }
    }

    #[test]
    fn ui_7_3_the_first_installed_face_is_used_without_a_warning() {
        let mut bag = DiagBag::new();
        let c = choose_font(
            &cfg(&["Yu Gothic UI", "Meiryo UI"], Some(10)),
            &Installed(vec!["Yu Gothic UI", "Meiryo UI"]),
            &mut bag,
        );
        assert_eq!(
            c,
            FontChoice {
                face: Some("Yu Gothic UI".into()),
                size_tenths: Some(100)
            }
        );
        assert!(bag.all().is_empty());
    }

    #[test]
    fn ui_7_3_missing_leading_faces_fall_through_silently() {
        let mut bag = DiagBag::new();
        let c = choose_font(
            &cfg(&["Nope", "Meiryo UI"], None),
            &Installed(vec!["Meiryo UI"]),
            &mut bag,
        );
        assert_eq!(c.face.as_deref(), Some("Meiryo UI"));
        assert_eq!(c.size_tenths, None);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn ui_7_6_all_faces_missing_use_the_os_font_and_warn_once() {
        let mut bag = DiagBag::new();
        let c = choose_font(&cfg(&["A", "B"], Some(12)), &Installed(vec![]), &mut bag);
        assert_eq!(
            c,
            FontChoice {
                face: None,
                size_tenths: Some(120)
            }
        );
        assert_eq!(
            bag.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["ui.font_missing"]
        );
        // 空の文字列だけの指定も、すべてない場合として扱う。
        let mut bag = DiagBag::new();
        assert_eq!(
            choose_font(&cfg(&["", "  "], None), &Installed(vec![""]), &mut bag).face,
            None
        );
        assert_eq!(bag.all().len(), 1);
    }

    #[test]
    fn ui_7_3_no_face_setting_means_the_os_font_without_a_warning() {
        let mut bag = DiagBag::new();
        let c = choose_font(&cfg(&[], None), &Installed(vec![]), &mut bag);
        assert_eq!(
            c,
            FontChoice {
                face: None,
                size_tenths: None
            }
        );
        assert!(bag.all().is_empty());
    }

    fn cfg2(faces: &[&str], cjk: &[&str], points: Option<u8>) -> FontConfig {
        FontConfig {
            cjk_faces: cjk.iter().map(|s| (*s).to_string()).collect(),
            ..cfg(faces, points)
        }
    }

    fn resolve(
        global: &FontConfig,
        input: &FontConfig,
        list: &FontConfig,
        same: bool,
        status: &FontConfig,
        installed: Vec<&'static str>,
    ) -> (AreaFontSet, Vec<String>) {
        let mut bag = DiagBag::new();
        let set = resolve_fonts(
            &FontSources {
                global,
                input,
                list,
                list_same_as_input: same,
                status,
                style: &StyleFonts::default(),
            },
            &Installed(installed),
            &mut bag,
        );
        let keys = bag
            .all()
            .iter()
            .map(|d| match &d.detail {
                Detail::Key { key, .. } => format!("{}:{}", d.id, key.as_str()),
                _ => d.id.to_string(),
            })
            .collect();
        (set, keys)
    }

    fn face(c: &FontChoice) -> Option<&str> {
        c.face.as_deref()
    }

    /// `modern` の既定（CJK は `Yu Gothic UI`）と、利用者の指定の組み合わせを解決する。
    fn resolve_modern(
        global: &FontConfig,
        list: &FontConfig,
        installed: Vec<&'static str>,
    ) -> AreaFontSet {
        let style = StyleFonts {
            input: cfg2(&["Segoe UI Variable"], &[], None),
            list: cfg2(&["Segoe UI Variable"], &["Yu Gothic UI", "Meiryo UI"], None),
            status: cfg2(&["Segoe UI Variable"], &["Yu Gothic UI", "Meiryo UI"], None),
        };
        let mut bag = DiagBag::new();
        resolve_fonts(
            &FontSources {
                global,
                input: &cfg(&[], None),
                list,
                list_same_as_input: false,
                status: &cfg(&[], None),
                style: &style,
            },
            &Installed(installed),
            &mut bag,
        )
    }

    /// 全体レビュー UIR-01（`UIC-01`）、`ui/9.2`: `face` だけを指定したとき、CJK の文字も、その書体を使う
    /// （スタイルの既定の CJK の書体を使わない）。 指定がなければ、スタイルの既定の CJK の書体を使う。
    #[test]
    fn ui_9_2_a_user_face_without_cjk_face_is_used_for_cjk_characters_too() {
        let installed = vec![
            "BIZ UDGothic",
            "Segoe UI Variable",
            "Yu Gothic UI",
            "Meiryo UI",
        ];
        // 全体の `face` だけ。
        let set = resolve_modern(
            &cfg(&["BIZ UDGothic"], None),
            &cfg(&[], None),
            installed.clone(),
        );
        assert_eq!(face(&set.list.latin), Some("BIZ UDGothic"));
        assert_eq!(face(&set.list.cjk), Some("BIZ UDGothic"));
        assert_eq!(face(&set.status.cjk), Some("BIZ UDGothic"));
        // 領域（一覧）の `face` だけ: 状態は、スタイルの既定のまま。
        let set = resolve_modern(
            &cfg(&[], None),
            &cfg(&["BIZ UDGothic"], None),
            installed.clone(),
        );
        assert_eq!(face(&set.list.cjk), Some("BIZ UDGothic"));
        assert_eq!(face(&set.status.cjk), Some("Yu Gothic UI"));
        // 利用者の `cjk_face` があれば、それを使う。
        let set = resolve_modern(
            &cfg2(&["BIZ UDGothic"], &["Meiryo UI"], None),
            &cfg(&[], None),
            installed.clone(),
        );
        assert_eq!(face(&set.list.cjk), Some("Meiryo UI"));
        // 指定がなければ、スタイルの既定（`modern` の `Yu Gothic UI`）。
        let set = resolve_modern(&cfg(&[], None), &cfg(&[], None), installed);
        assert_eq!(face(&set.list.latin), Some("Segoe UI Variable"));
        assert_eq!(face(&set.list.cjk), Some("Yu Gothic UI"));
    }

    /// CJK の範囲の境界: 各範囲の最初と最後は CJK、その前後は、隣の範囲でなければ、それ以外。
    #[test]
    fn ui_9_3_the_cjk_ranges_have_exact_boundaries() {
        use Script::{Cjk, Other};
        // 設計（`ui/9.3`）に書いた範囲を、定数とは別に、数値で書く（定数との自己比較にしない）。
        let expected: [(u32, u32); 12] = [
            (0x1100, 0x11FF),
            (0x3000, 0x303F),
            (0x3040, 0x30FF),
            (0x3100, 0x312F),
            (0x3130, 0x318F),
            (0x3200, 0x33FF),
            (0x3400, 0x4DBF),
            (0x4E00, 0x9FFF),
            (0xAC00, 0xD7AF),
            (0xF900, 0xFAFF),
            (0xFF00, 0xFFEF),
            (0x20000, 0x2FFFF),
        ];
        let in_expected = |v: u32| expected.iter().any(|&(lo, hi)| (lo..=hi).contains(&v));
        for (lo, hi) in expected {
            // 各範囲の最初と最後は CJK。 直前と直後は、隣の範囲に入らない限り、CJK でない。
            for v in [lo, hi, lo - 1, hi + 1] {
                let c = char::from_u32(v).expect("scalar value");
                let want = if in_expected(v) { Cjk } else { Other };
                assert_eq!(script_of(c), want, "U+{v:04X}");
            }
        }
        // 範囲の直前と直後は、CJK でない（隣の範囲に入る値は、含めない）。
        for v in [
            0x10FFu32, 0x1200, 0x2FFF, 0x3190, 0x31FF, 0xA000, 0xABFF, 0xD7B0, 0xF8FF, 0xFB00,
            0xFEFF, 0xFFF0, 0x1FFFF, 0x30000,
        ] {
            let c = char::from_u32(v).expect("scalar value");
            assert_eq!(script_of(c), Other, "U+{v:04X}");
        }
        // 範囲の外を、名前つきで確かめる。
        for (c, want) in [
            ('a', Other),
            ('Z', Other),
            ('0', Other),
            ('_', Other),
            (' ', Other),
            ('→', Other),
            ('①', Other),
            ('é', Other),
            ('я', Other),
            ('😀', Other),
            ('あ', Cjk),
            ('ア', Cjk),
            ('漢', Cjk),
            ('、', Cjk),
            ('・', Cjk),
            ('ー', Cjk),
            ('한', Cjk),
            ('ｱ', Cjk),
            ('Ａ', Cjk),
            ('！', Cjk),
            ('㈱', Cjk),
            ('𠀋', Cjk),
        ] {
            assert_eq!(script_of(c), want, "{c}");
        }
    }

    #[test]
    fn ui_9_3_runs_split_on_script_changes_at_char_boundaries() {
        use Script::{Cjk, Other};
        assert!(split_runs("").is_empty());
        assert_eq!(split_runs("abc"), vec![(Other, 0..3)]);
        assert_eq!(split_runs("日本語"), vec![(Cjk, 0..9)]);
        let s = "ab日本cd.txt";
        assert_eq!(
            split_runs(s),
            vec![(Other, 0..2), (Cjk, 2..8), (Other, 8..14)]
        );
        // 先頭が CJK、末尾が CJK、サロゲート ペア（4 バイト）、全角の英数字。
        let s = "𠀋a漢Ａ";
        let runs = split_runs(s);
        assert_eq!(runs, vec![(Cjk, 0..4), (Other, 4..5), (Cjk, 5..11)]);
        for (_, r) in &runs {
            assert!(s.is_char_boundary(r.start) && s.is_char_boundary(r.end));
        }
        assert_eq!(runs.iter().map(|(_, r)| r.len()).sum::<usize>(), s.len());
    }

    #[test]
    fn ui_9_1_an_area_setting_overrides_the_global_one_item_by_item() {
        let global = cfg(&["Consolas"], Some(10));
        let list = cfg(&[], Some(12));
        let (set, warns) = resolve(
            &global,
            &FontConfig::default(),
            &list,
            false,
            &FontConfig::default(),
            vec!["Consolas"],
        );
        assert_eq!(
            (face(&set.list.latin), set.list.latin.size_tenths),
            (Some("Consolas"), Some(120))
        );
        assert_eq!(
            (face(&set.input.latin), set.input.latin.size_tenths),
            (Some("Consolas"), Some(100))
        );
        assert_eq!(set.status.latin.size_tenths, Some(100));
        assert!(warns.is_empty());
    }

    #[test]
    fn ui_9_2_latin_and_cjk_faces_are_chosen_separately() {
        let global = cfg2(&["Consolas"], &["Nope", "BIZ UDGothic"], Some(10));
        let none = FontConfig::default();
        let (set, warns) = resolve(
            &global,
            &none,
            &none,
            false,
            &none,
            vec!["Consolas", "BIZ UDGothic"],
        );
        assert_eq!(face(&set.list.latin), Some("Consolas"));
        assert_eq!(face(&set.list.cjk), Some("BIZ UDGothic"));
        assert_eq!(face(&set.status.cjk), Some("BIZ UDGothic"));
        // 入力欄は 1 つの書体で、CJK の指定を使わない（警告もしない）。
        assert_eq!(face(&set.input.latin), Some("Consolas"));
        assert_eq!(set.input.cjk, set.input.latin);
        assert!(warns.is_empty(), "先頭にない書体は、警告しない: {warns:?}");
        // CJK の指定がなければ、全文字に同じ書体を使う。
        let g = cfg(&["Consolas"], None);
        let (set, _) = resolve(&g, &none, &none, false, &none, vec!["Consolas"]);
        assert_eq!(set.list.cjk, set.list.latin);
    }

    #[test]
    fn ui_9_10_missing_faces_fall_back_to_the_parent_and_warn_once_per_source() {
        let global = cfg2(&["Consolas"], &["Gone"], None);
        let list = cfg(&["Absent"], None);
        let none = FontConfig::default();
        let (set, warns) = resolve(&global, &none, &list, false, &none, vec!["Consolas"]);
        // 一覧の書体がすべてない: 全体の書体を使い、一覧の分を警告する。
        assert_eq!(face(&set.list.latin), Some("Consolas"));
        // CJK の書体がすべてない: OS のフォント（None）にして警告する。 状態と一覧で、同じ出どころの警告は 1 回。
        assert_eq!(face(&set.list.cjk), None);
        assert_eq!(face(&set.status.cjk), None);
        assert_eq!(
            warns,
            vec![
                "ui.font_missing:ui.list.font.face".to_string(),
                "ui.font_missing:ui.font.cjk_face".to_string(),
            ]
        );
        // どこにも指定がない領域は、警告せず、OS のフォント。
        let (set, warns) = resolve(&none, &none, &none, false, &none, vec![]);
        assert_eq!(face(&set.list.latin), None);
        assert!(warns.is_empty());
        // すべての出どころがない: OS のフォントにして、出どころごとに 1 回ずつ警告する。
        let g = cfg(&["G"], None);
        let i = cfg(&["I"], None);
        let (set, warns) = resolve(&g, &i, &none, false, &none, vec![]);
        assert_eq!(
            (face(&set.input.latin), face(&set.list.latin)),
            (None, None)
        );
        assert_eq!(
            warns,
            vec![
                "ui.font_missing:ui.input.font.face",
                "ui.font_missing:ui.font.face"
            ]
        );
    }

    #[test]
    fn ui_9_15_same_as_input_inherits_face_and_size_from_the_resolved_input_font() {
        let global = cfg2(&["Global"], &["BIZ UDGothic"], Some(9));
        let input = cfg(&["Consolas"], Some(11));
        let none = FontConfig::default();
        let all = vec!["Global", "Consolas", "BIZ UDGothic", "Other"];
        let (set, _) = resolve(&global, &input, &none, true, &none, all.clone());
        assert_eq!(
            (face(&set.list.latin), set.list.latin.size_tenths),
            (Some("Consolas"), Some(110))
        );
        // 入力ボックスの設定を使わない一覧と状態は、全体の指定。
        assert_eq!(face(&set.status.latin), Some("Global"));
        // CJK の書体は、入力ボックスを経由しない。
        assert_eq!(face(&set.list.cjk), Some("BIZ UDGothic"));
        // 一覧に書いた項目が優先される。
        let list = cfg(&["Other"], None);
        let (set, _) = resolve(&global, &input, &list, true, &none, all.clone());
        assert_eq!(
            (face(&set.list.latin), set.list.latin.size_tenths),
            (Some("Other"), Some(110))
        );
        // 指定なしの `false` では、全体の指定。
        let (set, _) = resolve(&global, &input, &none, false, &none, all.clone());
        assert_eq!(
            (face(&set.list.latin), set.list.latin.size_tenths),
            (Some("Global"), Some(90))
        );
        // 入力ボックスの書体がない場合は、入力ボックスの分だけ警告し、一覧は全体の指定を引き継ぐ。
        let (set, warns) = resolve(
            &global,
            &input,
            &none,
            true,
            &none,
            vec!["Global", "BIZ UDGothic"],
        );
        assert_eq!(face(&set.list.latin), Some("Global"));
        assert_eq!(
            warns,
            vec!["ui.font_missing:ui.input.font.face".to_string()]
        );
    }

    fn resolve_styled(
        global: &FontConfig,
        list: &FontConfig,
        style: &StyleFonts,
        installed: Vec<&'static str>,
    ) -> (AreaFontSet, Vec<String>) {
        let mut bag = DiagBag::new();
        let none = FontConfig::default();
        let set = resolve_fonts(
            &FontSources {
                global,
                input: &none,
                list,
                list_same_as_input: false,
                status: &none,
                style,
            },
            &Installed(installed),
            &mut bag,
        );
        let keys = bag
            .all()
            .iter()
            .map(|d| format!("{:?}", d.detail))
            .collect();
        (set, keys)
    }

    #[test]
    fn ui_13_4_style_fonts_are_the_last_source_and_never_warn() {
        let modern = crate::ui::style::style_fonts(crate::ui::style::UiStyle::Modern);
        let none = FontConfig::default();
        // 指定がなければ、スタイルの書体と大きさ。 候補の先頭がなければ、次の候補。
        let (set, warns) = resolve_styled(&none, &none, &modern, vec!["Segoe UI", "Yu Gothic UI"]);
        assert_eq!(
            (face(&set.list.latin), set.list.latin.size_tenths),
            (Some("Segoe UI"), Some(105))
        );
        assert_eq!(face(&set.list.cjk), Some("Yu Gothic UI"));
        assert_eq!(
            (face(&set.status.latin), set.status.latin.size_tenths),
            (Some("Segoe UI"), Some(90))
        );
        assert_eq!(
            (face(&set.input.latin), set.input.latin.size_tenths),
            (Some("Segoe UI"), Some(105))
        );
        assert!(warns.is_empty());
        // スタイルの書体がすべてなければ、OS のフォントにし、警告しない。
        let (set, warns) = resolve_styled(&none, &none, &modern, vec![]);
        assert_eq!(face(&set.list.latin), None);
        assert_eq!(face(&set.list.cjk), None);
        assert_eq!(set.list.latin.size_tenths, Some(105));
        assert!(warns.is_empty());
        // 利用者の指定が先。 利用者の書体がなければ、その分だけ警告し、スタイルの書体を使う。
        let global = cfg(&["Missing"], Some(12));
        let (set, warns) = resolve_styled(&global, &none, &modern, vec!["Segoe UI Variable Text"]);
        assert_eq!(
            (face(&set.list.latin), set.list.latin.size_tenths),
            (Some("Segoe UI Variable Text"), Some(120))
        );
        assert_eq!(warns.len(), 1);
        assert!(warns[0].contains("ui.font.face"), "{warns:?}");
        // classic（スタイルの書体なし）は、従来どおり OS のフォント。
        let (set, warns) = resolve_styled(&none, &none, &StyleFonts::default(), vec!["Segoe UI"]);
        assert_eq!(
            (face(&set.list.latin), set.list.latin.size_tenths),
            (None, None)
        );
        assert_eq!(set.list.cjk, set.list.latin);
        assert!(warns.is_empty());
    }
}
