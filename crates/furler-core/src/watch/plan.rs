//! 監視の計画（`watcher-scanner/1.4`、`4.3`）。
//!
//! 定義の対象ディレクトリから、監視する単位を求める。 再帰する対象が別の対象を含む場合は、外側の 1 つにまとめる。

use crate::index::build::is_same_or_ancestor;

/// 監視の対象の指定（定義の対象ディレクトリ 1 つ）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootSpec {
    /// 対象ディレクトリ（正準なパス）。
    pub path: String,
    /// サブフォルダーを再帰するか。
    pub recurse: bool,
    /// リンク先の実体のパス。 リンクを辿る定義で、対象がリンクのとき `Some`（`path` がリンクのパス）。
    pub link_target: Option<String>,
}

/// 監視の単位。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchSpec {
    /// 開くパス（リンクはリンク先）。
    pub open_path: String,
    /// 通知のパスの前に付けるパス（リンクはリンクのパス。 `index` が持つパスと一致させる）。
    pub report_path: String,
    /// サブツリーを監視するか。
    pub subtree: bool,
}

fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('\\')
        .eq_ignore_ascii_case(b.trim_end_matches('\\'))
}

/// 監視の計画を求める。 同じ対象は 1 つにまとめる（再帰する指定が優先）。
/// 再帰する対象が、別の（リンクでない）対象を含む場合は、内側を外側にまとめる。
#[must_use]
pub fn plan_watches(roots: &[RootSpec]) -> Vec<WatchSpec> {
    let mut specs: Vec<WatchSpec> = Vec::new();
    for r in roots {
        let (open_path, report_path) = match &r.link_target {
            Some(t) => (t.clone(), r.path.clone()),
            None => (r.path.clone(), r.path.clone()),
        };
        if let Some(existing) = specs
            .iter_mut()
            .find(|s| same(&s.open_path, &open_path) && same(&s.report_path, &report_path))
        {
            existing.subtree |= r.recurse;
        } else {
            specs.push(WatchSpec {
                open_path,
                report_path,
                subtree: r.recurse,
            });
        }
    }
    // 内側を、再帰する外側にまとめる。 リンクの対象（開くパスと報告するパスが異なる）は、まとめない。
    let snapshot = specs.clone();
    specs.retain(|inner| {
        let plain = same(&inner.open_path, &inner.report_path);
        !(plain
            && snapshot.iter().any(|outer| {
                outer.subtree
                    && same(&outer.open_path, &outer.report_path)
                    && !same(&outer.open_path, &inner.open_path)
                    && is_same_or_ancestor(&outer.open_path, &inner.open_path)
            }))
    });
    specs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(path: &str, recurse: bool) -> RootSpec {
        RootSpec {
            path: path.to_string(),
            recurse,
            link_target: None,
        }
    }

    fn paths(w: &[WatchSpec]) -> Vec<(&str, bool)> {
        w.iter()
            .map(|s| (s.open_path.as_str(), s.subtree))
            .collect()
    }

    #[test]
    fn watcher_scanner_1_4_overlapping_recursive_roots_collapse_to_the_outer_one() {
        let w = plan_watches(&[
            root("C:\\a\\b", true),
            root("C:\\a", true),
            root("C:\\a\\b\\c", true),
        ]);
        assert_eq!(paths(&w), vec![("C:\\a", true)]);
    }

    #[test]
    fn watcher_scanner_1_4_non_recursive_outer_does_not_swallow_inner_roots() {
        let w = plan_watches(&[root("C:\\a", false), root("C:\\a\\b", true)]);
        assert_eq!(paths(&w), vec![("C:\\a", false), ("C:\\a\\b", true)]);
    }

    #[test]
    fn watcher_scanner_1_4_duplicates_merge_and_recursion_wins() {
        let w = plan_watches(&[
            root("C:\\a", false),
            root("c:\\A\\", true),
            root("C:\\a", false),
        ]);
        assert_eq!(paths(&w), vec![("C:\\a", true)]);
        let w = plan_watches(&[root("C:\\a", false), root("C:\\a", false)]);
        assert_eq!(paths(&w), vec![("C:\\a", false)]);
    }

    #[test]
    fn watcher_scanner_1_4_prefix_lookalikes_are_not_nested() {
        let w = plan_watches(&[root("C:\\a", true), root("C:\\ab", true)]);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn watcher_scanner_4_3_link_targets_report_with_the_link_path() {
        let link = RootSpec {
            path: "C:\\r\\junction".to_string(),
            recurse: true,
            link_target: Some("D:\\real\\target".to_string()),
        };
        let w = plan_watches(&[root("C:\\r", true), link]);
        assert_eq!(w.len(), 2);
        let l = w
            .iter()
            .find(|s| s.open_path == "D:\\real\\target")
            .unwrap();
        assert_eq!(l.report_path, "C:\\r\\junction");
        assert!(l.subtree);
        // 外側の通常の対象は、リンクの対象を取り込まない（実体の場所が別のため）。
        assert!(w.iter().any(|s| s.open_path == "C:\\r"));
    }

    #[test]
    fn watcher_scanner_1_4_empty_input_gives_an_empty_plan() {
        assert!(plan_watches(&[]).is_empty());
    }

    /// 同じ実体を指す別のリンクと、実体そのものの対象は、報告のパスが異なるため、まとめない。
    #[test]
    fn watcher_scanner_4_3_links_to_the_same_target_are_watched_separately() {
        let link = |path: &str| RootSpec {
            path: path.to_string(),
            recurse: true,
            link_target: Some("D:\\real".to_string()),
        };
        let w = plan_watches(&[link("C:\\r\\j1"), link("C:\\r\\j2"), root("D:\\real", true)]);
        assert_eq!(
            w.iter().map(|s| s.report_path.as_str()).collect::<Vec<_>>(),
            vec!["C:\\r\\j1", "C:\\r\\j2", "D:\\real"]
        );
    }
}
