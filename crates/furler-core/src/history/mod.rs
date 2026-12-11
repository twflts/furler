//! 実行履歴と順位（`history-ranking` の設計）。 記録、順位の値、保存形式、設定。

pub mod codec;
pub mod config;
pub mod score;
pub mod store;

use crate::common::diag::DiagBag;
use crate::common::store::Storage;
use codec::HistoryLimits;
use store::HistoryStore;

/// 起動時に、履歴ファイルを読んで表に設定する（`history-ranking/3.1`〜`3.3`）。
pub fn restore_into(store: &HistoryStore, storage: &Storage, bag: &mut DiagBag) {
    store.load(codec::restore(storage, &HistoryLimits::default(), bag));
}

/// 保存の要求があれば保存する。 保存したとき真。 保存に失敗したときは、次の機会に再度保存するため要求を立て直す
/// （権限の失敗は、`Storage` が `ReadOnly` にし、以後の保存は書き込まずに終わる）。
pub fn save_if_requested(store: &HistoryStore, storage: &mut Storage, bag: &mut DiagBag) -> bool {
    if !store.take_save_request() {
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
}
