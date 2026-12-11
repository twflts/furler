//! スナップショットの保存、復元、孤立したファイルの削除（`index/6.1`〜`6.9`）。
//!
//! ファイルは、ローカル用フォルダーの `idx_<名前のハッシュ>.snap` である。 名前のハッシュにするのは、
//! インデックスの名前の文字（空白や禁則文字）に、ファイル名が依存しないためである。

use super::config::{IndexConfigSet, SearchTarget};
use super::diag::IndexDiag;
use super::set::IndexSet;
use super::snapshot::{
    FORMAT_VERSION, HEADER_LEN, SnapshotError, SnapshotLimits, decode, encode_body, seal,
};
use crate::common::diag::{Detail, Diag, DiagBag, SafeText};
use crate::common::store::{Dir, Storage, StoreError};
use crate::rules::definition::Definition;
use std::time::Instant;

const FILE_PREFIX: &str = "idx_";
const FILE_SUFFIX: &str = ".snap";

fn fnv1a64(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in *p {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // 部品の境界を区別する。
        h ^= 0xff;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// インデックスの名前から、スナップショットのファイル名を決める。 名前は、ASCII の大文字小文字を区別しない。
#[must_use]
pub fn snapshot_file_name(index_name: &str) -> String {
    let h = fnv1a64(&[index_name.to_ascii_lowercase().as_bytes()]);
    format!("{FILE_PREFIX}{h:016x}{FILE_SUFFIX}")
}

/// 定義の指紋。 定義の正規の表現（並びに依存しない）、検索の対象、形式の版から計算する。
/// 異なる場合は、保存した内容を使わずに、作り直す（要件 6.4）。
#[must_use]
pub fn fingerprint(target: SearchTarget, defs: &[Definition]) -> u64 {
    let mut canon: Vec<String> = defs.iter().map(Definition::canonical).collect();
    canon.sort();
    let target = match target {
        SearchTarget::Name => "name",
        SearchTarget::Path => "path",
    };
    let version = FORMAT_VERSION.to_le_bytes();
    let joined = canon.join("\n");
    fnv1a64(&[
        b"furler-index",
        &version,
        target.as_bytes(),
        joined.as_bytes(),
    ])
}

fn limits_file_max(limits: &SnapshotLimits) -> u64 {
    // 圧縮の結果が、圧縮前より少し大きくなる場合に備え、余裕を持たせる。
    limits
        .max_raw
        .saturating_add(HEADER_LEN as u64)
        .saturating_add(1024 * 1024)
}

fn name_detail(name: &str) -> Detail {
    Detail::Name(SafeText::from_config(name))
}

/// 保存したスナップショットを復元して、差し替える。 復元できたとき真（呼び出し側は、差分走査を要求する。 要件 6.3）。
/// 欠落と、定義の変更（指紋の不一致）は、警告しない。 それ以外の失敗は、警告して、作り直しに任せる。
pub fn restore_index(storage: &Storage, set: &IndexSet, index: usize, bag: &mut DiagBag) -> bool {
    restore_index_with(storage, set, index, bag, &SnapshotLimits::default())
}

/// 上限を指定して復元する（試験用）。
pub fn restore_index_with(
    storage: &Storage,
    set: &IndexSet,
    index: usize,
    bag: &mut DiagBag,
    limits: &SnapshotLimits,
) -> bool {
    let (Some(name), Some(target)) = (set.name(index), set.search_target(index)) else {
        return false;
    };
    let file = snapshot_file_name(name);
    let fp = fingerprint(target, set.definitions(index));
    let bytes = match storage.read_limited(Dir::Local, &file, limits_file_max(limits)) {
        Ok(Some(b)) => b,
        Ok(None) => return false,
        Err(StoreError::TooLarge { .. }) => {
            bag.push(Diag::new(IndexDiag::SnapshotTooLarge, name_detail(name)));
            return false;
        }
        Err(_) => {
            bag.push(Diag::new(IndexDiag::SnapshotCorrupt, name_detail(name)));
            return false;
        }
    };
    match decode(&bytes, fp, limits, target == SearchTarget::Path) {
        Ok(data) => {
            drop(bytes);
            // 他のインデックスとの合計が上限を超えるときは、差し替えずに偽を返す。 作成が上限で止まり、警告する。
            set.install(index, data)
        }
        Err(SnapshotError::FingerprintMismatch) => false,
        Err(SnapshotError::BadVersion) => {
            bag.push(Diag::new(IndexDiag::SnapshotVersion, name_detail(name)));
            false
        }
        Err(SnapshotError::TooLarge) => {
            bag.push(Diag::new(IndexDiag::SnapshotTooLarge, name_detail(name)));
            false
        }
        Err(_) => {
            bag.push(Diag::new(IndexDiag::SnapshotCorrupt, name_detail(name)));
            false
        }
    }
}

/// 1 つのインデックスを保存する。 読み取りの共有ロックは、符号化の間だけ持つ。 失敗した場合は、保存が必要な印を戻す。
pub fn save_index(storage: &mut Storage, set: &IndexSet, index: usize, bag: &mut DiagBag) -> bool {
    let (Some(name), Some(target)) = (set.name(index), set.search_target(index)) else {
        return false;
    };
    let fp = fingerprint(target, set.definitions(index));
    // 共有ロックの中では、本体を作るだけにする。 圧縮と CRC の計算は、ロックの外で行う（全体レビュー I6）。
    let body = match set.read(index) {
        Some(guard) => encode_body(guard.data()),
        None => return false,
    };
    let bytes = seal(&body, fp);
    match storage.write_atomic(Dir::Local, &snapshot_file_name(name), &bytes, bag) {
        Ok(()) => true,
        Err(_) => {
            set.mark_dirty_index(index);
            false
        }
    }
}

/// すべてのインデックスを保存する（終了時と、保存のコマンド。 要件 6.1、6.9）。
pub fn save_all(storage: &mut Storage, set: &IndexSet, bag: &mut DiagBag) {
    // 先に変更の記録を消す。 保存の間に起きた変更と、失敗した保存（`save_index` が印を戻す）は、再び記録される。
    let _ = set.take_dirty();
    for i in 0..set.len() {
        save_index(storage, set, i, bag);
    }
}

/// 保存の期限が過ぎたインデックスだけを保存する（要件 6.2）。
pub fn save_due(storage: &mut Storage, set: &IndexSet, now: Instant, bag: &mut DiagBag) {
    for i in set.take_due(now) {
        save_index(storage, set, i, bag);
    }
}

/// 設定にないインデックスのスナップショットを削除する（要件 6.8）。 `idx_` で始まり `.snap` で終わる名前に限る。
/// インデックスが 0 件の設定（読み込みの失敗を含む）では、何も削除しない。 保存先が `ReadOnly` のときも、削除しない。
pub fn cleanup_orphans(storage: &Storage, cfg: &IndexConfigSet) {
    if cfg.indexes.is_empty() {
        return;
    }
    let keep: Vec<String> = cfg
        .indexes
        .iter()
        .map(|c| snapshot_file_name(&c.name))
        .collect();
    for name in storage.list_names(Dir::Local) {
        if name.starts_with(FILE_PREFIX) && name.ends_with(FILE_SUFFIX) && !keep.contains(&name) {
            let _ = storage.remove_file(Dir::Local, &name);
        }
    }
}
