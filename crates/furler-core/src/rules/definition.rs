//! 定義（対象ディレクトリ、パターン、オプション）と判定（`path-rules` の要件 2〜4）。
//!
//! 判定（[`Definition::judge`]）は、状態を持たない関数である。 同じ定義と同じ入力に、同じ結果を返す（要件 3.6）。
//! `index` の作成と変更の反映、`watcher-scanner` の走査が、同じ関数を使う。

use super::pattern::{Pattern, PatternKind};
use crate::index::event::{Attrs, EntryKind};

/// 照合の対象の文字列。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchTarget {
    /// 拡張子を含むファイル名（パスの最後の成分）。 既定。
    #[default]
    Name,
    /// 正準化した絶対パスの全体（ドライブ文字から）。
    Path,
}

/// 対象のオプション。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// サブフォルダーを再帰する。 既定は真。
    pub recurse: bool,
    /// 隠しファイルを対象にする。 既定は真。
    pub hidden: bool,
    /// システム ファイルを対象にする。 既定は偽。
    pub system: bool,
    /// ジャンクションとシンボリック リンクを辿る。 既定は偽。
    pub follow_links: bool,
    /// フォルダー自体を対象にする。 既定は偽。
    pub include_dirs: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            recurse: true,
            hidden: true,
            system: false,
            follow_links: false,
            include_dirs: false,
        }
    }
}

/// 判定の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judge {
    /// 登録する。 ディレクトリは、配下も辿る。
    Include,
    /// 登録しない。 ディレクトリは、配下を辿る。
    Skip,
    /// 登録しない。 ディレクトリの配下を辿らない（ファイルには返さない）。
    SkipSubtree,
    /// 登録する。 ディレクトリの配下を辿らない（辿らない設定のリンクのディレクトリ。 `path-rules/4.4`。 ファイルには返さない）。
    IncludeNoDescend,
}

impl Judge {
    /// 項目として登録するか。
    #[must_use]
    pub fn registers(self) -> bool {
        matches!(self, Self::Include | Self::IncludeNoDescend)
    }

    /// ディレクトリの配下を辿るか。
    #[must_use]
    pub fn descends(self) -> bool {
        matches!(self, Self::Include | Self::Skip)
    }
}

/// インデックスに入れるファイルを定義する規則。 設定の読み込みごとに作る不変の値である。
#[derive(Clone, Debug)]
pub struct Definition {
    root: String,
    target: MatchTarget,
    include: Vec<Pattern>,
    exclude: Vec<Pattern>,
    options: Options,
    label: String,
    /// すべてのインデックスに共通の除外リスト（`[indexes] exclude`）。 フルパスに照合する（`path-rules/10`）。
    global_exclude: Vec<Pattern>,
    /// `root` 自身、またはその祖先が、`global_exclude` に一致する。 真の定義は、何も登録しない（要件 10.5）。
    root_excluded: bool,
}

impl Definition {
    /// 定義を作る。
    ///
    /// `root` は、`canonicalize_path` で正準化した対象ディレクトリである（呼び出し側が保証する）。
    /// `label` は、診断に使う識別（利用者が書いたインデックスの名前と定義の番号）である。
    #[must_use]
    pub fn new(
        root: String,
        target: MatchTarget,
        include: Vec<Pattern>,
        exclude: Vec<Pattern>,
        options: Options,
        label: String,
    ) -> Self {
        Self {
            root,
            target,
            include,
            exclude,
            options,
            label,
            global_exclude: Vec::new(),
            root_excluded: false,
        }
    }

    /// すべてのインデックスに共通の除外リスト（`[indexes] exclude`）を持たせる。 `root` 自身と祖先が一致するか、ここで判定する。
    #[must_use]
    pub fn with_global_exclude(mut self, patterns: Vec<Pattern>) -> Self {
        self.root_excluded = root_or_ancestor_matches(&self.root, &patterns);
        self.global_exclude = patterns;
        self
    }

    /// 共通の除外リスト。
    #[must_use]
    pub fn global_exclude_patterns(&self) -> &[Pattern] {
        &self.global_exclude
    }

    /// 対象ディレクトリが、共通の除外リストで除外されているか（`path-rules/10.5`）。
    #[must_use]
    pub fn is_root_excluded(&self) -> bool {
        self.root_excluded
    }

    /// 対象ディレクトリ（正準形）。
    #[must_use]
    pub fn root(&self) -> &str {
        &self.root
    }

    /// オプション。
    #[must_use]
    pub fn options(&self) -> &Options {
        &self.options
    }

    /// `path` が、対象ディレクトリの配下（自身を含まない）にあるか。
    #[must_use]
    pub fn covers(&self, path: &str) -> bool {
        self.relative_to_root(path).is_some()
    }

    /// 照合の対象。
    #[must_use]
    pub fn target(&self) -> MatchTarget {
        self.target
    }

    /// 定義の識別。
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// 含めるパターン。
    #[must_use]
    pub fn include_patterns(&self) -> &[Pattern] {
        &self.include
    }

    /// 除外パターン。
    #[must_use]
    pub fn exclude_patterns(&self) -> &[Pattern] {
        &self.exclude
    }

    /// 項目を判定する。 `path` は、正準化した絶対パスである。
    ///
    /// 順序は次のとおり。 (0) 共通の除外リスト（`[indexes] exclude`）に一致する、または対象ディレクトリが除外されているなら、
    /// ファイルは `Skip`、ディレクトリは `SkipSubtree`（配下の判定の後の手順を、すべて飛ばす）。
    /// (1) 対象ディレクトリの配下でなければ `Skip`。 `recurse = false` で直下より深い場合は、
    /// ファイルは `Skip`、ディレクトリは `SkipSubtree`。 (2) リンクのディレクトリを辿らない設定なら `SkipSubtree`
    /// （リンク自体も登録しない）。 (3) 隠しとシステムの属性。 (4) 照合する文字列を決める。
    /// (5) 除外パターン（含めるパターンに優先）。 (6) 含めるパターン。 ディレクトリの登録は `include_dirs` が真のときだけ。
    #[must_use]
    pub fn judge(&self, path: &str, kind: EntryKind, attrs: Attrs) -> Judge {
        let skip = skip_for(kind);
        let Some(relative) = self.relative_to_root(path) else {
            return Judge::Skip;
        };
        // 共通の除外リストは、定義の照合の対象によらず、フルパスに照合する（要件 10.2〜10.5）。
        if self.root_excluded || self.global_exclude.iter().any(|p| p.is_match(path)) {
            return skip;
        }
        if !self.options.recurse && relative.contains('\\') {
            return skip;
        }
        // 辿らない設定のリンクのディレクトリは、配下を辿らない。 リンク自体は、ほかの規則で登録するかを決める
        // （ジャンクションを、種類の要素 `\@` で示すため。 `ui/8.10`）。
        let unfollowed_link = kind == EntryKind::Dir && attrs.reparse && !self.options.follow_links;
        if (attrs.hidden && !self.options.hidden) || (attrs.system && !self.options.system) {
            return skip;
        }
        let subject = match self.target {
            MatchTarget::Name => last_component(path),
            MatchTarget::Path => path,
        };
        if self.exclude.iter().any(|p| p.is_match(subject)) {
            return skip;
        }
        let included = self.include.is_empty() || self.include.iter().any(|p| p.is_match(subject));
        match kind {
            EntryKind::File if included => Judge::Include,
            EntryKind::Dir if included && self.options.include_dirs && unfollowed_link => {
                Judge::IncludeNoDescend
            }
            EntryKind::Dir if included && self.options.include_dirs => Judge::Include,
            EntryKind::Dir if unfollowed_link => Judge::SkipSubtree,
            EntryKind::File | EntryKind::Dir => Judge::Skip,
        }
    }

    /// 対象ディレクトリの配下の、祖先のディレクトリのどれかが、除外パターンに一致するか。
    /// 属性は使わない。 `path` 自身は対象にしない（`path` 自身の判定は `judge` が行う）。
    /// `watcher-scanner` が、除外されたディレクトリの配下の通知を捨てるために使う。
    #[must_use]
    pub fn is_pruned(&self, path: &str) -> bool {
        if self.exclude.is_empty() && self.global_exclude.is_empty() && !self.root_excluded {
            return false;
        }
        let Some(relative) = self.relative_to_root(path) else {
            return false;
        };
        if self.root_excluded {
            return true;
        }
        // `relative` は `path` の末尾である。 根の区切りの有無（`C:\` と `C:\Docs`）に依存しない基点にする。
        let base = path.len().saturating_sub(relative.len());
        let mut offset = 0;
        let mut components = relative.split('\\').peekable();
        while let Some(component) = components.next() {
            if components.peek().is_none() {
                break; // 最後の成分は、`path` 自身である。
            }
            let end = base + offset + component.len();
            offset += component.len() + 1; // 次の成分の開始は、区切り 1 文字の後ろ。
            let Some(ancestor) = path.get(..end) else {
                return false;
            };
            let subject = match self.target {
                MatchTarget::Name => component,
                MatchTarget::Path => ancestor,
            };
            if self.exclude.iter().any(|p| p.is_match(subject))
                || self.global_exclude.iter().any(|p| p.is_match(ancestor))
            {
                return true;
            }
        }
        false
    }

    /// フォルダーの名前の変更と移動で、再判定が要る定義か。
    /// 照合の対象がパスである、または、フォルダーを除外できる（除外パターンがある）定義で真になる。
    #[must_use]
    pub fn path_sensitive(&self) -> bool {
        self.target == MatchTarget::Path
            || !self.exclude.is_empty()
            || !self.global_exclude.is_empty()
    }

    /// 指紋用の、決まった文字列表現。 パターンの順序は結果に影響しないため、並べ替えて固定する。
    /// 診断用の `label` は含めない。
    #[must_use]
    pub fn canonical(&self) -> String {
        let o = &self.options;
        let flag = |b: bool| if b { '1' } else { '0' };
        let global = if self.global_exclude.is_empty() {
            // 共通の除外リストがない定義は、従来と同じ文字列にする（保存済みのスナップショットの指紋を変えない）。
            String::new()
        } else {
            format!(
                ";global_exclude=[{}]",
                canonical_patterns(&self.global_exclude)
            )
        };
        format!(
            "root={};target={};recurse={};hidden={};system={};links={};dirs={};include=[{}];exclude=[{}]{global}",
            self.root,
            match self.target {
                MatchTarget::Name => "name",
                MatchTarget::Path => "path",
            },
            flag(o.recurse),
            flag(o.hidden),
            flag(o.system),
            flag(o.follow_links),
            flag(o.include_dirs),
            canonical_patterns(&self.include),
            canonical_patterns(&self.exclude),
        )
    }

    /// `root` からの相対パス。 `path` が `root` 自身、または配下でなければ `None`。
    /// 比較は、ASCII の大文字小文字を区別しない（照合の規則と同じ）。
    fn relative_to_root<'a>(&self, path: &'a str) -> Option<&'a str> {
        let head = path.get(..self.root.len())?;
        if !head.eq_ignore_ascii_case(&self.root) {
            return None;
        }
        let tail = path.get(self.root.len()..)?;
        let relative = if self.root.ends_with('\\') {
            tail
        } else {
            tail.strip_prefix('\\')?
        };
        if relative.is_empty() {
            None
        } else {
            Some(relative)
        }
    }
}

/// `root` 自身と、その祖先のディレクトリが、パターンのどれかに一致するか。
/// 祖先は、末尾の区切りのない形（`C:\Docs`）で照合し、ドライブの根は、`C:` と `C:\` の両方で照合する。
fn root_or_ancestor_matches(root: &str, patterns: &[Pattern]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let mut current = root;
    loop {
        if patterns.iter().any(|p| p.is_match(current)) {
            return true;
        }
        match current.rfind('\\') {
            Some(i) => current = current.get(..i).unwrap_or(""),
            None => break,
        }
    }
    // ドライブの根（`C:` で終わった場合）は、`C:\` でも照合する。
    let drive_root = format!("{current}\\");
    current.ends_with(':') && patterns.iter().any(|p| p.is_match(&drive_root))
}

fn skip_for(kind: EntryKind) -> Judge {
    match kind {
        EntryKind::File => Judge::Skip,
        EntryKind::Dir => Judge::SkipSubtree,
    }
}

fn last_component(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// 種別、文字数、ソースを、曖昧さなく連結し、並べ替える。
fn canonical_patterns(patterns: &[Pattern]) -> String {
    let mut items: Vec<String> = patterns
        .iter()
        .map(|p| {
            let k = match p.kind() {
                PatternKind::Wildcard => 'w',
                PatternKind::Regex => 'r',
            };
            format!("{k}{}:{}", p.source().chars().count(), p.source())
        })
        .collect();
    items.sort();
    items.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::pattern::PatternLimits;

    fn pat(kind: PatternKind, s: &str) -> Pattern {
        Pattern::compile(kind, s, &PatternLimits::default()).unwrap()
    }

    fn w(s: &str) -> Pattern {
        pat(PatternKind::Wildcard, s)
    }

    fn def(
        target: MatchTarget,
        include: &[&str],
        exclude: &[&str],
        options: Options,
    ) -> Definition {
        Definition::new(
            "C:\\Docs".to_string(),
            target,
            include.iter().map(|s| w(s)).collect(),
            exclude.iter().map(|s| w(s)).collect(),
            options,
            "t definition 1".to_string(),
        )
    }

    const NONE: Attrs = Attrs {
        hidden: false,
        system: false,
        reparse: false,
        online_only: false,
        pinned: false,
    };

    fn file(d: &Definition, p: &str) -> Judge {
        d.judge(p, EntryKind::File, NONE)
    }

    fn dir(d: &Definition, p: &str) -> Judge {
        d.judge(p, EntryKind::Dir, NONE)
    }

    #[test]
    fn path_rules_2_1_default_target_is_name() {
        assert_eq!(MatchTarget::default(), MatchTarget::Name);
    }

    #[test]
    fn path_rules_2_2_name_target_matches_the_whole_name_with_extension() {
        let d = def(MatchTarget::Name, &["report.pdf"], &[], Options::default());
        assert_eq!(file(&d, "C:\\Docs\\sub\\Report.PDF"), Judge::Include);
        let d = def(MatchTarget::Name, &["report"], &[], Options::default());
        assert_eq!(file(&d, "C:\\Docs\\report.pdf"), Judge::Skip);
        // 親ディレクトリの名前は、照合の対象にならない。
        let d = def(MatchTarget::Name, &["sub"], &[], Options::default());
        assert_eq!(file(&d, "C:\\Docs\\sub\\a.txt"), Judge::Skip);
    }

    #[test]
    fn path_rules_2_3_path_target_matches_the_whole_canonical_path() {
        let d = def(
            MatchTarget::Path,
            &["C:\\Docs\\*\\a.txt"],
            &[],
            Options::default(),
        );
        assert_eq!(file(&d, "C:\\Docs\\sub\\a.txt"), Judge::Include);
        assert_eq!(file(&d, "C:\\Docs\\sub\\b.txt"), Judge::Skip);
        let d = def(MatchTarget::Path, &["a.txt"], &[], Options::default());
        assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Skip);
        let d = def(MatchTarget::Path, &["*\\a.txt"], &[], Options::default());
        assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Include);
    }

    #[test]
    fn path_rules_3_1_any_include_pattern_matches() {
        let d = def(
            MatchTarget::Name,
            &["*.docx", "*.xlsx"],
            &[],
            Options::default(),
        );
        assert_eq!(file(&d, "C:\\Docs\\a.docx"), Judge::Include);
        assert_eq!(file(&d, "C:\\Docs\\a.xlsx"), Judge::Include);
        assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Skip);
    }

    #[test]
    fn path_rules_3_2_no_include_pattern_means_all_files() {
        let d = def(MatchTarget::Name, &[], &[], Options::default());
        assert_eq!(file(&d, "C:\\Docs\\anything"), Judge::Include);
    }

    #[test]
    fn path_rules_3_3_and_3_4_exclude_wins_over_include() {
        let d = def(
            MatchTarget::Name,
            &["*.txt"],
            &["~$*", "*.tmp"],
            Options::default(),
        );
        assert_eq!(file(&d, "C:\\Docs\\~$a.txt"), Judge::Skip);
        assert_eq!(file(&d, "C:\\Docs\\a.tmp"), Judge::Skip);
        assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Include);
    }

    #[test]
    fn path_rules_3_5_excluded_directory_skips_its_subtree() {
        let d = def(
            MatchTarget::Name,
            &[],
            &["node_modules", ".git"],
            Options::default(),
        );
        assert_eq!(dir(&d, "C:\\Docs\\p\\node_modules"), Judge::SkipSubtree);
        assert_eq!(dir(&d, "C:\\Docs\\.GIT"), Judge::SkipSubtree);
        assert_eq!(dir(&d, "C:\\Docs\\p"), Judge::Skip);
        assert!(d.is_pruned("C:\\Docs\\p\\node_modules\\x\\a.js"));
        assert!(d.is_pruned("C:\\Docs\\node_modules\\a.js"));
        assert!(!d.is_pruned("C:\\Docs\\p\\a.js"));
        // path 自身は、祖先に数えない。
        assert!(!d.is_pruned("C:\\Docs\\p\\node_modules"));
    }

    #[test]
    fn path_rules_3_5_path_target_excludes_a_directory_by_full_path() {
        let d = def(
            MatchTarget::Path,
            &[],
            &["C:\\Docs\\private*"],
            Options::default(),
        );
        assert_eq!(dir(&d, "C:\\Docs\\private"), Judge::SkipSubtree);
        assert_eq!(dir(&d, "C:\\Docs\\x\\private"), Judge::Skip);
        assert!(d.is_pruned("C:\\Docs\\private\\a.txt"));
        assert!(!d.is_pruned("C:\\Docs\\x\\a.txt"));
    }

    /// 根が `\` で終わる定義（`C:\`）でも、祖先の終端を誤らない（全体レビュー S1）。
    #[test]
    fn path_rules_3_5_is_pruned_with_a_root_ending_in_a_separator() {
        let d = Definition::new(
            "C:\\".to_string(),
            MatchTarget::Path,
            vec![],
            vec![w("C:\\Users\\*\\AppData")],
            Options::default(),
            "t definition 1".to_string(),
        );
        assert_eq!(dir(&d, "C:\\Users\\bob\\AppData"), Judge::SkipSubtree);
        assert!(d.is_pruned("C:\\Users\\bob\\AppData\\x.txt"));
        assert!(d.is_pruned("C:\\Users\\bob\\AppData\\a\\b\\x.txt"));
        assert!(!d.is_pruned("C:\\Users\\bob\\Docs\\x.txt"));
        // 非 ASCII の成分でも、文字の途中で切らない。
        let d = Definition::new(
            "C:\\".to_string(),
            MatchTarget::Path,
            vec![],
            vec![w("C:\\ユーザー\\*\\AppData")],
            Options::default(),
            "t definition 1".to_string(),
        );
        assert!(d.is_pruned("C:\\ユーザー\\太郎\\AppData\\x.txt"));
        assert!(!d.is_pruned("C:\\ユーザー\\太郎\\Docs\\x.txt"));
        // 名前の対象では、根が `C:\` でも、成分の名前で除外される。
        let n = Definition::new(
            "C:\\".to_string(),
            MatchTarget::Name,
            vec![],
            vec![w("node_modules")],
            Options::default(),
            "t definition 1".to_string(),
        );
        assert!(n.is_pruned("C:\\p\\q\\node_modules\\x\\a.js"));
        assert!(!n.is_pruned("C:\\p\\q\\a.js"));
    }

    #[test]
    fn path_rules_4_1_recurse_false_limits_to_direct_children() {
        let o = Options {
            recurse: false,
            ..Options::default()
        };
        let d = def(MatchTarget::Name, &[], &[], o);
        assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Include);
        assert_eq!(file(&d, "C:\\Docs\\sub\\a.txt"), Judge::Skip);
        assert_eq!(dir(&d, "C:\\Docs\\sub\\deep"), Judge::SkipSubtree);
        assert!(Options::default().recurse);
    }

    #[test]
    fn path_rules_4_2_and_4_3_hidden_and_system_options() {
        let h = Attrs {
            hidden: true,
            ..NONE
        };
        let s = Attrs {
            system: true,
            ..NONE
        };
        let d = def(MatchTarget::Name, &[], &[], Options::default());
        assert_eq!(d.judge("C:\\Docs\\a", EntryKind::File, h), Judge::Include);
        assert_eq!(d.judge("C:\\Docs\\a", EntryKind::File, s), Judge::Skip);
        assert_eq!(
            d.judge("C:\\Docs\\a", EntryKind::Dir, s),
            Judge::SkipSubtree
        );
        let o = Options {
            hidden: false,
            system: true,
            ..Options::default()
        };
        let d = def(MatchTarget::Name, &[], &[], o);
        assert_eq!(d.judge("C:\\Docs\\a", EntryKind::File, h), Judge::Skip);
        assert_eq!(
            d.judge("C:\\Docs\\a", EntryKind::Dir, h),
            Judge::SkipSubtree
        );
        assert_eq!(d.judge("C:\\Docs\\a", EntryKind::File, s), Judge::Include);
    }

    #[test]
    fn path_rules_4_4_links_are_followed_only_when_enabled() {
        let r = Attrs {
            reparse: true,
            ..NONE
        };
        let d = def(MatchTarget::Name, &[], &[], Options::default());
        assert_eq!(
            d.judge("C:\\Docs\\link", EntryKind::Dir, r),
            Judge::SkipSubtree
        );
        // ファイルのリンクは、辿る対象でないため、通常どおり判定する。
        assert_eq!(
            d.judge("C:\\Docs\\link.lnk", EntryKind::File, r),
            Judge::Include
        );
        let o = Options {
            follow_links: true,
            ..Options::default()
        };
        let d = def(MatchTarget::Name, &[], &[], o);
        assert_eq!(d.judge("C:\\Docs\\link", EntryKind::Dir, r), Judge::Skip);
    }

    #[test]
    fn path_rules_4_4_an_unfollowed_link_directory_is_registered_without_its_contents() {
        let r = Attrs {
            reparse: true,
            ..NONE
        };
        let dirs = |follow_links: bool| Options {
            include_dirs: true,
            follow_links,
            ..Options::default()
        };
        // 辿らない設定: リンク自体は登録し、配下は辿らない。 辿る設定: 通常のディレクトリと同じ。
        let d = def(MatchTarget::Name, &[], &[], dirs(false));
        assert_eq!(
            d.judge("C:\\Docs\\link", EntryKind::Dir, r),
            Judge::IncludeNoDescend
        );
        let d = def(MatchTarget::Name, &[], &[], dirs(true));
        assert_eq!(d.judge("C:\\Docs\\link", EntryKind::Dir, r), Judge::Include);
        // 登録しない規則（隠し属性、除外、含めるパターン）に当たるリンクは、登録も、配下も辿らない。
        let hidden_link = Attrs { hidden: true, ..r };
        let no_hidden = Options {
            hidden: false,
            ..dirs(false)
        };
        let d = def(MatchTarget::Name, &[], &[], no_hidden);
        assert_eq!(
            d.judge("C:\\Docs\\link", EntryKind::Dir, hidden_link),
            Judge::SkipSubtree
        );
        let d = def(MatchTarget::Name, &[], &["link"], dirs(false));
        assert_eq!(
            d.judge("C:\\Docs\\link", EntryKind::Dir, r),
            Judge::SkipSubtree
        );
        let d = def(MatchTarget::Name, &["*.txt"], &[], dirs(false));
        assert_eq!(
            d.judge("C:\\Docs\\link", EntryKind::Dir, r),
            Judge::SkipSubtree
        );
    }

    #[test]
    fn path_rules_4_4_judge_tells_registration_and_descent_apart() {
        let cases = [
            (Judge::Include, true, true),
            (Judge::Skip, false, true),
            (Judge::SkipSubtree, false, false),
            (Judge::IncludeNoDescend, true, false),
        ];
        for (j, registers, descends) in cases {
            assert_eq!(
                (j.registers(), j.descends()),
                (registers, descends),
                "{j:?}"
            );
        }
    }

    #[test]
    fn path_rules_4_6_directories_are_registered_only_with_include_dirs() {
        let d = def(MatchTarget::Name, &[], &[], Options::default());
        assert_eq!(dir(&d, "C:\\Docs\\sub"), Judge::Skip);
        let o = Options {
            include_dirs: true,
            ..Options::default()
        };
        let d = def(MatchTarget::Name, &["s*"], &[], o);
        assert_eq!(dir(&d, "C:\\Docs\\sub"), Judge::Include);
        assert_eq!(dir(&d, "C:\\Docs\\other"), Judge::Skip);
        let d = def(MatchTarget::Name, &["s*"], &["sub"], o);
        assert_eq!(dir(&d, "C:\\Docs\\sub"), Judge::SkipSubtree);
    }

    #[test]
    fn path_rules_judge_outside_the_root_is_skipped() {
        let d = def(MatchTarget::Name, &[], &[], Options::default());
        assert_eq!(file(&d, "C:\\Other\\a.txt"), Judge::Skip);
        assert_eq!(file(&d, "C:\\DocsX\\a.txt"), Judge::Skip);
        assert_eq!(file(&d, "C:\\Docs"), Judge::Skip);
        assert_eq!(file(&d, "D:\\Docs\\a.txt"), Judge::Skip);
        assert_eq!(file(&d, "c:\\docs\\a.txt"), Judge::Include); // ASCII の大文字小文字は区別しない
    }

    #[test]
    fn path_rules_judge_works_for_a_drive_root() {
        let d = Definition::new(
            "C:\\".to_string(),
            MatchTarget::Name,
            vec![],
            vec![w("Windows")],
            Options::default(),
            "t".to_string(),
        );
        assert_eq!(file(&d, "C:\\a.txt"), Judge::Include);
        assert_eq!(dir(&d, "C:\\Windows"), Judge::SkipSubtree);
        assert!(d.is_pruned("C:\\Windows\\x.dll"));
        assert!(!d.is_pruned("C:\\x.dll"));
    }

    #[test]
    fn path_rules_3_6_path_sensitive_and_canonical_are_stable() {
        let a = def(MatchTarget::Name, &["*.a", "*.b"], &[], Options::default());
        assert!(!a.path_sensitive());
        assert!(def(MatchTarget::Path, &[], &[], Options::default()).path_sensitive());
        assert!(def(MatchTarget::Name, &[], &["x"], Options::default()).path_sensitive());
        let reordered = def(MatchTarget::Name, &["*.b", "*.a"], &[], Options::default());
        assert_eq!(a.canonical(), reordered.canonical());
        assert_eq!(a.canonical(), a.clone().canonical());
        let other = def(MatchTarget::Name, &["*.a", "*.c"], &[], Options::default());
        assert_ne!(a.canonical(), other.canonical());
        let o = Options {
            hidden: false,
            ..Options::default()
        };
        assert_ne!(
            a.canonical(),
            def(MatchTarget::Name, &["*.a", "*.b"], &[], o).canonical()
        );
        // 種別の違いと、区切りを含むソースを、取り違えない。
        let rx = Definition::new(
            "C:\\Docs".to_string(),
            MatchTarget::Name,
            vec![pat(PatternKind::Regex, "a,w1:b")],
            vec![],
            Options::default(),
            String::new(),
        );
        let wc = Definition::new(
            "C:\\Docs".to_string(),
            MatchTarget::Name,
            vec![w("a,w1:b")],
            vec![],
            Options::default(),
            String::new(),
        );
        assert_ne!(rx.canonical(), wc.canonical());
    }

    /// 乱数のパスとパターンで、同じ入力が常に同じ結果を返し、`is_pruned` が祖先の `judge` と一致する。
    #[test]
    fn path_rules_3_6_judge_is_deterministic_and_prune_agrees_with_judge() {
        let mut seed = 0x1234_5678_9abc_def0_u64;
        let mut next = move |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            usize::try_from(seed >> 33).unwrap() % n
        };
        let names = [
            "a",
            "B",
            "node_modules",
            "x.txt",
            "Y.TXT",
            "日本",
            ".git",
            "tmp~",
        ];
        let patterns = ["*", "*.txt", "node_modules", ".g*", "?", "*~", "日*", "b"];
        for _ in 0..300 {
            let inc: Vec<&str> = (0..next(3))
                .map(|_| patterns[next(patterns.len())])
                .collect();
            let exc: Vec<&str> = (0..next(3))
                .map(|_| patterns[next(patterns.len())])
                .collect();
            let target = if next(2) == 0 {
                MatchTarget::Name
            } else {
                MatchTarget::Path
            };
            let exc: Vec<String> = exc
                .iter()
                .map(|p| {
                    if target == MatchTarget::Path {
                        format!("*\\{p}")
                    } else {
                        (*p).to_string()
                    }
                })
                .collect();
            let exc_ref: Vec<&str> = exc.iter().map(String::as_str).collect();
            let d = def(target, &inc, &exc_ref, Options::default());
            let depth = 1 + next(4);
            let mut path = "C:\\Docs".to_string();
            for _ in 0..depth {
                path.push('\\');
                path.push_str(names[next(names.len())]);
            }
            for kind in [EntryKind::File, EntryKind::Dir] {
                assert_eq!(
                    d.judge(&path, kind, NONE),
                    d.clone().judge(&path, kind, NONE)
                );
            }
            // 祖先のどれかのディレクトリが SkipSubtree になることと、is_pruned が一致する。
            let mut any_ancestor_pruned = false;
            let mut ancestor = String::from("C:\\Docs");
            let comps: Vec<&str> = path["C:\\Docs\\".len()..].split('\\').collect();
            for c in &comps[..comps.len() - 1] {
                ancestor.push('\\');
                ancestor.push_str(c);
                if d.judge(&ancestor, EntryKind::Dir, NONE) == Judge::SkipSubtree {
                    any_ancestor_pruned = true;
                }
            }
            assert_eq!(d.is_pruned(&path), any_ancestor_pruned, "{path} {exc:?}");
        }
    }

    // ---- 共通の除外リスト（`path-rules/10`）----

    fn rx(s: &str) -> Pattern {
        pat(PatternKind::Regex, s)
    }

    fn with_global(target: MatchTarget, include: &[&str], patterns: Vec<Pattern>) -> Definition {
        def(target, include, &[], Options::default()).with_global_exclude(patterns)
    }

    #[test]
    fn path_rules_10_2_global_entries_match_the_full_path_even_when_the_target_is_the_name() {
        for target in [MatchTarget::Name, MatchTarget::Path] {
            let d = with_global(
                target,
                &[],
                vec![w("C:\\Docs\\Tmp\\*"), w("C:\\Docs\\a.txt")],
            );
            assert_eq!(file(&d, "C:\\Docs\\Tmp\\x.txt"), Judge::Skip, "{target:?}");
            assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Skip, "完全なパスの指定");
            assert_eq!(file(&d, "C:\\Docs\\b.txt"), Judge::Include, "{target:?}");
            // 名前だけでは、一致しない（フルパスに照合する）
            assert_eq!(
                file(&d, "C:\\Docs\\Sub\\a.txt"),
                Judge::Include,
                "{target:?}"
            );
        }
    }

    #[test]
    fn path_rules_10_3_a_global_entry_beats_the_include_patterns_and_attributes_are_not_needed() {
        let d = with_global(MatchTarget::Name, &["*.txt"], vec![w("C:\\Docs\\keep.txt")]);
        assert_eq!(file(&d, "C:\\Docs\\keep.txt"), Judge::Skip);
        assert_eq!(file(&d, "C:\\Docs\\other.txt"), Judge::Include);
    }

    #[test]
    fn path_rules_10_4_a_matching_directory_skips_its_whole_subtree_and_prunes_its_descendants() {
        let d = with_global(
            MatchTarget::Name,
            &[],
            vec![w("C:\\Docs\\Tmp"), rx(r"(?i)\\node_modules$")],
        );
        assert_eq!(dir(&d, "C:\\Docs\\Tmp"), Judge::SkipSubtree);
        assert_eq!(dir(&d, "C:\\Docs\\A\\node_modules"), Judge::SkipSubtree);
        assert_eq!(dir(&d, "C:\\Docs\\Tmp2"), Judge::Skip);
        // 配下の通知は、除外の対象として捨てられる
        assert!(d.is_pruned("C:\\Docs\\Tmp\\x\\y.txt"));
        assert!(d.is_pruned("C:\\Docs\\A\\node_modules\\p\\i.js"));
        assert!(!d.is_pruned("C:\\Docs\\Other\\y.txt"));
        // 自分自身は、`is_pruned` の対象にしない（`judge` が判定する）
        assert!(!d.is_pruned("C:\\Docs\\Tmp"));
    }

    #[test]
    fn path_rules_10_5_a_definition_whose_root_or_ancestor_is_excluded_registers_nothing() {
        for pattern in ["C:\\Docs", "C:", "C:\\"] {
            let d = with_global(MatchTarget::Name, &[], vec![w(pattern)]);
            assert!(d.is_root_excluded(), "{pattern}");
            assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Skip, "{pattern}");
            assert_eq!(dir(&d, "C:\\Docs\\Sub"), Judge::SkipSubtree, "{pattern}");
            assert!(d.is_pruned("C:\\Docs\\Sub\\a.txt"), "{pattern}");
        }
        // 祖先でも、根でもない、似た名前のディレクトリは、除外しない
        for pattern in ["C:\\Doc", "C:\\Docs2", "D:\\Docs", "C:\\Docs\\Sub"] {
            let d = with_global(MatchTarget::Name, &[], vec![w(pattern)]);
            assert!(!d.is_root_excluded(), "{pattern}");
            assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Include, "{pattern}");
        }
    }

    #[test]
    fn path_rules_10_9_the_global_list_changes_the_fingerprint_text_only_when_it_is_not_empty() {
        let plain = def(MatchTarget::Name, &[], &[], Options::default());
        let before = plain.canonical();
        let empty = plain.clone().with_global_exclude(Vec::new());
        assert_eq!(
            empty.canonical(),
            before,
            "空のリストは、従来の文字列と同じ"
        );
        let a = plain
            .clone()
            .with_global_exclude(vec![w("C:\\x"), w("C:\\y")]);
        let b = plain
            .clone()
            .with_global_exclude(vec![w("C:\\y"), w("C:\\x")]);
        let c = plain.clone().with_global_exclude(vec![w("C:\\x")]);
        assert_ne!(a.canonical(), before);
        assert_eq!(a.canonical(), b.canonical(), "要素の順序は影響しない");
        assert_ne!(a.canonical(), c.canonical());
        // 種別が違えば、同じソースでも異なる
        let wild = plain.clone().with_global_exclude(vec![w("abc")]);
        let regex = plain.with_global_exclude(vec![rx("abc")]);
        assert_ne!(wild.canonical(), regex.canonical());
    }

    #[test]
    fn path_rules_10_4_a_definition_with_a_global_list_is_path_sensitive() {
        let plain = def(MatchTarget::Name, &[], &[], Options::default());
        assert!(!plain.path_sensitive());
        assert!(plain.with_global_exclude(vec![w("C:\\x")]).path_sensitive());
    }

    #[test]
    fn path_rules_10_10_the_same_input_gives_the_same_result_every_time() {
        let d = with_global(MatchTarget::Path, &["*.txt"], vec![w("C:\\Docs\\Tmp\\*")]);
        for _ in 0..3 {
            assert_eq!(file(&d, "C:\\Docs\\Tmp\\a.txt"), Judge::Skip);
            assert_eq!(file(&d, "C:\\Docs\\a.txt"), Judge::Include);
        }
    }
}
