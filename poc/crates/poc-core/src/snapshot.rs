//! スナップショットの形式、圧縮、検証、原子的な保存（PoC-02）。

use crate::synth::{Corpus, DirRec, FileRec, NO_PARENT};
use std::io::Read;
use std::path::Path;

const MAGIC: &[u8; 4] = b"FSNP";
const VERSION: u16 = 1;
const HEADER_LEN: usize = 4 + 2 + 1 + 1 + 8 + 8 + 8 + 4;

/// データの並び。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// 項目ごとの絶対パスを NUL で区切って並べる。
    Flat,
    /// ディレクトリの表と、項目（ディレクトリの番号と名前）に分ける。
    DirTable,
}

/// 圧縮方式。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec {
    Raw,
    Ruzstd,
    Lz4,
    Deflate,
    /// C のライブラリ。参考値。feature `zstd` が必要。
    ZstdRef,
}

impl Codec {
    fn id(self) -> u8 {
        match self {
            Codec::Raw => 0,
            Codec::Ruzstd => 1,
            Codec::Lz4 => 2,
            Codec::Deflate => 3,
            Codec::ZstdRef => 4,
        }
    }

    fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            0 => Codec::Raw,
            1 => Codec::Ruzstd,
            2 => Codec::Lz4,
            3 => Codec::Deflate,
            4 => Codec::ZstdRef,
            _ => return None,
        })
    }

    /// 表示用の名前。
    pub fn label(self) -> &'static str {
        match self {
            Codec::Raw => "raw",
            Codec::Ruzstd => "ruzstd(Fastest)",
            Codec::Lz4 => "lz4_flex",
            Codec::Deflate => "miniz_oxide(deflate 6)",
            Codec::ZstdRef => "zstd(C, level 3, 参考)",
        }
    }
}

/// 読み込みの上限。
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_raw: u64,
    pub max_items: u64,
    pub max_name_len: usize,
}

/// 読み込みの失敗。
#[derive(Debug, PartialEq, Eq)]
pub enum SnapshotError {
    Truncated,
    BadMagic,
    BadVersion,
    BadCodec,
    TooLarge,
    Checksum,
    Decompress(String),
    Malformed(&'static str),
}

/// 読み込みの結果。
pub struct Decoded {
    pub items: usize,
    pub dirs: usize,
    pub raw_len: usize,
    /// ディレクトリの表の形式のときの、復元した集合。
    pub corpus: Option<Corpus>,
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

/// CRC-32（IEEE）を求める。
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = CRC_TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(data: &[u8], pos: &mut usize) -> Result<u64, SnapshotError> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *data.get(*pos).ok_or(SnapshotError::Malformed("varint が途中で終わる"))?;
        *pos += 1;
        if shift >= 63 {
            return Err(SnapshotError::Malformed("varint が長すぎる"));
        }
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
    }
}

fn encode_body(corpus: &Corpus, layout: Layout) -> Vec<u8> {
    let mut out = Vec::new();
    match layout {
        Layout::Flat => {
            let mut paths: std::collections::HashMap<u32, String> = std::collections::HashMap::new();
            for f in &corpus.files {
                let dir = paths.entry(f.dir).or_insert_with(|| corpus.dir_path(f.dir));
                out.extend_from_slice(dir.as_bytes());
                out.push(b'\\');
                out.extend_from_slice(f.name.as_bytes());
                out.push(0);
            }
        }
        Layout::DirTable => {
            put_varint(&mut out, corpus.dirs.len() as u64);
            for d in &corpus.dirs {
                put_varint(&mut out, if d.parent == NO_PARENT { 0 } else { u64::from(d.parent) + 1 });
                put_varint(&mut out, d.name.len() as u64);
                out.extend_from_slice(d.name.as_bytes());
            }
            put_varint(&mut out, corpus.files.len() as u64);
            for f in &corpus.files {
                put_varint(&mut out, u64::from(f.dir));
                put_varint(&mut out, f.name.len() as u64);
                out.extend_from_slice(f.name.as_bytes());
            }
        }
    }
    out
}

fn decode_body(
    layout: Layout,
    raw: &[u8],
    item_count: u64,
    limits: &Limits,
) -> Result<Decoded, SnapshotError> {
    match layout {
        Layout::Flat => {
            let text = std::str::from_utf8(raw).map_err(|_| SnapshotError::Malformed("UTF-8 でない"))?;
            let nul = memchr::memchr_iter(0, raw).count() as u64;
            if nul != item_count {
                return Err(SnapshotError::Malformed("項目数が一致しない"));
            }
            let _ = text;
            Ok(Decoded { items: item_count as usize, dirs: 0, raw_len: raw.len(), corpus: None })
        }
        Layout::DirTable => {
            let mut pos = 0usize;
            let dir_count = get_varint(raw, &mut pos)?;
            if dir_count > limits.max_items {
                return Err(SnapshotError::TooLarge);
            }
            let mut dirs: Vec<DirRec> = Vec::with_capacity(dir_count.min(1 << 20) as usize);
            for i in 0..dir_count {
                let parent_plus = get_varint(raw, &mut pos)?;
                let parent = if parent_plus == 0 { NO_PARENT } else { (parent_plus - 1) as u32 };
                if parent != NO_PARENT && u64::from(parent) >= i {
                    return Err(SnapshotError::Malformed("親の番号が不正"));
                }
                let name = get_name(raw, &mut pos, limits)?;
                dirs.push(DirRec { parent, name });
            }
            let file_count = get_varint(raw, &mut pos)?;
            if file_count > limits.max_items || file_count != item_count {
                return Err(SnapshotError::Malformed("項目数が一致しない"));
            }
            let mut files: Vec<FileRec> = Vec::with_capacity(file_count.min(1 << 24) as usize);
            for _ in 0..file_count {
                let dir = get_varint(raw, &mut pos)?;
                if dir >= dir_count {
                    return Err(SnapshotError::Malformed("ディレクトリの番号が不正"));
                }
                let name = get_name(raw, &mut pos, limits)?;
                files.push(FileRec { dir: dir as u32, name });
            }
            if pos != raw.len() {
                return Err(SnapshotError::Malformed("末尾に余りがある"));
            }
            Ok(Decoded {
                items: files.len(),
                dirs: dirs.len(),
                raw_len: raw.len(),
                corpus: Some(Corpus { dirs, files }),
            })
        }
    }
}

fn get_name(raw: &[u8], pos: &mut usize, limits: &Limits) -> Result<String, SnapshotError> {
    let len = get_varint(raw, pos)? as usize;
    if len > limits.max_name_len {
        return Err(SnapshotError::Malformed("名前が長すぎる"));
    }
    let end = pos.checked_add(len).filter(|e| *e <= raw.len()).ok_or(SnapshotError::Truncated)?;
    let name = std::str::from_utf8(&raw[*pos..end]).map_err(|_| SnapshotError::Malformed("UTF-8 でない"))?;
    *pos = end;
    Ok(name.to_string())
}

/// 圧縮する。
pub fn compress(codec: Codec, raw: &[u8]) -> Vec<u8> {
    match codec {
        Codec::Raw => raw.to_vec(),
        Codec::Ruzstd => ruzstd::encoding::compress_to_vec(raw, ruzstd::encoding::CompressionLevel::Fastest),
        Codec::Lz4 => lz4_flex::block::compress(raw),
        Codec::Deflate => miniz_oxide::deflate::compress_to_vec(raw, 6),
        #[cfg(feature = "zstd")]
        Codec::ZstdRef => zstd::bulk::compress(raw, 3).expect("zstd の圧縮"),
        #[cfg(not(feature = "zstd"))]
        Codec::ZstdRef => panic!("feature zstd が必要"),
    }
}

/// 展開する。展開後の大きさは `raw_len` に一致しなければならない。
pub fn decompress(codec: Codec, comp: &[u8], raw_len: usize) -> Result<Vec<u8>, SnapshotError> {
    let out = match codec {
        Codec::Raw => comp.to_vec(),
        Codec::Ruzstd => {
            let mut decoder = ruzstd::decoding::StreamingDecoder::new(comp)
                .map_err(|e| SnapshotError::Decompress(e.to_string()))?;
            let mut out = Vec::with_capacity(raw_len);
            (&mut decoder)
                .take(raw_len as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|e| SnapshotError::Decompress(e.to_string()))?;
            out
        }
        Codec::Lz4 => lz4_flex::block::decompress(comp, raw_len)
            .map_err(|e| SnapshotError::Decompress(e.to_string()))?,
        Codec::Deflate => miniz_oxide::inflate::decompress_to_vec_with_limit(comp, raw_len)
            .map_err(|e| SnapshotError::Decompress(format!("{e:?}")))?,
        #[cfg(feature = "zstd")]
        Codec::ZstdRef => {
            zstd::bulk::decompress(comp, raw_len).map_err(|e| SnapshotError::Decompress(e.to_string()))?
        }
        #[cfg(not(feature = "zstd"))]
        Codec::ZstdRef => return Err(SnapshotError::BadCodec),
    };
    if out.len() > raw_len {
        return Err(SnapshotError::TooLarge);
    }
    if out.len() != raw_len {
        return Err(SnapshotError::Decompress("展開後の大きさが宣言と異なる".to_string()));
    }
    Ok(out)
}

/// スナップショットを作る（ヘッダー、圧縮した本体）。
///
/// Args:
///     corpus: 保存する集合。
///     layout: データの並び。
///     codec: 圧縮方式。
pub fn write_snapshot(corpus: &Corpus, layout: Layout, codec: Codec) -> Vec<u8> {
    let raw = encode_body(corpus, layout);
    snapshot_from_raw(&raw, corpus.files.len() as u64, layout, codec)
}

/// 本体（圧縮前）からスナップショットを作る。
pub fn snapshot_from_raw(raw: &[u8], items: u64, layout: Layout, codec: Codec) -> Vec<u8> {
    let comp = compress(codec, raw);
    let mut out = Vec::with_capacity(HEADER_LEN + comp.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.push(match layout {
        Layout::Flat => 0,
        Layout::DirTable => 1,
    });
    out.push(codec.id());
    out.extend_from_slice(&items.to_le_bytes());
    out.extend_from_slice(&(raw.len() as u64).to_le_bytes());
    out.extend_from_slice(&(comp.len() as u64).to_le_bytes());
    out.extend_from_slice(&crc32(raw).to_le_bytes());
    out.extend_from_slice(&comp);
    out
}

/// 圧縮前の本体を作る（圧縮の測定用）。
pub fn raw_body(corpus: &Corpus, layout: Layout) -> Vec<u8> {
    encode_body(corpus, layout)
}

/// スナップショットを検証して読む。
///
/// Args:
///     bytes: ファイルの内容。
///     limits: 展開後の大きさなどの上限。宣言された大きさが上限を超えれば、展開しない。
///
/// Returns:
///     復元の結果。破損や上限超過は、異常終了せずにエラーを返す。
pub fn read_snapshot(bytes: &[u8], limits: &Limits) -> Result<Decoded, SnapshotError> {
    if bytes.len() < HEADER_LEN {
        return Err(SnapshotError::Truncated);
    }
    if &bytes[..4] != MAGIC {
        return Err(SnapshotError::BadMagic);
    }
    if u16::from_le_bytes([bytes[4], bytes[5]]) != VERSION {
        return Err(SnapshotError::BadVersion);
    }
    let layout = match bytes[6] {
        0 => Layout::Flat,
        1 => Layout::DirTable,
        _ => return Err(SnapshotError::Malformed("並びが不明")),
    };
    let codec = Codec::from_id(bytes[7]).ok_or(SnapshotError::BadCodec)?;
    let le64 = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().expect("8 バイト"));
    let (items, raw_len, comp_len) = (le64(8), le64(16), le64(24));
    let crc = u32::from_le_bytes(bytes[32..36].try_into().expect("4 バイト"));
    if raw_len > limits.max_raw || items > limits.max_items {
        return Err(SnapshotError::TooLarge);
    }
    let body = &bytes[HEADER_LEN..];
    if comp_len != body.len() as u64 {
        return Err(SnapshotError::Truncated);
    }
    let raw = decompress(codec, body, raw_len as usize)?;
    if crc32(&raw) != crc {
        return Err(SnapshotError::Checksum);
    }
    decode_body(layout, &raw, items, limits)
}

/// 一時ファイルに書いて、置き換える。
///
/// Args:
///     path: 保存先。
///     bytes: 内容。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut file = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut file, bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}
