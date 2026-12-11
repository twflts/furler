//! 画面を持つ PoC。Lab（PoC-06 のウィンドウ、ホットキー、IME の実験）と、
//! Mock（PoC-09 の操作モック）が、土台を共有する。

use crate::shell::{plan_run, shell_execute};
use crate::win::{
    describe_error, from_wide, from_wide_os, hotkey_parts, last_error, log, log_init, now_ms, opt,
    opts, results_dir, wide, wide_os,
};
use poc_core::display::{DisplayOptions, MarkStyle, SegKind, ZwjPolicy, render, truncate_keep_ext};
use poc_core::index::{ArenaIndex, CaseMode, Hist, PathMode, Terms, rank_top};
use poc_core::pattern::{Mode as SearchMode, Options as QueryOptions, Query};
use poc_core::synth::{Corpus, DirRec, FileRec, NO_PARENT, Profile};
use poc_core::uiconf::{mix_color, parse_color, strip_comment};
use poc_core::wildcard::Wildcard;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, CreateMutexW, GetCurrentProcess, GetCurrentThreadId, GetProcessTimes,
};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// 動作の種類。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// ウィンドウ、ホットキー、IME の実験。
    Lab,
    /// 操作モック。
    Mock,
}

const CLASS: &str = "PocLauncherWindow";
const WM_APP_RESULT: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_SHOW: u32 = WM_APP + 3;
const WM_APP_ICON: u32 = WM_APP + 4;
const TIMER_CHECK: usize = 1;
const TIMER_FLASH: usize = 2;
const TIMER_SAMPLE: usize = 3;
const SS_NOPREFIX: u32 = 0x80;
const ID_EDIT: isize = 101;
const ID_LIST: isize = 102;
const ID_STATUS: isize = 103;
const HOTKEY_ID: i32 = 1;
const MENU_SHOW: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_RELOAD: usize = 3;
const MENU_RESULTS: usize = 4;
const MENU_EXIT: usize = 5;

// ---- 設定 --------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PathStyle {
    Inline,
    SecondLine,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ExtEmphasis {
    Bold,
    Color,
    Underline,
}

/// 配色のテーマの選択。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeChoice {
    System,
    Light,
    Dark,
}

/// mock.toml の設定。
#[derive(Clone, Debug)]
struct Settings {
    rows: usize,
    position_y_percent: u32,
    path_style: PathStyle,
    ext_emphasis: ExtEmphasis,
    control_char_style: MarkStyle,
    zwj: ZwjPolicy,
    icons: bool,
    ime_live: bool,
    close_on_blur: bool,
    clear_on_show: bool,
    modes: Vec<SearchMode>,
    regex_and: bool,
    match_target_path: bool,
    hotkey: String,
    activate: u32,
    external: String,
    /// フォントの書体名。空なら、OS のアイコン タイトル用フォント（SPI_GETICONTITLELOGFONT）の書体。
    font_face: String,
    /// フォントの大きさ（ポイント）。0 なら OS の既定。
    font_pt: u32,
    /// 配色のテーマ。System は OS のアプリのテーマ（ライト / ダーク）に合わせる。
    theme: ThemeChoice,
    /// 色（COLORREF）。None ならテーマの色（ライトは OS のシステム カラー）。
    color_bg: Option<u32>,
    color_fg: Option<u32>,
    color_sel_bg: Option<u32>,
    color_sel_fg: Option<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            rows: 10,
            position_y_percent: 20,
            path_style: PathStyle::Right,
            ext_emphasis: ExtEmphasis::Underline,
            control_char_style: MarkStyle::Code,
            zwj: ZwjPolicy::EmojiAware,
            icons: true,
            ime_live: true,
            close_on_blur: false,
            clear_on_show: true,
            modes: vec![SearchMode::Partial, SearchMode::Wildcard, SearchMode::Regex],
            regex_and: false,
            match_target_path: false,
            hotkey: "Win+Ctrl+I".to_string(),
            activate: 1,
            external: "notepad.exe {paths}".to_string(),
            font_face: String::new(),
            font_pt: 0,
            theme: ThemeChoice::System,
            color_bg: None,
            color_fg: None,
            color_sel_bg: None,
            color_sel_fg: None,
        }
    }
}

impl Settings {
    /// `key = value` 形式の行を読む。未知のキーと不正な値は警告にして、既定を使う。
    fn load(path: &Path) -> (Self, Vec<String>) {
        let mut s = Self::default();
        let mut warnings = Vec::new();
        let Ok(text) = std::fs::read_to_string(path) else {
            return (s, warnings);
        };
        for (n, raw) in text.lines().enumerate() {
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                warnings.push(format!("{} 行目: `=` がない", n + 1));
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let unq = v.trim_matches('"');
            let on = |x: &str| match x {
                "on" | "true" => Some(true),
                "off" | "false" => Some(false),
                _ => None,
            };
            let mut bad = false;
            match k {
                "rows" => match unq.parse::<usize>() {
                    Ok(x) if (1..=30).contains(&x) => s.rows = x,
                    _ => bad = true,
                },
                "position_y_percent" => match unq.parse::<u32>() {
                    Ok(x) if x <= 90 => s.position_y_percent = x,
                    _ => bad = true,
                },
                "path_style" => match unq {
                    "inline" => s.path_style = PathStyle::Inline,
                    "second_line" => s.path_style = PathStyle::SecondLine,
                    "right" => s.path_style = PathStyle::Right,
                    _ => bad = true,
                },
                "ext_emphasis" => match unq {
                    "bold" => s.ext_emphasis = ExtEmphasis::Bold,
                    "color" => s.ext_emphasis = ExtEmphasis::Color,
                    "underline" => s.ext_emphasis = ExtEmphasis::Underline,
                    _ => bad = true,
                },
                "control_char_style" => match unq {
                    "code" => s.control_char_style = MarkStyle::Code,
                    "name" => s.control_char_style = MarkStyle::Name,
                    _ => bad = true,
                },
                "zwj" => match unq {
                    "always" => s.zwj = ZwjPolicy::AlwaysShow,
                    "never" => s.zwj = ZwjPolicy::NeverShow,
                    "aware" => s.zwj = ZwjPolicy::EmojiAware,
                    _ => bad = true,
                },
                "icons" => match on(unq) {
                    Some(x) => s.icons = x,
                    None => bad = true,
                },
                "ime_live" => match on(unq) {
                    Some(x) => s.ime_live = x,
                    None => bad = true,
                },
                "close_on_blur" => match on(unq) {
                    Some(x) => s.close_on_blur = x,
                    None => bad = true,
                },
                "clear_on_show" => match on(unq) {
                    Some(x) => s.clear_on_show = x,
                    None => bad = true,
                },
                "regex_and" => match on(unq) {
                    Some(x) => s.regex_and = x,
                    None => bad = true,
                },
                "match_target" => match unq {
                    "name" => s.match_target_path = false,
                    "path" => s.match_target_path = true,
                    _ => bad = true,
                },
                "hotkey" => s.hotkey = unq.to_string(),
                "activate" => match unq.parse::<u32>() {
                    Ok(x) if (1..=4).contains(&x) => s.activate = x,
                    _ => bad = true,
                },
                "external" => s.external = unq.to_string(),
                "font_face" => {
                    s.font_face = if unq == "system" {
                        String::new()
                    } else {
                        unq.to_string()
                    }
                }
                "font_pt" => match unq {
                    "system" => s.font_pt = 0,
                    _ => match unq.parse::<u32>() {
                        Ok(x) if (6..=72).contains(&x) => s.font_pt = x,
                        _ => bad = true,
                    },
                },
                "theme" => match unq {
                    "system" => s.theme = ThemeChoice::System,
                    "light" => s.theme = ThemeChoice::Light,
                    "dark" => s.theme = ThemeChoice::Dark,
                    _ => bad = true,
                },
                "color_bg" => match parse_color(unq) {
                    Some(c) => s.color_bg = c,
                    None => bad = true,
                },
                "color_fg" => match parse_color(unq) {
                    Some(c) => s.color_fg = c,
                    None => bad = true,
                },
                "color_sel_bg" => match parse_color(unq) {
                    Some(c) => s.color_sel_bg = c,
                    None => bad = true,
                },
                "color_sel_fg" => match parse_color(unq) {
                    Some(c) => s.color_sel_fg = c,
                    None => bad = true,
                },
                "modes" => {
                    let names: Vec<&str> = v
                        .trim_matches(['[', ']'])
                        .split(',')
                        .map(|x| x.trim().trim_matches('"'))
                        .filter(|x| !x.is_empty())
                        .collect();
                    let parsed: Option<Vec<SearchMode>> = names
                        .iter()
                        .map(|n| match *n {
                            "partial" => Some(SearchMode::Partial),
                            "wildcard" => Some(SearchMode::Wildcard),
                            "regex" => Some(SearchMode::Regex),
                            _ => None,
                        })
                        .collect();
                    let unique = names.iter().collect::<HashSet<_>>().len() == names.len();
                    match parsed {
                        Some(p) if !p.is_empty() && unique => s.modes = p,
                        _ => bad = true,
                    }
                }
                other => warnings.push(format!("{} 行目: 未知のキー {other}", n + 1)),
            }
            if bad {
                warnings.push(format!("{} 行目: {k} の値が不正（{v}）。既定を使う", n + 1));
            }
        }
        (s, warnings)
    }
}

/// NUL で終わる UTF-16 の文字列を、最大 max_units 単位まで読む（WM_SETTINGCHANGE の lParam 用）。
///
/// # Safety
/// `ptr` は、NUL で終わる UTF-16 の文字列、または max_units 単位以上の領域を指すこと。
unsafe fn read_wide_ptr(ptr: *const u16, max_units: usize) -> String {
    let mut units = Vec::new();
    for i in 0..max_units {
        // SAFETY: 呼び出し元の保証により、NUL までの領域を読める。NUL で止める。
        let u = unsafe { *ptr.add(i) };
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

/// OS のアプリのテーマがダークか。レジストリの `AppsUseLightTheme`（0 = ダーク）を読む。
/// 公式ドキュメントが示す方法は `UISettings`（WinRT）で、レジストリの値は参考の方法。
fn os_apps_use_dark_theme() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let mut value = 1u32;
    let mut size = 4u32;
    // SAFETY: 値の取得のみ。取得できないときは value を 1（ライト）のままにする。
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    rc == 0 && value == 0
}

/// 設定の色。指定がなければ、テーマの色（ライトは OS のシステム カラー）を使う。
fn pick_color(setting: Option<u32>, theme_default: Option<u32>, system_index: i32) -> u32 {
    // SAFETY: 色の取得のみ。
    setting
        .or(theme_default)
        .unwrap_or_else(|| unsafe { GetSysColor(system_index) })
}

/// ダークの既定の配色（COLORREF）。背景、文字、選択の背景、選択の文字。選択の背景は OS のアクセント色の代わりにシステムの選択色を使う。
const fn dark_palette() -> (u32, u32, u32, u32) {
    // 0x00BBGGRR
    (0x0020_2020, 0x00E8_E8E8, 0x00AD_640A, 0x00FF_FFFF)
}

/// 背景、文字、選択の背景、選択の文字（COLORREF）。
fn theme_colors() -> (u32, u32, u32, u32) {
    app(|a| {
        let s = &a.settings;
        let dark = match s.theme {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => os_apps_use_dark_theme(),
        };
        let d = dark_palette();
        let (db, df, dsb, dsf) = if dark {
            (Some(d.0), Some(d.1), Some(d.2), Some(d.3))
        } else {
            (None, None, None, None)
        };
        (
            pick_color(s.color_bg, db, COLOR_WINDOW),
            pick_color(s.color_fg, df, COLOR_WINDOWTEXT),
            pick_color(s.color_sel_bg, dsb, COLOR_HIGHLIGHT),
            pick_color(s.color_sel_fg, dsf, COLOR_HIGHLIGHTTEXT),
        )
    })
}

/// 背景の色のブラシ（ウィンドウの背景と、入力欄・リスト・状態表示の背景に使う）。設定の再読み込みで作り直す。
fn refresh_theme_brush() {
    let (bg, _, _, _) = theme_colors();
    // SAFETY: 新しいブラシを作って置き換え、古いブラシを削除する。
    let old = unsafe { CreateSolidBrush(bg) };
    let previous = THEME_BRUSH.with(|b| b.replace(old as isize));
    if previous != 0 {
        // SAFETY: 自分が作ったブラシで、置き換えの後は使われない。
        unsafe { DeleteObject(previous as HGDIOBJ) };
    }
}

// ---- 索引 --------------------------------------------------------------

struct IndexData {
    name: String,
    index: ArenaIndex,
    /// 孤立したサロゲートなどで、元の名前を保つ項目（実行に使う）。
    original_names: HashMap<u32, OsString>,
}

/// フォルダーを再帰して、集合にする。
fn scan_to_corpus(
    roots: &[PathBuf],
    accept: &dyn Fn(&str) -> bool,
) -> (Corpus, HashMap<u32, OsString>) {
    let mut dirs: Vec<DirRec> = Vec::new();
    let mut files: Vec<FileRec> = Vec::new();
    let mut originals: HashMap<u32, OsString> = HashMap::new();
    for root in roots {
        let root_id = dirs.len() as u32;
        dirs.push(DirRec {
            parent: NO_PARENT,
            name: root.to_string_lossy().into_owned(),
        });
        let mut stack = vec![(root.clone(), root_id)];
        while let Some((dir, id)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                let os = e.file_name();
                let (name, lossy) = match os.to_str() {
                    Some(s) => (s.to_string(), false),
                    None => (os.to_string_lossy().into_owned(), true),
                };
                if ft.is_dir() {
                    let child = dirs.len() as u32;
                    dirs.push(DirRec { parent: id, name });
                    stack.push((e.path(), child));
                } else if accept(&name) {
                    if lossy {
                        originals.insert(files.len() as u32, os);
                    }
                    files.push(FileRec { dir: id, name });
                }
            }
        }
    }
    (Corpus { dirs, files }, originals)
}

fn build_indexes(sources: &[String], warnings: &mut Vec<String>) -> Vec<IndexData> {
    let mut out = Vec::new();
    let sources: Vec<String> = if sources.is_empty() {
        vec!["startmenu".to_string()]
    } else {
        sources.to_vec()
    };
    for s in &sources {
        let t0 = now_ms();
        if let Some(n) = s.strip_prefix("synthetic:") {
            let n: usize = n.replace('_', "").parse().unwrap_or(100_000);
            let corpus = Corpus::generate(n, &Profile::default(), 7);
            out.push(IndexData {
                name: format!("合成 {n} 件"),
                index: ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::DirTable),
                original_names: HashMap::new(),
            });
        } else {
            let (label, roots, patterns): (String, Vec<PathBuf>, Vec<Wildcard>) =
                if s == "startmenu" {
                    let mut roots = Vec::new();
                    for var in ["APPDATA", "ProgramData"] {
                        if let Some(base) = std::env::var_os(var) {
                            roots.push(
                                PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"),
                            );
                        }
                    }
                    (
                        "スタート メニュー".into(),
                        roots,
                        ["*.lnk", "*.url", "*.exe", "*.appref-ms"]
                            .iter()
                            .map(|p| Wildcard::new(p))
                            .collect(),
                    )
                } else if s == "evil" {
                    let dir = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.join("poc-evil")))
                        .unwrap_or_default();
                    ("攻撃の事例".into(), vec![dir], vec![Wildcard::new("*")])
                } else {
                    let p = PathBuf::from(s);
                    (
                        p.file_name()
                            .map_or_else(|| s.clone(), |n| n.to_string_lossy().into_owned()),
                        vec![p],
                        vec![Wildcard::new("*")],
                    )
                };
            let roots: Vec<PathBuf> = roots
                .into_iter()
                .filter(|r| {
                    let ok = r.is_dir();
                    if !ok {
                        warnings.push(format!("フォルダーがない: {}", r.display()));
                    }
                    ok
                })
                .collect();
            let (corpus, originals) =
                scan_to_corpus(&roots, &|n: &str| patterns.iter().any(|p| p.is_match(n)));
            out.push(IndexData {
                name: label,
                index: ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::DirTable),
                original_names: originals,
            });
        }
        log(&format!("索引を作成: {s}、{:.0} ms", now_ms() - t0));
    }
    out
}

// ---- アプリの状態 ------------------------------------------------------

#[derive(Clone, Copy)]
struct Hw {
    main: HWND,
    edit: HWND,
    list: HWND,
    status: HWND,
}

impl Default for Hw {
    fn default() -> Self {
        Self {
            main: std::ptr::null_mut(),
            edit: std::ptr::null_mut(),
            list: std::ptr::null_mut(),
            status: std::ptr::null_mut(),
        }
    }
}

struct Job {
    generation: u64,
    index: usize,
    mode: SearchMode,
    query: String,
    options: QueryOptions,
    path_target: bool,
    history: HashMap<u32, Hist>,
}

struct JobResult {
    generation: u64,
    total: usize,
    top: Vec<u32>,
    error: Option<String>,
    ms: f64,
}

struct App {
    ui: Mode,
    settings: Settings,
    settings_path: PathBuf,
    warnings: Vec<String>,
    indexes: Arc<Vec<IndexData>>,
    cur_index: usize,
    mode_idx: usize,
    run_mode: bool,
    results: Vec<u32>,
    total: usize,
    error: Option<String>,
    marked: HashSet<u32>,
    history: Vec<HashMap<u32, Hist>>,
    clock: u64,
    generation: u64,
    composing: bool,
    t_query: f64,
    t_hotkey: f64,
    visible: bool,
    dpi: u32,
    font: HFONT,
    font_bold: HFONT,
    font_underline: HFONT,
    default_icon: HICON,
    icon_cache: Arc<Mutex<HashMap<String, usize>>>,
    icon_pending: HashSet<String>,
    icon_tx: Sender<(String, Vec<u16>, bool)>,
    job_tx: Sender<Job>,
    shared: Arc<Mutex<Option<JobResult>>>,
    latencies: Vec<(f64, usize, usize, f64)>,
    lab_lines: Vec<String>,
    flashes_left: u32,
    cpu_prev: (u64, f64),
    status_note: String,
    /// F7 で切り替える表示のプリセットの番号。
    preset: usize,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static HW: std::cell::Cell<Option<Hw>> = const { std::cell::Cell::new(None) };
    static EDIT_PREV: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static ITEM_H: std::cell::Cell<i32> = const { std::cell::Cell::new(24) };
    static THEME_BRUSH: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

fn hw() -> Hw {
    HW.with(|h| h.get().unwrap_or_default())
}

/// アプリの状態を借りて処理する。借りている間は、ウィンドウに影響する API を呼ばない。
fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(a.borrow_mut().as_mut().expect("アプリの初期化前")))
}

fn lab(msg: &str) {
    log(msg);
    let (ui, text) = app(|a| {
        if a.ui == Mode::Lab {
            a.lab_lines.push(format!("{msg}"));
            let n = a.lab_lines.len();
            if n > 14 {
                a.lab_lines.drain(..n - 14);
            }
        }
        (a.ui, a.lab_lines.join("\r\n"))
    });
    if ui == Mode::Lab {
        set_text(hw().status, &text);
    }
}

fn get_text(h: HWND) -> String {
    // SAFETY: バッファの長さを渡している。
    unsafe {
        let n = GetWindowTextLengthW(h);
        let mut buf = vec![0u16; n.max(0) as usize + 1];
        let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

fn set_text(h: HWND, s: &str) {
    let w = wide(s);
    // SAFETY: NUL 終端の文字列。
    unsafe { SetWindowTextW(h, w.as_ptr()) };
}

fn scale(px: i32, dpi: u32) -> i32 {
    (px as i64 * dpi as i64 / 96) as i32
}

fn make_fonts(dpi: u32, face: &str, pt: u32) -> (HFONT, HFONT, HFONT, i32) {
    // SAFETY: LOGFONTW は 0 で初期化して OS に埋めさせる。
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        SystemParametersInfoForDpi(
            SPI_GETICONTITLELOGFONT,
            std::mem::size_of::<LOGFONTW>() as u32,
            (&mut lf as *mut LOGFONTW).cast(),
            0,
            dpi,
        );
        if !face.is_empty() {
            lf.lfFaceName = [0; 32];
            for (slot, unit) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
                *slot = unit;
            }
        }
        if pt > 0 {
            // ポイントから論理単位（負の値は文字の高さ）へ。72 ポイント = 1 インチ。
            lf.lfHeight = -(((pt * dpi + 36) / 72) as i32);
        }
        let height = lf.lfHeight.abs();
        let normal = CreateFontIndirectW(&lf);
        lf.lfWeight = 700;
        let bold = CreateFontIndirectW(&lf);
        lf.lfWeight = 400;
        lf.lfUnderline = 1;
        let underline = CreateFontIndirectW(&lf);
        (normal, bold, underline, height)
    }
}

// ---- 検索のワーカー ----------------------------------------------------

fn spawn_worker(
    indexes: Arc<Vec<IndexData>>,
    rx: std::sync::mpsc::Receiver<Job>,
    shared: Arc<Mutex<Option<JobResult>>>,
    hwnd: usize,
) {
    std::thread::spawn(move || {
        while let Ok(mut job) = rx.recv() {
            while let Ok(newer) = rx.try_recv() {
                job = newer;
            }
            let start = now_ms();
            let data = &indexes[job.index];
            let outcome = run_job(&data.index, &job);
            let result = match outcome {
                Ok((total, top)) => JobResult {
                    generation: job.generation,
                    total,
                    top,
                    error: None,
                    ms: now_ms() - start,
                },
                Err(e) => JobResult {
                    generation: job.generation,
                    total: 0,
                    top: Vec::new(),
                    error: Some(e),
                    ms: now_ms() - start,
                },
            };
            *shared.lock().expect("ロック") = Some(result);
            // SAFETY: ウィンドウが破棄済みなら失敗するだけ。
            unsafe { PostMessageW(hwnd as HWND, WM_APP_RESULT, 0, 0) };
        }
    });
}

fn run_job(index: &ArenaIndex, job: &Job) -> Result<(usize, Vec<u32>), String> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let hits: Vec<u32> = match job.mode {
        SearchMode::Partial if !(job.query.chars().count() > job.options.max_len) => {
            let terms = Terms::parse(&job.query);
            if job.path_target {
                index.search_paths(&terms, threads)
            } else {
                index.search_names(&terms, threads)
            }
        }
        mode => {
            Query::compile(mode, &job.query, &job.options).map_err(|e| format!("{e:?}"))?;
            let n = index.len();
            let chunk = n.div_ceil(threads);
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..threads)
                    .map(|t| {
                        let (lo, hi) = (t * chunk, ((t + 1) * chunk).min(n));
                        scope.spawn(move || {
                            // 正規表現は、スレッドごとにコンパイルする（PoC-03 の知見）。
                            let q = Query::compile(mode, &job.query, &job.options)
                                .expect("コンパイル済み");
                            (lo..hi)
                                .filter(|&i| {
                                    let id = i as u32;
                                    if job.path_target {
                                        q.is_match(&index.full_path(id))
                                    } else {
                                        q.is_match(index.name(id))
                                    }
                                })
                                .map(|i| i as u32)
                                .collect::<Vec<u32>>()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().expect("スレッド"))
                    .collect()
            })
        }
    };
    let total = hits.len();
    Ok((total, rank_top(index, &hits, &job.history, 1000)))
}

/// 入力欄の内容で、検索を依頼する。
fn request_search() {
    let text = get_text(hw().edit);
    let job = app(|a| {
        if a.run_mode {
            return None;
        }
        a.generation += 1;
        a.t_query = now_ms();
        let options = QueryOptions {
            regex_and: a.settings.regex_and,
            ..QueryOptions::default()
        };
        let job = Job {
            generation: a.generation,
            index: a.cur_index,
            mode: a.settings.modes[a.mode_idx % a.settings.modes.len()],
            query: text,
            options,
            path_target: a.settings.match_target_path,
            history: a.history[a.cur_index].clone(),
        };
        Some((job, a.job_tx.clone()))
    });
    if let Some((job, tx)) = job {
        let _ = tx.send(job);
    }
}

fn apply_result() {
    let result = app(|a| a.shared.lock().expect("ロック").take());
    let Some(r) = result else { return };
    let (list, count) = app(|a| {
        if r.generation != a.generation {
            return (std::ptr::null_mut(), None);
        }
        let ms = now_ms() - a.t_query;
        match r.error {
            Some(e) => a.error = Some(e),
            None => {
                a.error = None;
                a.results = r.top;
                a.total = r.total;
                a.latencies.push((now_ms(), 0, a.total, ms));
            }
        }
        (hw().list, Some(a.results.len()))
    });
    if let Some(n) = count {
        if !list.is_null() {
            // SAFETY: リストボックスに件数を伝える。
            unsafe {
                SendMessageW(list, LB_SETCOUNT, n, 0);
                SendMessageW(list, LB_SETCURSEL, 0, 0);
                InvalidateRect(list, std::ptr::null(), 1);
            }
        }
        refresh_status();
    }
}

fn mode_label(m: SearchMode, regex_and: bool) -> &'static str {
    match m {
        SearchMode::Partial => "部分一致",
        SearchMode::Wildcard => "ワイルドカード",
        SearchMode::Regex if regex_and => "正規表現+AND",
        SearchMode::Regex => "正規表現",
    }
}

fn refresh_status() {
    let (ui, text) = app(|a| {
        let mode = mode_label(
            a.settings.modes[a.mode_idx % a.settings.modes.len()],
            a.settings.regex_and,
        );
        let idx = &a.indexes[a.cur_index];
        let mut s = if a.run_mode {
            "【実行モード】Enter で実行 / F4 で戻る".to_string()
        } else {
            format!(
                "[{mode}] [{} {}/{}] {} 件{}",
                idx.name,
                a.cur_index + 1,
                a.indexes.len(),
                a.total,
                if a.total > 1000 {
                    "（上位 1,000）"
                } else {
                    ""
                }
            )
        };
        if !a.marked.is_empty() {
            s.push_str(&format!(" 選択 {}", a.marked.len()));
        }
        if let Some(e) = &a.error {
            s.push_str(&format!(
                " ⚠ 式が不正: {}",
                e.chars().take(40).collect::<String>()
            ));
        }
        if !a.warnings.is_empty() {
            s.push_str(&format!(
                " ⚠ 警告 {} 件（{}）",
                a.warnings.len(),
                a.warnings
                    .last()
                    .cloned()
                    .unwrap_or_default()
                    .chars()
                    .take(40)
                    .collect::<String>()
            ));
        }
        if !a.status_note.is_empty() {
            s.push_str(&format!(" | {}", a.status_note));
        }
        (a.ui, s)
    });
    if ui == Mode::Mock {
        set_text(hw().status, &text);
    }
}

// ---- 表示と位置 --------------------------------------------------------

fn layout(dpi: u32) {
    let h = hw();
    let (ui, rows) = app(|a| (a.ui, a.settings.rows));
    let pad = scale(8, dpi);
    let edit_h = scale(28, dpi);
    let item_h = ITEM_H.with(|i| i.get());
    // SAFETY: 子ウィンドウの配置のみ。
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(h.main, &mut rc);
        let w = rc.right - rc.left;
        MoveWindow(h.edit, pad, pad, w - 2 * pad, edit_h, 1);
        let list_y = pad + edit_h + pad;
        if ui == Mode::Mock {
            let list_h = rows as i32 * item_h;
            MoveWindow(h.list, pad, list_y, w - 2 * pad, list_h, 1);
            MoveWindow(
                h.status,
                pad,
                list_y + list_h + pad / 2,
                w - 2 * pad,
                scale(20, dpi),
                1,
            );
        } else {
            MoveWindow(h.status, pad, list_y, w - 2 * pad, scale(14 * 18, dpi), 1);
        }
    }
}

fn desired_size(dpi: u32) -> (i32, i32) {
    let (ui, rows) = app(|a| (a.ui, a.settings.rows));
    let pad = scale(8, dpi);
    let item_h = ITEM_H.with(|i| i.get());
    let w = scale(if ui == Mode::Mock { 760 } else { 640 }, dpi);
    let body = if ui == Mode::Mock {
        rows as i32 * item_h + scale(20, dpi) + pad / 2
    } else {
        scale(14 * 18, dpi)
    };
    (w, pad * 3 + scale(28, dpi) + body + 2)
}

fn show_window(from_hotkey: bool) {
    let h = hw();
    let (variant, ypct, clear) = app(|a| {
        a.mode_idx = 0;
        a.cur_index = 0;
        a.run_mode = false;
        a.marked.clear();
        a.visible = true;
        (
            a.settings.activate,
            a.settings.position_y_percent,
            a.settings.clear_on_show,
        )
    });
    // SAFETY: ウィンドウの表示と前面化。
    unsafe {
        let fg = GetForegroundWindow();
        let monitor = MonitorFromWindow(
            if fg.is_null() { h.main } else { fg },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let dpi = dx.max(96);
        let changed = app(|a| std::mem::replace(&mut a.dpi, dpi) != dpi);
        if changed {
            rebuild_fonts(dpi);
        }
        let (w, hgt) = desired_size(dpi);
        let work = mi.rcWork;
        let x = work.left + ((work.right - work.left) - w) / 2;
        let y = work.top + (work.bottom - work.top) * ypct as i32 / 100;
        if clear {
            set_text(h.edit, "");
        }
        let flags = SWP_SHOWWINDOW | SWP_NOACTIVATE;
        SetWindowPos(
            h.main,
            if variant == 4 {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            },
            x,
            y,
            w,
            hgt,
            flags,
        );
        layout(dpi);
        match variant {
            2 => {
                let fg_thread = if fg.is_null() {
                    0
                } else {
                    GetWindowThreadProcessId(fg, std::ptr::null_mut())
                };
                let me = GetCurrentThreadId();
                if fg_thread != 0 && fg_thread != me {
                    AttachThreadInput(me, fg_thread, 1);
                    SetForegroundWindow(h.main);
                    BringWindowToTop(h.main);
                    AttachThreadInput(me, fg_thread, 0);
                } else {
                    SetForegroundWindow(h.main);
                }
            }
            3 => {
                keybd_event(VK_MENU as u8, 0, 0, 0);
                keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
                SetForegroundWindow(h.main);
            }
            _ => {
                SetForegroundWindow(h.main);
            }
        }
        SetFocus(h.edit);
        SetTimer(h.main, TIMER_CHECK, 80, None);
    }
    lab(&format!(
        "表示（方式 {variant}、呼び出し元: {}、DPI {}）",
        if from_hotkey {
            "ホットキー"
        } else {
            "その他"
        },
        app(|a| a.dpi)
    ));
    request_search();
    refresh_status();
}

fn hide_window(reason: &str) {
    let h = hw();
    let was = app(|a| std::mem::replace(&mut a.visible, false));
    if was {
        // SAFETY: ウィンドウを隠す。
        unsafe { ShowWindow(h.main, SW_HIDE) };
        lab(&format!("非表示: {reason}"));
        flush_latency();
    }
}

fn rebuild_fonts(dpi: u32) {
    let (face, pt) = app(|a| (a.settings.font_face.clone(), a.settings.font_pt));
    let (n, b, u, text_h) = make_fonts(dpi, &face, pt);
    let item_h = scale(24, dpi).max(text_h * 3 / 2 + 4);
    ITEM_H.with(|i| i.set(item_h));
    let h = hw();
    app(|a| {
        a.font = n;
        a.font_bold = b;
        a.font_underline = u;
    });
    // SAFETY: フォントの設定と項目の高さの変更。
    unsafe {
        for c in [h.edit, h.list, h.status] {
            if !c.is_null() {
                SendMessageW(c, WM_SETFONT, n as usize, 1);
            }
        }
        if !h.list.is_null() {
            SendMessageW(h.list, LB_SETITEMHEIGHT, 0, item_h as isize);
        }
    }
}

fn flush_latency() {
    let (rows, ui) = app(|a| (a.latencies.clone(), a.ui));
    if ui != Mode::Mock || rows.is_empty() {
        return;
    }
    let mut csv = String::from("t_ms,hits,ms_to_display\n");
    for (t, _, hits, ms) in rows {
        csv.push_str(&format!("{t:.1},{hits},{ms:.2}\n"));
    }
    let _ = std::fs::write(results_dir().join("poc09_latency.csv"), csv);
}

// ---- 実行 --------------------------------------------------------------

fn item_path(a: &App, id: u32) -> (OsString, OsString) {
    let data = &a.indexes[a.cur_index];
    let dir = OsString::from(data.index.dir_path_of(id));
    let name = data
        .original_names
        .get(&id)
        .cloned()
        .unwrap_or_else(|| OsString::from(data.index.name(id)));
    let mut full = dir.clone();
    full.push("\\");
    full.push(&name);
    (full, dir)
}

fn targets() -> Vec<(u32, OsString, OsString)> {
    let list = hw().list;
    // SAFETY: 現在の選択の取得のみ。
    let cur = unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) };
    app(|a| {
        let ids: Vec<u32> = if a.marked.is_empty() {
            usize::try_from(cur)
                .ok()
                .and_then(|i| a.results.get(i).copied())
                .into_iter()
                .collect()
        } else {
            a.results
                .iter()
                .copied()
                .filter(|id| a.marked.contains(id))
                .collect()
        };
        ids.into_iter()
            .map(|id| {
                let (full, dir) = item_path(a, id);
                (id, full, dir)
            })
            .collect()
    })
}

fn execute_selected() {
    let items = targets();
    if items.is_empty() {
        return;
    }
    if items.len() > 10 {
        app(|a| a.status_note = format!("対象リストは 10 件まで（{} 件）", items.len()));
        refresh_status();
        return;
    }
    let (mut failed, mut ok_ids) = (Vec::new(), Vec::new());
    for (id, full, dir) in &items {
        let o = shell_execute(None, full, None, Some(dir), false);
        lab(&format!(
            "実行 {:?}: {} hInstApp={} {}",
            full,
            if o.ok { "成功" } else { "失敗" },
            o.inst_app,
            if o.ok {
                String::new()
            } else {
                describe_error(o.code)
            }
        ));
        if o.ok {
            ok_ids.push(*id)
        } else {
            failed.push((full.to_string_lossy().into_owned(), o.code))
        }
    }
    app(|a| {
        for id in &ok_ids {
            a.clock += 1;
            let clock = a.clock;
            let e = a.history[a.cur_index]
                .entry(*id)
                .or_insert(Hist { count: 0, last: 0 });
            e.count += 1;
            e.last = clock;
        }
        a.status_note = if failed.is_empty() {
            String::new()
        } else {
            format!(
                "{} 件の実行に失敗: {}",
                failed.len(),
                describe_error(failed[0].1)
            )
        };
        a.marked.clear();
    });
    if failed.is_empty() {
        hide_window("実行に成功");
    } else {
        refresh_status();
    }
}

fn execute_external() {
    let items = targets();
    let template = app(|a| a.settings.external.clone());
    let mut parts = template.split_whitespace();
    let Some(program) = parts.next() else { return };
    let mut cmd = std::process::Command::new(program);
    for token in parts {
        match token {
            "{paths}" => {
                for (_, full, _) in &items {
                    cmd.arg(full);
                }
            }
            "{path}" => {
                if let Some((_, full, _)) = items.first() {
                    cmd.arg(full);
                }
            }
            other => {
                cmd.arg(other);
            }
        }
    }
    let note = match cmd.spawn() {
        Ok(_) => String::new(),
        Err(e) => format!("外部アプリを起動できない: {e}"),
    };
    lab(&format!(
        "外部アプリ: {template} ({} 件) {note}",
        items.len()
    ));
    app(|a| a.status_note = note.clone());
    if note.is_empty() {
        hide_window("外部アプリに渡した")
    } else {
        refresh_status()
    }
}

fn execute_run_mode() {
    let text = get_text(hw().edit);
    let Some(plan) = plan_run(&text) else { return };
    let profile = std::env::var_os("USERPROFILE");
    let o = shell_execute(
        None,
        OsStr::new(&plan.target),
        if plan.params.is_empty() {
            None
        } else {
            Some(&plan.params)
        },
        profile.as_deref(),
        false,
    );
    lab(&format!(
        "実行モード: 対象={} 引数={} ({}) → {}",
        plan.target,
        plan.params,
        plan.reason,
        if o.ok {
            "成功".to_string()
        } else {
            describe_error(o.code)
        }
    ));
    if o.ok {
        hide_window("実行モードで成功");
    } else {
        app(|a| a.status_note = format!("実行に失敗: {}", describe_error(o.code)));
        refresh_status();
    }
}

// ---- 描画 --------------------------------------------------------------

fn text_width(hdc: HDC, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    // SAFETY: 文字列の長さを渡している。
    unsafe {
        let mut size: SIZE = std::mem::zeroed();
        GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &mut size);
        size.cx
    }
}

fn draw_text(hdc: HDC, x: i32, y: i32, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    // SAFETY: 文字列の長さを渡している。
    unsafe {
        TextOutW(hdc, x, y, w.as_ptr(), w.len() as i32);
    }
    text_width(hdc, s)
}

struct ItemView {
    name: poc_core::display::Rendered,
    dir: poc_core::display::Rendered,
    marked: bool,
    icon_key: String,
    icon_path: Vec<u16>,
    icon_by_ext: bool,
    settings: Settings,
}

fn item_view(a: &mut App, idx: usize) -> Option<ItemView> {
    let id = *a.results.get(idx)?;
    let data = &a.indexes[a.cur_index];
    let opts = DisplayOptions {
        zwj: a.settings.zwj,
        style: a.settings.control_char_style,
    };
    let name = render(data.index.name(id), &opts);
    let dir = render(data.index.dir_path_of(id), &opts);
    let (full, _) = item_path(a, id);
    let ext = Path::new(data.index.name(id))
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let by_ext = !matches!(
        ext.as_str(),
        "exe" | "lnk" | "url" | "ico" | "appref-ms" | "msc"
    );
    let key = if by_ext {
        format!(".{ext}")
    } else {
        full.to_string_lossy().into_owned()
    };
    Some(ItemView {
        name,
        dir,
        marked: a.marked.contains(&id),
        icon_key: key,
        icon_path: wide_os(&full),
        icon_by_ext: by_ext,
        settings: a.settings.clone(),
    })
}

unsafe fn draw_item(dis: &DRAWITEMSTRUCT) {
    if dis.itemID == u32::MAX {
        return;
    }
    let view = app(|a| item_view(a, dis.itemID as usize));
    let Some(v) = view else { return };
    let selected = dis.itemState & ODS_SELECTED != 0;
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let (c_bg, c_fg, c_sel_bg, c_sel_fg) = theme_colors();
    let (bg_color, fg_color) = if selected {
        (c_sel_bg, c_sel_fg)
    } else {
        (c_bg, c_fg)
    };
    // 灰色の文字は、背景と文字の中間の色にする（背景色の指定に依らず読めるようにする）。
    let gray_color = mix_color(fg_color, bg_color);
    let bg_brush = CreateSolidBrush(bg_color);
    FillRect(hdc, &rc, bg_brush);
    DeleteObject(bg_brush);
    SetBkMode(hdc, 1);
    let (dpi, font, bold, underline, default_icon, cache) = app(|a| {
        (
            a.dpi,
            a.font,
            a.font_bold,
            a.font_underline,
            a.default_icon,
            Arc::clone(&a.icon_cache),
        )
    });
    let s = |px: i32| scale(px, dpi);
    let mut x = rc.left + s(6);
    let row_h = rc.bottom - rc.top;
    let line_h = if v.settings.path_style == PathStyle::SecondLine {
        row_h / 2
    } else {
        row_h
    };
    // 選択状態は、色以外に記号でも示す。
    SelectObject(hdc, font as HGDIOBJ);
    SetTextColor(hdc, fg_color);
    if v.marked {
        x += draw_text(hdc, x, rc.top + (line_h - s(16)) / 2, "[*]") + s(4);
    }
    if v.settings.icons {
        let hicon = {
            let found = cache.lock().ok().and_then(|c| c.get(&v.icon_key).copied());
            match found {
                Some(h) => h as HICON,
                None => {
                    request_icon(&v.icon_key, &v.icon_path, v.icon_by_ext);
                    default_icon
                }
            }
        };
        let size = s(16);
        DrawIconEx(
            hdc,
            x,
            rc.top + (line_h - size) / 2,
            hicon,
            size,
            size,
            0,
            std::ptr::null_mut(),
            DI_NORMAL,
        );
        x += size + s(6);
    }
    let total_w = rc.right - x - s(6);
    let avg = s(8).max(1);
    let name_budget_px = if v.settings.path_style == PathStyle::Inline {
        total_w * 6 / 10
    } else {
        total_w
    };
    let name_view = truncate_keep_ext(&v.name, (name_budget_px / avg).max(8) as usize);
    let y = rc.top + (line_h - s(16)) / 2;
    for seg in &name_view.segments {
        let (f, color) = match seg.kind {
            SegKind::Mark => (font, RGB(200, 0, 0)),
            SegKind::Ellipsis => (font, gray_color),
            SegKind::Ext => match v.settings.ext_emphasis {
                ExtEmphasis::Bold => (bold, fg_color),
                ExtEmphasis::Underline => (underline, fg_color),
                ExtEmphasis::Color => (font, if selected { fg_color } else { RGB(0, 90, 200) }),
            },
            SegKind::Plain => (font, fg_color),
        };
        SelectObject(hdc, f as HGDIOBJ);
        SetTextColor(hdc, color);
        x += draw_text(hdc, x, y, &seg.text);
    }
    SelectObject(hdc, font as HGDIOBJ);
    SetTextColor(hdc, if selected { fg_color } else { gray_color });
    let dir_budget = match v.settings.path_style {
        PathStyle::Inline => rc.right - x - s(12),
        _ => total_w,
    };
    let dir_view = truncate_keep_ext(&v.dir, (dir_budget / avg).max(6) as usize);
    let dir_text: String = dir_view.segments.iter().map(|g| g.text.as_str()).collect();
    match v.settings.path_style {
        PathStyle::Inline => {
            draw_text(hdc, x + s(12), y, &dir_text);
        }
        PathStyle::SecondLine => {
            let x0 = rc.left + s(6) + if v.settings.icons { s(22) } else { 0 };
            draw_text(hdc, x0, rc.top + line_h + (line_h - s(16)) / 2, &dir_text);
        }
        PathStyle::Right => {
            let w = text_width(hdc, &dir_text);
            draw_text(hdc, (rc.right - w - s(8)).max(x + s(8)), y, &dir_text);
        }
    }
}

#[allow(non_snake_case)]
fn RGB(r: u8, g: u8, b: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

fn request_icon(key: &str, path: &[u16], by_ext: bool) {
    let send = app(|a| {
        if a.icon_pending.insert(key.to_string()) {
            Some(a.icon_tx.clone())
        } else {
            None
        }
    });
    if let Some(tx) = send {
        let _ = tx.send((key.to_string(), path.to_vec(), by_ext));
    }
}

fn spawn_icon_worker(
    rx: std::sync::mpsc::Receiver<(String, Vec<u16>, bool)>,
    cache: Arc<Mutex<HashMap<String, usize>>>,
    hwnd: usize,
) {
    std::thread::spawn(move || {
        // SAFETY: シェルのアイコン取得のため、この専用スレッドで COM を初期化する。
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(std::ptr::null(), 2) };
        while let Ok((key, path, by_ext)) = rx.recv() {
            // SAFETY: 構造体は 0 で初期化し、パスは NUL 終端。
            let icon = unsafe {
                let mut info: SHFILEINFOW = std::mem::zeroed();
                let mut flags = SHGFI_ICON | SHGFI_SMALLICON;
                let mut attrs = 0;
                let target = if by_ext {
                    flags |= SHGFI_USEFILEATTRIBUTES;
                    attrs = 0x80;
                    wide(&key)
                } else {
                    path
                };
                SHGetFileInfoW(
                    target.as_ptr(),
                    attrs,
                    &mut info,
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    flags,
                );
                info.hIcon as usize
            };
            if icon != 0 {
                if let Ok(mut c) = cache.lock() {
                    c.insert(key, icon);
                }
                // SAFETY: ウィンドウが破棄済みなら失敗するだけ。
                unsafe { PostMessageW(hwnd as HWND, WM_APP_ICON, 0, 0) };
            }
        }
    });
}

// ---- トレイ ------------------------------------------------------------

fn tray_data(icon: HICON) -> NOTIFYICONDATAW {
    // SAFETY: 構造体は 0 で初期化する。
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hw().main;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = icon;
        let tip = wide("PoC ランチャ");
        nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
        nid
    }
}

fn tray_add() {
    // SAFETY: 通知領域のアイコンを追加する。
    unsafe {
        let icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        Shell_NotifyIconW(NIM_ADD, &tray_data(icon));
    }
}

fn tray_flash_start() {
    app(|a| a.flashes_left = 8);
    // SAFETY: タイマーの設定。
    unsafe { SetTimer(hw().main, TIMER_FLASH, 350, None) };
}

fn tray_menu() {
    // SAFETY: ポップアップ メニューの表示。終了後に破棄する。
    unsafe {
        let menu = CreatePopupMenu();
        for (id, label) in [
            (MENU_SHOW, "表示"),
            (MENU_SETTINGS, "設定ファイル（mock.toml）を開く"),
            (MENU_RELOAD, "設定の再読み込み"),
            (MENU_RESULTS, "結果フォルダーを開く"),
            (MENU_EXIT, "終了"),
        ] {
            AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
        }
        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hw().main);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hw().main,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        match cmd as usize {
            MENU_SHOW => show_window(false),
            MENU_SETTINGS => {
                let p = app(|a| a.settings_path.clone());
                shell_execute(None, p.as_os_str(), None, None, false);
            }
            MENU_RELOAD => reload_settings(),
            MENU_RESULTS => {
                shell_execute(None, results_dir().as_os_str(), None, None, false);
            }
            MENU_EXIT => {
                DestroyWindow(hw().main);
            }
            _ => {}
        }
    }
}

/// 表示形式の比較用のプリセット（名前、パスの配置、拡張子の強調、制御文字の記号）。F7 で順に切り替える。
const PRESETS: [(&str, PathStyle, ExtEmphasis, MarkStyle); 3] = [
    (
        "A: パスは名前の右、拡張子は太字、記号はコード",
        PathStyle::Inline,
        ExtEmphasis::Bold,
        MarkStyle::Code,
    ),
    (
        "B: パスは 2 行目、拡張子は色、記号は名前",
        PathStyle::SecondLine,
        ExtEmphasis::Color,
        MarkStyle::Name,
    ),
    (
        "C: パスは右端、拡張子は下線、記号はコード",
        PathStyle::Right,
        ExtEmphasis::Underline,
        MarkStyle::Code,
    ),
];

fn cycle_preset() {
    let index = app(|a| {
        a.preset = (a.preset + 1) % PRESETS.len();
        let (_, path_style, ext, mark) = PRESETS[a.preset];
        a.settings.path_style = path_style;
        a.settings.ext_emphasis = ext;
        a.settings.control_char_style = mark;
        a.status_note = format!("表示 {}", PRESETS[a.preset].0);
        a.preset
    });
    lab(&format!("表示のプリセット: {}", PRESETS[index].0));
    let dpi = app(|a| a.dpi);
    layout(dpi);
    request_search();
    refresh_status();
    // SAFETY: 再描画の要求のみ。
    unsafe { InvalidateRect(hw().list, std::ptr::null(), 1) };
}

fn reload_settings() {
    let (path, ui) = app(|a| (a.settings_path.clone(), a.ui));
    let (s, w) = Settings::load(&path);
    let hotkey_changed = app(|a| {
        let changed = a.settings.hotkey != s.hotkey;
        a.settings = s;
        a.warnings = w;
        a.mode_idx = 0;
        changed
    });
    if hotkey_changed {
        register_hotkey();
    }
    let dpi = app(|a| a.dpi);
    apply_theme(dpi);
    layout(dpi);
    lab(&format!("設定を再読み込みした（{:?}）", ui));
    request_search();
    refresh_status();
}

/// フォントと色の設定を反映する（起動時と、設定の再読み込み時）。
fn apply_theme(dpi: u32) {
    refresh_theme_brush();
    rebuild_fonts(dpi);
    let h = hw();
    // SAFETY: 再描画の要求のみ。
    unsafe {
        for c in [h.main, h.edit, h.list, h.status] {
            if !c.is_null() {
                InvalidateRect(c, std::ptr::null(), 1);
            }
        }
    }
}

fn register_hotkey() {
    let h = hw().main;
    let spec = app(|a| a.settings.hotkey.clone());
    // SAFETY: 既存の登録を解除してから、登録し直す。
    unsafe {
        UnregisterHotKey(h, HOTKEY_ID);
        match hotkey_parts(&spec) {
            Err(e) => {
                app(|a| {
                    a.warnings
                        .push(format!("呼び出しキーの表記が不正: {spec} ({e})"))
                });
                lab(&format!("呼び出しキーの表記が不正: {spec} ({e})"));
            }
            Ok((mods, vk)) => {
                if RegisterHotKey(h, HOTKEY_ID, mods, vk) == 0 {
                    let code = last_error();
                    app(|a| {
                        a.warnings.push(format!(
                            "呼び出しキーを登録できない: {spec}: {}",
                            describe_error(code)
                        ))
                    });
                    lab(&format!(
                        "RegisterHotKey({spec}) 失敗: {}",
                        describe_error(code)
                    ));
                    show_window(false);
                } else {
                    lab(&format!("RegisterHotKey({spec}) 成功"));
                }
            }
        }
    }
}

fn sample_resources() {
    let usage = poc_core::mem::usage();
    // SAFETY: プロセスの時間の取得のみ。
    let cpu = unsafe {
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) =
            std::mem::zeroed();
        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        let ticks = |f: &FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
        ticks(&k) + ticks(&u)
    };
    let now = now_ms();
    let (prev_cpu, prev_t) = app(|a| std::mem::replace(&mut a.cpu_prev, (cpu, now)));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let pct = if prev_t > 0.0 {
        (cpu.saturating_sub(prev_cpu)) as f64 / 10_000.0 / (now - prev_t) * 100.0 / cores
    } else {
        0.0
    };
    log(&format!(
        "資源: プライベート {} KiB、CPU {pct:.3}%（全コアに対する割合）",
        usage.current / 1024
    ));
}

// ---- 操作 --------------------------------------------------------------

fn move_cursor(delta: isize) {
    let list = hw().list;
    let count = app(|a| a.results.len()) as isize;
    if count == 0 {
        return;
    }
    // SAFETY: 現在位置の取得と設定。
    unsafe {
        let cur = SendMessageW(list, LB_GETCURSEL, 0, 0).max(0);
        let next = (cur + delta).clamp(0, count - 1);
        SendMessageW(list, LB_SETCURSEL, next as usize, 0);
    }
}

fn toggle_mark() {
    let list = hw().list;
    // SAFETY: 現在位置の取得。
    let cur = unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) };
    app(|a| {
        if let Some(id) = usize::try_from(cur)
            .ok()
            .and_then(|i| a.results.get(i).copied())
        {
            if !a.marked.remove(&id) {
                a.marked.insert(id);
            }
        }
    });
    move_cursor(1);
    // SAFETY: 再描画の要求。
    unsafe { InvalidateRect(list, std::ptr::null(), 1) };
    refresh_status();
}

fn cycle_mode() {
    let label = app(|a| {
        a.mode_idx = (a.mode_idx + 1) % a.settings.modes.len();
        mode_label(a.settings.modes[a.mode_idx], a.settings.regex_and)
    });
    lab(&format!("検索モード: {label}"));
    request_search();
    refresh_status();
}

fn cycle_index(delta: isize) {
    let name = app(|a| {
        let n = a.indexes.len() as isize;
        a.cur_index = ((a.cur_index as isize + delta).rem_euclid(n)) as usize;
        a.marked.clear();
        a.indexes[a.cur_index].name.clone()
    });
    lab(&format!("インデックス: {name}"));
    request_search();
    refresh_status();
}

fn toggle_run_mode() {
    let on = app(|a| {
        a.run_mode = !a.run_mode;
        a.run_mode
    });
    lab(&format!("実行モード: {}", if on { "入る" } else { "戻る" }));
    if !on {
        request_search();
    }
    refresh_status();
}

fn ctrl_down() -> bool {
    // SAFETY: キーの状態の取得のみ。
    unsafe { GetKeyState(VK_CONTROL as i32) < 0 }
}

fn shift_down() -> bool {
    // SAFETY: キーの状態の取得のみ。
    unsafe { GetKeyState(VK_SHIFT as i32) < 0 }
}

/// 入力欄のメッセージ（EM_GETSEL、EM_SETSEL）。
const EM_GETSEL_MESSAGE: u32 = 0x00B0;
const EM_SETSEL_MESSAGE: u32 = 0x00B1;

/// Emacs 風のキー（Ctrl + A、B、E、F、N、P）の機能。 IME の変換中は VK_PROCESSKEY になるため、ここへは届かない。
fn emacs_key(vk: u16) -> Option<EmacsKey> {
    match vk {
        0x41 => Some(EmacsKey::LineStart),
        0x45 => Some(EmacsKey::LineEnd),
        0x42 => Some(EmacsKey::CharBack),
        0x46 => Some(EmacsKey::CharForward),
        0x4E => Some(EmacsKey::ListDown),
        0x50 => Some(EmacsKey::ListUp),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
enum EmacsKey {
    LineStart,
    LineEnd,
    CharBack,
    CharForward,
    ListDown,
    ListUp,
}

/// 入力欄のカーソルを動かす。 位置は UTF-16 の単位で、サロゲート ペアの途中には止めない。
unsafe fn move_edit_caret(edit: HWND, key: EmacsKey) {
    let mut start = 0u32;
    let mut end = 0u32;
    SendMessageW(
        edit,
        EM_GETSEL_MESSAGE,
        (&mut start as *mut u32) as usize,
        (&mut end as *mut u32) as isize,
    );
    let len = GetWindowTextLengthW(edit).max(0) as usize;
    let mut buf = vec![0u16; len + 1];
    GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
    let caret = (end as usize).min(len);
    let is_high = |i: usize| (0xD800..0xDC00).contains(&buf[i]);
    let is_low = |i: usize| (0xDC00..0xE000).contains(&buf[i]);
    let new = match key {
        EmacsKey::LineStart => 0,
        EmacsKey::LineEnd => len,
        EmacsKey::CharBack if caret == 0 => 0,
        EmacsKey::CharBack if caret >= 2 && is_low(caret - 1) && is_high(caret - 2) => caret - 2,
        EmacsKey::CharBack => caret - 1,
        EmacsKey::CharForward if caret >= len => len,
        EmacsKey::CharForward if caret + 1 < len && is_high(caret) && is_low(caret + 1) => {
            caret + 2
        }
        EmacsKey::CharForward => caret + 1,
        _ => caret,
    };
    SendMessageW(edit, EM_SETSEL_MESSAGE, new, new as isize);
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let prev = EDIT_PREV.with(|p| p.get());
    let ui = app(|a| a.ui);
    match msg {
        WM_KEYDOWN => {
            if ui == Mode::Lab {
                lab(&format!(
                    "WM_KEYDOWN vk=0x{wparam:02X}{}",
                    if wparam == 0xE5 {
                        "（VK_PROCESSKEY: IME が処理中）"
                    } else {
                        ""
                    }
                ));
            }
            let vk = wparam as u16;
            let handled = match vk {
                VK_ESCAPE => {
                    if app(|a| a.run_mode) {
                        toggle_run_mode()
                    } else {
                        hide_window("Esc")
                    }
                    true
                }
                VK_RETURN if ui == Mode::Mock => {
                    if app(|a| a.run_mode) {
                        execute_run_mode()
                    } else if ctrl_down() {
                        execute_external()
                    } else {
                        execute_selected()
                    }
                    true
                }
                VK_UP if ui == Mode::Mock => {
                    move_cursor(-1);
                    true
                }
                VK_DOWN if ui == Mode::Mock => {
                    move_cursor(1);
                    true
                }
                VK_PRIOR if ui == Mode::Mock => {
                    move_cursor(-(app(|a| a.settings.rows) as isize));
                    true
                }
                VK_NEXT if ui == Mode::Mock => {
                    move_cursor(app(|a| a.settings.rows) as isize);
                    true
                }
                VK_TAB if ui == Mode::Mock => {
                    toggle_mark();
                    true
                }
                _ if ui == Mode::Mock
                    && ctrl_down()
                    && GetKeyState(VK_MENU as i32) >= 0
                    && emacs_key(vk).is_some() =>
                {
                    match emacs_key(vk) {
                        Some(EmacsKey::ListDown) => move_cursor(1),
                        Some(EmacsKey::ListUp) => move_cursor(-1),
                        Some(k) => move_edit_caret(hwnd, k),
                        None => {}
                    }
                    true
                }
                VK_F2 => {
                    cycle_mode();
                    true
                }
                VK_F3 => {
                    cycle_index(if shift_down() { -1 } else { 1 });
                    true
                }
                VK_F4 => {
                    toggle_run_mode();
                    true
                }
                VK_F5 => {
                    reload_settings();
                    true
                }
                VK_F7 => {
                    cycle_preset();
                    true
                }
                VK_F6 => {
                    let ok = MessageBoxW(
                        hw().main,
                        wide("履歴をすべて消去しますか？").as_ptr(),
                        wide("確認").as_ptr(),
                        MB_YESNO | MB_ICONQUESTION,
                    ) == IDYES;
                    if ok {
                        app(|a| a.history.iter_mut().for_each(HashMap::clear));
                        lab("履歴を消去した");
                        request_search();
                    }
                    true
                }
                _ => false,
            };
            if handled {
                return 0;
            }
        }
        WM_CHAR => {
            if ui == Mode::Lab {
                lab(&format!("WM_CHAR U+{wparam:04X}"));
            }
            // Enter、Tab、Esc と、Emacs 風のキー（Ctrl + A、B、E、F、N、P）の制御文字は、入力欄に渡さない。
            if matches!(wparam, 0x0D | 0x09 | 0x1B)
                || (ui == Mode::Mock && matches!(wparam, 0x01 | 0x02 | 0x05 | 0x06 | 0x0E | 0x10))
            {
                return 0;
            }
        }
        WM_IME_STARTCOMPOSITION => {
            app(|a| a.composing = true);
            lab("WM_IME_STARTCOMPOSITION");
        }
        WM_IME_COMPOSITION => {
            let himc = windows_sys::Win32::UI::Input::Ime::ImmGetContext(hwnd);
            let read = |flag: u32| -> String {
                let mut buf = [0u16; 256];
                let n = windows_sys::Win32::UI::Input::Ime::ImmGetCompositionStringW(
                    himc,
                    flag,
                    buf.as_mut_ptr().cast(),
                    512,
                );
                String::from_utf16_lossy(&buf[..(n.max(0) as usize / 2).min(256)])
            };
            let comp = read(0x0008);
            let result = read(0x0800);
            windows_sys::Win32::UI::Input::Ime::ImmReleaseContext(hwnd, himc);
            lab(&format!(
                "WM_IME_COMPOSITION 変換中=\"{comp}\" 確定=\"{result}\" (lParam=0x{lparam:X})"
            ));
        }
        WM_IME_ENDCOMPOSITION => {
            app(|a| a.composing = false);
            lab("WM_IME_ENDCOMPOSITION");
        }
        _ => {}
    }
    CallWindowProcW(
        Some(std::mem::transmute::<
            isize,
            unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        >(prev)),
        hwnd,
        msg,
        wparam,
        lparam,
    )
}

fn initialised() -> bool {
    APP.with(|a| a.try_borrow().map_or(true, |b| b.is_some()))
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if !initialised() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        WM_HOTKEY => {
            app(|a| a.t_hotkey = now_ms());
            if app(|a| a.visible) {
                hide_window("呼び出しキーで閉じる")
            } else {
                show_window(true)
            }
            0
        }
        WM_COMMAND => {
            let (id, notif) = ((wparam & 0xFFFF) as isize, ((wparam >> 16) & 0xFFFF) as u32);
            if id == ID_EDIT && notif == EN_CHANGE {
                let text = get_text(hw().edit);
                let (composing, live, ui) = app(|a| (a.composing, a.settings.ime_live, a.ui));
                if ui == Mode::Lab {
                    lab(&format!(
                        "EN_CHANGE テキスト=\"{text}\" 変換中={composing}{}",
                        if composing && !live {
                            "（ime_live=off のため更新しない）"
                        } else {
                            ""
                        }
                    ));
                }
                if !(composing && !live) {
                    request_search();
                }
            } else if id == ID_LIST && notif == LBN_DBLCLK as u32 {
                execute_selected();
            }
            0
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            // OS のテーマの切り替えは、lParam が "ImmersiveColorSet" の WM_SETTINGCHANGE で通知される。
            let name = if msg == WM_SETTINGCHANGE && lparam != 0 {
                read_wide_ptr(lparam as *const u16, 64)
            } else {
                String::new()
            };
            if msg == WM_SYSCOLORCHANGE || name == "ImmersiveColorSet" {
                let dpi = app(|a| a.dpi);
                apply_theme(dpi);
                lab(&format!(
                    "テーマの変更を検知した（{}）。ダーク: {}",
                    if msg == WM_SYSCOLORCHANGE {
                        "WM_SYSCOLORCHANGE"
                    } else {
                        "ImmersiveColorSet"
                    },
                    os_apps_use_dark_theme()
                ));
            }
            0
        }
        WM_ERASEBKGND => {
            let brush = THEME_BRUSH.with(|b| b.get());
            if brush == 0 {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            FillRect(wparam as HDC, &rc, brush as HBRUSH);
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX => {
            let brush = THEME_BRUSH.with(|b| b.get());
            if brush == 0 {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let (bg, fg, _, _) = theme_colors();
            SetTextColor(wparam as HDC, fg);
            SetBkColor(wparam as HDC, bg);
            brush
        }
        WM_MEASUREITEM => {
            let mis = &mut *(lparam as *mut MEASUREITEMSTRUCT);
            mis.itemHeight = ITEM_H.with(|i| i.get()) as u32;
            1
        }
        WM_DRAWITEM => {
            draw_item(&*(lparam as *const DRAWITEMSTRUCT));
            1
        }
        WM_ACTIVATE => {
            let inactive = (wparam & 0xFFFF) == 0;
            let (visible, close) = app(|a| (a.visible, a.settings.close_on_blur));
            if inactive {
                lab(&format!(
                    "WM_ACTIVATE: 非アクティブ（close_on_blur={close}）"
                ));
                if close && visible {
                    hide_window("他のウィンドウがアクティブになった");
                }
            } else {
                let dt = now_ms() - app(|a| a.t_hotkey);
                lab(&format!(
                    "WM_ACTIVATE: アクティブ（呼び出しから {dt:.1} ms）"
                ));
            }
            0
        }
        WM_TIMER => {
            match wparam {
                TIMER_CHECK => {
                    KillTimer(hwnd, TIMER_CHECK);
                    let ok = GetForegroundWindow() == hwnd;
                    let dt = now_ms() - app(|a| a.t_hotkey);
                    lab(&format!(
                        "前面化: {}（方式 {}、呼び出しから {dt:.1} ms）",
                        if ok { "成功" } else { "失敗" },
                        app(|a| a.settings.activate)
                    ));
                    if !ok {
                        tray_flash_start();
                    }
                }
                TIMER_FLASH => {
                    let left = app(|a| {
                        a.flashes_left = a.flashes_left.saturating_sub(1);
                        a.flashes_left
                    });
                    let icon = LoadIconW(
                        std::ptr::null_mut(),
                        if left % 2 == 0 {
                            IDI_APPLICATION
                        } else {
                            IDI_WARNING
                        },
                    );
                    Shell_NotifyIconW(NIM_MODIFY, &tray_data(icon));
                    if left == 0 {
                        KillTimer(hwnd, TIMER_FLASH);
                    }
                }
                TIMER_SAMPLE => sample_resources(),
                _ => {}
            }
            0
        }
        WM_DPICHANGED => {
            let dpi = ((wparam >> 16) & 0xFFFF) as u32;
            let r = &*(lparam as *const RECT);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            app(|a| a.dpi = dpi);
            rebuild_fonts(dpi);
            layout(dpi);
            lab(&format!("WM_DPICHANGED: {dpi} DPI"));
            0
        }
        WM_APP_RESULT => {
            apply_result();
            0
        }
        WM_APP_ICON => {
            InvalidateRect(hw().list, std::ptr::null(), 0);
            0
        }
        WM_APP_SHOW => {
            show_window(false);
            0
        }
        WM_APP_TRAY => {
            match (lparam & 0xFFFF) as u32 {
                WM_LBUTTONUP => {
                    if app(|a| a.visible) {
                        hide_window("トレイのクリック")
                    } else {
                        show_window(false)
                    }
                }
                WM_RBUTTONUP => tray_menu(),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            hide_window("WM_CLOSE");
            0
        }
        WM_DESTROY => {
            flush_latency();
            Shell_NotifyIconW(NIM_DELETE, &tray_data(std::ptr::null_mut()));
            UnregisterHotKey(hwnd, HOTKEY_ID);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---- 自動起動（PoC-11） ------------------------------------------------

fn autostart(args: &[String]) -> i32 {
    let on = opt(args, "autostart").as_deref() == Some("on");
    let method = opt(args, "method").unwrap_or_else(|| "run".to_string());
    let exe = std::env::current_exe().unwrap_or_default();
    let name = "PocLauncher";
    let outcome: String = match method.as_str() {
        "run" => unsafe {
            use windows_sys::Win32::System::Registry::*;
            let mut key: HKEY = std::ptr::null_mut();
            let sub = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
            let rc = RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut key);
            if rc != 0 {
                format!("キーを開けない: {}", describe_error(rc))
            } else {
                let rc = if on {
                    let value = wide(&format!("\"{}\"", exe.display()));
                    RegSetValueExW(
                        key,
                        wide(name).as_ptr(),
                        0,
                        REG_SZ,
                        value.as_ptr().cast(),
                        (value.len() * 2) as u32,
                    )
                } else {
                    RegDeleteValueW(key, wide(name).as_ptr())
                };
                RegCloseKey(key);
                if rc == 0 {
                    "成功".to_string()
                } else {
                    format!("失敗: {}", describe_error(rc))
                }
            }
        },
        "task" => {
            // schtasks の出力は、コンソールのコード ページ（日本語の環境では CP932）になる。UTF-8 で読むため、cmd 経由で chcp 65001 を先に実行する。
            use std::os::windows::process::CommandExt;
            let schtasks = if on {
                format!(
                    "schtasks /Create /TN {name} /SC ONLOGON /RL LIMITED /F /TR \"\\\"{}\\\"\"",
                    exe.display()
                )
            } else {
                format!("schtasks /Delete /TN {name} /F")
            };
            let mut cmd = std::process::Command::new("cmd");
            cmd.raw_arg(format!("/C chcp 65001 >nul & {schtasks}"));
            match cmd.output() {
                Ok(o) => format!(
                    "終了コード {:?}: {} {}",
                    o.status.code(),
                    String::from_utf8_lossy(&o.stdout).trim(),
                    String::from_utf8_lossy(&o.stderr).trim()
                ),
                Err(e) => format!("schtasks を起動できない: {e}"),
            }
        }
        other => format!(
            "未知の方式: {other}（run または task。スタートアップ フォルダーは手動で確認する）"
        ),
    };
    let text = format!(
        "# 自動起動 {} （方式 {method}）\n\n- 実行ファイル: {}\n- 結果: {outcome}\n- 昇格: {}\n",
        if on { "on" } else { "off" },
        exe.display(),
        crate::win::is_elevated()
    );
    // 実行ごとに別のファイルへ書く（登録と削除の結果が上書きされないようにする）。
    let _ = std::fs::write(
        results_dir().join(format!(
            "poc11_autostart_{}_{method}.md",
            if on { "on" } else { "off" }
        )),
        &text,
    );
    // 自動実行のため、--quiet のときは、結果の表示で止まらない。
    if !args.iter().any(|a| a == "--quiet") {
        // SAFETY: 結果の表示。
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                wide(&text).as_ptr(),
                wide("PoC 自動起動").as_ptr(),
                MB_OK,
            )
        };
    }
    if outcome.starts_with("成功") || outcome.contains("終了コード Some(0)") {
        0
    } else {
        1
    }
}

// ---- 起動 --------------------------------------------------------------

/// OS の色・フォント・テーマの設定を表示する（フォントと色のカスタマイズの設計のための調査）。
fn sysinfo() -> i32 {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut out = String::from(
        "# sysinfo（OS の色・フォント・テーマ）\n\n## システム カラー（GetSysColor）\n\n| 名前 | 値 |\n| --- | --- |\n",
    );
    // SAFETY: 取得のみ。構造体は 0 で初期化し、サイズを設定して渡す。
    unsafe {
        for (name, index) in [
            ("COLOR_WINDOW", COLOR_WINDOW),
            ("COLOR_WINDOWTEXT", COLOR_WINDOWTEXT),
            ("COLOR_HIGHLIGHT", COLOR_HIGHLIGHT),
            ("COLOR_HIGHLIGHTTEXT", COLOR_HIGHLIGHTTEXT),
            ("COLOR_GRAYTEXT", COLOR_GRAYTEXT),
            ("COLOR_HOTLIGHT", COLOR_HOTLIGHT),
            ("COLOR_BTNTEXT", COLOR_BTNTEXT),
            ("COLOR_3DFACE", COLOR_3DFACE),
        ] {
            let c = GetSysColor(index);
            out.push_str(&format!(
                "| {name} | #{:02X}{:02X}{:02X} |\n",
                c & 0xFF,
                (c >> 8) & 0xFF,
                (c >> 16) & 0xFF
            ));
        }
        let dpi = GetDpiForSystem();
        out.push_str(&format!("\n## フォント（システムの DPI {dpi}）\n\n"));
        let mut lf: LOGFONTW = std::mem::zeroed();
        SystemParametersInfoForDpi(
            SPI_GETICONTITLELOGFONT,
            std::mem::size_of::<LOGFONTW>() as u32,
            (&mut lf as *mut LOGFONTW).cast(),
            0,
            dpi,
        );
        out.push_str(&format!("- アイコン タイトルのフォント（PoC の既定）: {}、高さ {}（論理単位。負の値は文字の高さ）\n", from_wide(&lf.lfFaceName), lf.lfHeight));
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        if SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            ncm.cbSize,
            (&mut ncm as *mut NONCLIENTMETRICSW).cast(),
            0,
            dpi,
        ) != 0
        {
            out.push_str(&format!(
                "- メッセージのフォント（NONCLIENTMETRICS）: {}、高さ {}\n",
                from_wide(&ncm.lfMessageFont.lfFaceName),
                ncm.lfMessageFont.lfHeight
            ));
        }
        let mut hc: HIGHCONTRASTW = std::mem::zeroed();
        hc.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
        {
            out.push_str(&format!(
                "\n## ハイ コントラスト\n\n- 有効: {}\n",
                if hc.dwFlags & HCF_HIGHCONTRASTON != 0 {
                    "はい"
                } else {
                    "いいえ"
                }
            ));
        }
        out.push_str(&format!("\n## アプリのテーマ（PoC の判定: {}）\n\nレジストリの値は参考の方法。公式ドキュメントが示す方法は UISettings。\n\n", if os_apps_use_dark_theme() { "ダーク" } else { "ライト" }));
        let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            let mut value = 0u32;
            let mut size = 4u32;
            let rc = RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut value as *mut u32).cast(),
                &mut size,
            );
            if rc == 0 {
                out.push_str(&format!("- {name}: {value}（1 = ライト、0 = ダーク）\n"));
            } else {
                out.push_str(&format!("- {name}: 取得できない（コード {rc}）\n"));
            }
        }
    }
    print!("{out}");
    let _ = std::fs::write(results_dir().join("poc06_sysinfo.md"), &out);
    0
}

pub fn main_entry(ui: Mode) -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // SAFETY: プロセス全体の設定。
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    log_init(if ui == Mode::Lab { "poc06" } else { "poc09" });
    if opt(&args, "autostart").is_some() {
        return autostart(&args);
    }
    if args.iter().any(|a| a == "--sysinfo") {
        return sysinfo();
    }
    let class = wide(CLASS);
    // SAFETY: 多重起動の確認。既に起動していれば、既存のウィンドウを表示して終了する。
    unsafe {
        let mutex_name = wide(&format!("PocLauncher-{ui:?}"));
        CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
        if last_error() == ERROR_ALREADY_EXISTS {
            let existing = FindWindowW(class.as_ptr(), std::ptr::null());
            if !existing.is_null() {
                PostMessageW(existing, WM_APP_SHOW, 0, 0);
            }
            log("多重起動: 既存のウィンドウを表示して終了");
            return 0;
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let settings_path = opt(&args, "settings")
        .map(PathBuf::from)
        .unwrap_or_else(|| exe_dir.join("mock.toml"));
    let (mut settings, mut warnings) = Settings::load(&settings_path);
    if let Some(v) = opt(&args, "hotkey") {
        settings.hotkey = v;
    }
    if let Some(v) = opt(&args, "activate").and_then(|v| v.parse().ok()) {
        settings.activate = v;
    }
    if let Some(v) = opt(&args, "close-on-blur") {
        settings.close_on_blur = v == "on";
    }
    if let Some(v) = opt(&args, "ime-live") {
        settings.ime_live = v == "on";
    }
    let indexes: Arc<Vec<IndexData>> = Arc::new(if ui == Mode::Mock {
        build_indexes(&opts(&args, "source"), &mut warnings)
    } else {
        let corpus = Corpus {
            dirs: vec![DirRec {
                parent: NO_PARENT,
                name: "C:\\".into(),
            }],
            files: Vec::new(),
        };
        vec![IndexData {
            name: "（実験用）".into(),
            index: ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::DirTable),
            original_names: HashMap::new(),
        }]
    });
    let (job_tx, job_rx) = channel::<Job>();
    let (icon_tx, icon_rx) = channel::<(String, Vec<u16>, bool)>();
    let shared = Arc::new(Mutex::new(None));
    let icon_cache = Arc::new(Mutex::new(HashMap::new()));
    // SAFETY: ウィンドウの作成。クラス名とタイトルは、呼び出しの間、生きている。
    let main = unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        wc.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("PoC ランチャ").as_ptr(),
            WS_POPUP | WS_BORDER,
            0,
            0,
            400,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if main.is_null() {
        return 1;
    }
    let default_icon = unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) };
    let history = vec![HashMap::new(); indexes.len()];
    let dpi = unsafe { GetDpiForWindow(main) }.max(96);
    spawn_worker(
        Arc::clone(&indexes),
        job_rx,
        Arc::clone(&shared),
        main as usize,
    );
    spawn_icon_worker(icon_rx, Arc::clone(&icon_cache), main as usize);
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            ui,
            settings,
            settings_path,
            warnings,
            indexes,
            cur_index: 0,
            mode_idx: 0,
            run_mode: false,
            results: Vec::new(),
            total: 0,
            error: None,
            marked: HashSet::new(),
            history,
            clock: 0,
            generation: 0,
            composing: false,
            t_query: 0.0,
            t_hotkey: 0.0,
            visible: false,
            dpi,
            font: std::ptr::null_mut(),
            font_bold: std::ptr::null_mut(),
            font_underline: std::ptr::null_mut(),
            default_icon,
            icon_cache,
            icon_pending: HashSet::new(),
            icon_tx,
            job_tx,
            shared,
            latencies: Vec::new(),
            lab_lines: Vec::new(),
            flashes_left: 0,
            cpu_prev: (0, 0.0),
            status_note: String::new(),
            preset: 2,
        });
    });
    ITEM_H.with(|i| i.set(scale(24, dpi)));
    // SAFETY: 子ウィンドウの作成と、入力欄の拡張。
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let child = |class: &str, style: u32, id: isize| {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide("").as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                10,
                10,
                main,
                id as _,
                hinstance,
                std::ptr::null(),
            )
        };
        let edit = child("EDIT", ES_AUTOHSCROLL as u32, ID_EDIT);
        let list = if ui == Mode::Mock {
            child(
                "LISTBOX",
                (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_NODATA | LBS_NOINTEGRALHEIGHT) as u32
                    | WS_VSCROLL,
                ID_LIST,
            )
        } else {
            std::ptr::null_mut()
        };
        let status = child("STATIC", SS_NOPREFIX, ID_STATUS);
        HW.with(|h| {
            h.set(Some(Hw {
                main,
                edit,
                list,
                status,
            }))
        });
        let prev = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as usize as isize);
        EDIT_PREV.with(|p| p.set(prev));
    }
    apply_theme(dpi);
    tray_add();
    register_hotkey();
    // SAFETY: 資源の記録用タイマー（60 秒ごと）。
    unsafe { SetTimer(main, TIMER_SAMPLE, 60_000, None) };
    let warn_count = app(|a| a.warnings.len());
    lab(&format!(
        "起動: {ui:?}、設定 {}、警告 {warn_count} 件、昇格 {}",
        app(|a| a.settings_path.display().to_string()),
        crate::win::is_elevated()
    ));
    for w in app(|a| a.warnings.clone()) {
        log(&format!("警告: {w}"));
    }
    show_window(false);
    // SAFETY: メッセージ ループ。
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = (from_wide, from_wide_os);
    0
}
