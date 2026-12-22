//! 実行履歴と順位（`history-ranking` の設計）。 記録、順位の値、保存形式、設定。

pub mod codec;
pub mod config;
pub mod score;
pub mod store;

use crate::common::diag::DiagBag;
use crate::common::store::{Storage, StorageState};
use codec::HistoryLimits;
use store::HistoryStore;

/// 起動時に、履歴ファイルを読んで表に設定する（`history-ranking/3.1`〜`3.3`）。
/// 入出力の失敗で読めなかったときは、既存のファイルを上書きしないよう、保存を保留する（`HistoryStore::clear` で解く）。
pub fn restore_into(store: &HistoryStore, storage: &Storage, bag: &mut DiagBag) {
    let (entries, unreadable) = codec::restore(storage, &HistoryLimits::default(), bag);
    store.load(entries);
    if unreadable {
        store.hold_saves();
    }
}

/// 有効で、まだ読み込んでいないときだけ、履歴ファイルを読む（起動時と、設定の再読み込みで無効から有効になったとき。
/// 無効の間は、読まない。 設計 `history-ranking` の `loaded`。 全体レビュー SRCH-10）。
pub fn restore_if_needed(store: &HistoryStore, storage: &Storage, bag: &mut DiagBag) {
    if store.is_enabled() && !store.is_loaded() {
        restore_into(store, storage, bag);
    }
}

/// 保存の要求があれば保存する。 保存したとき真。 保存に失敗したときは、次の機会に再度保存するため要求を立て直す。
/// 保存先が書き込み不可（`ReadOnly`）のときと、保存を保留している間（`HistoryStore::hold_saves`）は、符号化も書き込みも
/// せず、要求を消費して偽を返す（立て直すと、毎回、空振りの保存が続く。 全体レビュー SRCH-07、SRCH-08）。
pub fn save_if_requested(store: &HistoryStore, storage: &mut Storage, bag: &mut DiagBag) -> bool {
    if !store.take_save_request() {
        return false;
    }
    if storage.state() == StorageState::ReadOnly || store.saves_held() {
        return false;
    }
    if codec::save(storage, &store.snapshot(), bag) {
        true
    } else {
        store.request_save_again();
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::store::StorageLayout;
    use store::{HistoryStore, SystemClock};

    fn storage(tag: &str) -> (Storage, std::path::PathBuf) {
        let root =
            std::env::temp_dir().join(format!("furler-histmod-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut s = Storage::new(StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        });
        s.ensure_dirs(&mut DiagBag::new());
        (s, root)
    }

    #[test]
    fn history_ranking_3_1_record_save_restart_restore_keeps_the_history_and_clear_persists_empty()
    {
        let (mut st, root) = storage("flow");
        let mut bag = DiagBag::new();
        let a = HistoryStore::new(true, Box::new(SystemClock));
        assert!(
            !save_if_requested(&a, &mut st, &mut bag),
            "要求がなければ保存しない"
        );
        a.record("C:\\x\\y.exe");
        a.record("C:\\x\\y.exe");
        assert!(save_if_requested(&a, &mut st, &mut bag));
        assert!(!save_if_requested(&a, &mut st, &mut bag));
        let b = HistoryStore::new(true, Box::new(SystemClock));
        restore_into(&b, &st, &mut bag);
        assert_eq!(b.snapshot(), a.snapshot());
        assert_eq!(b.snapshot()[0].count, 2);
        b.clear();
        assert!(save_if_requested(&b, &mut st, &mut bag));
        let c = HistoryStore::new(true, Box::new(SystemClock));
        restore_into(&c, &st, &mut bag);
        assert!(c.is_empty() && bag.all().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn history_ranking_2_3_a_failed_save_is_retried_at_the_next_opportunity() {
        let (mut st, root) = storage("fail");
        let mut bag = DiagBag::new();
        let a = HistoryStore::new(true, Box::new(SystemClock));
        a.record("C:\\x");
        // 保存先を消して、書き込みを失敗させる。
        let _ = std::fs::remove_dir_all(root.join("l"));
        assert!(!save_if_requested(&a, &mut st, &mut bag));
        std::fs::create_dir_all(root.join("l")).unwrap();
        assert!(save_if_requested(&a, &mut st, &mut bag));
        let _ = std::fs::remove_dir_all(root);
    }

    /// 保存先が書き込み不可のとき、符号化も書き込みもせず、保存の要求を消費する（再要求の空振りが、続かない。 SRCH-07）。
    #[test]
    fn history_ranking_2_3_a_read_only_storage_consumes_the_request_without_retrying() {
        let mut st = Storage::unavailable();
        let mut bag = DiagBag::new();
        let a = HistoryStore::new(true, Box::new(SystemClock));
        a.record("C:\\x");
        assert!(!save_if_requested(&a, &mut st, &mut bag));
        assert!(!a.take_save_request(), "要求は、立て直さない");
        a.record("C:\\y");
        assert!(!save_if_requested(&a, &mut st, &mut bag));
        assert!(!a.take_save_request());
    }

    /// 入出力の失敗で読めなかった履歴ファイルは、上書きせず、`clear` の後に保存する（SRCH-08）。
    #[test]
    fn history_ranking_3_3_an_unreadable_file_is_not_overwritten_until_the_history_is_cleared() {
        let (mut st, root) = storage("unreadable");
        let mut bag = DiagBag::new();
        let seed = HistoryStore::new(true, Box::new(SystemClock));
        seed.record("C:\\keep.exe");
        assert!(save_if_requested(&seed, &mut st, &mut bag));
        let file = root.join("l").join(codec::HISTORY_FILE);
        let original = std::fs::read(&file).unwrap();
        // ファイルの代わりにフォルダーがあると、読み込みが入出力の失敗になる。
        let aside = root.join("aside.bin");
        std::fs::rename(&file, &aside).unwrap();
        std::fs::create_dir(&file).unwrap();
        let a = HistoryStore::new(true, Box::new(SystemClock));
        restore_into(&a, &st, &mut bag);
        assert!(a.saves_held() && a.is_empty());
        assert_eq!(bag.all().last().map(|d| d.id), Some("history.unreadable"));
        a.record("C:\\new.exe");
        assert!(
            !save_if_requested(&a, &mut st, &mut bag),
            "保留中は書かない"
        );
        assert!(!a.take_save_request());
        // 元のファイルを戻すと、読める。 利用者が消去したときだけ、保留を解いて保存する。
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&aside, &file).unwrap();
        a.clear();
        assert!(!a.saves_held());
        assert!(save_if_requested(&a, &mut st, &mut bag));
        assert_ne!(std::fs::read(&file).unwrap(), original);
        let _ = std::fs::remove_dir_all(root);
    }

    /// 無効の間は、履歴ファイルを読まず（破損していても、警告しない）、有効になったとき、1 回だけ読む（SRCH-10）。
    #[test]
    fn history_ranking_1_3_a_disabled_history_is_not_read_until_it_is_enabled() {
        let (st, root) = storage("lazy");
        std::fs::write(root.join("l").join(codec::HISTORY_FILE), b"garbage").unwrap();
        let mut bag = DiagBag::new();
        let h = HistoryStore::new(false, Box::new(SystemClock));
        restore_if_needed(&h, &st, &mut bag);
        assert!(!h.is_loaded() && bag.all().is_empty());
        h.set_enabled(true);
        restore_if_needed(&h, &st, &mut bag);
        assert!(h.is_loaded());
        assert_eq!(
            bag.all().iter().map(|d| d.id).collect::<Vec<_>>(),
            vec!["history.corrupt"]
        );
        // 読み込み済みなら、再び読まない。
        restore_if_needed(&h, &st, &mut bag);
        assert_eq!(bag.all().len(), 1);
        // 有効で始めたときは、読む。
        let mut bag = DiagBag::new();
        let on = HistoryStore::new(true, Box::new(SystemClock));
        restore_if_needed(&on, &st, &mut bag);
        assert!(on.is_loaded());
        let _ = std::fs::remove_dir_all(root);
    }
}
