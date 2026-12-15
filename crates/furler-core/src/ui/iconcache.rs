//! 縮小した画像の保持の表と、保存のファイル（`icons.bin`）の形式（`ui/12.6`、`12.7`、`12.9`、`12.10`、`12.11`）。
//!
//! 項目は 2 つの鍵で引ける。 起動中の鍵（システムのイメージ リストの添字と描く大きさ）は、起動している間だけ有効で、
//! 同じ添字を返すファイル（同じ関連付けの拡張子など）をまとめる。 保存の鍵（アイコンの場所と、元と描く大きさ）は、
//! 次の起動の後の照合に使う。 方式が `smooth_cached` のときだけ使う。

use super::lru::LruMap;
use crate::common::crc32::crc32;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// 項目の数の上限の既定（`[ui] icon_cache_entries`）。
pub const DEFAULT_ENTRIES: usize = 256;
/// 画素の合計の上限（バイト）。 大きいアイコンと多い件数の組み合わせ（128 画素で 65536 件は 4 GiB）で、
/// メモリを使い切らないための固定の値である。
pub const MAX_PIXEL_BYTES: usize = 256 * 1024 * 1024;
/// 保存のファイルの大きさの上限（バイト）。 画素の上限に、パスなどの分の 8 MiB を足した値。
pub const MAX_FILE_BYTES: usize = MAX_PIXEL_BYTES + 8 * 1024 * 1024;
/// 保存するパスの長さの上限（UTF-16 の単位）。 壊れたファイルの読み込みで確保する量を抑える。
pub const MAX_PATH_UNITS: usize = 1024;
/// 画像の一辺の上限（画素）。 システムのイメージ リストの最大（ジャンボ）と同じ。
pub const MAX_IMAGE_SIZE: u16 = 256;
/// 最初の変更から、保存するまでの時間（インデックスと同じ）。
pub const SAVE_DELAY: Duration = crate::index::set::SAVE_DELAY;

const MAGIC: [u8; 8] = *b"FURLICO\0";
const VERSION: u32 = 1;
const HEADER_LEN: usize = 32;
/// 縮小の方法の番号（1: 面積平均）。 方法を変えたら、別の番号にする。
const METHOD_AREA: u8 = 1;
/// 項目の、パスと画素を除いた長さ（パスの長さ 2、番号 4、ファイルの大きさ 8、最終更新日時 8、元と描く大きさ 2 + 2、
/// 縮小の方法 1、予約 1）。
const ITEM_FIXED_LEN: usize = 28;

/// アイコンの場所（アイコンを持つファイルと、その中の番号）と、照合に使うファイルの情報。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconLocation {
    /// アイコンを持つファイルのパス（UTF-16 のまま。 終端の 0 を含めない）。
    pub path: Vec<u16>,
    /// ファイルの中のアイコンの番号。
    pub index: i32,
    /// ファイルの大きさ（バイト）。
    pub file_size: u64,
    /// 最終更新日時（FILETIME）。
    pub last_write: u64,
}

/// 起動中の鍵。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RuntimeKey {
    /// システムのイメージ リストの添字。
    pub image_index: i32,
    /// 描く大きさ。
    pub target: u16,
}

/// 保存の鍵。 パスは ASCII の英字を小文字にそろえる（Windows のパスは大文字と小文字を区別しない）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SavedKey {
    path: Vec<u16>,
    index: i32,
    source_size: u16,
    target: u16,
}

fn fold_ascii(path: &[u16]) -> Vec<u16> {
    path.iter()
        .map(|&u| {
            if (u16::from(b'A')..=u16::from(b'Z')).contains(&u) {
                u + 32
            } else {
                u
            }
        })
        .collect()
}

impl SavedKey {
    fn of(loc: &IconLocation, source_size: u16, target: u16) -> Self {
        Self {
            path: fold_ascii(&loc.path),
            index: loc.index,
            source_size,
            target,
        }
    }
}

/// 保存のファイルから読んだ 1 項目。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedEntry {
    /// アイコンの場所。
    pub location: IconLocation,
    /// 元のリストの大きさ。
    pub source_size: u16,
    /// 描く大きさ。
    pub target: u16,
    /// 事前乗算した画素（`target` × `target`）。
    pub pixels: Vec<u32>,
}

#[derive(Debug)]
struct Entry {
    source_size: u16,
    target: u16,
    pixels: Vec<u32>,
    location: Option<IconLocation>,
    runtime_keys: Vec<RuntimeKey>,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.pixels.len() * 4
    }
}

/// 縮小した画像の表。
#[derive(Debug)]
pub struct IconStore {
    entries: LruMap<u64, Entry>,
    by_runtime: HashMap<RuntimeKey, u64>,
    by_saved: HashMap<SavedKey, u64>,
    pixel_bytes: usize,
    max_pixel_bytes: usize,
    next_id: u64,
    dirty_since: Option<Instant>,
}

impl IconStore {
    /// 項目の数の上限 `capacity` と、画素の合計の上限 `max_pixel_bytes` の、空の表を作る。
    #[must_use]
    pub fn new(capacity: usize, max_pixel_bytes: usize) -> Self {
        Self {
            entries: LruMap::new(capacity),
            by_runtime: HashMap::new(),
            by_saved: HashMap::new(),
            pixel_bytes: 0,
            max_pixel_bytes,
            next_id: 0,
            dirty_since: None,
        }
    }

    /// 項目の数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 空か。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 画素の合計（バイト）。
    #[must_use]
    pub fn pixel_bytes(&self) -> usize {
        self.pixel_bytes
    }

    fn mark_dirty(&mut self, now: Instant) {
        self.dirty_since.get_or_insert(now);
    }

    fn forget(&mut self, entry: &Entry, now: Instant) {
        self.pixel_bytes -= entry.bytes();
        // 項目の鍵は、いつもその項目を指す（置き換えでは、先に古い項目を消してから入れるため）。
        for k in &entry.runtime_keys {
            self.by_runtime.remove(k);
        }
        if let Some(loc) = &entry.location {
            self.by_saved
                .remove(&SavedKey::of(loc, entry.source_size, entry.target));
            self.mark_dirty(now);
        }
    }

    fn remove_id(&mut self, id: u64, now: Instant) {
        if let Some(e) = self.entries.remove(&id) {
            self.forget(&e, now);
        }
    }

    fn enforce_limits(&mut self, evicted: Vec<(u64, Entry)>, now: Instant) {
        for (_, e) in evicted {
            self.forget(&e, now);
        }
        while self.pixel_bytes > self.max_pixel_bytes {
            let Some((_, e)) = self.entries.pop_oldest() else {
                break;
            };
            self.forget(&e, now);
        }
    }

    fn add(&mut self, entry: Entry, now: Instant) {
        let id = self.next_id;
        self.next_id += 1;
        if let Some(loc) = &entry.location {
            self.by_saved
                .insert(SavedKey::of(loc, entry.source_size, entry.target), id);
            self.mark_dirty(now);
        }
        for k in &entry.runtime_keys {
            self.by_runtime.insert(*k, id);
        }
        self.pixel_bytes += entry.bytes();
        let evicted = self.entries.insert(id, entry);
        self.enforce_limits(evicted, now);
    }

    /// 起動中の鍵で引き、画素を返す（その項目を、最も新しく使ったことにする）。
    pub fn get(&mut self, key: RuntimeKey) -> Option<&[u32]> {
        let id = *self.by_runtime.get(&key)?;
        self.entries.get(&id).map(|e| e.pixels.as_slice())
    }

    /// 縮小した画像を入れる。 同じ起動中の鍵か、同じ保存の鍵の項目があれば、置き換える。
    /// `location` がない項目（パスが空か長すぎる場合を含む）は、起動中の鍵だけで引け、保存しない。
    /// 大きさが範囲外の場合と、画素の数が `target` × `target` でない場合は、入れない。
    pub fn insert(
        &mut self,
        key: RuntimeKey,
        source_size: u16,
        pixels: Vec<u32>,
        location: Option<IconLocation>,
        now: Instant,
    ) {
        if !valid_size(key.target)
            || !valid_size(source_size)
            || pixels.len() != usize::from(key.target) * usize::from(key.target)
        {
            return;
        }
        // 保存できない長さのパスは、起動中の鍵だけで保持する。
        let location = location.filter(|l| !l.path.is_empty() && l.path.len() <= MAX_PATH_UNITS);
        if let Some(&old) = self.by_runtime.get(&key) {
            self.remove_id(old, now);
        }
        if let Some(loc) = &location
            && let Some(&old) = self
                .by_saved
                .get(&SavedKey::of(loc, source_size, key.target))
        {
            self.remove_id(old, now);
        }
        let entry = Entry {
            source_size,
            target: key.target,
            pixels,
            location,
            runtime_keys: vec![key],
        };
        self.add(entry, now);
    }

    /// 保存の鍵で表を引き、ファイルの大きさと最終更新日時が一致すれば、起動中の鍵を結び付けて真を返す。
    /// 一致しなければ、その項目を捨てて偽を返す（12.10）。 項目がなければ偽。
    pub fn bind(
        &mut self,
        key: RuntimeKey,
        location: &IconLocation,
        source_size: u16,
        now: Instant,
    ) -> bool {
        let saved = SavedKey::of(location, source_size, key.target);
        let Some(&id) = self.by_saved.get(&saved) else {
            return false;
        };
        let matches = self.entries.peek(&id).is_some_and(|e| {
            e.location.as_ref().is_some_and(|l| {
                l.file_size == location.file_size && l.last_write == location.last_write
            })
        });
        if !matches {
            self.remove_id(id, now);
            return false;
        }
        if let Some(&other) = self.by_runtime.get(&key)
            && other != id
        {
            self.remove_id(other, now);
        }
        self.by_runtime.insert(key, id);
        // 結び付けた項目を、最も新しく使ったことにする。
        let _ = self.entries.get(&id);
        if let Some(e) = self.entries.peek_mut(&id)
            && !e.runtime_keys.contains(&key)
        {
            e.runtime_keys.push(key);
        }
        true
    }

    /// 保存のファイルから読んだ項目を、保存の鍵だけで入れる。 `entries` は新しい順で、上限に収まる分だけを使う。
    /// すでに同じ保存の鍵の項目があれば、読んだ項目を使わない。 読み込みは変更に数えない。
    pub fn load(&mut self, entries: Vec<LoadedEntry>, now: Instant) {
        let was_dirty = self.dirty_since;
        let room = self.entries.capacity().saturating_sub(self.entries.len());
        let mut budget = self.max_pixel_bytes.saturating_sub(self.pixel_bytes);
        let mut accepted = Vec::new();
        // 入力の中の同じ保存の鍵（大文字と小文字だけが違うパスなど）は、新しい順の先頭だけを使う
        // （重複を入れると、後の項目が孤立し、追い出しで、残った項目の鍵が消える。 全体レビュー UIR-09）。
        let mut seen = std::collections::HashSet::new();
        for e in entries {
            if accepted.len() >= room {
                break;
            }
            let bytes = e.pixels.len() * 4;
            if bytes > budget {
                break;
            }
            let key = SavedKey::of(&e.location, e.source_size, e.target);
            if self.by_saved.contains_key(&key) || !seen.insert(key) {
                continue;
            }
            budget -= bytes;
            accepted.push(e);
        }
        // 古い順に入れ、最後に入れた（最も新しい）項目が、最も新しく使ったことになるようにする。
        for e in accepted.into_iter().rev() {
            self.add(
                Entry {
                    source_size: e.source_size,
                    target: e.target,
                    pixels: e.pixels,
                    location: Some(e.location),
                    runtime_keys: Vec::new(),
                },
                now,
            );
        }
        self.dirty_since = was_dirty;
    }

    /// 起動中の鍵をすべて外す（関連付けやイメージ リストの変更の通知）。 保存の鍵のない項目は、引けなくなるため捨てる。
    pub fn unbind_runtime(&mut self, now: Instant) {
        self.by_runtime.clear();
        let ids: Vec<u64> = self
            .entries
            .iter_recent_first()
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let savable = match self.entries.peek_mut(&id) {
                Some(e) => {
                    e.runtime_keys.clear();
                    e.location.is_some()
                }
                None => continue,
            };
            if !savable {
                self.remove_id(id, now);
            }
        }
    }

    /// 起動中の鍵を持たない項目（前の保存先から読んだもの）を捨てる（保存先の変更）。 残った保存できる項目を、
    /// 新しい保存先に書くため、変更の印を付ける。
    pub fn drop_unbound(&mut self, now: Instant) {
        let ids: Vec<u64> = self
            .entries
            .iter_recent_first()
            .filter(|(_, e)| e.runtime_keys.is_empty())
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.remove_id(id, now);
        }
        self.dirty_since = None;
        self.mark_changed(now);
    }

    /// 項目の数の上限を変える。 超える分を、古い順に捨てる。
    pub fn set_capacity(&mut self, capacity: usize, now: Instant) {
        let evicted = self.entries.set_capacity(capacity);
        self.enforce_limits(evicted, now);
    }

    /// 全件を捨てる（方式を変えたとき）。 保存しない。
    pub fn clear(&mut self) {
        self.entries.clear();
        self.by_runtime.clear();
        self.by_saved.clear();
        self.pixel_bytes = 0;
        self.dirty_since = None;
    }

    /// 最後の保存より後の、最初の変更の時刻。
    #[must_use]
    pub fn dirty_since(&self) -> Option<Instant> {
        self.dirty_since
    }

    /// 保存の期限を過ぎたか。
    #[must_use]
    pub fn save_due(&self, now: Instant) -> bool {
        self.dirty_since.is_some_and(|t| t + SAVE_DELAY <= now)
    }

    /// 保存のファイルの内容を作る。 保存できる項目を、新しい順に、`max_file_bytes` を超えない分だけ書く。
    /// 変更の印を消す（書き込みに失敗した場合は、呼び出し側が [`Self::mark_changed`] で戻す）。
    pub fn encode(&mut self, max_file_bytes: usize) -> Vec<u8> {
        let mut body = Vec::new();
        let mut count: u32 = 0;
        for (_, e) in self.entries.iter_recent_first() {
            let Some(loc) = &e.location else { continue };
            let item_len = ITEM_FIXED_LEN + loc.path.len() * 2 + e.pixels.len() * 4;
            if HEADER_LEN + body.len() + item_len > max_file_bytes {
                break;
            }
            // パスの長さは MAX_PATH_UNITS（1024）以下なので、u16 に収まる。
            body.extend_from_slice(&(loc.path.len() as u16).to_le_bytes());
            for u in &loc.path {
                body.extend_from_slice(&u.to_le_bytes());
            }
            body.extend_from_slice(&loc.index.to_le_bytes());
            body.extend_from_slice(&loc.file_size.to_le_bytes());
            body.extend_from_slice(&loc.last_write.to_le_bytes());
            body.extend_from_slice(&e.source_size.to_le_bytes());
            body.extend_from_slice(&e.target.to_le_bytes());
            body.push(METHOD_AREA);
            body.push(0);
            for p in &e.pixels {
                body.extend_from_slice(&p.to_le_bytes());
            }
            count += 1;
        }
        self.dirty_since = None;
        let mut out = Vec::with_capacity(HEADER_LEN + body.len());
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        // 本体は max_file_bytes（u32 に収まる 264 MiB）以下である。
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&crc32(&body).to_le_bytes());
        let header_crc = crc32(&out);
        out.extend_from_slice(&header_crc.to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    /// 書き込みに失敗したとき、変更の印を戻す。
    pub fn mark_changed(&mut self, now: Instant) {
        if self
            .entries
            .iter_recent_first()
            .any(|(_, e)| e.location.is_some())
        {
            self.mark_dirty(now);
        }
    }
}

/// 保存のファイルを読めない理由。 いずれも、ファイル全体を使わない（12.11）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// 識別子が異なる。
    BadMagic,
    /// 版が異なる。
    BadVersion,
    /// 先頭の CRC が一致しない。
    BadHeaderCrc,
    /// 本体の長さが、ファイルの長さと一致しない。
    BadLength,
    /// 本体の CRC が一致しない。
    BadBodyCrc,
    /// 途中で終わる。
    Truncated,
    /// 項目の値が範囲外。
    BadValue,
    /// 項目の数が、本体の内容と一致しない。
    BadCount,
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let end = self.pos.checked_add(N).ok_or(DecodeError::Truncated)?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(DecodeError::Truncated)?;
        self.pos = end;
        let mut out = [0u8; N];
        out.copy_from_slice(slice);
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.take()?))
    }
}

fn valid_size(s: u16) -> bool {
    (1..=MAX_IMAGE_SIZE).contains(&s)
}

/// 保存のファイルを読む。 項目は、ファイルの順（新しい順）で返す。
///
/// # Errors
/// 識別子・版・CRC・長さの不一致、途中で終わる、範囲外の値、項目の数の不一致。
pub fn decode(bytes: &[u8]) -> Result<Vec<LoadedEntry>, DecodeError> {
    let mut r = Reader { bytes, pos: 0 };
    if r.take::<8>()? != MAGIC {
        return Err(DecodeError::BadMagic);
    }
    let version = r.u32()?;
    let _reserved = r.u32()?;
    let count = r.u32()?;
    let body_len = r.u32()? as usize;
    let body_crc = r.u32()?;
    let header_crc = r.u32()?;
    if crc32(bytes.get(..HEADER_LEN - 4).ok_or(DecodeError::Truncated)?) != header_crc {
        return Err(DecodeError::BadHeaderCrc);
    }
    if version != VERSION {
        return Err(DecodeError::BadVersion);
    }
    let body = bytes.get(HEADER_LEN..).ok_or(DecodeError::Truncated)?;
    if body.len() != body_len {
        return Err(DecodeError::BadLength);
    }
    if crc32(body) != body_crc {
        return Err(DecodeError::BadBodyCrc);
    }
    let mut r = Reader {
        bytes: body,
        pos: 0,
    };
    let mut out = Vec::new();
    while r.pos < body.len() {
        let path_len = usize::from(r.u16()?);
        if path_len == 0 || path_len > MAX_PATH_UNITS {
            return Err(DecodeError::BadValue);
        }
        let mut path = Vec::with_capacity(path_len);
        for _ in 0..path_len {
            path.push(r.u16()?);
        }
        let index = r.i32()?;
        let file_size = r.u64()?;
        let last_write = r.u64()?;
        let source_size = r.u16()?;
        let target = r.u16()?;
        let method = r.u8()?;
        let _reserved = r.u8()?;
        if !valid_size(source_size) || !valid_size(target) || method != METHOD_AREA {
            return Err(DecodeError::BadValue);
        }
        let n = usize::from(target) * usize::from(target);
        let mut pixels = Vec::with_capacity(n);
        for _ in 0..n {
            pixels.push(r.u32()?);
        }
        out.push(LoadedEntry {
            location: IconLocation {
                path,
                index,
                file_size,
                last_write,
            },
            source_size,
            target,
            pixels,
        });
    }
    if out.len() != count as usize {
        return Err(DecodeError::BadCount);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{
        DecodeError, IconLocation, IconStore, LoadedEntry, MAX_PATH_UNITS, RuntimeKey, SAVE_DELAY,
        decode,
    };
    use crate::common::crc32::crc32;
    use std::time::{Duration, Instant};

    fn key(image_index: i32, target: u16) -> RuntimeKey {
        RuntimeKey {
            image_index,
            target,
        }
    }

    fn loc(path: &str, index: i32) -> IconLocation {
        IconLocation {
            path: path.encode_utf16().collect(),
            index,
            file_size: 1000,
            last_write: 77,
        }
    }

    fn px(target: u16, fill: u32) -> Vec<u32> {
        vec![fill; usize::from(target) * usize::from(target)]
    }

    /// 2 画素の項目 3 件と、上限 `cap` の表。
    fn store(cap: usize) -> IconStore {
        IconStore::new(cap, 1 << 20)
    }

    fn fix_header_crc(bytes: &mut [u8]) {
        let c = crc32(&bytes[..28]);
        bytes[28..32].copy_from_slice(&c.to_le_bytes());
    }

    fn fix_body_crc(bytes: &mut [u8]) {
        let c = crc32(&bytes[32..]);
        bytes[24..28].copy_from_slice(&c.to_le_bytes());
        fix_header_crc(bytes);
    }

    /// 全体レビュー UIR-09: 同じ保存の鍵の項目が、入力に重なっても、1 件だけを入れる。 追い出しで、残った項目の鍵が消えない。
    #[test]
    fn ui_12_6_load_skips_duplicate_saved_keys_inside_the_input() {
        let now = Instant::now();
        let entry = |path: &str, fill: u32| LoadedEntry {
            location: loc(path, 0),
            source_size: 4,
            target: 2,
            pixels: px(2, fill),
        };
        let mut s = store(8);
        // 大文字と小文字だけが違うパスは、同じ鍵。 新しい順の先頭（fill 1）を使う。
        s.load(
            vec![
                entry(r"C:\A.exe", 1),
                entry(r"C:\a.EXE", 2),
                entry(r"C:\b.exe", 3),
            ],
            now,
        );
        assert_eq!(s.len(), 2, "重複を除く");
        // 上限 2 の表で、重複を含めて読み、続けて 1 件を入れて追い出しても、残る項目の鍵は消えない。
        let mut s = store(2);
        s.load(vec![entry(r"C:\A.exe", 1), entry(r"C:\a.exe", 2)], now);
        assert_eq!(s.len(), 1);
        assert!(
            s.bind(key(9, 2), &loc(r"C:\a.exe", 0), 4, now),
            "残った項目を、保存の鍵で引ける"
        );
    }

    #[test]
    fn ui_12_7_the_fixed_limits_match_the_design() {
        assert_eq!(super::MAX_PIXEL_BYTES, 256 << 20);
        assert_eq!(super::MAX_FILE_BYTES, 264 << 20);
    }

    #[test]
    fn ui_12_6_runtime_keys_hit_and_miss() {
        let now = Instant::now();
        let mut s = store(8);
        s.insert(key(5, 2), 4, px(2, 0xAA), None, now);
        assert!(!s.is_empty());
        assert_eq!(s.get(key(5, 2)), Some(&px(2, 0xAA)[..]));
        assert_eq!(s.get(key(5, 3)), None);
        assert_eq!(s.get(key(6, 2)), None);
        assert_eq!(s.pixel_bytes(), 16);
        // 起動中の鍵だけの項目は、保存の対象でなく、変更に数えない。
        assert_eq!(s.dirty_since(), None);
    }

    #[test]
    fn ui_12_6_invalid_sizes_and_pixel_counts_are_not_inserted() {
        let now = Instant::now();
        let mut s = store(8);
        s.insert(key(1, 2), 4, px(3, 1), None, now);
        s.insert(key(1, 0), 4, Vec::new(), None, now);
        s.insert(key(1, 2), 0, px(2, 1), None, now);
        s.insert(key(1, 2), 257, px(2, 1), None, now);
        assert!(s.is_empty());
    }

    #[test]
    fn ui_12_9_a_saved_entry_is_bound_from_different_image_indexes() {
        let now = Instant::now();
        let mut s = store(8);
        s.insert(
            key(5, 2),
            4,
            px(2, 1),
            Some(loc(r"C:\App\Edit.exe", 0)),
            now,
        );
        assert_eq!(s.dirty_since(), Some(now));
        // 大文字と小文字だけが違うパスと、別の添字は、同じ項目になる。
        assert!(s.bind(key(9, 2), &loc(r"c:\app\EDIT.EXE", 0), 4, now));
        assert_eq!(s.get(key(9, 2)), Some(&px(2, 1)[..]));
        assert_eq!(s.get(key(5, 2)), Some(&px(2, 1)[..]));
        assert_eq!(s.len(), 1);
        // 番号、元の大きさ、描く大きさが違えば、別の鍵。
        assert!(!s.bind(key(9, 2), &loc(r"C:\App\Edit.exe", 1), 4, now));
        assert!(!s.bind(key(9, 2), &loc(r"C:\App\Edit.exe", 0), 8, now));
        assert!(!s.bind(key(9, 3), &loc(r"C:\App\Edit.exe", 0), 4, now));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn ui_12_10_a_changed_file_drops_the_saved_entry() {
        let now = Instant::now();
        let later = now + Duration::from_secs(1);
        for change in [
            |l: &mut IconLocation| l.file_size += 1,
            |l: &mut IconLocation| l.last_write += 1,
        ] {
            let mut s = store(8);
            s.load(
                vec![LoadedEntry {
                    location: loc(r"C:\a.exe", 0),
                    source_size: 4,
                    target: 2,
                    pixels: px(2, 1),
                }],
                now,
            );
            assert_eq!(s.dirty_since(), None, "読み込みは変更に数えない");
            let mut changed = loc(r"C:\a.exe", 0);
            change(&mut changed);
            assert!(!s.bind(key(3, 2), &changed, 4, later));
            assert!(s.is_empty());
            assert_eq!(s.dirty_since(), Some(later));
        }
    }

    #[test]
    fn ui_12_7_the_entry_count_and_pixel_bytes_are_capped_oldest_first() {
        let now = Instant::now();
        let mut s = store(2);
        s.insert(key(1, 2), 4, px(2, 1), None, now);
        s.insert(key(2, 2), 4, px(2, 2), None, now);
        assert_eq!(s.len(), 2);
        let _ = s.get(key(1, 2));
        s.insert(key(3, 2), 4, px(2, 3), None, now);
        assert_eq!(s.len(), 2);
        assert!(s.get(key(2, 2)).is_none(), "最も古い項目を捨てる");
        assert!(s.get(key(1, 2)).is_some());
        assert_eq!(s.pixel_bytes(), 32);

        // 画素の上限 40 バイト: 16 + 16 は収まり、3 件目で最も古い項目を捨てる。
        let mut b = IconStore::new(10, 40);
        b.insert(key(1, 2), 4, px(2, 1), None, now);
        b.insert(key(2, 2), 4, px(2, 2), None, now);
        assert_eq!((b.len(), b.pixel_bytes()), (2, 32));
        b.insert(key(3, 2), 4, px(2, 3), None, now);
        assert_eq!((b.len(), b.pixel_bytes()), (2, 32));
        assert!(b.get(key(1, 2)).is_none());
        // 上限ちょうど（40 = 36 + 4）は収まる。
        let mut c = IconStore::new(10, 40);
        c.insert(key(1, 3), 4, px(3, 1), None, now);
        c.insert(key(2, 1), 4, px(1, 1), None, now);
        assert_eq!((c.len(), c.pixel_bytes()), (2, 40));

        // 直前の get で、1 が最も新しい。
        s.set_capacity(1, now);
        assert_eq!(s.len(), 1);
        assert!(s.get(key(1, 2)).is_some());
        assert!(s.get(key(3, 2)).is_none());
    }

    #[test]
    fn ui_12_6_replacing_a_runtime_or_saved_key_keeps_one_entry() {
        let now = Instant::now();
        let mut s = store(8);
        s.insert(key(1, 2), 4, px(2, 1), Some(loc(r"C:\a.exe", 0)), now);
        s.insert(key(1, 2), 4, px(2, 2), None, now);
        assert_eq!((s.len(), s.pixel_bytes()), (1, 16));
        assert_eq!(s.get(key(1, 2)), Some(&px(2, 2)[..]));
        s.insert(key(4, 2), 4, px(2, 3), Some(loc(r"C:\b.exe", 0)), now);
        s.insert(key(5, 2), 4, px(2, 4), Some(loc(r"C:\b.exe", 0)), now);
        assert_eq!(s.len(), 2);
        assert!(s.get(key(4, 2)).is_none());
        // 長すぎるパスは、保存の鍵を持たない。
        let long = IconLocation {
            path: vec![u16::from(b'a'); MAX_PATH_UNITS + 1],
            ..loc("x", 0)
        };
        let mut t = store(8);
        t.insert(key(1, 2), 4, px(2, 1), Some(long.clone()), now);
        assert_eq!(t.dirty_since(), None);
        assert!(!t.bind(key(2, 2), &long, 4, now));
    }

    #[test]
    fn ui_3_15_unbinding_keeps_saved_entries_and_drops_runtime_only_ones() {
        let now = Instant::now();
        let mut s = store(8);
        s.insert(key(1, 2), 4, px(2, 1), Some(loc(r"C:\a.exe", 0)), now);
        s.insert(key(2, 2), 4, px(2, 2), None, now);
        s.unbind_runtime(now);
        assert_eq!(s.len(), 1);
        assert!(s.get(key(1, 2)).is_none());
        assert!(s.bind(key(7, 2), &loc(r"C:\a.exe", 0), 4, now));
        assert_eq!(s.get(key(7, 2)), Some(&px(2, 1)[..]));
    }

    #[test]
    fn ui_12_16_dropping_unbound_entries_keeps_bound_ones_and_marks_a_save() {
        let now = Instant::now();
        let mut s = store(8);
        s.load(
            vec![LoadedEntry {
                location: loc(r"C:\old.exe", 0),
                source_size: 4,
                target: 2,
                pixels: px(2, 1),
            }],
            now,
        );
        s.insert(key(1, 2), 4, px(2, 2), Some(loc(r"C:\a.exe", 0)), now);
        s.load(
            vec![LoadedEntry {
                location: loc(r"C:\bound.exe", 0),
                source_size: 4,
                target: 2,
                pixels: px(2, 3),
            }],
            now,
        );
        assert!(s.bind(key(2, 2), &loc(r"C:\bound.exe", 0), 4, now));
        let t = now + Duration::from_secs(9);
        s.drop_unbound(t);
        assert_eq!(s.len(), 2, "結び付けた項目は残る");
        assert!(s.get(key(1, 2)).is_some());
        assert!(s.get(key(2, 2)).is_some());
        assert_eq!(s.dirty_since(), Some(t));
        s.clear();
        assert!(s.is_empty());
        assert_eq!((s.pixel_bytes(), s.dirty_since()), (0, None));
        s.drop_unbound(t);
        assert_eq!(
            s.dirty_since(),
            None,
            "保存する項目がなければ、印を付けない"
        );
    }

    #[test]
    fn ui_12_8_save_is_due_five_minutes_after_the_first_change() {
        let now = Instant::now();
        let mut s = store(8);
        assert!(!s.save_due(now + SAVE_DELAY));
        s.insert(key(1, 2), 4, px(2, 1), Some(loc(r"C:\a.exe", 0)), now);
        s.insert(
            key(2, 2),
            4,
            px(2, 1),
            Some(loc(r"C:\b.exe", 0)),
            now + SAVE_DELAY,
        );
        assert!(!s.save_due(now + SAVE_DELAY - Duration::from_millis(1)));
        assert!(s.save_due(now + SAVE_DELAY));
        let _ = s.encode(usize::MAX);
        assert_eq!(s.dirty_since(), None);
        s.mark_changed(now);
        assert_eq!(s.dirty_since(), Some(now));
    }

    #[test]
    fn ui_12_8_load_respects_limits_skips_duplicates_and_keeps_order() {
        let now = Instant::now();
        let entry = |p: &str, fill| LoadedEntry {
            location: loc(p, 0),
            source_size: 4,
            target: 2,
            pixels: px(2, fill),
        };
        let mut s = store(3);
        s.insert(key(1, 2), 4, px(2, 9), Some(loc(r"C:\a.exe", 0)), now);
        let before = s.dirty_since();
        s.load(
            vec![
                entry(r"C:\a.exe", 1),
                entry(r"C:\b.exe", 2),
                entry(r"C:\c.exe", 3),
                entry(r"C:\d.exe", 4),
            ],
            now,
        );
        assert_eq!(s.len(), 3);
        assert_eq!(s.dirty_since(), before);
        assert!(s.bind(key(1, 2), &loc(r"C:\a.exe", 0), 4, now));
        assert_eq!(s.get(key(1, 2)), Some(&px(2, 9)[..]), "既存の項目を残す");
        assert!(s.bind(key(2, 2), &loc(r"C:\b.exe", 0), 4, now));
        assert!(
            !s.bind(key(4, 2), &loc(r"C:\d.exe", 0), 4, now),
            "上限を超えた分は使わない"
        );
        // 画素の上限で止まる。 既存の項目を、読んだ項目で押し出さない。 残りちょうどの大きさは入る。
        let mut b = IconStore::new(10, 48);
        b.insert(key(9, 2), 4, px(2, 9), None, now);
        b.load(
            vec![
                entry(r"C:\b.exe", 2),
                entry(r"C:\c.exe", 3),
                entry(r"C:\d.exe", 4),
            ],
            now,
        );
        assert_eq!((b.len(), b.pixel_bytes()), (3, 48));
        assert!(b.get(key(9, 2)).is_some());
        assert!(b.bind(key(1, 2), &loc(r"C:\b.exe", 0), 4, now));
        assert!(b.bind(key(2, 2), &loc(r"C:\c.exe", 0), 4, now));
    }

    fn sample() -> (IconStore, Vec<u8>) {
        let now = Instant::now();
        let mut s = store(8);
        s.insert(
            key(1, 2),
            4,
            px(2, 0x1122_3344),
            Some(loc(r"C:\a.exe", 3)),
            now,
        );
        s.insert(
            key(2, 1),
            2,
            px(1, 0xFF00_00FF),
            Some(loc(r"D:\b.dll", -5)),
            now,
        );
        s.insert(key(3, 2), 4, px(2, 7), None, now);
        let bytes = s.encode(usize::MAX);
        (s, bytes)
    }

    #[test]
    fn ui_12_8_encode_and_decode_round_trip_newest_first() {
        let (_, bytes) = sample();
        let got = decode(&bytes).unwrap();
        assert_eq!(got.len(), 2, "起動中の鍵だけの項目は保存しない");
        assert_eq!(got[0].location, loc(r"D:\b.dll", -5));
        assert_eq!((got[0].source_size, got[0].target), (2, 1));
        assert_eq!(got[0].pixels, px(1, 0xFF00_00FF));
        assert_eq!(got[1].location, loc(r"C:\a.exe", 3));
        assert_eq!(got[1].pixels, px(2, 0x1122_3344));
        // 空の表も、往復する。
        assert!(decode(&store(1).encode(usize::MAX)).unwrap().is_empty());
    }

    #[test]
    fn ui_12_8_encode_writes_only_what_fits_in_the_file_limit() {
        let (mut s, full) = sample();
        let first_item = 2 + 8 * 2 + 4 + 8 + 8 + 6 + 4;
        let limited = s.encode(32 + first_item);
        assert_eq!(decode(&limited).unwrap().len(), 1);
        let none = s.encode(32 + first_item - 1);
        assert!(decode(&none).unwrap().is_empty());
        assert!(full.len() > limited.len());
    }

    #[test]
    fn ui_12_11_broken_headers_are_rejected() {
        let (_, good) = sample();
        let mut b = good.clone();
        b[0] = b'X';
        assert_eq!(decode(&b), Err(DecodeError::BadMagic));
        let mut b = good.clone();
        b[8] = 2;
        assert_eq!(decode(&b), Err(DecodeError::BadHeaderCrc));
        fix_header_crc(&mut b);
        assert_eq!(decode(&b), Err(DecodeError::BadVersion));
        let mut b = good.clone();
        b.push(0);
        assert_eq!(decode(&b), Err(DecodeError::BadLength));
        let mut b = good.clone();
        let last = b.len() - 1;
        b[last] ^= 1;
        assert_eq!(decode(&b), Err(DecodeError::BadBodyCrc));
        let mut b = good.clone();
        b[16] = 5;
        fix_header_crc(&mut b);
        assert_eq!(decode(&b), Err(DecodeError::BadCount));
        for n in [0, 7, 31] {
            assert_eq!(decode(&good[..n]), Err(DecodeError::Truncated), "{n}");
        }
    }

    /// 1 項目の本体を作り、正しい先頭を付ける。
    fn one_item(path_len: u16, source: u16, target: u16, method: u8, pixels: usize) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&path_len.to_le_bytes());
        body.extend(std::iter::repeat_n(0x41u8, usize::from(path_len) * 2));
        body.extend_from_slice(&[0; 4 + 8 + 8]);
        body.extend_from_slice(&source.to_le_bytes());
        body.extend_from_slice(&target.to_le_bytes());
        body.extend_from_slice(&[method, 0]);
        body.extend(std::iter::repeat_n(0u8, pixels * 4));
        let mut out = Vec::new();
        out.extend_from_slice(b"FURLICO\0");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&body);
        fix_body_crc(&mut out);
        out
    }

    #[test]
    fn ui_12_11_item_values_out_of_range_are_rejected() {
        assert_eq!(decode(&one_item(1, 4, 2, 1, 4)).unwrap().len(), 1);
        assert_eq!(decode(&one_item(1024, 256, 1, 1, 1)).unwrap().len(), 1);
        for (bad, why) in [
            (one_item(0, 4, 2, 1, 4), "パスの長さ 0"),
            (one_item(1025, 4, 2, 1, 4), "パスの長さ 1025"),
            (one_item(1, 4, 0, 1, 0), "描く大きさ 0"),
            (one_item(1, 4, 257, 1, 0), "描く大きさ 257"),
            (one_item(1, 0, 2, 1, 4), "元の大きさ 0"),
            (one_item(1, 257, 2, 1, 4), "元の大きさ 257"),
            (one_item(1, 4, 2, 2, 4), "縮小の方法"),
        ] {
            assert_eq!(decode(&bad), Err(DecodeError::BadValue), "{why}");
        }
        assert_eq!(
            decode(&one_item(1, 4, 2, 1, 3)),
            Err(DecodeError::Truncated)
        );
    }
}
