//! 履歴ファイルの符号化と復号（`history-ranking/3.1`〜`3.3`）。
//!
//! 形式（リトル エンディアン）: マジック `FHST`（4）、形式の版 u16、予約 u16、件数 u32、本体の CRC-32 u32、
//! ヘッダーの CRC-32 u32（直前の 16 バイト）、本体。 本体は、件ごとに、パスの長さ（u16）、パスの UTF-8、実行回数（u32）、
//! 最終実行日時（i64）。 圧縮しない。 パス、実行回数、最終実行日時だけを持つ（`history-ranking/1.5`）。

use super::store::HistoryEntry;
use crate::common::crc32::crc32;
use crate::common::diag::{Detail, Diag, DiagBag, DiagKind, Severity, StoreKind};
use crate::common::store::{Dir, Storage, StoreError};
use std::collections::HashMap;

const MAGIC: &[u8; 4] = b"FHST";
/// 形式の版。
pub const FORMAT_VERSION: u16 = 1;
const HEADER_LEN: usize = 20;
/// 保存先のファイル名（ローカル用フォルダー）。
pub const HISTORY_FILE: &str = "history.bin";

/// 履歴の上限。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryLimits {
    /// 件数の上限。
    pub max_entries: u32,
    /// パスの長さの上限（UTF-8 のバイト数）。
    pub max_path_bytes: u32,
    /// ファイルの大きさの上限（バイト）。
    pub max_file_bytes: u64,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            max_entries: 10_000,
            max_path_bytes: 2_048,
            max_file_bytes: 24 * 1024 * 1024,
        }
    }
}

/// 復号の失敗。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryError {
    /// 長さが足りない。
    Truncated,
    /// マジックが違う。
    BadMagic,
    /// 版が違う。
    BadVersion,
    /// 整合の値が違う。
    BadChecksum,
    /// 件数またはファイルの大きさが上限を超えた。
    TooLarge,
    /// 構造の不正。
    Malformed(&'static str),
}

/// 履歴の診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryDiag {
    /// ファイルが破損している。
    Corrupt,
    /// 版が対応していない。
    Version,
    /// 上限を超えている。
    TooLarge,
    /// ファイルを読めなかった（入出力の失敗。 他のプロセスのロクなど）。 破損ではない。
    Unreadable,
}

impl DiagKind for HistoryDiag {
    fn id(self) -> &'static str {
        match self {
            Self::Corrupt => "history.corrupt",
            Self::Version => "history.version",
            Self::TooLarge => "history.too_large",
            Self::Unreadable => "history.unreadable",
        }
    }

    fn severity(self) -> Severity {
        Severity::Warn
    }

    fn message(self) -> &'static str {
        match self {
            Self::Corrupt => "The history file is damaged. The history was reset.",
            Self::Version => "The history file has an unsupported version. The history was reset.",
            Self::TooLarge => "The history file is too large. The history was reset.",
            Self::Unreadable => {
                "The history file could not be read. It will not be overwritten until the history is cleared."
            }
        }
    }
}

/// 復号が受け付ける項目か（パスが空でなく、NUL を含まず、長さが上限以下で、実行回数が 1 以上）。
#[must_use]
pub fn is_storable(e: &HistoryEntry, max_path_bytes: u32) -> bool {
    !e.path.is_empty()
        && !e.path.contains('\0')
        && e.path.len() <= max_path_bytes as usize
        && e.count > 0
}

/// 符号化する。 復号の上限（件数、パスの長さ。 既定の `HistoryLimits`）を超える分と、復号が拒否する項目（空のパス、NUL、
/// 実行回数 0）は書かない（書くと、復号が履歴の全体を拒否し、空になる。 全体レビュー S18、SRCH-05）。
#[must_use]
pub fn encode(entries: &[HistoryEntry]) -> Vec<u8> {
    let limits = HistoryLimits::default();
    let writable: Vec<&HistoryEntry> = entries
        .iter()
        .filter(|e| is_storable(e, limits.max_path_bytes))
        .take(limits.max_entries as usize)
        .collect();
    let mut body = Vec::with_capacity(writable.len() * 160);
    for e in &writable {
        let path = e.path.as_bytes();
        // 上限（2,048 バイト）を超えるパスは、すでに除いたため、`u16` に収まる。
        let Ok(len) = u16::try_from(path.len()) else {
            continue;
        };
        body.extend_from_slice(&len.to_le_bytes());
        body.extend_from_slice(path);
        body.extend_from_slice(&e.count.to_le_bytes());
        body.extend_from_slice(&e.last.to_le_bytes());
    }
    let written = u32::try_from(writable.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(HEADER_LEN + body.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&written.to_le_bytes());
    out.extend_from_slice(&crc32(&body).to_le_bytes());
    let header_crc = crc32(&out);
    out.extend_from_slice(&header_crc.to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// 同じキー（ASCII の小文字のパス）の項目を統合する（回数は合計、日時は新しい方）。
#[must_use]
pub fn merge_duplicates(entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<HistoryEntry> = Vec::with_capacity(entries.len());
    for e in entries {
        let key = e.path.to_ascii_lowercase();
        match index.get(&key) {
            Some(&i) => {
                if let Some(x) = out.get_mut(i) {
                    x.count = x.count.saturating_add(e.count);
                    if e.last > x.last {
                        x.last = e.last;
                        x.path = e.path;
                    }
                }
            }
            None => {
                index.insert(key, out.len());
                out.push(e);
            }
        }
    }
    out
}

/// 復号して、検証する。 同じキーの項目は、統合する。
///
/// # Errors
/// 長さ、マジック、版、整合、件数、構造、各項目（UTF-8、NUL、長さ、実行回数）の検証の失敗。
pub fn decode(bytes: &[u8], limits: &HistoryLimits) -> Result<Vec<HistoryEntry>, HistoryError> {
    use HistoryError::{BadChecksum, BadMagic, BadVersion, Malformed, TooLarge, Truncated};
    if bytes.len() < HEADER_LEN {
        return Err(Truncated);
    }
    if bytes.get(..4) != Some(MAGIC.as_slice()) {
        return Err(BadMagic);
    }
    let version = u16::from_le_bytes(
        bytes
            .get(4..6)
            .ok_or(Truncated)?
            .try_into()
            .map_err(|_| Truncated)?,
    );
    if version != FORMAT_VERSION {
        return Err(BadVersion);
    }
    if crc32(bytes.get(..16).ok_or(Truncated)?) != le_u32(bytes, 16).ok_or(Truncated)? {
        return Err(BadChecksum);
    }
    let count = le_u32(bytes, 8).ok_or(Truncated)?;
    if count > limits.max_entries {
        return Err(TooLarge);
    }
    let body = bytes.get(HEADER_LEN..).ok_or(Truncated)?;
    // 本体の長さが、件数とパスの長さから計算した長さと一致すること。
    let mut pos = 0usize;
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let len = usize::from(u16::from_le_bytes(
            body.get(pos..pos + 2)
                .ok_or(Truncated)?
                .try_into()
                .map_err(|_| Truncated)?,
        ));
        if len > limits.max_path_bytes as usize {
            return Err(Malformed("path length"));
        }
        let start = pos + 2;
        let end = start + len;
        if body.get(end..end + 12).is_none() {
            return Err(Truncated);
        }
        spans.push((start, len));
        pos = end + 12;
    }
    if pos != body.len() {
        return Err(Malformed("body length"));
    }
    if crc32(body) != le_u32(bytes, 12).ok_or(Truncated)? {
        return Err(BadChecksum);
    }
    let mut out = Vec::with_capacity(spans.len());
    for (start, len) in spans {
        let raw = body.get(start..start + len).ok_or(Truncated)?;
        let path = std::str::from_utf8(raw).map_err(|_| Malformed("path not utf-8"))?;
        if path.is_empty() || path.contains('\0') {
            return Err(Malformed("path"));
        }
        let tail = start + len;
        let count_v = le_u32(body, tail).ok_or(Truncated)?;
        let last = i64::from_le_bytes(
            body.get(tail + 4..tail + 12)
                .ok_or(Truncated)?
                .try_into()
                .map_err(|_| Truncated)?,
        );
        if count_v == 0 {
            return Err(Malformed("count"));
        }
        out.push(HistoryEntry {
            path: path.to_string(),
            count: count_v,
            last,
        });
    }
    Ok(merge_duplicates(out))
}

fn name_detail() -> Detail {
    Detail::Store(StoreKind::History)
}

/// 履歴を読み込む。 ファイルがなければ、空（警告しない）。 破損、版の違い、上限の超過は、空にして警告する。
/// 破損したファイルは、削除も退避もしない（次の保存で置き換わる）。 戻り値の 2 つ目は、入出力の失敗で読めなかったとき真
/// （破損ではない。 呼び出し側は、ファイルを上書きしない。 全体レビュー SRCH-08）。
pub fn restore(
    storage: &Storage,
    limits: &HistoryLimits,
    bag: &mut DiagBag,
) -> (Vec<HistoryEntry>, bool) {
    match storage.read_limited(Dir::Local, HISTORY_FILE, limits.max_file_bytes) {
        Ok(None) => (Vec::new(), false),
        Ok(Some(bytes)) => match decode(&bytes, limits) {
            Ok(v) => (v, false),
            Err(e) => {
                let kind = match e {
                    HistoryError::BadVersion => HistoryDiag::Version,
                    HistoryError::TooLarge => HistoryDiag::TooLarge,
                    _ => HistoryDiag::Corrupt,
                };
                bag.push(Diag::new(kind, name_detail()));
                (Vec::new(), false)
            }
        },
        Err(StoreError::TooLarge { .. }) => {
            bag.push(Diag::new(HistoryDiag::TooLarge, name_detail()));
            (Vec::new(), false)
        }
        Err(StoreError::Io { .. }) => {
            bag.push(Diag::new(HistoryDiag::Unreadable, name_detail()));
            (Vec::new(), true)
        }
        Err(_) => {
            bag.push(Diag::new(HistoryDiag::Corrupt, name_detail()));
            (Vec::new(), false)
        }
    }
}

/// 履歴を原子的に保存する。 失敗は、`Storage` の規則で警告する。 成功したとき真。
pub fn save(storage: &mut Storage, entries: &[HistoryEntry], bag: &mut DiagBag) -> bool {
    storage
        .write_atomic(Dir::Local, HISTORY_FILE, &encode(entries), bag)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::store::StorageLayout;
    use std::fs;

    fn e(path: &str, count: u32, last: i64) -> HistoryEntry {
        HistoryEntry {
            path: path.to_string(),
            count,
            last,
        }
    }

    fn sample() -> Vec<HistoryEntry> {
        vec![
            e("C:\\a\\b.exe", 3, 1_700_000_000),
            e("C:\\日本語\\𠮷.txt", 1, 1_700_000_100),
            e("D:\\x y\\z", u32::MAX, -5),
        ]
    }

    /// 符号化は、復号の上限を超える分を書かず、残りを復号できる（全体レビュー S18）。
    #[test]
    fn history_ranking_3_1_encode_never_writes_what_decode_would_reject() {
        let mut entries: Vec<HistoryEntry> = (0..10_005)
            .map(|i| e(&format!("C:\\d\\f{i}"), 1, i64::from(i)))
            .collect();
        entries.insert(0, e(&format!("C:\\{}", "x".repeat(3_000)), 1, 1));
        let back = decode(&encode(&entries), &HistoryLimits::default()).unwrap();
        assert_eq!(back.len(), 10_000);
        assert!(back.iter().all(|x| x.path.len() <= 2_048));
    }

    #[test]
    fn history_ranking_3_1_round_trip_and_empty() {
        let s = sample();
        assert_eq!(decode(&encode(&s), &HistoryLimits::default()).unwrap(), s);
        assert_eq!(
            decode(&encode(&[]), &HistoryLimits::default()).unwrap(),
            Vec::<HistoryEntry>::new()
        );
    }

    #[test]
    fn history_ranking_3_3_every_bit_flip_and_truncation_is_rejected_or_harmless() {
        let s = sample();
        let bytes = encode(&s);
        for i in 0..bytes.len() {
            for bit in 0..8 {
                let mut m = bytes.clone();
                m[i] ^= 1 << bit;
                if let Ok(v) = decode(&m, &HistoryLimits::default()) {
                    assert_eq!(v, s, "byte {i} bit {bit} changed the content");
                }
            }
        }
        for len in 0..bytes.len() {
            assert!(
                decode(&bytes[..len], &HistoryLimits::default()).is_err(),
                "truncated at {len}"
            );
        }
    }

    fn with_header(count: u32, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&crc32(body).to_le_bytes());
        let c = crc32(&out);
        out.extend_from_slice(&c.to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    fn body_of(entries: &[(&[u8], u32, i64)]) -> Vec<u8> {
        let mut b = Vec::new();
        for (p, c, l) in entries {
            b.extend_from_slice(&(p.len() as u16).to_le_bytes());
            b.extend_from_slice(p);
            b.extend_from_slice(&c.to_le_bytes());
            b.extend_from_slice(&l.to_le_bytes());
        }
        b
    }

    #[test]
    fn history_ranking_3_3_structural_violations_are_rejected_with_a_kind() {
        let l = HistoryLimits::default();
        // 版の違い。
        let mut v = encode(&sample());
        v[4] = 9;
        let c = crc32(&v[..16]);
        v[16..20].copy_from_slice(&c.to_le_bytes());
        assert_eq!(decode(&v, &l).unwrap_err(), HistoryError::BadVersion);
        // 件数が 10,001。
        assert_eq!(
            decode(&with_header(10_001, &[]), &l).unwrap_err(),
            HistoryError::TooLarge
        );
        // パスの長さが上限超過。
        let long = vec![b'a'; 2_049];
        assert_eq!(
            decode(&with_header(1, &body_of(&[(&long, 1, 0)])), &l).unwrap_err(),
            HistoryError::Malformed("path length")
        );
        assert!(decode(&with_header(1, &body_of(&[(&long[..2048], 1, 0)])), &l).is_ok());
        // UTF-8 でない、NUL、空、回数 0。
        for (p, c, why) in [
            (&[0xFFu8, 0xFE][..], 1u32, "path not utf-8"),
            (b"a\0b", 1, "path"),
            (b"", 1, "path"),
            (b"C:\\a", 0, "count"),
        ] {
            assert_eq!(
                decode(&with_header(1, &body_of(&[(p, c, 0)])), &l).unwrap_err(),
                HistoryError::Malformed(why)
            );
        }
        // 件数と本体の長さの不一致、末尾の余り。
        assert!(decode(&with_header(2, &body_of(&[(b"C:\\a", 1, 0)])), &l).is_err());
        let mut extra = body_of(&[(b"C:\\a", 1, 0)]);
        extra.push(0);
        assert_eq!(
            decode(&with_header(1, &extra), &l).unwrap_err(),
            HistoryError::Malformed("body length")
        );
    }

    #[test]
    fn history_ranking_3_1_duplicate_keys_are_merged() {
        let body = body_of(&[
            (b"C:\\Dup\\A.exe", 2, 100),
            (b"c:\\dup\\a.EXE", 3, 200),
            (b"C:\\other", u32::MAX, 5),
            (b"c:\\OTHER", 7, 4),
        ]);
        let v = decode(&with_header(4, &body), &HistoryLimits::default()).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(
            (v[0].count, v[0].last, v[0].path.as_str()),
            (5, 200, "c:\\dup\\a.EXE")
        );
        assert_eq!((v[1].count, v[1].last), (u32::MAX, 5));
    }

    /// 同じキーで最終実行日時も同じときは、先に読んだ項目の綴りを残す（後の項目は、回数だけを足す）。
    #[test]
    fn history_ranking_3_1_duplicate_keys_with_equal_times_keep_the_first_spelling() {
        let v = merge_duplicates(vec![e("C:\\First", 2, 100), e("c:\\first", 3, 100)]);
        assert_eq!(v, vec![e("C:\\First", 5, 100)]);
    }

    /// 診断の文は、種類ごとに異なる、空でない英語の 1 文である（同じ文なら、利用者が原因を区別できない）。
    #[test]
    fn history_ranking_3_3_diagnostic_messages_are_distinct_english_sentences() {
        let kinds = [
            HistoryDiag::Corrupt,
            HistoryDiag::Version,
            HistoryDiag::TooLarge,
        ];
        let mut messages: Vec<&str> = kinds.iter().map(|k| k.message()).collect();
        for m in &messages {
            assert!(
                m.is_ascii() && m.ends_with('.') && m.contains("history"),
                "{m}"
            );
        }
        messages.sort_unstable();
        messages.dedup();
        assert_eq!(messages.len(), kinds.len());
    }

    fn storage(tag: &str) -> (Storage, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("furler-hist-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut s = Storage::new(StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        });
        s.ensure_dirs(&mut DiagBag::new());
        (s, root)
    }

    #[test]
    fn history_ranking_3_2_missing_file_is_an_empty_history_without_a_warning() {
        let (st, root) = storage("missing");
        let mut bag = DiagBag::new();
        assert!(
            restore(&st, &HistoryLimits::default(), &mut bag)
                .0
                .is_empty()
        );
        assert!(bag.all().is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn history_ranking_3_1_save_then_restore_and_3_3_corrupt_oversized_files_warn_once() {
        let (mut st, root) = storage("flow");
        let mut bag = DiagBag::new();
        assert!(save(&mut st, &sample(), &mut bag));
        assert_eq!(
            restore(&st, &HistoryLimits::default(), &mut bag).0,
            sample()
        );
        assert!(bag.all().is_empty());
        let path = root.join("l").join(HISTORY_FILE);
        let mut damaged = fs::read(&path).unwrap();
        damaged[10] ^= 0xFF;
        fs::write(&path, &damaged).unwrap();
        let mut b1 = DiagBag::new();
        assert!(
            restore(&st, &HistoryLimits::default(), &mut b1)
                .0
                .is_empty()
        );
        assert_eq!(
            b1.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["history.corrupt"]
        );
        assert!(path.exists(), "破損したファイルは、削除しない");
        let tiny = HistoryLimits {
            max_file_bytes: 10,
            ..HistoryLimits::default()
        };
        let mut b2 = DiagBag::new();
        assert!(restore(&st, &tiny, &mut b2).0.is_empty());
        assert_eq!(
            b2.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["history.too_large"]
        );
        let mut v = encode(&sample());
        v[4] = 2;
        let c = crc32(&v[..16]);
        v[16..20].copy_from_slice(&c.to_le_bytes());
        fs::write(&path, &v).unwrap();
        let mut b3 = DiagBag::new();
        let _ = restore(&st, &HistoryLimits::default(), &mut b3);
        assert_eq!(
            b3.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["history.version"]
        );
        // 件数がヘッダーで上限を超えるファイルは、破損ではなく、上限の超過として警告する。
        fs::write(&path, with_header(10_001, &[])).unwrap();
        let mut b4 = DiagBag::new();
        assert!(
            restore(&st, &HistoryLimits::default(), &mut b4)
                .0
                .is_empty()
        );
        assert_eq!(
            b4.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["history.too_large"]
        );
        // 次の保存で、置き換わる。
        assert!(save(&mut st, &sample(), &mut bag));
        assert_eq!(
            restore(&st, &HistoryLimits::default(), &mut DiagBag::new()).0,
            sample()
        );
        let _ = fs::remove_dir_all(root);
    }

    /// 符号化は、復号が拒否する項目（空のパス、NUL、実行回数 0）を書かず、残りを復号できる（SRCH-05）。
    #[test]
    fn history_ranking_3_1_encode_skips_entries_that_decode_rejects() {
        let entries = vec![
            e("", 1, 1),
            e("C:\\nul\0", 1, 1),
            e("C:\\zero", 0, 1),
            e("C:\\ok", 1, 1),
        ];
        let back = decode(&encode(&entries), &HistoryLimits::default()).unwrap();
        assert_eq!(back, vec![e("C:\\ok", 1, 1)]);
    }

    /// 入出力の失敗は、破損と区別する（SRCH-08）。
    #[test]
    fn history_ranking_3_3_an_io_failure_is_unreadable_not_corrupt() {
        let (st, root) = storage("io");
        fs::create_dir(root.join("l").join(HISTORY_FILE)).unwrap();
        let mut bag = DiagBag::new();
        let (entries, unreadable) = restore(&st, &HistoryLimits::default(), &mut bag);
        assert!(entries.is_empty() && unreadable);
        assert_eq!(
            bag.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["history.unreadable"]
        );
        // 破損は、これまでどおり、空にして、保留しない。
        fs::remove_dir(root.join("l").join(HISTORY_FILE)).unwrap();
        fs::write(root.join("l").join(HISTORY_FILE), b"garbage").unwrap();
        let mut bag = DiagBag::new();
        assert!(!restore(&st, &HistoryLimits::default(), &mut bag).1);
        assert_eq!(
            bag.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["history.corrupt"]
        );
        let _ = fs::remove_dir_all(root);
    }
}
