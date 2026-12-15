//! スナップショットの符号化と復号（`index/6.4`〜`6.7`）。
//!
//! ファイルは、ヘッダー（48 バイト、リトル エンディアン）と、zstd のフレームで圧縮した本体からなる。
//! 本体は、ディレクトリ表（親の番号、名前）と項目（ディレクトリの番号、名前）の並びで、名前と階層だけを持つ。
//! 検索語と実行履歴は、符号化に渡さない（受け取る型が、`IndexData` だけである）。
//! 復号は、改ざんされ得る入力として、長さ、版、整合、宣言された大きさの上限、構造の順に検証する。

use super::cap::CapCounter;
use super::data::{AddResult, IndexData, NO_PARENT};
use super::flags::ItemFlags;
use crate::common::crc32::crc32;
use std::io::Read;
use std::sync::Arc;

/// マジック。
const MAGIC: &[u8; 4] = b"FSNP";
/// 形式の版。 形式を変えたら上げる（旧い版は使わずに作り直す）。
pub const FORMAT_VERSION: u16 = 2;
/// 並び: 1 = ディレクトリ表。
const LAYOUT_DIR_TABLE: u8 = 1;
/// 列の表の列 1: 項目の種類と属性（1 項目 1 バイト。 `index/9.3`）。 列を加えるときは、番号を足し、版を上げる。
const COLUMN_ITEM_FLAGS: u64 = 1;
/// 圧縮方式: 1 = zstd のフレーム。
const CODEC_ZSTD: u8 = 1;
/// ヘッダーの大きさ（バイト）。
pub const HEADER_LEN: usize = 48;

/// 復号の上限。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotLimits {
    /// 項目の数の上限。
    pub max_items: u64,
    /// ディレクトリの数の上限。
    pub max_dirs: u64,
    /// 名前の長さの上限（UTF-8 のバイト数）。
    pub max_name_bytes: u32,
    /// 圧縮前の本体の大きさの上限（宣言値。 超えるファイルは、展開しない）。
    pub max_raw: u64,
}

impl Default for SnapshotLimits {
    fn default() -> Self {
        Self {
            max_items: 1_000_000,
            max_dirs: 1_000_000,
            max_name_bytes: 1_024,
            max_raw: 256 * 1024 * 1024,
        }
    }
}

/// 復号に失敗した理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotError {
    /// 長さが足りない。
    Truncated,
    /// マジックが違う。
    BadMagic,
    /// 版、並び、圧縮方式が、対応していない。
    BadVersion,
    /// 定義の指紋が違う（定義が変わった。 警告しない）。
    FingerprintMismatch,
    /// 宣言された大きさが上限を超えた。
    TooLarge,
    /// 整合の値（CRC-32）が違う。
    BadChecksum,
    /// 構造が不正（理由は固定の文字列）。
    Malformed(&'static str),
}

// ---- 符号化 ----

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_name(out: &mut Vec<u8>, name: &str) {
    put_varint(out, name.len() as u64);
    out.extend_from_slice(name.as_bytes());
}

/// インデックスのデータを符号化する。 生存する項目だけを出力する（読み込み後の番号は詰まる）。
#[must_use]
pub fn encode(data: &IndexData, fingerprint: u64) -> Vec<u8> {
    seal(&encode_body(data), fingerprint)
}

/// 圧縮前の本体と、項目の数。 `encode_body` が共有ロックの中で作り、`seal` がロックの外で圧縮する。
#[derive(Debug)]
pub struct EncodedBody {
    raw: Vec<u8>,
    items: u64,
}

/// 本体（圧縮前のバイト列）を作る。 データの走査だけで、圧縮と CRC の計算は `seal` が行う
/// （共有ロックを持つ時間を短くする。 全体レビュー I6）。
#[must_use]
pub fn encode_body(data: &IndexData) -> EncodedBody {
    let dirs = data.dirs_parent_first();
    let mut remap = vec![u32::MAX; data.dir_slots()];
    for (new, &old) in dirs.iter().enumerate() {
        if let Some(slot) = remap.get_mut(old as usize) {
            *slot = new as u32;
        }
    }
    let mut raw: Vec<u8> = Vec::with_capacity(data.names().byte_len() + dirs.len() * 16 + 64);
    put_varint(&mut raw, dirs.len() as u64);
    let mut lossy_dirs: Vec<(u32, &[u16])> = Vec::new();
    for (new, &old) in dirs.iter().enumerate() {
        let parent = data
            .dir_parent(old)
            .and_then(|p| remap.get(p as usize).copied())
            .map_or(0, |p| u64::from(p) + 1);
        put_varint(&mut raw, parent);
        put_name(&mut raw, &data.dir_name(old));
        if let Some(e) = data.dir_exact(old) {
            lossy_dirs.push((new as u32, e));
        }
    }
    put_varint(&mut raw, data.live_items());
    let mut lossy_items: Vec<(u32, &[u16])> = Vec::new();
    for (new, id) in data.alive_items().enumerate() {
        let dir = data
            .item_dir(id)
            .and_then(|d| remap.get(d as usize).copied())
            .unwrap_or(0);
        put_varint(&mut raw, u64::from(dir));
        put_name(&mut raw, &data.item_name(id));
        if let Some(e) = data.item_exact(id) {
            lossy_items.push((new as u32, e));
        }
    }
    for table in [&lossy_dirs, &lossy_items] {
        put_varint(&mut raw, table.len() as u64);
        for (index, units) in table {
            put_varint(&mut raw, u64::from(*index));
            put_varint(&mut raw, units.len() as u64);
            for u in *units {
                raw.extend_from_slice(&u.to_le_bytes());
            }
        }
    }
    // 列の表（版 2）。 列 1 は、生存する項目の順（項目の並びと同じ）の印。
    put_varint(&mut raw, 1);
    put_varint(&mut raw, COLUMN_ITEM_FLAGS);
    put_varint(&mut raw, data.live_items());
    raw.extend(data.alive_items().map(|id| data.item_flags(id).bits()));
    EncodedBody {
        raw,
        items: data.live_items(),
    }
}

/// 本体を圧縮し、ヘッダーを付けて、ファイルの内容にする。 ロックを持たずに呼べる。
#[must_use]
pub fn seal(body: &EncodedBody, fingerprint: u64) -> Vec<u8> {
    let raw = &body.raw;
    let body_crc = crc32(raw);
    let compressed = ruzstd::encoding::compress_to_vec(
        raw.as_slice(),
        ruzstd::encoding::CompressionLevel::Fastest,
    );

    let mut out = Vec::with_capacity(HEADER_LEN + compressed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.push(LAYOUT_DIR_TABLE);
    out.push(CODEC_ZSTD);
    out.extend_from_slice(&body.items.to_le_bytes());
    out.extend_from_slice(&(raw.len() as u64).to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
    out.extend_from_slice(&body_crc.to_le_bytes());
    out.extend_from_slice(&fingerprint.to_le_bytes());
    let header_crc = crc32(&out);
    out.extend_from_slice(&header_crc.to_le_bytes());
    out.extend_from_slice(&compressed);
    out
}

// ---- 復号 ----

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Result<u64, SnapshotError> {
        let mut v = 0u64;
        for shift in (0..70).step_by(7) {
            let b = *self
                .bytes
                .get(self.pos)
                .ok_or(SnapshotError::Malformed("varint"))?;
            self.pos += 1;
            if shift == 63 && b > 1 {
                return Err(SnapshotError::Malformed("varint overflow"));
            }
            v |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(SnapshotError::Malformed("varint too long"))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], SnapshotError> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(SnapshotError::Malformed("length"))?;
        let s = self
            .bytes
            .get(self.pos..end)
            .ok_or(SnapshotError::Malformed("truncated body"))?;
        self.pos = end;
        Ok(s)
    }

    fn name(&mut self, limits: &SnapshotLimits) -> Result<&'a str, SnapshotError> {
        let len = self.varint()?;
        if len == 0 || len > u64::from(limits.max_name_bytes) {
            return Err(SnapshotError::Malformed("name length"));
        }
        let raw = self.take(len as usize)?;
        let s = std::str::from_utf8(raw).map_err(|_| SnapshotError::Malformed("name not utf-8"))?;
        if s.contains(['\0', '\\']) {
            return Err(SnapshotError::Malformed("name has nul or separator"));
        }
        Ok(s)
    }
}

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn le_u64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// 復号して、データを作る。 `path_target` が真なら、ディレクトリのパスの領域を作る。
/// 返すデータは、上限のない私的な計数を持つ（差し替えのとき、呼び出し側が `rebind` する）。
///
/// # Errors
/// 検証の失敗は、[`SnapshotError`] の種類で返す（異常終了しない）。
pub fn decode(
    bytes: &[u8],
    expect_fingerprint: u64,
    limits: &SnapshotLimits,
    path_target: bool,
) -> Result<IndexData, SnapshotError> {
    use SnapshotError::{
        BadChecksum, BadMagic, BadVersion, FingerprintMismatch, Malformed, TooLarge, Truncated,
    };
    if bytes.len() < HEADER_LEN {
        return Err(Truncated);
    }
    if bytes.get(..4) != Some(MAGIC.as_slice()) {
        return Err(BadMagic);
    }
    let version = le_u16(bytes, 4).ok_or(Truncated)?;
    let layout = *bytes.get(6).ok_or(Truncated)?;
    let codec = *bytes.get(7).ok_or(Truncated)?;
    if version != FORMAT_VERSION || layout != LAYOUT_DIR_TABLE || codec != CODEC_ZSTD {
        return Err(BadVersion);
    }
    let header_crc = le_u32(bytes, 44).ok_or(Truncated)?;
    if crc32(bytes.get(..44).ok_or(Truncated)?) != header_crc {
        return Err(BadChecksum);
    }
    let items = le_u64(bytes, 8).ok_or(Truncated)?;
    let raw_len = le_u64(bytes, 16).ok_or(Truncated)?;
    let comp_len = le_u64(bytes, 24).ok_or(Truncated)?;
    let body_crc = le_u32(bytes, 32).ok_or(Truncated)?;
    let fingerprint = le_u64(bytes, 36).ok_or(Truncated)?;
    if items > limits.max_items || raw_len > limits.max_raw {
        return Err(TooLarge);
    }
    let payload = bytes.get(HEADER_LEN..).ok_or(Truncated)?;
    match (payload.len() as u64).cmp(&comp_len) {
        std::cmp::Ordering::Less => return Err(Truncated),
        std::cmp::Ordering::Greater => return Err(Malformed("trailing bytes")),
        std::cmp::Ordering::Equal => {}
    }
    if fingerprint != expect_fingerprint {
        return Err(FingerprintMismatch);
    }
    // 展開は、宣言された大きさ + 1 バイトで打ち切り、ちょうど一致することを確認する（展開爆弾の対策）。
    // 窓の上限は、宣言した本体の大きさ（窓が本体より大きくても、利点がない）。 宣言値は信用しないため、
    // 先の確保は `PREALLOC_MAX` までにして、残りは展開に応じて伸ばす（細工した小さなファイルで、大きく確保させない）。
    let window = raw_len.clamp(MIN_WINDOW, MAX_WINDOW);
    let mut decoder = ruzstd::decoding::StreamingDecoder::new_with_max_window_size(payload, window)
        .map_err(|_| Malformed("zstd header"))?;
    let mut raw = Vec::with_capacity((raw_len as usize).min(PREALLOC_MAX));
    (&mut decoder)
        .take(raw_len + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Malformed("zstd body"))?;
    drop(decoder);
    if raw.len() as u64 != raw_len {
        return Err(Malformed("raw length"));
    }
    if crc32(&raw) != body_crc {
        return Err(BadChecksum);
    }
    parse_body(&raw, items, limits, path_target)
}

/// 展開の前に確保する大きさの上限（バイト）。
const PREALLOC_MAX: usize = 16 * 1024 * 1024;
/// 展開の窓の上限の範囲（バイト）。 上限は、ruzstd の既定（128 MiB）と同じ。
const MIN_WINDOW: u64 = 1024 * 1024;
const MAX_WINDOW: u64 = 128 * 1024 * 1024;
/// ディレクトリ 1 件と項目 1 件の、本体での最小のバイト数（番号の varint と名前の長さの varint）。
const MIN_ENTRY_BYTES: u64 = 2;

/// ファイル名またはディレクトリ名（ドライブの根を除く）として有効か。 `.`、`..`、制御文字、Windows が名前に許さない文字
/// （`/ : * ? " < > |`）を拒否する。 細工したファイルが、パスの解釈を変えることを防ぐ（全体レビュー I8）。
fn valid_component(name: &str) -> bool {
    name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

/// 根のディレクトリの名前として有効か（`<ASCII 英字>:`。 ネットワーク パスは、索引に入れない）。 細工したファイルが、UNC 類似の
/// パスやパスの移動（`..`）を作ることを防ぐ（全体レビュー IDX-07）。
fn valid_root(name: &str) -> bool {
    matches!(name.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

/// 列の表を読む。 版 2 は、列 1（項目の種類と属性）を必ず持つ。 未知の列、重複、長さの不一致、予約ビットは不正。
fn read_columns(
    r: &mut Reader<'_>,
    data: &mut IndexData,
    item_names: &[(u32, &str)],
) -> Result<(), SnapshotError> {
    use SnapshotError::Malformed;
    let count = r.varint()?;
    let mut has_flags = false;
    for _ in 0..count {
        let column = r.varint()?;
        let len = r.varint()?;
        let bytes = r.take(usize::try_from(len).map_err(|_| Malformed("column length"))?)?;
        match column {
            COLUMN_ITEM_FLAGS if !has_flags => {
                if bytes.len() != item_names.len() {
                    return Err(Malformed("flags column length"));
                }
                for (&(id, _), &b) in item_names.iter().zip(bytes) {
                    let flags = ItemFlags::from_bits(b).ok_or(Malformed("reserved flag bits"))?;
                    data.set_item_flags(id, flags);
                }
                has_flags = true;
            }
            COLUMN_ITEM_FLAGS => return Err(Malformed("duplicate column")),
            _ => return Err(Malformed("unknown column")),
        }
    }
    if !has_flags {
        return Err(Malformed("missing flags column"));
    }
    Ok(())
}

fn parse_body(
    raw: &[u8],
    items: u64,
    limits: &SnapshotLimits,
    path_target: bool,
) -> Result<IndexData, SnapshotError> {
    use SnapshotError::Malformed;
    let mut r = Reader { bytes: raw, pos: 0 };
    let dir_count = r.varint()?;
    if dir_count > limits.max_dirs {
        return Err(SnapshotError::TooLarge);
    }
    // 宣言された件数が、残りのバイト数で表せる件数を超えるなら、確保の前に拒否する（細工したファイルへの対策）。
    let remaining = (raw.len() - r.pos) as u64;
    if dir_count
        .saturating_add(items)
        .saturating_mul(MIN_ENTRY_BYTES)
        > remaining
    {
        return Err(Malformed("counts exceed the body"));
    }
    let mut data = IndexData::with_capacity(
        Arc::new(CapCounter::new(u64::MAX)),
        path_target,
        items as usize,
        dir_count as usize,
    );
    // ディレクトリ: 親は、自分より前（親の番号 + 1。 0 は根）。 同じ親の下の同名は、重複である。
    let mut dir_ids: Vec<u32> = Vec::with_capacity(dir_count as usize);
    let mut dir_names: Vec<&str> = Vec::with_capacity(dir_count as usize);
    for index in 0..dir_count {
        let parent_plus = r.varint()?;
        let parent = if parent_plus == 0 {
            NO_PARENT
        } else {
            let p = parent_plus - 1;
            if p >= index {
                return Err(Malformed("parent index"));
            }
            *dir_ids.get(p as usize).ok_or(Malformed("parent index"))?
        };
        let name = r.name(limits)?;
        if parent == NO_PARENT {
            if !valid_root(name) {
                return Err(Malformed("invalid root name"));
            }
        } else if !valid_component(name) {
            return Err(Malformed("invalid directory name"));
        }
        if data
            .find_child_dir(parent, name.to_ascii_lowercase().as_bytes())
            .is_some()
        {
            return Err(Malformed("duplicate directory"));
        }
        let id = data
            .add_dir(parent, name, None)
            .ok_or(Malformed("directory capacity"))?;
        dir_ids.push(id);
        dir_names.push(name);
    }
    let item_count = r.varint()?;
    if item_count != items {
        return Err(Malformed("item count"));
    }
    let mut item_names: Vec<(u32, &str)> = Vec::with_capacity(item_count as usize);
    for _ in 0..item_count {
        let dir_index = r.varint()?;
        let dir = *dir_ids
            .get(dir_index as usize)
            .ok_or(Malformed("directory index"))?;
        let name = r.name(limits)?;
        if !valid_component(name) {
            return Err(Malformed("invalid item name"));
        }
        match data.add_item(dir, name, None, ItemFlags::default()) {
            AddResult::Added(id) => item_names.push((id, name)),
            AddResult::Exists(_) => return Err(Malformed("duplicate item")),
            AddResult::CapReached => return Err(Malformed("item capacity")),
        }
    }
    // 側表: 孤立したサロゲートを含む名前の、元の UTF-16。 置換した名前と一致しなければ不正。
    let mut lossy_dirs: Vec<(u32, Box<[u16]>)> = Vec::new();
    let mut lossy_items: Vec<(u32, Box<[u16]>)> = Vec::new();
    for (is_dir, out) in [(true, &mut lossy_dirs), (false, &mut lossy_items)] {
        let count = r.varint()?;
        let mut previous: Option<u64> = None;
        for _ in 0..count {
            let index = r.varint()?;
            if previous.is_some_and(|p| index <= p) {
                return Err(Malformed("side table order"));
            }
            previous = Some(index);
            let units = r.varint()?;
            if units == 0 || units > u64::from(limits.max_name_bytes) {
                return Err(Malformed("side table length"));
            }
            let bytes = r.take(units as usize * 2)?;
            let utf16: Box<[u16]> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let (id, name) = if is_dir {
                let n = *dir_names
                    .get(index as usize)
                    .ok_or(Malformed("side table index"))?;
                (
                    *dir_ids
                        .get(index as usize)
                        .ok_or(Malformed("side table index"))?,
                    n,
                )
            } else {
                *item_names
                    .get(index as usize)
                    .ok_or(Malformed("side table index"))?
            };
            if String::from_utf16_lossy(&utf16) != name {
                return Err(Malformed("side table mismatch"));
            }
            out.push((id, utf16));
        }
    }
    read_columns(&mut r, &mut data, &item_names)?;
    if r.pos != raw.len() {
        return Err(Malformed("trailing body"));
    }
    data.set_lossy(lossy_dirs, lossy_items);
    data.shrink_to_fit();
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::data::split_path;

    fn data(path_target: bool) -> IndexData {
        IndexData::new(Arc::new(CapCounter::new(u64::MAX)), path_target)
    }

    fn add(d: &mut IndexData, path: &str) -> u32 {
        let (dir, name) = split_path(path).unwrap();
        let dir_id = d.ensure_dir(dir, None).unwrap();
        let AddResult::Added(id) = d.add_plain_item(dir_id, name, None) else {
            panic!("{path}")
        };
        id
    }

    fn paths(d: &IndexData) -> std::collections::BTreeSet<String> {
        d.alive_items()
            .filter_map(|i| d.item_full_path(i))
            .collect()
    }

    fn sample() -> IndexData {
        let mut d = data(false);
        for i in 0..40 {
            add(
                &mut d,
                &format!("C:\\Users\\Name{}\\Docs\\File{i}.TXT", i % 4),
            );
        }
        add(&mut d, "D:\\x\\y.bin");
        d
    }

    fn limits() -> SnapshotLimits {
        SnapshotLimits::default()
    }

    /// ヘッダーの整合の値を作り直す（試験で、ヘッダーの項目だけを書き換えるため）。
    fn fix_header_crc(bytes: &mut [u8]) {
        let c = crc32(&bytes[..44]);
        bytes[44..48].copy_from_slice(&c.to_le_bytes());
    }

    fn wrap_body(raw: &[u8], items: u64) -> Vec<u8> {
        let comp =
            ruzstd::encoding::compress_to_vec(raw, ruzstd::encoding::CompressionLevel::Fastest);
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&[LAYOUT_DIR_TABLE, CODEC_ZSTD]);
        out.extend_from_slice(&items.to_le_bytes());
        out.extend_from_slice(&(raw.len() as u64).to_le_bytes());
        out.extend_from_slice(&(comp.len() as u64).to_le_bytes());
        out.extend_from_slice(&crc32(raw).to_le_bytes());
        out.extend_from_slice(&7u64.to_le_bytes());
        let c = crc32(&out);
        out.extend_from_slice(&c.to_le_bytes());
        out.extend_from_slice(&comp);
        out
    }

    fn body(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut v = Vec::new();
        f(&mut v);
        v
    }

    #[test]
    fn index_6_3_round_trip_keeps_names_spelling_and_hierarchy() {
        let d = sample();
        let bytes = encode(&d, 42);
        let back = decode(&bytes, 42, &limits(), false).unwrap();
        assert_eq!(paths(&d), paths(&back));
        assert_eq!(back.live_items(), 41);
        assert!(
            back.find_item_by_path("c:\\users\\name1\\docs\\file1.txt")
                .is_some()
        );
    }

    #[test]
    fn index_6_3_round_trip_of_a_body_larger_than_the_minimum_decompression_window() {
        // 本体が 1 MiB を超えても、窓の上限（宣言した本体の大きさ）で、自分が書いたファイルを復元できる。
        let mut d = data(false);
        for i in 0..40_000 {
            add(
                &mut d,
                &format!("C:\\r\\d{}\\file_with_a_long_name_{i:08}.txt", i % 50),
            );
        }
        let bytes = encode(&d, 9);
        let raw_len = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        assert!(raw_len > 1024 * 1024, "{raw_len}");
        let back = decode(&bytes, 9, &limits(), false).unwrap();
        assert_eq!(back.live_items(), 40_000);
    }

    #[test]
    fn index_6_3_round_trip_of_an_empty_index_and_with_path_target() {
        let d = data(false);
        let back = decode(&encode(&d, 1), 1, &limits(), false).unwrap();
        assert_eq!((back.live_items(), back.live_dirs()), (0, 0));
        let mut p = data(true);
        add(&mut p, "C:\\a\\b.txt");
        let back = decode(&encode(&p, 1), 1, &limits(), true).unwrap();
        assert!(back.has_dir_paths());
        let dir = back.find_dir("C:\\a").unwrap();
        assert_eq!(back.dir_paths().unwrap().original(dir), "C:\\a");
    }

    #[test]
    fn index_6_3_deleted_items_are_not_written_and_numbers_are_packed() {
        let mut d = sample();
        let victim = d
            .find_item_by_path("C:\\Users\\Name0\\Docs\\File0.TXT")
            .unwrap();
        d.remove_item(victim);
        let sub = d.find_dir("C:\\Users\\Name1").unwrap();
        d.remove_dir_tree(sub);
        let back = decode(&encode(&d, 5), 5, &limits(), false).unwrap();
        assert_eq!(paths(&d), paths(&back));
        assert_eq!(back.item_slots() as u64, back.live_items());
    }

    #[test]
    fn index_6_3_lone_surrogate_names_survive_in_items_and_directories() {
        let mut d = data(false);
        let units: Vec<u16> = vec![0x61, 0xD800, 0x62];
        let dir = d
            .ensure_dir("C:\\x\\d\u{FFFD}", Some(&[0x64, 0xDC00][..]))
            .unwrap();
        d.add_plain_item(dir, "a\u{FFFD}b", Some(&units));
        d.add_plain_item(dir, "normal", None);
        // 側表に 2 件以上（番号の昇順）並ぶ場合も、復元できる。
        let units2: Vec<u16> = vec![0x63, 0xDC00];
        d.add_plain_item(dir, "c\u{FFFD}", Some(&units2));
        let back = decode(&encode(&d, 9), 9, &limits(), false).unwrap();
        let exact: Vec<&[u16]> = back
            .alive_items()
            .filter_map(|i| back.item_exact(i))
            .collect();
        assert_eq!(exact, vec![&units[..], &units2[..]]);
        let bdir = back.find_dir("C:\\x\\d\u{FFFD}").unwrap();
        assert_eq!(back.dir_exact(bdir), Some(&[0x64u16, 0xDC00][..]));
    }

    #[test]
    fn index_6_4_a_different_fingerprint_is_reported_separately() {
        let bytes = encode(&sample(), 1);
        assert_eq!(
            decode(&bytes, 2, &limits(), false).unwrap_err(),
            SnapshotError::FingerprintMismatch
        );
    }

    #[test]
    fn index_6_5_wrong_magic_version_layout_and_codec_are_rejected() {
        let bytes = encode(&sample(), 1);
        let mut m = bytes.clone();
        m[0] = b'X';
        assert_eq!(
            decode(&m, 1, &limits(), false).unwrap_err(),
            SnapshotError::BadMagic
        );
        // 版 1（種類と属性の列がない、古い Furler の形式）と、未知の版 3 は、使わない（`index/6.5`、`9.3`）。
        for (at, v) in [(4usize, 1u8), (4, 3), (6, 2), (7, 2)] {
            let mut m = bytes.clone();
            m[at] = v;
            fix_header_crc(&mut m);
            assert_eq!(
                decode(&m, 1, &limits(), false).unwrap_err(),
                SnapshotError::BadVersion,
                "{at}"
            );
        }
        assert_eq!(
            decode(&bytes[..10], 1, &limits(), false).unwrap_err(),
            SnapshotError::Truncated
        );
        assert_eq!(
            decode(&[], 1, &limits(), false).unwrap_err(),
            SnapshotError::Truncated
        );
    }

    #[test]
    fn index_6_5_every_single_bit_flip_and_every_truncation_is_rejected_or_harmless() {
        let d = sample();
        let bytes = encode(&d, 77);
        let original = paths(&d);
        let mut accepted_unchanged = 0;
        for i in 0..bytes.len() {
            for bit in 0..8 {
                let mut m = bytes.clone();
                m[i] ^= 1 << bit;
                match decode(&m, 77, &limits(), false) {
                    Err(_) => {}
                    Ok(back) => {
                        // 検証を通った場合は、元と同じ内容でなければならない（すり抜け 0 件）。
                        assert_eq!(
                            paths(&back),
                            original,
                            "byte {i} bit {bit} changed the content"
                        );
                        accepted_unchanged += 1;
                    }
                }
            }
        }
        for len in 0..bytes.len() {
            assert!(
                decode(&bytes[..len], 77, &limits(), false).is_err(),
                "truncated at {len}"
            );
        }
        // 圧縮したフレームの、値に影響しないビットだけが、変更を通す。 内容は、変わらない。
        assert!(
            accepted_unchanged < bytes.len() * 8 / 4,
            "{accepted_unchanged}"
        );
    }

    #[test]
    fn index_6_5_declared_size_over_the_limit_is_rejected_without_decompressing() {
        let mut bytes = encode(&sample(), 1);
        bytes[16..24].copy_from_slice(&(limits().max_raw + 1).to_le_bytes());
        fix_header_crc(&mut bytes);
        assert_eq!(
            decode(&bytes, 1, &limits(), false).unwrap_err(),
            SnapshotError::TooLarge
        );
        let mut bytes = encode(&sample(), 1);
        bytes[8..16].copy_from_slice(&(limits().max_items + 1).to_le_bytes());
        fix_header_crc(&mut bytes);
        assert_eq!(
            decode(&bytes, 1, &limits(), false).unwrap_err(),
            SnapshotError::TooLarge
        );
    }

    #[test]
    fn index_6_5_declared_counts_larger_than_the_body_are_rejected_before_allocating() {
        // 本体は数バイトで、宣言は 100 万ディレクトリ + 100 万項目（レビューの I7）。
        let l = limits();
        let b = body(|v| put_varint(v, l.max_dirs));
        let bytes = wrap_body(&b, l.max_items);
        assert_eq!(
            decode(&bytes, 7, &l, false).unwrap_err(),
            SnapshotError::Malformed("counts exceed the body")
        );
    }

    #[test]
    fn index_6_5_decompression_stops_at_the_declared_size() {
        // 宣言は 100 バイト、実際の展開結果は 5 MiB（展開爆弾）。
        let big = vec![0u8; 5 * 1024 * 1024];
        let comp = ruzstd::encoding::compress_to_vec(
            big.as_slice(),
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&[LAYOUT_DIR_TABLE, CODEC_ZSTD]);
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&100u64.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u64).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&7u64.to_le_bytes());
        let c = crc32(&out);
        out.extend_from_slice(&c.to_le_bytes());
        out.extend_from_slice(&comp);
        assert_eq!(
            decode(&out, 7, &limits(), false).unwrap_err(),
            SnapshotError::Malformed("raw length")
        );
    }

    /// 項目とディレクトリの名前に、`.`、`..`、Windows が許さない文字、制御文字があるファイルは拒否する（全体レビュー I8）。
    #[test]
    fn index_6_5_names_that_change_the_meaning_of_a_path_are_rejected() {
        let name = |v: &mut Vec<u8>, s: &[u8]| {
            put_varint(v, s.len() as u64);
            v.extend_from_slice(s);
        };
        for bad in [&b".."[..], b".", b"a:b", b"a*", b"a?b", b"a|b", b"a\x01b"] {
            let b = body(|v| {
                put_varint(v, 1); // ディレクトリ 1 件（根）
                put_varint(v, 0);
                name(v, b"C:");
                put_varint(v, 1); // 項目 1 件
                put_varint(v, 0);
                name(v, bad);
                put_varint(v, 0);
                put_varint(v, 0);
            });
            assert_eq!(
                decode(&wrap_body(&b, 1), 7, &limits(), false).unwrap_err(),
                SnapshotError::Malformed("invalid item name"),
                "{bad:?}"
            );
        }
    }

    /// 根のディレクトリの名前は、ドライブ（`C:`）だけを受け付ける（細工した名前で、UNC 類似のパスや `..` を作れない。
    /// 全体レビュー IDX-07）。
    #[test]
    fn index_6_5_a_root_directory_name_must_be_a_drive() {
        let name = |v: &mut Vec<u8>, s: &[u8]| {
            put_varint(v, s.len() as u64);
            v.extend_from_slice(s);
        };
        let with_root = |root: &[u8]| {
            body(|v| {
                put_varint(v, 1); // ディレクトリ 1 件（根）
                put_varint(v, 0);
                name(v, root);
                put_varint(v, 1); // 項目 1 件
                put_varint(v, 0);
                name(v, b"p.exe");
                put_varint(v, 0);
                put_varint(v, 0);
            })
        };
        for bad in [
            &b"//evil/share"[..],
            b"..",
            b".",
            b"C",
            b"CC:",
            b"1:",
            b":",
            b"C\x01",
        ] {
            assert_eq!(
                decode(&wrap_body(&with_root(bad), 1), 7, &limits(), false).unwrap_err(),
                SnapshotError::Malformed("invalid root name"),
                "{bad:?}"
            );
        }
        for good in [&b"C:"[..], b"z:", b"D:"] {
            // 根の名前の検査だけを通ればよい（本体の残りの形は、この試験の対象でない）。
            assert_ne!(
                decode(&wrap_body(&with_root(good), 1), 7, &limits(), false).err(),
                Some(SnapshotError::Malformed("invalid root name")),
                "{good:?}"
            );
        }
    }

    #[test]
    fn index_6_5_structural_violations_are_rejected_with_a_kind() {
        let name = |v: &mut Vec<u8>, s: &[u8]| {
            put_varint(v, s.len() as u64);
            v.extend_from_slice(s);
        };
        let l = limits();
        // 親の番号が自分以上。
        let b = body(|v| {
            put_varint(v, 1);
            put_varint(v, 2);
            name(v, b"C:");
            put_varint(v, 0);
            put_varint(v, 0);
            put_varint(v, 0);
        });
        assert_eq!(
            decode(&wrap_body(&b, 0), 7, &l, false).unwrap_err(),
            SnapshotError::Malformed("parent index")
        );
        // 項目のディレクトリの番号が範囲外。
        let b = body(|v| {
            put_varint(v, 1);
            put_varint(v, 0);
            name(v, b"C:");
            put_varint(v, 1);
            put_varint(v, 5);
            name(v, b"f");
            put_varint(v, 0);
            put_varint(v, 0);
        });
        assert_eq!(
            decode(&wrap_body(&b, 1), 7, &l, false).unwrap_err(),
            SnapshotError::Malformed("directory index")
        );
        // 名前に NUL、区切り、UTF-8 でないバイト、空、長すぎ。
        for (bad, why) in [
            (b"a\0b".to_vec(), "name has nul or separator"),
            (b"a\\b".to_vec(), "name has nul or separator"),
            (vec![0xFF, 0xFE], "name not utf-8"),
            (Vec::new(), "name length"),
            (vec![b'x'; 1025], "name length"),
        ] {
            let b = body(|v| {
                put_varint(v, 1);
                put_varint(v, 0);
                name(v, &bad);
                put_varint(v, 0);
                put_varint(v, 0);
                put_varint(v, 0);
            });
            assert_eq!(
                decode(&wrap_body(&b, 0), 7, &l, false).unwrap_err(),
                SnapshotError::Malformed(why)
            );
        }
        // 項目数が、ヘッダーと一致しない（宣言の件数を表せる大きさの本体で）。
        let b = body(|v| {
            for _ in 0..8 {
                put_varint(v, 0);
            }
        });
        assert_eq!(
            decode(&wrap_body(&b, 3), 7, &l, false).unwrap_err(),
            SnapshotError::Malformed("item count")
        );
        // 同じ名前の重複（大文字小文字の違いを含む）。
        let b = body(|v| {
            put_varint(v, 1);
            put_varint(v, 0);
            name(v, b"C:");
            put_varint(v, 2);
            put_varint(v, 0);
            name(v, b"F");
            put_varint(v, 0);
            name(v, b"f");
            put_varint(v, 0);
            put_varint(v, 0);
        });
        assert_eq!(
            decode(&wrap_body(&b, 2), 7, &l, false).unwrap_err(),
            SnapshotError::Malformed("duplicate item")
        );
        // 側表が、名前と一致しない。 末尾に余りがある。
        let b = body(|v| {
            put_varint(v, 1);
            put_varint(v, 0);
            name(v, b"C:");
            put_varint(v, 1);
            put_varint(v, 0);
            name(v, "x\u{FFFD}".as_bytes());
            put_varint(v, 0);
            put_varint(v, 1);
            put_varint(v, 0);
            put_varint(v, 2);
            for u in [0x79u16, 0xD800] {
                v.extend_from_slice(&u.to_le_bytes());
            }
        });
        assert_eq!(
            decode(&wrap_body(&b, 1), 7, &l, false).unwrap_err(),
            SnapshotError::Malformed("side table mismatch")
        );
        let mut ok = body(|v| {
            put_varint(v, 0);
            put_varint(v, 0);
            put_varint(v, 0);
            put_varint(v, 0);
            // 列の表: 1 列、列 1、長さ 0。
            put_varint(v, 1);
            put_varint(v, 1);
            put_varint(v, 0);
        });
        assert!(decode(&wrap_body(&ok, 0), 7, &l, false).is_ok());
        ok.push(0);
        assert_eq!(
            decode(&wrap_body(&ok, 0), 7, &l, false).unwrap_err(),
            SnapshotError::Malformed("trailing body")
        );
    }

    #[test]
    fn index_6_6_compressed_size_is_at_most_a_fifth_of_flat_absolute_paths() {
        let mut d = data(false);
        let mut flat = 0usize;
        for i in 0..60_000 {
            let p = format!(
                "C:\\Program Files\\Vendor{}\\Product {}\\Resources\\Locale{}\\strings_{i}.dat",
                i % 37,
                i % 211,
                i % 13
            );
            flat += p.len();
            add(&mut d, &p);
        }
        let bytes = encode(&d, 3);
        assert!(
            bytes.len() * 5 <= flat,
            "{} bytes vs flat {flat}",
            bytes.len()
        );
        let back = decode(&bytes, 3, &limits(), false).unwrap();
        assert_eq!(back.live_items(), 60_000);
    }

    /// 実測（`cargo test --release -p furler-core --lib measure_snapshot -- --ignored --nocapture`）。
    /// 50 万項目、5 万ディレクトリの保存（`encode`）と復元（`decode`）の時間を測る（全体レビュー I16〜I18）。
    #[test]
    #[ignore = "実測用。 通常の試験に含めない"]
    #[allow(clippy::print_stderr)] // 実測の結果を、標準エラーに出す
    fn measure_snapshot_on_500k_items() {
        use std::time::Instant;
        let mut d = data(false);
        for dir_n in 0..50_000u32 {
            let path = format!("C:\\r\\a{}\\b{}\\c{dir_n}", dir_n % 20, dir_n % 500);
            let dir = d.ensure_dir(&path, None).unwrap();
            for i in 0..10 {
                d.add_plain_item(
                    dir,
                    &format!("file_{dir_n}_{i}_{}.txt", (dir_n * 7 + i) % 97),
                    None,
                );
            }
        }
        let t = Instant::now();
        let bytes = encode(&d, 5);
        eprintln!("encode: {:?} ({} bytes)", t.elapsed(), bytes.len());
        let t = Instant::now();
        let back = decode(&bytes, 5, &limits(), false).unwrap();
        eprintln!("decode: {:?} ({} items)", t.elapsed(), back.live_items());
    }

    #[test]
    fn index_6_5_varint_accepts_the_full_u64_range_and_rejects_overflow() {
        for v in [0, 127, 128, 1 << 63, u64::MAX] {
            let b = body(|out| put_varint(out, v));
            assert_eq!(Reader { bytes: &b, pos: 0 }.varint(), Ok(v), "{v}");
        }
        // 10 バイト目は、0 と 1 だけが u64 に収まる。
        let tenth = |last: u8| {
            let mut b = vec![0x80u8; 9];
            b.push(last);
            Reader { bytes: &b, pos: 0 }.varint()
        };
        assert_eq!(tenth(0), Ok(0));
        assert_eq!(tenth(2), Err(SnapshotError::Malformed("varint overflow")));
    }

    #[test]
    fn index_6_5_a_name_of_exactly_the_maximum_length_is_accepted() {
        let l = SnapshotLimits {
            max_name_bytes: 4,
            ..limits()
        };
        let read = |s: &[u8]| {
            let b = body(|v| {
                put_varint(v, s.len() as u64);
                v.extend_from_slice(s);
            });
            Reader { bytes: &b, pos: 0 }.name(&l).map(str::to_string)
        };
        assert_eq!(read(b"abcd"), Ok("abcd".to_string()));
        assert_eq!(read(b"abcde"), Err(SnapshotError::Malformed("name length")));
    }

    /// ヘッダーだけ（48 バイト）で、本体の大きさが 0 のファイルは、長さの不足ではなく、圧縮の形式の誤りとして拒否する。
    #[test]
    fn index_6_5_a_header_with_an_empty_body_is_rejected_as_malformed() {
        let mut bytes = wrap_body(&[], 0);
        bytes.truncate(HEADER_LEN);
        bytes[24..32].copy_from_slice(&0u64.to_le_bytes());
        fix_header_crc(&mut bytes);
        assert_eq!(
            decode(&bytes, 7, &limits(), false).unwrap_err(),
            SnapshotError::Malformed("zstd header")
        );
    }

    #[test]
    fn index_6_5_declared_sizes_equal_to_the_limits_are_accepted() {
        let d = sample();
        let bytes = encode(&d, 1);
        let raw_len = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let exact = SnapshotLimits {
            max_items: d.live_items(),
            max_raw: raw_len,
            ..limits()
        };
        assert_eq!(decode(&bytes, 1, &exact, false).unwrap().live_items(), 41);
    }

    /// 件数の事前の確認は、ディレクトリの数の後ろに残るバイト数と比べる。 ちょうど表せる件数は、確認を通す。
    #[test]
    fn index_6_5_declared_counts_are_checked_against_the_bytes_after_the_directory_count() {
        // ディレクトリ 0 件、項目 1 件（最小 2 バイト）に対して、残りは 1 バイト。
        assert_eq!(
            decode(&wrap_body(&[0, 0], 1), 7, &limits(), false).unwrap_err(),
            SnapshotError::Malformed("counts exceed the body")
        );
        // ディレクトリ 1 件（最小 2 バイト）に対して、残りは 2 バイト。 確認を通り、名前の検証で拒否する。
        assert_eq!(
            decode(&wrap_body(&[1, 0, 0], 0), 7, &limits(), false).unwrap_err(),
            SnapshotError::Malformed("name length")
        );
    }

    #[test]
    fn index_6_5_side_table_lengths_are_checked_against_the_name_limit() {
        let l = SnapshotLimits {
            max_name_bytes: 4,
            ..limits()
        };
        // (側表の UTF-16 の単位数, 期待する拒否の理由)。 上限ちょうどは長さの確認を通り、内容の照合で拒否する。
        for (units, why) in [
            (0u64, "side table length"),
            (4, "side table mismatch"),
            (5, "side table length"),
        ] {
            let b = body(|v| {
                put_varint(v, 1);
                put_varint(v, 0);
                put_name(v, "C:");
                put_varint(v, 1);
                put_varint(v, 0);
                put_name(v, "x\u{FFFD}");
                put_varint(v, 0);
                put_varint(v, 1);
                put_varint(v, 0);
                put_varint(v, units);
                v.extend(std::iter::repeat_n(0x41, units as usize * 2));
            });
            assert_eq!(
                decode(&wrap_body(&b, 1), 7, &l, false).unwrap_err(),
                SnapshotError::Malformed(why),
                "{units}"
            );
        }
    }

    /// 宣言した本体の大きさまでの窓は、1 MiB（窓の下限）を超えても受け付ける。
    /// 自作のフレーム（窓 2 MiB、128 KiB の RLE ブロック 16 個で 2 MiB の 0）で確かめる。
    #[test]
    fn index_6_5_a_frame_window_up_to_the_declared_body_size_is_accepted() {
        const BLOCK: u32 = 128 * 1024;
        const BLOCKS: u32 = 16;
        // マジック、フレームのヘッダー（単一セグメントでない、大きさの欄なし）、窓の記述子（2^(10+11) = 2 MiB）。
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x00, 11 << 3];
        for i in 0..BLOCKS {
            let last = u32::from(i + 1 == BLOCKS);
            // ブロックのヘッダー: 最後の印、種別（1 = RLE）、大きさ。 内容は、繰り返す 1 バイト。
            let header = (BLOCK << 3) | (1 << 1) | last;
            frame.extend_from_slice(&header.to_le_bytes()[..3]);
            frame.push(0);
        }
        let raw_len = u64::from(BLOCK * BLOCKS);
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&[LAYOUT_DIR_TABLE, CODEC_ZSTD]);
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&raw_len.to_le_bytes());
        out.extend_from_slice(&(frame.len() as u64).to_le_bytes());
        out.extend_from_slice(&crc32(&vec![0u8; raw_len as usize]).to_le_bytes());
        out.extend_from_slice(&7u64.to_le_bytes());
        let c = crc32(&out);
        out.extend_from_slice(&c.to_le_bytes());
        out.extend_from_slice(&frame);
        // 展開と整合の確認を通り、本体の構造（0 件の後ろに、列の表がない）で拒否する。
        assert_eq!(
            decode(&out, 7, &limits(), false).unwrap_err(),
            SnapshotError::Malformed("missing flags column")
        );
    }

    #[test]
    fn index_9_3_item_flags_round_trip_through_the_snapshot() {
        use crate::index::event::{Attrs, EntryKind};
        let mut d = data(false);
        let dir = d.ensure_dir("C:\\r", None).unwrap();
        let link_dir = ItemFlags::from_entry(
            EntryKind::Dir,
            Attrs {
                reparse: true,
                ..Attrs::default()
            },
        );
        let cloud = ItemFlags::from_entry(
            EntryKind::File,
            Attrs {
                online_only: true,
                system: true,
                ..Attrs::default()
            },
        );
        d.add_item(dir, "plain.txt", None, ItemFlags::default());
        let AddResult::Added(gone) = d.add_item(dir, "gone.txt", None, cloud) else {
            panic!()
        };
        d.add_item(dir, "Link", None, link_dir);
        d.add_item(dir, "cloud.exe", None, cloud);
        // 削除した項目を挟んでも、生存する項目の順に、印が並ぶ。
        d.remove_item(gone);
        let back = decode(&encode(&d, 3), 3, &limits(), false).unwrap();
        let flags_of =
            |n: &str| back.item_flags(back.find_item_by_path(&format!("C:\\r\\{n}")).unwrap());
        assert_eq!(flags_of("plain.txt"), ItemFlags::default());
        assert_eq!(flags_of("Link"), link_dir);
        assert_eq!(flags_of("cloud.exe"), cloud);
        assert_eq!(back.live_items(), 3);
    }

    #[test]
    fn index_9_3_broken_flags_columns_are_rejected() {
        let name = |v: &mut Vec<u8>, s: &[u8]| {
            put_varint(v, s.len() as u64);
            v.extend_from_slice(s);
        };
        // ディレクトリ 1 つ（根 "C:"）、項目 1 つ、側表なし、続けて列の表。
        let with_columns = |cols: &dyn Fn(&mut Vec<u8>)| {
            body(|v| {
                put_varint(v, 1);
                put_varint(v, 0);
                name(v, b"C:");
                put_varint(v, 1);
                put_varint(v, 0);
                name(v, b"a");
                put_varint(v, 0);
                put_varint(v, 0);
                cols(v);
            })
        };
        let l = limits();
        let ok = with_columns(&|v| {
            put_varint(v, 1);
            put_varint(v, 1);
            put_varint(v, 1);
            v.push(ItemFlags::DIR | ItemFlags::PINNED);
        });
        let back = decode(&wrap_body(&ok, 1), 7, &l, false).unwrap();
        assert!(back.item_flags(0).is_dir() && back.item_flags(0).has(ItemFlags::PINNED));
        for (cols, why) in [
            (with_columns(&|v| put_varint(v, 0)), "missing flags column"),
            (
                with_columns(&|v| {
                    put_varint(v, 1);
                    put_varint(v, 2);
                    put_varint(v, 0);
                }),
                "unknown column",
            ),
            (
                with_columns(&|v| {
                    put_varint(v, 2);
                    for _ in 0..2 {
                        put_varint(v, 1);
                        put_varint(v, 1);
                        v.push(0);
                    }
                }),
                "duplicate column",
            ),
            (
                with_columns(&|v| {
                    put_varint(v, 1);
                    put_varint(v, 1);
                    put_varint(v, 2);
                    v.extend_from_slice(&[0, 0]);
                }),
                "flags column length",
            ),
            (
                with_columns(&|v| {
                    put_varint(v, 1);
                    put_varint(v, 1);
                    put_varint(v, 1);
                    v.push(0x20);
                }),
                "reserved flag bits",
            ),
        ] {
            assert_eq!(
                decode(&wrap_body(&cols, 1), 7, &l, false).unwrap_err(),
                SnapshotError::Malformed(why),
                "{why}"
            );
        }
        // 列の長さが本体を超える。
        let long = with_columns(&|v| {
            put_varint(v, 1);
            put_varint(v, 1);
            put_varint(v, 9);
            v.push(0);
        });
        assert!(matches!(
            decode(&wrap_body(&long, 1), 7, &l, false).unwrap_err(),
            SnapshotError::Malformed(_)
        ));
    }
}
