//! 索引の構成（PoC-01 で比較する）。

use crate::synth::{Corpus, NO_PARENT};
use memchr::{memchr, memchr2, memmem};
use std::collections::HashMap;

/// ASCII の大文字小文字の扱い。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CaseMode {
    /// 検索の最中に ASCII だけを畳み込む（構成 A）。
    FoldOnTheFly,
    /// ASCII を小文字にした複製を持ち、そこで検索する（構成 B）。
    LoweredCopy,
}

/// パスを含めた検索の持ち方。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathMode {
    /// ファイル名のみ。
    NameOnly,
    /// 項目ごとに絶対パス全体を連結して持つ（P1）。
    FullPathArena,
    /// ディレクトリの表を持ち、必要なときに組み立てる（P2）。
    DirTable,
}

/// 検索語（半角スペース区切りの AND）。
pub struct Terms {
    lowered: Vec<Vec<u8>>,
    finders: Vec<memmem::Finder<'static>>,
    primary: usize,
}

impl Terms {
    /// 検索語を解釈する。空の語は作らない。
    pub fn parse(input: &str) -> Self {
        let lowered: Vec<Vec<u8>> = input
            .split(' ')
            .filter(|t| !t.is_empty())
            .map(|t| t.to_ascii_lowercase().into_bytes())
            .collect();
        let finders = lowered.iter().map(|n| memmem::Finder::new(n).into_owned()).collect();
        let primary = (0..lowered.len()).max_by_key(|&i| lowered[i].len()).unwrap_or(0);
        Self { lowered, finders, primary }
    }

    /// 語がないか。
    pub fn is_empty(&self) -> bool {
        self.lowered.is_empty()
    }
}

/// 連続した文字列領域。項目は NUL で区切る。
pub struct Arena {
    pub text: String,
    /// 項目の開始位置。最後に、全体の長さを足してある（項目数 + 1 個）。
    pub starts: Vec<u32>,
}

impl Arena {
    fn with_capacity(items: usize, bytes: usize) -> Self {
        let mut starts = Vec::with_capacity(items + 1);
        starts.push(0);
        Self { text: String::with_capacity(bytes), starts }
    }

    fn push(&mut self, s: &str) {
        self.text.push_str(s);
        self.text.push('\0');
        self.starts.push(self.text.len() as u32);
    }

    fn item_range(&self, i: usize) -> (usize, usize) {
        (self.starts[i] as usize, self.starts[i + 1] as usize - 1)
    }

    /// 項目数。
    pub fn len(&self) -> usize {
        self.starts.len() - 1
    }

    /// 項目が空か。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 項目の文字列。
    pub fn item(&self, i: usize) -> &str {
        let (s, e) = self.item_range(i);
        &self.text[s..e]
    }

    fn bytes(&self) -> usize {
        self.text.len() + self.starts.len() * 4
    }
}

/// ASCII の大文字小文字を区別せずに探す。`needle` は小文字化済み。
fn ci_find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let first = needle[0];
    let upper = first.to_ascii_uppercase();
    let mut i = from;
    while i < hay.len() {
        let rel = if first == upper {
            memchr(first, &hay[i..])?
        } else {
            memchr2(first, upper, &hay[i..])?
        };
        let p = i + rel;
        let end = p + needle.len();
        if end > hay.len() {
            return None;
        }
        if hay[p + 1..end].iter().zip(&needle[1..]).all(|(h, n)| h.to_ascii_lowercase() == *n) {
            return Some(p);
        }
        i = p + 1;
    }
    None
}

/// 走査に使う文字列領域の見え方。
struct View<'a> {
    text: &'a [u8],
    lower: Option<&'a [u8]>,
    starts: &'a [u32],
}

impl View<'_> {
    fn find(&self, terms: &Terms, term: usize, hay_range: (usize, usize), from: usize) -> Option<usize> {
        let (lo, hi) = hay_range;
        match self.lower {
            Some(lower) => terms.finders[term].find(&lower[from..hi]).map(|p| p + from),
            None => ci_find(&self.text[lo..hi], &terms.lowered[term], from - lo).map(|p| p + lo),
        }
    }

    fn item_has_all(&self, terms: &Terms, i: usize, skip: Option<usize>) -> bool {
        let s = self.starts[i] as usize;
        let e = self.starts[i + 1] as usize - 1;
        (0..terms.lowered.len()).filter(|t| Some(*t) != skip).all(|t| self.find(terms, t, (s, e), s).is_some())
    }

    /// 項目 [lo, hi) を走査し、すべての語を含む項目の番号を返す。
    fn scan(&self, terms: &Terms, lo: usize, hi: usize, alive: &[bool]) -> Vec<u32> {
        let mut out = Vec::new();
        if lo >= hi {
            return out;
        }
        if terms.is_empty() {
            return (lo..hi).filter(|&i| alive[i]).map(|i| i as u32).collect();
        }
        let limit = self.starts[hi] as usize;
        let mut cursor = self.starts[lo] as usize;
        while cursor < limit {
            let Some(pos) = self.find(terms, terms.primary, (self.starts[lo] as usize, limit), cursor)
            else {
                break;
            };
            let i = lo + self.starts[lo..hi].partition_point(|&s| (s as usize) <= pos) - 1;
            if alive[i] && self.item_has_all(terms, i, Some(terms.primary)) {
                out.push(i as u32);
            }
            cursor = self.starts[i + 1] as usize;
        }
        out
    }
}

/// ディレクトリの節。
struct DirNode {
    parent: u32,
    name: String,
}

/// UTF-8 の索引（構成 A、B と、パスの持ち方 P1、P2）。
pub struct ArenaIndex {
    names: Arena,
    names_lower: Option<String>,
    item_dir: Vec<u32>,
    alive: Vec<bool>,
    dirs: Vec<DirNode>,
    children: Vec<Vec<u32>>,
    dir_paths: Vec<String>,
    dir_paths_lower: Vec<String>,
    paths: Option<Arena>,
    paths_lower: Option<String>,
    case_mode: CaseMode,
    path_mode: PathMode,
}

impl ArenaIndex {
    /// 合成データから索引を構築する。
    pub fn build(corpus: &Corpus, case_mode: CaseMode, path_mode: PathMode) -> Self {
        let mut names = Arena::with_capacity(corpus.files.len(), corpus.name_bytes() + corpus.files.len());
        let mut item_dir = Vec::with_capacity(corpus.files.len());
        for f in &corpus.files {
            names.push(&f.name);
            item_dir.push(f.dir);
        }
        let dirs: Vec<DirNode> =
            corpus.dirs.iter().map(|d| DirNode { parent: d.parent, name: d.name.clone() }).collect();
        let mut children = vec![Vec::new(); dirs.len()];
        for (i, d) in dirs.iter().enumerate() {
            if d.parent != NO_PARENT {
                children[d.parent as usize].push(i as u32);
            }
        }
        let mut index = Self {
            names_lower: (case_mode == CaseMode::LoweredCopy).then(|| names.text.to_ascii_lowercase()),
            alive: vec![true; corpus.files.len()],
            names,
            item_dir,
            dir_paths: vec![String::new(); dirs.len()],
            dir_paths_lower: vec![String::new(); dirs.len()],
            dirs,
            children,
            paths: None,
            paths_lower: None,
            case_mode,
            path_mode,
        };
        let roots: Vec<u32> = (0..index.dirs.len() as u32).filter(|d| index.dirs[*d as usize].parent == NO_PARENT).collect();
        for root in roots {
            index.recompute_dir_paths(root);
        }
        if path_mode == PathMode::FullPathArena {
            index.rebuild_paths();
        }
        index
    }

    /// 項目数（削除済みを含む）。
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// 項目が空か。
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// 生きている項目の数。
    pub fn alive_count(&self) -> usize {
        self.alive.iter().filter(|a| **a).count()
    }

    /// 項目の名前。
    pub fn name(&self, id: u32) -> &str {
        self.names.item(id as usize)
    }

    /// 項目が属するディレクトリのパス。
    pub fn dir_path_of(&self, id: u32) -> &str {
        &self.dir_paths[self.item_dir[id as usize] as usize]
    }

    /// 項目が属するディレクトリの番号。
    pub fn dir_of(&self, id: u32) -> u32 {
        self.item_dir[id as usize]
    }

    /// 項目の絶対パスを組み立てる。
    pub fn full_path(&self, id: u32) -> String {
        format!("{}\\{}", self.dir_paths[self.item_dir[id as usize] as usize], self.name(id))
    }

    /// 索引の概算のメモリ使用量（バイト）。
    pub fn memory_bytes(&self) -> usize {
        self.names.bytes()
            + self.names_lower.as_ref().map_or(0, |l| l.len())
            + self.item_dir.len() * 4
            + self.alive.len()
            + self.dirs.iter().map(|d| d.name.len() + 32).sum::<usize>()
            + self.dir_paths.iter().map(|p| p.len() + 24).sum::<usize>()
            + self.dir_paths_lower.iter().map(|p| p.len() + 24).sum::<usize>()
            + self.paths.as_ref().map_or(0, Arena::bytes)
            + self.paths_lower.as_ref().map_or(0, |l| l.len())
    }

    fn name_view(&self) -> View<'_> {
        View {
            text: self.names.text.as_bytes(),
            lower: self.names_lower.as_deref().map(str::as_bytes),
            starts: &self.names.starts,
        }
    }

    /// 名前を検索する。
    ///
    /// Args:
    ///     terms: 検索語。
    ///     threads: 走査のスレッド数。
    pub fn search_names(&self, terms: &Terms, threads: usize) -> Vec<u32> {
        let view = self.name_view();
        parallel_scan(self.len(), threads, |lo, hi| view.scan(terms, lo, hi, &self.alive))
    }

    /// パスを含めて検索する。構成は構築時の `PathMode` による。
    pub fn search_paths(&self, terms: &Terms, threads: usize) -> Vec<u32> {
        match self.path_mode {
            PathMode::FullPathArena => {
                let paths = self.paths.as_ref().expect("P1 の構築が必要");
                let view = View {
                    text: paths.text.as_bytes(),
                    lower: self.paths_lower.as_deref().map(str::as_bytes),
                    starts: &paths.starts,
                };
                parallel_scan(self.len(), threads, |lo, hi| view.scan(terms, lo, hi, &self.alive))
            }
            PathMode::DirTable => parallel_scan(self.len(), threads, |lo, hi| self.scan_dir_table(terms, lo, hi)),
            PathMode::NameOnly => self.search_names(terms, threads),
        }
    }

    /// P2: 項目ごとに「ディレクトリのパス + 名前」を組み立てて照合する。
    fn scan_dir_table(&self, terms: &Terms, lo: usize, hi: usize) -> Vec<u32> {
        let mut out = Vec::new();
        let mut buf: Vec<u8> = Vec::with_capacity(512);
        let lowered = self.case_mode == CaseMode::LoweredCopy;
        for i in lo..hi {
            if !self.alive[i] {
                continue;
            }
            buf.clear();
            let dir = self.item_dir[i] as usize;
            let (s, e) = self.names.item_range(i);
            if lowered {
                buf.extend_from_slice(self.dir_paths_lower[dir].as_bytes());
                buf.push(b'\\');
                buf.extend_from_slice(&self.names_lower.as_ref().unwrap().as_bytes()[s..e]);
            } else {
                buf.extend_from_slice(self.dir_paths[dir].as_bytes());
                buf.push(b'\\');
                buf.extend_from_slice(&self.names.text.as_bytes()[s..e]);
            }
            let ok = (0..terms.lowered.len()).all(|t| {
                if lowered {
                    terms.finders[t].find(&buf).is_some()
                } else {
                    ci_find(&buf, &terms.lowered[t], 0).is_some()
                }
            });
            if ok {
                out.push(i as u32);
            }
        }
        out
    }

    /// 前回の結果の集合を、検索語で絞り込む（名前のみ）。
    pub fn refine_names(&self, previous: &[u32], terms: &Terms) -> Vec<u32> {
        let view = self.name_view();
        previous
            .iter()
            .copied()
            .filter(|&id| self.alive[id as usize] && view.item_has_all(terms, id as usize, None))
            .collect()
    }

    fn recompute_dir_paths(&mut self, root: u32) -> usize {
        let mut queue = vec![root];
        let mut count = 0usize;
        while let Some(d) = queue.pop() {
            let node = &self.dirs[d as usize];
            let path = if node.parent == NO_PARENT {
                node.name.clone()
            } else {
                format!("{}\\{}", self.dir_paths[node.parent as usize], node.name)
            };
            self.dir_paths_lower[d as usize] = path.to_ascii_lowercase();
            self.dir_paths[d as usize] = path;
            queue.extend(self.children[d as usize].iter().copied());
            count += 1;
        }
        count
    }

    fn rebuild_paths(&mut self) {
        let mut arena = Arena::with_capacity(self.len(), self.names.text.len() * 4);
        for i in 0..self.len() {
            let dir = self.item_dir[i] as usize;
            arena.push(&format!("{}\\{}", self.dir_paths[dir], self.names.item(i)));
        }
        self.paths_lower =
            (self.case_mode == CaseMode::LoweredCopy).then(|| arena.text.to_ascii_lowercase());
        self.paths = Some(arena);
    }

    /// ファイルを追加する（末尾に足す）。
    pub fn add_file(&mut self, dir: u32, name: &str) -> u32 {
        let id = self.names.len() as u32;
        self.names.push(name);
        if let Some(l) = self.names_lower.as_mut() {
            l.push_str(&name.to_ascii_lowercase());
            l.push('\0');
        }
        self.item_dir.push(dir);
        self.alive.push(true);
        if let Some(p) = self.paths.as_mut() {
            let full = format!("{}\\{}", self.dir_paths[dir as usize], name);
            p.push(&full);
            if let Some(l) = self.paths_lower.as_mut() {
                l.push_str(&full.to_ascii_lowercase());
                l.push('\0');
            }
        }
        id
    }

    /// ファイルを削除する（印を付ける）。
    pub fn delete_file(&mut self, id: u32) {
        self.alive[id as usize] = false;
    }

    /// ディレクトリの名前を変更する。配下の項目のパスを更新する。
    ///
    /// Returns:
    ///     更新したディレクトリの数。P1 では、パスの領域の全体を作り直す。
    pub fn rename_dir(&mut self, dir: u32, new_name: &str) -> usize {
        self.dirs[dir as usize].name = new_name.to_string();
        let affected = self.recompute_dir_paths(dir);
        if self.path_mode == PathMode::FullPathArena {
            self.rebuild_paths();
        }
        affected
    }

    /// ディレクトリの配下（自身を含む）のファイル数を数える。
    pub fn files_under(&self, dir: u32) -> usize {
        let mut under = vec![false; self.dirs.len()];
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            under[d as usize] = true;
            stack.extend(self.children[d as usize].iter().copied());
        }
        self.item_dir.iter().filter(|d| under[**d as usize]).count()
    }

    /// 子の多い（配下のファイルが多い）ディレクトリの番号。
    pub fn largest_subtree_dir(&self) -> u32 {
        // 根の直下の子のうち、配下のファイルが最も多いもの。
        let mut best = (0usize, 0u32);
        for &c in &self.children[0] {
            let n = self.files_under(c);
            if n >= best.0 {
                best = (n, c);
            }
        }
        best.1
    }
}

/// 項目の範囲をスレッドに分けて走査し、結果をつなぐ。
fn parallel_scan<F>(items: usize, threads: usize, scan: F) -> Vec<u32>
where
    F: Fn(usize, usize) -> Vec<u32> + Sync,
{
    let threads = threads.max(1);
    if threads == 1 || items < 1024 {
        return scan(0, items);
    }
    let chunk = items.div_ceil(threads);
    let scan = &scan;
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let (lo, hi) = (t * chunk, ((t + 1) * chunk).min(items));
                scope.spawn(move || scan(lo, hi))
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("走査のスレッドが異常終了")).collect()
    })
}

/// UTF-16 の索引（構成 C）。名前のみ。
pub struct Utf16Index {
    text: Vec<u16>,
    starts: Vec<u32>,
}

impl Utf16Index {
    /// 合成データから構築する。
    pub fn build(corpus: &Corpus) -> Self {
        let mut text: Vec<u16> = Vec::with_capacity(corpus.name_bytes() + corpus.files.len());
        let mut starts = Vec::with_capacity(corpus.files.len() + 1);
        starts.push(0u32);
        for f in &corpus.files {
            text.extend(f.name.encode_utf16());
            text.push(0);
            starts.push(text.len() as u32);
        }
        Self { text, starts }
    }

    /// 項目数。
    pub fn len(&self) -> usize {
        self.starts.len() - 1
    }

    /// 項目が空か。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 概算のメモリ使用量（バイト）。
    pub fn memory_bytes(&self) -> usize {
        self.text.len() * 2 + self.starts.len() * 4
    }

    /// 名前を検索する。
    pub fn search_names(&self, terms: &Terms, threads: usize) -> Vec<u32> {
        let needles: Vec<Vec<u16>> = terms
            .lowered
            .iter()
            .map(|n| String::from_utf8_lossy(n).encode_utf16().collect())
            .collect();
        parallel_scan(self.len(), threads, |lo, hi| self.scan(&needles, terms.primary, lo, hi))
    }

    fn scan(&self, needles: &[Vec<u16>], primary: usize, lo: usize, hi: usize) -> Vec<u32> {
        let mut out = Vec::new();
        if needles.is_empty() {
            return (lo..hi).map(|i| i as u32).collect();
        }
        let limit = self.starts[hi.max(lo)] as usize;
        let mut cursor = self.starts[lo] as usize;
        while cursor < limit {
            let Some(pos) = ci_find16(&self.text[..limit], &needles[primary], cursor) else { break };
            let i = lo + self.starts[lo..hi].partition_point(|&s| (s as usize) <= pos) - 1;
            let (s, e) = (self.starts[i] as usize, self.starts[i + 1] as usize - 1);
            let ok = needles
                .iter()
                .enumerate()
                .filter(|(t, _)| *t != primary)
                .all(|(_, n)| ci_find16(&self.text[s..e], n, 0).is_some());
            if ok {
                out.push(i as u32);
            }
            cursor = self.starts[i + 1] as usize;
        }
        out
    }
}

fn fold16(unit: u16) -> u16 {
    if (65..=90).contains(&unit) { unit + 32 } else { unit }
}

/// UTF-16 で、ASCII の大文字小文字を区別せずに探す。`needle` は小文字化済み。
fn ci_find16(hay: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if hay.len() < needle.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let first = needle[0];
    let mut i = from;
    while i <= last {
        if fold16(hay[i]) == first
            && hay[i + 1..i + needle.len()].iter().zip(&needle[1..]).all(|(h, n)| fold16(*h) == *n)
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// 履歴の記録。
#[derive(Clone, Copy)]
pub struct Hist {
    pub count: u32,
    pub last: u64,
}

/// ASCII の大文字小文字を区別せずに文字列を比べる。
fn cmp_ci(a: &str, b: &str) -> std::cmp::Ordering {
    a.bytes().map(|c| c.to_ascii_lowercase()).cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
}

/// 一致した項目から、上位 k 件を選んで並べる。
///
/// Args:
///     index: 索引。
///     hits: 一致した項目の番号。
///     history: 履歴（項目の番号から記録）。
///     k: 返す件数。
///
/// Returns:
///     履歴のある項目を先に、回数と最終実行の順、次にファイル名の昇順で並べた上位 k 件。
pub fn rank_top(index: &ArenaIndex, hits: &[u32], history: &HashMap<u32, Hist>, k: usize) -> Vec<u32> {
    let flags: Vec<bool> = {
        let mut f = vec![false; index.len()];
        for id in history.keys() {
            f[*id as usize] = true;
        }
        f
    };
    let compare = |a: &u32, b: &u32| {
        let (ha, hb) = (
            flags[*a as usize].then(|| history[a]),
            flags[*b as usize].then(|| history[b]),
        );
        match (ha, hb) {
            (Some(x), Some(y)) => y.count.cmp(&x.count).then(y.last.cmp(&x.last)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| cmp_ci(index.name(*a), index.name(*b)))
        .then(a.cmp(b))
    };
    let mut work: Vec<u32> = hits.to_vec();
    if work.len() > k {
        work.select_nth_unstable_by(k, compare);
        work.truncate(k);
    }
    work.sort_by(compare);
    work
}
