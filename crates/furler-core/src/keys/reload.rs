//! 設定の再読み込みの計画（`keybindings-modes/4.2`〜`4.4`）。
//!
//! 手順: バイナリが設定ファイルを読み、結果が構文の誤り、大きさの超過、UTF-8 でない、読めないのいずれかなら、
//! 現在の設定を、すべて維持する（`Keep`）。 設定ファイルがない場合は、内蔵の既定値を新しい設定として扱う。

use super::chord::KeyChord;
use super::config::KeysDiag;
use crate::common::config_read::{ConfigError, ConfigLoad};
use crate::common::diag::{Detail, Diag, SafeText};
use crate::index::config::IndexConfigSet;
use crate::index::snapshot_mgr::fingerprint;

/// 現在反映している設定。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppliedState {
    /// インデックスの名前と、定義の指紋（`index` の `fingerprint`）。
    pub indexes: Vec<(String, u64)>,
    /// 登録している呼び出しキー。
    pub hotkeys: Vec<KeyChord>,
}

impl AppliedState {
    /// インデックスの設定と呼び出しキーから作る。
    #[must_use]
    pub fn from_config(indexes: &IndexConfigSet, hotkeys: &[KeyChord]) -> Self {
        Self {
            indexes: fingerprints(indexes),
            hotkeys: hotkeys.to_vec(),
        }
    }
}

fn fingerprints(set: &IndexConfigSet) -> Vec<(String, u64)> {
    set.indexes
        .iter()
        .map(|i| (i.name.clone(), fingerprint(i.search_target, &i.definitions)))
        .collect()
}

/// 現在の設定を維持する理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReloadKeep {
    /// 構文の誤り。
    Syntax,
    /// 大きさが上限を超えた。
    TooLarge,
    /// UTF-8 でない。
    NotUtf8,
    /// 読めない。
    Unreadable,
}

impl ReloadKeep {
    fn label(self) -> &'static str {
        match self {
            Self::Syntax => "syntax",
            Self::TooLarge => "too_large",
            Self::NotUtf8 => "not_utf8",
            Self::Unreadable => "unreadable",
        }
    }

    /// 利用者への警告。 原因の種類だけを示す。
    #[must_use]
    pub fn diag(self) -> Diag {
        Diag::new(
            KeysDiag::ReloadKept,
            Detail::Key {
                key: SafeText::from_config(self.label()),
                line: None,
            },
        )
    }
}

/// 反映の計画。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReloadPlan {
    /// 作り直すインデックス（定義が変わった、または新しい）。 スナップショットを使わない（`index/6.4`）。
    pub rebuild: Vec<String>,
    /// そのまま維持するインデックス（データとスナップショットを維持）。
    pub keep: Vec<String>,
    /// なくなったインデックス（スナップショットを削除する）。
    pub drop: Vec<String>,
    /// 新しく登録する呼び出しキー。
    pub add_hotkeys: Vec<KeyChord>,
    /// 登録を解除する呼び出しキー。
    pub remove_hotkeys: Vec<KeyChord>,
}

/// 再読み込みの判断。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReloadDecision {
    /// 新しい設定を反映する。
    Apply(ReloadPlan),
    /// 現在の設定を維持する。
    Keep {
        /// 理由。
        reason: ReloadKeep,
    },
}

/// 再読み込みの計画を立てる。 `new` と `new_hotkeys` は、`Apply` のときに使う、新しい設定の読み取りの結果。
#[must_use]
pub fn plan_reload(
    load: &ConfigLoad,
    old: &AppliedState,
    new: &IndexConfigSet,
    new_hotkeys: &[KeyChord],
) -> ReloadDecision {
    if let ConfigLoad::Defaulted(e) = load {
        let reason = match e {
            ConfigError::Missing => None,
            ConfigError::Syntax { .. } => Some(ReloadKeep::Syntax),
            ConfigError::TooLarge { .. } => Some(ReloadKeep::TooLarge),
            ConfigError::NotUtf8 => Some(ReloadKeep::NotUtf8),
            ConfigError::Unreadable { .. } => Some(ReloadKeep::Unreadable),
        };
        if let Some(reason) = reason {
            return ReloadDecision::Keep { reason };
        }
    }
    let mut plan = ReloadPlan::default();
    let fresh = fingerprints(new);
    for (name, fp) in &fresh {
        match old.indexes.iter().find(|(n, _)| n == name) {
            Some((_, old_fp)) if old_fp == fp => plan.keep.push(name.clone()),
            _ => plan.rebuild.push(name.clone()),
        }
    }
    for (name, _) in &old.indexes {
        if !fresh.iter().any(|(n, _)| n == name) {
            plan.drop.push(name.clone());
        }
    }
    plan.add_hotkeys = new_hotkeys
        .iter()
        .filter(|k| !old.hotkeys.contains(k))
        .copied()
        .collect();
    plan.remove_hotkeys = old
        .hotkeys
        .iter()
        .filter(|k| !new_hotkeys.contains(k))
        .copied()
        .collect();
    ReloadDecision::Apply(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::parse;
    use crate::common::diag::DiagBag;
    use crate::index::config::{IndexConfig, SearchTarget};
    use crate::keys::chord::parse_chord;
    use crate::rules::definition::Definition;

    fn c(s: &str) -> KeyChord {
        parse_chord(s).unwrap()
    }

    struct AlwaysThere;

    impl crate::rules::root::RootProbe for AlwaysThere {
        fn probe(&self, canonical: &str) -> crate::rules::root::RootStatus {
            crate::rules::root::RootStatus::Ok {
                long_path: canonical.to_string(),
            }
        }
    }

    fn def(path: &str) -> Definition {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) =
            parse(format!("[[d]]\ndir = '{path}'\n").as_bytes(), &mut bag)
        else {
            panic!()
        };
        let secs = doc.root().items("d", &mut bag);
        let defs =
            crate::rules::config::read_definitions(&secs, "t", &|_| None, &AlwaysThere, &mut bag);
        defs.into_iter().next().expect("definition")
    }

    fn set(items: &[(&str, &str, SearchTarget)]) -> IndexConfigSet {
        IndexConfigSet {
            indexes: items
                .iter()
                .map(|(n, p, t)| IndexConfig {
                    name: (*n).into(),
                    search_target: *t,
                    definitions: vec![def(p)],
                })
                .collect(),
            default: 0,
        }
    }

    fn loaded() -> ConfigLoad {
        let mut bag = DiagBag::new();
        parse(b"", &mut bag)
    }

    fn apply(d: ReloadDecision) -> ReloadPlan {
        match d {
            ReloadDecision::Apply(p) => p,
            ReloadDecision::Keep { reason } => panic!("kept: {reason:?}"),
        }
    }

    #[test]
    fn keybindings_modes_4_2_syntax_size_encoding_and_read_errors_keep_the_current_settings() {
        let old =
            AppliedState::from_config(&set(&[("A", "C:\\a", SearchTarget::Name)]), &[c("W-C-i")]);
        let new = set(&[("B", "C:\\b", SearchTarget::Name)]);
        for (e, want) in [
            (ConfigError::Syntax { line: 3 }, ReloadKeep::Syntax),
            (
                ConfigError::TooLarge { bytes: 9_999_999 },
                ReloadKeep::TooLarge,
            ),
            (ConfigError::NotUtf8, ReloadKeep::NotUtf8),
            (
                ConfigError::Unreadable { os_error: 5 },
                ReloadKeep::Unreadable,
            ),
        ] {
            let d = plan_reload(&ConfigLoad::Defaulted(e), &old, &new, &[c("C-A-k")]);
            assert_eq!(d, ReloadDecision::Keep { reason: want });
            assert_eq!(want.diag().id, "reload.kept");
        }
    }

    #[test]
    fn keybindings_modes_4_2_a_missing_file_applies_the_builtin_defaults_as_the_new_settings() {
        let old =
            AppliedState::from_config(&set(&[("A", "C:\\a", SearchTarget::Name)]), &[c("C-A-k")]);
        let new = set(&[("Start Menu", "C:\\s", SearchTarget::Name)]);
        let p = apply(plan_reload(
            &ConfigLoad::Defaulted(ConfigError::Missing),
            &old,
            &new,
            &[c("W-C-i")],
        ));
        assert_eq!(
            (p.rebuild, p.drop),
            (vec!["Start Menu".to_string()], vec!["A".to_string()])
        );
        assert_eq!(
            (p.add_hotkeys, p.remove_hotkeys),
            (vec![c("W-C-i")], vec![c("C-A-k")])
        );
    }

    #[test]
    fn keybindings_modes_4_3_only_indexes_with_changed_definitions_are_rebuilt() {
        let old_set = set(&[
            ("A", "C:\\a", SearchTarget::Name),
            ("B", "C:\\b", SearchTarget::Name),
            ("C", "C:\\c", SearchTarget::Name),
        ]);
        let old = AppliedState::from_config(&old_set, &[]);
        // A: 同じ。 B: 定義が変わる。 C: 検索の対象が変わる。 D: 新しい。
        let new = set(&[
            ("A", "C:\\a", SearchTarget::Name),
            ("B", "C:\\b2", SearchTarget::Name),
            ("C", "C:\\c", SearchTarget::Path),
            ("D", "C:\\d", SearchTarget::Name),
        ]);
        let p = apply(plan_reload(&loaded(), &old, &new, &[]));
        assert_eq!(p.keep, vec!["A"]);
        assert_eq!(p.rebuild, vec!["B", "C", "D"]);
        assert!(p.drop.is_empty());
    }

    #[test]
    fn keybindings_modes_4_3_removed_indexes_are_dropped_and_identical_settings_change_nothing() {
        let s = set(&[
            ("A", "C:\\a", SearchTarget::Name),
            ("B", "C:\\b", SearchTarget::Name),
        ]);
        let old = AppliedState::from_config(&s, &[c("W-C-i")]);
        let p = apply(plan_reload(&loaded(), &old, &s, &[c("W-C-i")]));
        assert_eq!(
            (
                p.keep.len(),
                p.rebuild.len(),
                p.drop.len(),
                p.add_hotkeys.len(),
                p.remove_hotkeys.len()
            ),
            (2, 0, 0, 0, 0)
        );
        let fewer = set(&[("B", "C:\\b", SearchTarget::Name)]);
        let p = apply(plan_reload(&loaded(), &old, &fewer, &[c("W-C-i")]));
        assert_eq!(
            (p.keep, p.drop),
            (vec!["B".to_string()], vec!["A".to_string()])
        );
    }

    #[test]
    fn keybindings_modes_4_4_hotkeys_are_diffed_into_additions_and_removals() {
        let s = set(&[("A", "C:\\a", SearchTarget::Name)]);
        let old = AppliedState::from_config(&s, &[c("W-C-i"), c("C-A-k")]);
        let p = apply(plan_reload(&loaded(), &old, &s, &[c("C-A-k"), c("C-A-j")]));
        assert_eq!(p.add_hotkeys, vec![c("C-A-j")]);
        assert_eq!(p.remove_hotkeys, vec![c("W-C-i")]);
    }

    #[test]
    fn keybindings_modes_4_2_the_warning_names_the_reason_for_keeping() {
        let reasons = [
            ReloadKeep::Syntax,
            ReloadKeep::TooLarge,
            ReloadKeep::NotUtf8,
            ReloadKeep::Unreadable,
        ];
        let mut texts: Vec<String> = reasons.iter().map(|r| r.diag().render()).collect();
        texts.sort_unstable();
        texts.dedup();
        assert_eq!(texts.len(), reasons.len());
    }
}
