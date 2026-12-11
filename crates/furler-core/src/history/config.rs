//! 履歴の設定（`history-ranking/1.4`）。

use crate::common::config_read::ConfigDoc;
use crate::common::diag::DiagBag;

/// `[history]` の設定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryConfig {
    /// 履歴を記録し、順位に使う。 偽でも、保存済みの履歴は消さない。
    pub enabled: bool,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// `[history]` を読む。 型の誤りは、既定にして警告する。
pub fn read_history(doc: &ConfigDoc, bag: &mut DiagBag) -> HistoryConfig {
    let d = HistoryConfig::default();
    let sec = doc.section("history", bag);
    HistoryConfig {
        enabled: sec.get_bool("enabled", d.enabled, bag),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};

    fn read(text: &str) -> (HistoryConfig, Vec<&'static str>) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!()
        };
        let c = read_history(&doc, &mut bag);
        doc.report_unknown(&mut bag);
        (c, bag.all().iter().map(|d| d.id).collect())
    }

    #[test]
    fn history_ranking_1_4_enabled_defaults_to_true_and_can_be_turned_off() {
        assert_eq!(read(""), (HistoryConfig { enabled: true }, vec![]));
        assert_eq!(
            read("[history]\nenabled = false\n"),
            (HistoryConfig { enabled: false }, vec![])
        );
        assert!(read("[history]\nenabled = true\n").0.enabled);
    }

    #[test]
    fn history_ranking_1_4_wrong_type_falls_back_to_default_with_one_warning() {
        let (c, ids) = read("[history]\nenabled = \"no\"\n");
        assert!(c.enabled);
        assert_eq!(ids.len(), 1);
    }
}
