//! アイコンの取得と描画（`ui/3.2`、`3.3`、`11.4`）。
//!
//! システム イメージル リストの添字を、ワーカーのスレッドで取得する（シェルの呼び出しは、遅いネットワーク パスで止まり得る
//! ため、UI のスレッドでは呼ばない）。 取得までは、汎用のファイルのアイコンを描く（`ui/3.2`）。
//!
//! 問い合わせの単位は、core の `icon_key`（名前と、インデックスの種類と属性の印）が決める（`ui/3.14`）。 拡張子ごとの種類は、
//! 拡張子ごとに 1 回だけ、ファイルを読まずに（`SHGFI_USEFILEATTRIBUTES`）取得する。 それ以外は、パスごとに取得する。
//! 結果は、拡張子の表（1024 件）とパスの表（4096 件）に、最も長く使われていない項目から捨てる形で持つ。 関連付けや
//! イメージ リストの変更の通知で、表を空にする（`ui/3.15`。 [`Icons::clear`]）。
//!
//! 描き方は、core の `plan_icon_draw` が、描く大きさと方式から決める（`ui/12.2`〜`12.6`、`12.12`）。 添字は、システムの
//! イメージ リストの大きさによらず共通である。 方式が `smooth_cached` で縮小する場合は、縮小した画像を保持し、アイコンの
//! 場所（[`super::icon_location`]）を鍵にして、保存のファイル（[`super::icon_disk`]）に書く（`ui/12.6`〜`12.11`）。

use super::assoc::classify_extension;
use super::icon_disk::{IconDisk, LoadOutcome};
use super::icon_location;
use super::icon_pixels::{Canvas, image_pixels};
use furler_core::common::diag::{Detail, Diag};
use furler_core::index::flags::ItemFlags;
use furler_core::ui::iconcache::{
    IconLocation, IconStore, MAX_FILE_BYTES, MAX_PIXEL_BYTES, RuntimeKey,
};
use furler_core::ui::iconkind::{IconKey, TypeDecision, icon_key};
use furler_core::ui::iconscale::{
    IconPlan, IconScaling, ImageListSize, downscale_area, plan_icon_draw,
};
use furler_core::ui::lru::LruMap;
use furler_core::ui::settings::UiDiag;
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::Controls::{
    CLR_DEFAULT, CLR_NONE, HIMAGELIST, ILD_SCALE, ILD_TRANSPARENT, IMAGELISTDRAWPARAMS,
    ImageList_Draw, ImageList_DrawIndirect, ImageList_GetIconSize,
};
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_SMALLICON, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
    SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO, SHIL_LARGE, SHIL_SMALL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows_sys::core::{GUID, IUnknown_Vtbl};

/// アイコンの取得の完了を、メイン ウィンドウに知らせるメッセージ。
pub const WM_APP_ICON: u32 = WM_APP + 4;
/// 拡張子の表の上限。 拡張子の種類は、数百程度である（PoC-14 で 434 種類）。
const EXT_TABLE_MAX: usize = 1024;
/// パスの表の上限。 1 件はパスの文字列と添字で、4096 件でも約 1 MB 以下である。
const PATH_TABLE_MAX: usize = 4096;
/// 要求中の印の上限。 超えたら空にする（応答のない要求を、持ち続けないため）。
const PENDING_MAX: usize = 8192;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
/// `IID_IImageList`（commoncontrols.h）。 windows-sys は COM のインタフェースの定義を持たないため、値を書く。
/// 値は、Microsoft の windows-rs の `define_interface!(IImageList, ..., 0x46eb5926_582e_4017_9fdf_e8998daa0950)` で確認した。
static IID_IIMAGELIST: GUID = GUID::from_u128(0x46eb_5926_582e_4017_9fdf_e899_8daa_0950);

/// システムのイメージ リストの 1 つの大きさ。
#[derive(Debug)]
struct SizedList {
    himl: HIMAGELIST,
    size: i32,
    /// `SHGetImageList` が返したインタフェースか（真なら、破棄で `Release` する）。 `SHGetFileInfoW` の返すリストは偽。
    owned: bool,
}

/// アイコンの表。
#[derive(Debug)]
pub struct Icons {
    /// 大きさの異なるイメージ リスト。 先頭は、`SHGetFileInfoW` の小さいアイコンのリスト（取得の失敗時の代替）。
    /// ジャンボのリストは、あれば末尾に置く。
    lists: Vec<SizedList>,
    /// `lists` の各大きさと、ジャンボかどうか（描き方の計画に使う。 起動時に求める）。
    sizes: Vec<ImageListSize>,
    /// 縮小の方式（`ui/12.1`）。
    scaling: IconScaling,
    /// 描画の状態。 描画は、ほかの描画の資源（書体）を借りたまま呼ばれるため、`&self` で変更できる形にする
    /// （UI のスレッドだけで使う）。
    drawing: RefCell<Drawing>,
    default_index: i32,
    tables: Arc<Mutex<Tables>>,
    tx: Sender<(u64, Request)>,
    /// ワーカーが、添字に続けてアイコンの場所を得るか（`smooth_cached` で縮小する間だけ真。 設計の「アイコンの場所」）。
    want_location: Arc<AtomicBool>,
    /// 保存のファイル（`smooth_cached` で縮小し、保存先が決まる間だけ持つ。 `ui/12.13`）。
    disk: Option<IconDisk>,
    /// 保存先を手放すとき（縮小しなくなった）の書き込みの失敗。 次の `poll` が、警告として返す（全体レビュー WIN-12）。
    carried_write_failure: bool,
    hwnd: HWND,
}

/// 拡張子の種類。
#[derive(Clone, Copy, Debug)]
enum TypeClass {
    /// 拡張子ごとの添字。
    PerType(i32),
    /// パスごとに問い合わせる。
    PerPath,
}

/// 描画の状態。
#[derive(Debug)]
struct Drawing {
    /// 描く大きさと、その大きさの描き方の計画（`ui/12.3`。 大きさか方式が変わったときだけ求め直す）。
    plan: Option<(i32, IconPlan)>,
    /// 縮小した画像の保持の表（`smooth_cached` だけで使う。 `ui/12.6`）。
    store: IconStore,
    /// 縮小した画像を描く、作業用の画像（描く大きさが変わったら作り直す）。
    canvas: Option<Canvas>,
}

/// 取得の結果の表。 ワーカーと UI のスレッドで共有する。
#[derive(Debug)]
struct Tables {
    ext: LruMap<String, TypeClass>,
    path: LruMap<String, i32>,
    /// 表を空にした回数。 空にする前の要求の結果は、入れない。
    generation: u64,
    /// 要求中の鍵（`e:` + 拡張子、`p:` + パス）。 同じ要求を重ねて送らない。 ワーカーが、処理の後に外す（表から捨てられた
    /// 項目を、次の描画で要求し直せるように）。
    pending: HashSet<String>,
    /// 添字ごとのアイコンの場所（`want_location` の間だけ集める）。 上限は、2 つの表の合計。
    locations: LruMap<i32, IconLocation>,
}

/// ワーカーへの要求。
#[derive(Debug)]
enum Request {
    /// 拡張子の種類の判定。 パスごとと判定したら、`path` も問い合わせる。
    Ext { ext: String, path: String },
    /// パスごとの問い合わせ。
    Path(String),
}

impl Request {
    /// 要求中の印の鍵。
    fn key(&self) -> String {
        match self {
            Self::Ext { ext, .. } => format!("e:{ext}"),
            Self::Path(path) => format!("p:{path}"),
        }
    }
}

fn small_icon_index(path: &[u16], attrs: u32, flags: u32) -> Option<(HIMAGELIST, i32)> {
    // SAFETY: 構造体は 0 で初期化する。 `path` は NUL で終わる UTF-16。 サイズを渡している。
    unsafe {
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let himl = SHGetFileInfoW(
            path.as_ptr(),
            attrs,
            &raw mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_SMALLICON | flags,
        );
        (himl != 0).then_some((himl as HIMAGELIST, info.iIcon))
    }
}

/// ワーカーの処理の結果。
#[derive(Debug, Default)]
struct Resolved {
    /// 拡張子の種類（拡張子の要求だけ）。
    class: Option<TypeClass>,
    /// パスごとの添字。
    by_path: Option<i32>,
    /// 新しく得たアイコンの場所（添字ごと）。
    location: Option<(i32, IconLocation)>,
}

/// ワーカーで、要求を処理する。 `want_location` なら、場所が未知の添字について、アイコンの場所も得る。
fn resolve(request: &Request, want_location: bool, known: &dyn Fn(i32) -> bool) -> Resolved {
    let by_path = |path: &str| {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        small_icon_index(&wide, 0, 0).map(|(_, i)| i)
    };
    let located = |i: Option<i32>, get: &dyn Fn() -> Option<IconLocation>| {
        i.filter(|&i| want_location && !known(i))
            .and_then(|i| get().map(|l| (i, l)))
    };
    let path_result = |path: &str, class: Option<TypeClass>| {
        let i = by_path(path);
        Resolved {
            class,
            by_path: i,
            location: located(i, &|| icon_location::for_path(path)),
        }
    };
    match request {
        Request::Path(path) => path_result(path, None),
        Request::Ext { ext, path } => match classify_extension(ext) {
            TypeDecision::PerType => {
                let dotted: Vec<u16> = format!(".{ext}")
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                // 拡張子の添字が得られなければ、パスごとにする（判定に迷う場合と同じ側）。
                match small_icon_index(&dotted, FILE_ATTRIBUTE_NORMAL, SHGFI_USEFILEATTRIBUTES) {
                    Some((_, i)) => Resolved {
                        class: Some(TypeClass::PerType(i)),
                        by_path: None,
                        location: located(Some(i), &|| icon_location::for_extension(ext)),
                    },
                    None => path_result(path, Some(TypeClass::PerPath)),
                }
            }
            TypeDecision::PerPath => path_result(path, Some(TypeClass::PerPath)),
        },
    }
}

fn icon_size_of(himl: HIMAGELIST) -> Option<i32> {
    let (mut cx, mut cy) = (0, 0);
    // SAFETY: `himl` は、システムのイメージ リスト。 出力先は書き込み可能。
    let ok = unsafe { ImageList_GetIconSize(himl, &raw mut cx, &raw mut cy) } != 0;
    (ok && cx > 0).then_some(cx)
}

/// `SHGetImageList` で、1 つの大きさのシステムのイメージ リストを得る。 得られなければ `None`。
fn system_image_list(kind: u32) -> Option<SizedList> {
    let mut ppv: *mut std::ffi::c_void = std::ptr::null_mut();
    // SAFETY: IID は静的な値。 出力先は書き込み可能。 成功時の `ppv` は、参照を 1 つ持つ `IImageList`。
    let hr = unsafe { SHGetImageList(kind as i32, &raw const IID_IIMAGELIST, &raw mut ppv) };
    if hr < 0 || ppv.is_null() {
        return None;
    }
    // `IImageList` のポインタは、そのまま `HIMAGELIST` として使える（`SHGetImageList` の Remarks）。
    let mut list = SizedList {
        himl: ppv as HIMAGELIST,
        size: 0,
        owned: true,
    };
    // 大きさを得られないリストは、`list` の破棄で `Release` して、使わない。
    list.size = icon_size_of(list.himl)?;
    Some(list)
}

impl Drop for SizedList {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: `SHGetImageList` が返した COM のインタフェース。 先頭は、`IUnknown` の関数の表へのポインタ。
            // `Release` は 1 回だけ（`owned` の値は、この破棄でしか使わない）。
            unsafe {
                let this = self.himl as *mut std::ffi::c_void;
                let vtbl = *(this as *const *const IUnknown_Vtbl);
                ((*vtbl).Release)(this);
            }
        }
    }
}

impl Icons {
    /// 起動する。 `hwnd` は、完了の通知（`WM_APP_ICON`）の宛先。 イメージ リストを得られなければ `None`（アイコンなし）。
    #[must_use]
    pub fn start(hwnd: HWND) -> Option<Self> {
        let probe: Vec<u16> = "file".encode_utf16().chain(std::iter::once(0)).collect();
        let (himl, default_index) =
            small_icon_index(&probe, FILE_ATTRIBUTE_NORMAL, SHGFI_USEFILEATTRIBUTES)?;
        let mut lists = vec![SizedList {
            himl,
            size: icon_size_of(himl).unwrap_or(16),
            owned: false,
        }];
        let mut non_jumbo = 0;
        // ジャンボを最後に取得し、末尾に置く。
        for kind in [SHIL_SMALL, SHIL_LARGE, SHIL_EXTRALARGE, SHIL_JUMBO] {
            if kind == SHIL_JUMBO {
                non_jumbo = lists.len();
            }
            if let Some(l) = system_image_list(kind)
                && lists.iter().all(|e| e.size != l.size)
            {
                lists.push(l);
            }
        }
        let sizes = lists
            .iter()
            .enumerate()
            .map(|(i, l)| ImageListSize {
                size: l.size,
                jumbo: i >= non_jumbo,
            })
            .collect();
        let tables = Arc::new(Mutex::new(Tables {
            ext: LruMap::new(EXT_TABLE_MAX),
            path: LruMap::new(PATH_TABLE_MAX),
            generation: 0,
            pending: HashSet::new(),
            locations: LruMap::new(EXT_TABLE_MAX + PATH_TABLE_MAX),
        }));
        let (tx, rx) = channel::<(u64, Request)>();
        let worker_tables = Arc::clone(&tables);
        let want_location = Arc::new(AtomicBool::new(false));
        let worker_want = Arc::clone(&want_location);
        let target = hwnd as isize;
        std::thread::Builder::new()
            .name("furler-icons".to_string())
            .spawn(move || {
                // SAFETY: このスレッドで 1 回だけ初期化し、終わりに解放する。 シェルの呼び出しのため、STA にする。
                let com = unsafe {
                    CoInitializeEx(
                        std::ptr::null(),
                        (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
                    )
                } >= 0;
                while let Ok((generation, request)) = rx.recv() {
                    let known = |i: i32| {
                        worker_tables
                            .lock()
                            .is_ok_and(|t| t.locations.peek(&i).is_some())
                    };
                    let r = resolve(&request, worker_want.load(Ordering::Relaxed), &known);
                    let key = request.key();
                    if let Ok(mut t) = worker_tables.lock() {
                        // 表を空にした後は、古い要求の結果を捨てる。 要求中の印は、新しい世代のものを外さない
                        // （外すと、同じ鍵の要求が重なる。 全体レビュー WIN-02）。
                        if t.generation != generation {
                            continue;
                        }
                        t.pending.remove(&key);
                        if let Some((i, loc)) = r.location {
                            t.locations.insert(i, loc);
                        }
                        let path = match request {
                            Request::Ext { ext, path } => {
                                // 判定できなければ、パスごとの側に倒し、判定を表に入れる（入れないと、描画のたびに、同じ要求を
                                // 出し直す）。
                                t.ext.insert(ext, r.class.unwrap_or(TypeClass::PerPath));
                                path
                            }
                            Request::Path(path) => path,
                        };
                        let by_type = matches!(r.class, Some(TypeClass::PerType(_)));
                        match r.by_path {
                            Some(i) => {
                                t.path.insert(path, i);
                            }
                            // 添字を得られない（削除直後のファイル、切断された共有など）。 汎用の添字を、表に入れる。 入れないと、
                            // 通知の後の描画が、同じ要求を出し直し、再描画が止まらない（全体レビュー WIN-02）。 表は、
                            // 関連付けの変更の通知（`clear`）で空になり、取得し直す。
                            None if !by_type => {
                                t.path.insert(path, default_index);
                            }
                            None => {}
                        }
                    }
                    // SAFETY: ウィンドウが破棄済みなら、失敗するだけ。
                    unsafe { PostMessageW(target as HWND, WM_APP_ICON, 0, 0) };
                }
                if com {
                    // SAFETY: `CoInitializeEx` に成功した、同じスレッド。
                    unsafe { CoUninitialize() };
                }
            })
            .ok()?;
        Some(Self {
            lists,
            sizes,
            scaling: IconScaling::default(),
            drawing: RefCell::new(Drawing {
                plan: None,
                store: IconStore::new(furler_core::ui::iconcache::DEFAULT_ENTRIES, MAX_PIXEL_BYTES),
                canvas: None,
            }),
            default_index,
            tables,
            tx,
            want_location,
            disk: None,
            carried_write_failure: false,
            hwnd,
        })
    }

    /// 候補のアイコンの添字。 取得済みならその値、未取得なら、取得を要求して、汎用のファイルの添字（`ui/3.2`）。
    /// `name` と `flags` から、問い合わせの単位を決める（`ui/3.14`）。
    pub fn index_for(&mut self, path: &str, name: &str, flags: ItemFlags) -> i32 {
        let key = icon_key(name, flags);
        let Ok(mut t) = self.tables.lock() else {
            return self.default_index;
        };
        if let IconKey::Type(ext) = &key {
            // 拡張子のない内容がローカルにないファイルは、汎用のファイル（ファイルを読まない）。
            if ext.is_empty() {
                return self.default_index;
            }
            match t.ext.get(ext.as_str()).copied() {
                Some(TypeClass::PerType(i)) => return i,
                Some(TypeClass::PerPath) => {}
                None => {
                    let request = Request::Ext {
                        ext: ext.clone(),
                        path: path.to_string(),
                    };
                    self.request(&mut t, request);
                    return self.default_index;
                }
            }
        }
        if let Some(i) = t.path.get(path).copied() {
            return i;
        }
        self.request(&mut t, Request::Path(path.to_string()));
        self.default_index
    }

    /// 要求中でなければ、ワーカーに送る。
    fn request(&self, t: &mut Tables, request: Request) {
        if t.pending.len() > PENDING_MAX {
            t.pending.clear();
        }
        if t.pending.insert(request.key()) {
            let _ = self.tx.send((t.generation, request));
        }
    }

    /// 取得した添字を、すべて捨てる（関連付けかイメージ リストの変更の通知。 `ui/3.15`）。 次の描画で取得し直す。
    pub fn clear(&mut self) {
        if let Ok(mut t) = self.tables.lock() {
            t.ext.clear();
            t.path.clear();
            t.pending.clear();
            t.locations.clear();
            t.generation += 1;
        }
        // 添字は、作り直されたイメージ リストでは別の画像を指し得るため、起動中の鍵を外す（`ui/3.15`）。
        self.drawing.get_mut().store.unbind_runtime(Instant::now());
    }

    /// 縮小の方式、保持の数、描く大きさ、保存先を設定する（設定の読み込みと DPI の変更。 `ui/12.3`、`12.13`、`12.16`）。
    /// `cache_dir` は、保存先（決まらない場合は `None`）。
    ///
    /// - 方式が `smooth_cached` でなくなったら、保持した画像を、保存せずに捨てる
    /// - `smooth_cached` で縮小する間だけ、保存のファイルを読み書きする。 その間に入ったら、読み込みから始める
    /// - 保存先が変わったら、前の保存先から読んだ画像を捨て、新しい保存先から読み込む
    pub fn configure(
        &mut self,
        scaling: IconScaling,
        cache_entries: u32,
        size: i32,
        cache_dir: Option<PathBuf>,
    ) {
        let now = Instant::now();
        let plan = plan_icon_draw(size, &self.sizes, scaling);
        let cached =
            scaling == IconScaling::SmoothCached && matches!(plan, Some(IconPlan::Scale { .. }));
        let d = self.drawing.get_mut();
        if scaling != IconScaling::SmoothCached {
            d.store.clear();
        }
        d.store.set_capacity(cache_entries as usize, now);
        d.plan = plan.map(|p| (size, p));
        self.scaling = scaling;
        let dir = cache_dir.filter(|_| cached);
        match (self.disk.take(), dir) {
            (Some(disk), Some(dir)) if disk.dir() == dir => self.disk = Some(disk),
            (old, Some(dir)) => {
                if old.is_some() {
                    d.store.drop_unbound(now);
                }
                let disk = IconDisk::new(dir, self.hwnd);
                disk.spawn_load();
                self.disk = Some(disk);
            }
            (Some(mut old), None) => {
                // 縮小しなくなった（同じ大きさの画像がある）場合は、それまでの変更を書いてから止める。
                // このスレッドで書き（保存先は、この後に破棄する）、失敗を、次の `poll` で返す。
                if scaling == IconScaling::SmoothCached && d.store.dirty_since().is_some() {
                    old.save(d.store.encode(MAX_FILE_BYTES), false);
                    self.carried_write_failure |= old.take_write_failure();
                }
            }
            (None, None) => {}
        }
        let want = self.disk.is_some();
        if !self.want_location.swap(want, Ordering::Relaxed) && want {
            // 場所を集める前に得た添字には、場所がない。 取得し直して、場所を集める。
            self.clear();
        }
    }

    /// 別のスレッドの結果を受け取る（読み込みの完了、書き込みの失敗）。 戻り値は、画面に表示する診断と、
    /// ログだけに残す診断。
    pub fn poll(&mut self) -> (Vec<Diag>, Vec<Diag>) {
        let (mut shown, mut logged) = (Vec::new(), Vec::new());
        if std::mem::take(&mut self.carried_write_failure) {
            shown.push(Diag::new(UiDiag::IconCacheWriteFailed, Detail::None));
        }
        let Some(disk) = self.disk.as_mut() else {
            return (shown, logged);
        };
        match disk.take_loaded() {
            Some(LoadOutcome::Loaded(entries)) => {
                logged.push(Diag::new(
                    UiDiag::IconCacheLoaded,
                    Detail::Count(entries.len() as u64),
                ));
                self.drawing.get_mut().store.load(entries, Instant::now());
            }
            Some(LoadOutcome::Unreadable) => {
                logged.push(Diag::new(UiDiag::IconCacheUnreadable, Detail::None));
            }
            None => {}
        }
        if disk.take_write_failure() {
            shown.push(Diag::new(UiDiag::IconCacheWriteFailed, Detail::None));
        }
        (shown, logged)
    }

    /// 最初の変更から 5 分を過ぎていれば、別のスレッドで保存する（`ui/12.8`、`12.14`）。
    pub fn save_if_due(&mut self) {
        let Some(disk) = self.disk.as_ref().filter(|d| !d.stopped()) else {
            return;
        };
        let store = &mut self.drawing.get_mut().store;
        if store.save_due(Instant::now()) {
            disk.save(store.encode(MAX_FILE_BYTES), true);
        }
    }

    /// 変更があれば、このスレッドで保存する（終了と、アイコンを表示しない設定への変更）。
    pub fn save_now(&mut self) {
        let Some(disk) = self.disk.as_ref().filter(|d| !d.stopped()) else {
            return;
        };
        let store = &mut self.drawing.get_mut().store;
        if store.dirty_since().is_some() {
            disk.save(store.encode(MAX_FILE_BYTES), false);
        }
    }

    /// アイコンを、左上 (`x`, `y`) から、`size` 画素の正方形に描く（`ui/11.4`、`12.2`〜`12.6`、`12.12`）。
    /// 同じ大きさの画像は、そのまま描く。 小さい画像は、元の大きさで中央に描く（引き伸ばさない）。 大きい画像は、方式で縮小する。
    pub fn draw(&self, hdc: HDC, index: i32, x: i32, y: i32, size: i32) {
        let Ok(mut d) = self.drawing.try_borrow_mut() else {
            return;
        };
        // 計画は、大きさか方式が変わったときだけ求め直す。
        let plan = match d.plan {
            Some((s, plan)) if s == size => plan,
            _ => {
                let Some(plan) = plan_icon_draw(size, &self.sizes, self.scaling) else {
                    return;
                };
                d.plan = Some((size, plan));
                plan
            }
        };
        let at = (x, y, size);
        match plan {
            IconPlan::Native { list } | IconPlan::Center { list } => {
                let Some(l) = self.lists.get(list) else {
                    return;
                };
                let offset = (size - l.size).max(0) / 2;
                // SAFETY: `himl` は有効なシステムのイメージ リスト。 `hdc` は描画中の DC。
                unsafe {
                    ImageList_Draw(l.himl, index, hdc, x + offset, y + offset, ILD_TRANSPARENT)
                };
            }
            IconPlan::Scale { list, scaling } => {
                let Some(l) = self.lists.get(list) else {
                    return;
                };
                let smooth = match scaling {
                    IconScaling::Smooth => {
                        draw_smooth(&mut d, hdc, (l.himl, l.size), index, at, None)
                    }
                    IconScaling::SmoothCached => {
                        let location = || {
                            self.tables
                                .lock()
                                .ok()
                                .and_then(|t| t.locations.peek(&index).cloned())
                        };
                        draw_smooth(&mut d, hdc, (l.himl, l.size), index, at, Some(&location))
                    }
                    IconScaling::Fast | IconScaling::None => false,
                };
                // 画素の取り出しに失敗した場合も、`fast` で描く（設計の「異常系」）。
                if !smooth {
                    draw_fast(hdc, l.himl, index, at);
                }
            }
        }
    }
}

/// `fast`: `ILD_SCALE` で縮小して描く（`ui/12.4`）。 `at` は (x, y, 一辺)。
fn draw_fast(hdc: HDC, himl: HIMAGELIST, index: i32, (x, y, size): (i32, i32, i32)) {
    // SAFETY: すべて 0 の `IMAGELISTDRAWPARAMS` は有効な値。 大きさを設定している。
    let mut p: IMAGELISTDRAWPARAMS = unsafe { std::mem::zeroed() };
    p.cbSize = std::mem::size_of::<IMAGELISTDRAWPARAMS>() as u32;
    p.himl = himl;
    p.i = index;
    p.hdcDst = hdc;
    p.x = x;
    p.y = y;
    p.cx = size;
    p.cy = size;
    p.rgbBk = CLR_NONE as u32;
    p.rgbFg = CLR_DEFAULT as u32;
    p.fStyle = ILD_TRANSPARENT | ILD_SCALE;
    // SAFETY: `p` は、呼び出しの間、有効。 `himl` は有効なシステムのイメージ リスト。
    unsafe { ImageList_DrawIndirect(&raw const p) };
}

/// `smooth` と `smooth_cached`: 画素を取り出し、面積平均で縮小して、`AlphaBlend` で描く（`ui/12.5`、`12.6`）。
/// `location` があれば（`smooth_cached`）、保持の表を、起動中の鍵、続けてアイコンの場所（保存の鍵）で引き、なければ縮小して
/// 入れる（`ui/12.9`、`12.10`）。 `list` は (イメージ リスト, その大きさ)。 描けなかった場合は偽。
fn draw_smooth(
    d: &mut Drawing,
    hdc: HDC,
    (himl, list_size): (HIMAGELIST, i32),
    index: i32,
    (x, y, size): (i32, i32, i32),
    location: Option<&dyn Fn() -> Option<IconLocation>>,
) -> bool {
    let (Ok(target), Ok(source_size)) = (u16::try_from(size), u16::try_from(list_size)) else {
        return false;
    };
    if d.canvas.as_ref().is_none_or(|c| c.size() != size) {
        d.canvas = Canvas::new(size);
    }
    let Some(canvas) = d.canvas.as_mut() else {
        return false;
    };
    let key = RuntimeKey {
        image_index: index,
        target,
    };
    let now = Instant::now();
    // 表を使う場合は、起動中の鍵で引き、なければアイコンの場所（保存の鍵）で結び付けて引く。
    let mut known_location = None;
    if let Some(get) = location {
        let hit = d.store.get(key).is_some() || {
            known_location = get();
            known_location
                .as_ref()
                .is_some_and(|l| d.store.bind(key, l, source_size, now))
        };
        if hit && let Some(px) = d.store.get(key) {
            canvas.blend(hdc, x, y, px);
            return true;
        }
    }
    let Some((src, side)) = image_pixels(himl, index) else {
        return false;
    };
    let target_side = usize::from(target);
    let small = downscale_area(&src, side, side, target_side, target_side);
    canvas.blend(hdc, x, y, &small);
    if location.is_some() {
        // 場所が未知の画像は、起動中の鍵だけで保持し、保存しない。
        d.store.insert(key, source_size, small, known_location, now);
    }
    true
}
