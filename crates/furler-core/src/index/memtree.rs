//! メモリ上の木から、列挙と属性の取得を返す実装（試験用。 `index/2.4`）。
//!
//! パスは、ASCII の大文字小文字を区別せずに探す。 実際のファイル システムの動作に近づけるため、
//! 親のディレクトリを自動で作る。

use super::event::{Attrs, EntryKind, ListError, Lister, Probe, RawEntry};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug)]
struct Node {
    /// 元の綴りの名前（最後の成分）。
    name: String,
    exact: Option<Box<[u16]>>,
    kind: EntryKind,
    attrs: Attrs,
}

/// メモリ上の木。
#[derive(Clone, Debug, Default)]
pub struct MemTree {
    /// キーは、ASCII を小文字にしたパス。
    nodes: BTreeMap<String, Node>,
    errors: HashMap<String, ListError>,
}

fn key(path: &str) -> String {
    path.trim_end_matches('\\').to_ascii_lowercase()
}

fn parent_of(path: &str) -> Option<&str> {
    let t = path.trim_end_matches('\\');
    t.rfind('\\').and_then(|i| t.get(..i))
}

fn name_of(path: &str) -> &str {
    let t = path.trim_end_matches('\\');
    t.rsplit('\\').next().unwrap_or(t)
}

impl MemTree {
    /// 空の木。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 項目を追加する。 親のディレクトリがなければ作る。 同じパスがあれば置き換える。
    pub fn add(&mut self, path: &str, kind: EntryKind, attrs: Attrs) {
        self.add_exact(path, kind, attrs, None);
    }

    /// 元の UTF-16 を持つ項目を追加する（孤立したサロゲートを含む名前）。
    pub fn add_exact(
        &mut self,
        path: &str,
        kind: EntryKind,
        attrs: Attrs,
        exact: Option<Box<[u16]>>,
    ) {
        if let Some(parent) = parent_of(path)
            && parent.contains('\\')
            && !self.nodes.contains_key(&key(parent))
        {
            self.add(parent, EntryKind::Dir, Attrs::default());
        } else if let Some(parent) = parent_of(path)
            && !self.nodes.contains_key(&key(parent))
        {
            // ドライブ（`C:`）の節。
            self.nodes.insert(
                key(parent),
                Node {
                    name: parent.to_string(),
                    exact: None,
                    kind: EntryKind::Dir,
                    attrs: Attrs::default(),
                },
            );
        }
        self.nodes.insert(
            key(path),
            Node {
                name: name_of(path).to_string(),
                exact,
                kind,
                attrs,
            },
        );
    }

    /// ファイルを追加する。
    pub fn file(&mut self, path: &str) {
        self.add(path, EntryKind::File, Attrs::default());
    }

    /// ディレクトリを追加する。
    pub fn dir(&mut self, path: &str) {
        self.add(path, EntryKind::Dir, Attrs::default());
    }

    /// 項目（ディレクトリは配下を含む）を削除する。
    pub fn remove(&mut self, path: &str) {
        let k = key(path);
        let prefix = format!("{k}\\");
        self.nodes.retain(|n, _| *n != k && !n.starts_with(&prefix));
    }

    /// 名前の変更と移動（ディレクトリは配下を含む）。 `from` がなければ何もしない。
    pub fn rename(&mut self, from: &str, to: &str) {
        let from_key = key(from);
        let prefix = format!("{from_key}\\");
        let moved: Vec<(String, Node)> = self
            .nodes
            .iter()
            .filter(|(n, _)| **n == from_key || n.starts_with(&prefix))
            .map(|(n, v)| (n.clone(), v.clone()))
            .collect();
        if moved.is_empty() {
            return;
        }
        for (n, _) in &moved {
            self.nodes.remove(n);
        }
        let to_trimmed = to.trim_end_matches('\\');
        for (n, mut node) in moved {
            let rest = n.get(from_key.len()..).unwrap_or("");
            if rest.is_empty() {
                let (kind, attrs, exact) = (node.kind, node.attrs, node.exact.take());
                self.add_exact(to_trimmed, kind, attrs, exact);
            } else {
                let child_path = format!("{to_trimmed}{rest}");
                self.add_exact(&child_path, node.kind, node.attrs, node.exact.take());
            }
        }
    }

    /// 属性を変更する。
    pub fn set_attrs(&mut self, path: &str, attrs: Attrs) {
        if let Some(n) = self.nodes.get_mut(&key(path)) {
            n.attrs = attrs;
        }
    }

    /// `dir` の列挙を、指定した失敗にする。
    pub fn fail_listing(&mut self, dir: &str, error: ListError) {
        self.errors.insert(key(dir), error);
    }

    /// パスが存在するか。
    #[must_use]
    pub fn probe_exists(&self, path: &str) -> bool {
        self.nodes.contains_key(&key(path))
    }

    /// すべての項目のパス（元の綴り）、種別。 試験の期待値の作成に使う。
    #[must_use]
    pub fn all(&self) -> Vec<(String, EntryKind)> {
        let mut paths: HashMap<String, String> = HashMap::new();
        let mut out = Vec::new();
        for (k, node) in &self.nodes {
            let full = match parent_of(k).and_then(|p| paths.get(p)) {
                Some(parent) => format!("{parent}\\{}", node.name),
                None => node.name.clone(),
            };
            paths.insert(k.clone(), full.clone());
            out.push((full, node.kind));
        }
        out
    }
}

impl Lister for MemTree {
    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
        let k = key(dir);
        if let Some(e) = self.errors.get(&k) {
            return Err(*e);
        }
        let is_drive = k.len() == 2 && k.ends_with(':');
        if !is_drive && self.nodes.get(&k).is_none_or(|n| n.kind != EntryKind::Dir) {
            return Err(ListError::NotFound);
        }
        let prefix = format!("{k}\\");
        for (n, node) in self.nodes.range(prefix.clone()..) {
            if !n.starts_with(&prefix) {
                break;
            }
            if n.get(prefix.len()..).is_some_and(|r| !r.contains('\\')) {
                out.push(RawEntry {
                    name: node.name.clone(),
                    exact: node.exact.clone(),
                    kind: node.kind,
                    attrs: node.attrs,
                });
            }
        }
        Ok(())
    }
}

impl Probe for MemTree {
    fn probe(&mut self, path: &str) -> Option<(EntryKind, Attrs)> {
        self.nodes.get(&key(path)).map(|n| (n.kind, n.attrs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_2_4_list_returns_direct_children_with_names_unconverted() {
        let mut t = MemTree::new();
        t.file("C:\\Docs\\A.txt");
        t.dir("C:\\Docs\\Sub");
        t.file("C:\\Docs\\Sub\\deep.txt");
        let lone: Box<[u16]> = vec![0x61, 0xD800].into_boxed_slice();
        t.add_exact(
            "C:\\Docs\\a\u{FFFD}",
            EntryKind::File,
            Attrs::default(),
            Some(lone.clone()),
        );
        let mut out = Vec::new();
        t.list("c:\\docs", &mut out).unwrap();
        let mut names: Vec<_> = out.iter().map(|e| e.name.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["A.txt", "Sub", "a\u{FFFD}"]);
        let lossy = out.iter().find(|e| e.name == "a\u{FFFD}").unwrap();
        assert_eq!(lossy.exact.as_deref(), Some(&lone[..]));
        let mut root = Vec::new();
        t.list("C:\\", &mut root).unwrap();
        assert_eq!(root.len(), 1);
    }

    #[test]
    fn index_2_4_missing_directory_and_injected_errors() {
        let mut t = MemTree::new();
        t.file("C:\\a.txt");
        let mut out = Vec::new();
        assert_eq!(t.list("C:\\nope", &mut out), Err(ListError::NotFound));
        assert_eq!(t.list("C:\\a.txt", &mut out), Err(ListError::NotFound));
        t.dir("C:\\locked");
        t.fail_listing("C:\\locked", ListError::AccessDenied);
        assert_eq!(t.list("C:\\locked", &mut out), Err(ListError::AccessDenied));
    }

    #[test]
    fn index_2_4_probe_remove_and_rename() {
        let mut t = MemTree::new();
        t.file("C:\\d\\x\\f.txt");
        assert_eq!(
            t.probe("c:\\D\\X\\F.TXT").map(|p| p.0),
            Some(EntryKind::File)
        );
        t.rename("C:\\d\\x", "C:\\d\\y");
        assert!(t.probe("C:\\d\\x").is_none());
        assert!(t.probe("C:\\d\\y\\f.txt").is_some());
        t.remove("C:\\d\\y");
        assert!(t.probe("C:\\d\\y\\f.txt").is_none());
        assert!(t.probe("C:\\d").is_some());
    }

    #[test]
    fn index_2_4_drive_listing_existence_and_all_entries_in_original_spelling() {
        let mut t = MemTree::new();
        let mut out = Vec::new();
        // ドライブは、節がなくても列挙できる。 2 文字の名前や `:` で終わる名前は、ドライブではない。
        assert_eq!(t.list("D:\\", &mut out), Ok(()));
        assert!(out.is_empty());
        assert_eq!(t.list("ab", &mut out), Err(ListError::NotFound));
        assert_eq!(t.list("abc:", &mut out), Err(ListError::NotFound));
        t.file("C:\\Docs\\A.txt");
        assert!(t.probe_exists("c:\\docs\\a.TXT"));
        assert!(!t.probe_exists("C:\\Docs\\B.txt"));
        assert_eq!(
            t.all(),
            vec![
                ("C:".to_string(), EntryKind::Dir),
                ("C:\\Docs".to_string(), EntryKind::Dir),
                ("C:\\Docs\\A.txt".to_string(), EntryKind::File),
            ]
        );
    }
}

/// ディレクトリの実体の識別子を、パスごとに指定できる `Lister`（リンクの循環の試験用）。 同じ番号のパスは、同じ実体である。
/// 番号の指定がないパスは、どの実体とも一致しない。 `first_visit` は、番号が既出なら偽。
#[derive(Clone, Debug)]
pub struct IdentityTree {
    /// 木。
    pub tree: MemTree,
    /// パス → 実体の番号。
    pub ids: Vec<(&'static str, u32)>,
    seen: Vec<u32>,
}

impl IdentityTree {
    /// 木と、パスごとの実体の番号から作る。
    #[must_use]
    pub fn new(tree: MemTree, ids: Vec<(&'static str, u32)>) -> Self {
        Self {
            tree,
            ids,
            seen: Vec::new(),
        }
    }
}

impl Lister for IdentityTree {
    fn list(&mut self, dir: &str, out: &mut Vec<RawEntry>) -> Result<(), ListError> {
        self.tree.list(dir, out)
    }

    fn begin_walk(&mut self) {
        self.seen.clear();
    }

    fn first_visit(&mut self, dir: &str) -> bool {
        let Some(&(_, id)) = self.ids.iter().find(|(p, _)| p.eq_ignore_ascii_case(dir)) else {
            return true;
        };
        if self.seen.contains(&id) {
            return false;
        }
        self.seen.push(id);
        true
    }
}
