//! インデックスのデータ構造（`index/2.2`〜`2.4`、`3.1`）。
//!
//! 名前は小文字化した領域に連結し、ディレクトリは木で持つ。 項目は、所属するディレクトリの番号と名前で識別し、
//! 同じパスの重複は、探索の表で排除する。 削除は、生存の印を外して行い、領域は、圧縮（`compacted`）で詰める。

use super::cap::CapCounter;
use super::flags::ItemFlags;
use super::lookup::{Lookup, key_hash};
use super::names::{Bitmap, NameStore};
use std::collections::HashSet;
use std::sync::Arc;

/// 親のないディレクトリ（ドライブの根）の親の番号。
pub const NO_PARENT: u32 = u32::MAX;

/// 読み取り側が、前回の結果の有効性を判断する版。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    /// 圧縮と差し替えで増える。 変わったら、前回の項目の番号は無効である。
    pub epoch: u64,
    /// 項目の領域の長さ。 `epoch` が同じ間、単調に増える。
    pub len: u64,
    /// ディレクトリの名前の変更と移動、項目の種類と属性の印の更新で増える（前回の結果の一致が、変わり得る場合）。
    pub dir_gen: u64,
}

/// 項目を追加した結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddResult {
    /// 追加した（項目の番号）。
    Added(u32),
    /// 同じパスの項目がすでにある。
    Exists(u32),
    /// 件数の上限に達した（または領域が 32 ビットを超える）。
    CapReached,
}

/// ディレクトリの深さの上限。 Windows のパスの上限（拡張形式で約 32,767 文字）に収まる深さ（1 段あたり 2 文字以上）の半分を
/// 見込む。 超える木では、`is_under` などが偽になる（全体レビュー I9）。
const MAX_DIR_DEPTH: usize = 16_384;

/// インデックス 1 つ分のデータ。
#[derive(Debug)]
pub struct IndexData {
    cap: Arc<CapCounter>,
    items: NameStore,
    item_dir: Vec<u32>,
    /// 項目の種類と属性の印（`ItemFlags` の値。 `index/9.1`）。 添字は項目の番号。
    item_flags: Vec<u8>,
    alive: Bitmap,
    live_items: u64,
    item_lookup: Lookup,
    dirs: NameStore,
    /// ディレクトリの番号から、`dirs` の名前の番号へ。 名前の変更で、新しい名前を追加して差し替える。
    dir_name: Vec<u32>,
    dir_parent: Vec<u32>,
    dir_alive: Bitmap,
    live_dirs: u64,
    dir_lookup: Lookup,
    lossy_items: Vec<(u32, Box<[u16]>)>,
    lossy_dirs: Vec<(u32, Box<[u16]>)>,
    /// 検索の対象がパスのときだけ。 ディレクトリの番号ごとの絶対パス。
    dir_paths: Option<NameStore>,
    epoch: u64,
    dir_gen: u64,
}

impl Drop for IndexData {
    fn drop(&mut self) {
        self.cap.release(self.live_items);
    }
}

impl IndexData {
    /// 空のデータを作る。 `path_target` が真なら、ディレクトリのパスの領域を持つ。
    #[must_use]
    pub fn new(cap: Arc<CapCounter>, path_target: bool) -> Self {
        Self::with_capacity(cap, path_target, 0, 0)
    }

    /// 件数を見積もって作る（復元で、追加による容量の倍増を避ける）。
    #[must_use]
    pub fn with_capacity(
        cap: Arc<CapCounter>,
        path_target: bool,
        items: usize,
        dirs: usize,
    ) -> Self {
        Self {
            cap,
            items: NameStore::with_capacity(items, items * 24),
            item_dir: Vec::with_capacity(items),
            item_flags: Vec::with_capacity(items),
            alive: Bitmap::new(),
            live_items: 0,
            item_lookup: Lookup::with_capacity(items),
            dirs: NameStore::with_capacity(dirs, dirs * 16),
            dir_name: Vec::with_capacity(dirs),
            dir_parent: Vec::with_capacity(dirs),
            dir_alive: Bitmap::new(),
            live_dirs: 0,
            dir_lookup: Lookup::with_capacity(dirs),
            lossy_items: Vec::new(),
            lossy_dirs: Vec::new(),
            dir_paths: path_target.then(NameStore::new),
            epoch: 0,
            dir_gen: 0,
        }
    }

    /// 件数の枠を計数へ返し、このデータの生存件数を 0 にする（差し替えで外した古いデータの解放の前に、枠だけを先に返す）。
    pub fn release_cap(&mut self) {
        self.cap.release(self.live_items);
        self.live_items = 0;
    }

    /// 共有の計数が、このデータの件数を、すでに数えているとき（`CapCounter::try_replace` の後）の、付け替え。
    /// 今の計数へ、枠を返し、`cap` へは、加えない。
    pub fn attach_counted(&mut self, cap: Arc<CapCounter>) {
        self.cap.release(self.live_items);
        self.cap = cap;
    }

    /// 枠が、すでに返されているとき（`CapCounter::try_replace` の後）に、このデータの生存件数を 0 にする
    /// （解放のとき、枠を、二重に返さない）。
    pub fn forget_counted(&mut self) {
        self.live_items = 0;
    }

    /// 件数の計数を、別の計数に付け替える（再構築で、私的な計数で作ったデータを差し替えるとき）。
    pub fn rebind(&mut self, cap: Arc<CapCounter>) {
        self.cap.release(self.live_items);
        cap.add_unchecked(self.live_items);
        self.cap = cap;
    }

    /// 版。
    #[must_use]
    pub fn version(&self) -> Version {
        Version {
            epoch: self.epoch,
            len: self.items.len() as u64,
            dir_gen: self.dir_gen,
        }
    }

    /// 差し替えで、版を進める。
    pub fn bump_epoch(&mut self, previous: u64) {
        self.epoch = previous + 1;
    }

    /// 生存する項目の数。
    #[must_use]
    pub fn live_items(&self) -> u64 {
        self.live_items
    }

    /// 生存するディレクトリの数。
    #[must_use]
    pub fn live_dirs(&self) -> u64 {
        self.live_dirs
    }

    /// 項目の領域の長さ（削除済みを含む）。
    #[must_use]
    pub fn item_slots(&self) -> usize {
        self.items.len()
    }

    /// ディレクトリのパスの領域を持つか。
    #[must_use]
    pub fn has_dir_paths(&self) -> bool {
        self.dir_paths.is_some()
    }

    /// 項目の名前の領域。
    #[must_use]
    pub fn names(&self) -> &NameStore {
        &self.items
    }

    /// 項目の所属ディレクトリの表。
    #[must_use]
    pub fn item_dirs(&self) -> &[u32] {
        &self.item_dir
    }

    /// 生存の印。
    #[must_use]
    pub fn alive(&self) -> &Bitmap {
        &self.alive
    }

    /// ディレクトリのパスの領域。
    #[must_use]
    pub fn dir_paths(&self) -> Option<&NameStore> {
        self.dir_paths.as_ref()
    }

    // ---- ディレクトリ ----

    fn dir_lower(&self, dir: u32) -> &[u8] {
        let name = self.dir_name.get(dir as usize).copied().unwrap_or(0);
        self.dirs.lower_bytes(name)
    }

    fn dir_is_alive(&self, dir: u32) -> bool {
        self.dir_alive.get(dir as usize)
    }

    fn dir_key_hash(&self, dir: u32) -> Option<u64> {
        let parent = *self.dir_parent.get(dir as usize)?;
        self.dir_is_alive(dir)
            .then(|| key_hash(parent, self.dir_lower(dir)))
    }

    pub(crate) fn find_child_dir(&self, parent: u32, lower_name: &[u8]) -> Option<u32> {
        self.dir_lookup.find(key_hash(parent, lower_name), |d| {
            self.dir_is_alive(d)
                && self.dir_parent.get(d as usize) == Some(&parent)
                && self.dir_lower(d) == lower_name
        })
    }

    /// パス（`C:\a\b`）のディレクトリの節を探す。 区切りは `\`。 空の成分は飛ばす。
    #[must_use]
    pub fn find_dir(&self, path: &str) -> Option<u32> {
        let mut cur = NO_PARENT;
        for comp in path.split('\\').filter(|c| !c.is_empty()) {
            cur = self.find_child_dir(cur, comp.to_ascii_lowercase().as_bytes())?;
        }
        (cur != NO_PARENT).then_some(cur)
    }

    /// パスのディレクトリの節を、なければ、根から作る。 `exact` は、最後の成分の元の UTF-16。
    /// 領域が 32 ビットを超える場合は `None`。
    pub fn ensure_dir(&mut self, path: &str, exact: Option<&[u16]>) -> Option<u32> {
        let comps: Vec<&str> = path.split('\\').filter(|c| !c.is_empty()).collect();
        let mut cur = NO_PARENT;
        for (i, comp) in comps.iter().enumerate() {
            let lower = comp.to_ascii_lowercase();
            cur = match self.find_child_dir(cur, lower.as_bytes()) {
                Some(d) => d,
                None => {
                    let e = if i + 1 == comps.len() { exact } else { None };
                    self.add_dir(cur, comp, e)?
                }
            };
        }
        (cur != NO_PARENT).then_some(cur)
    }

    /// 親の下に、ディレクトリの節を追加する（重複の確認はしない）。
    pub(crate) fn add_dir(
        &mut self,
        parent: u32,
        name: &str,
        exact: Option<&[u16]>,
    ) -> Option<u32> {
        let id = u32::try_from(self.dir_parent.len()).ok()?;
        let name_id = self.dirs.push(name)?;
        self.dir_name.push(name_id);
        self.dir_parent.push(parent);
        self.dir_alive.push(true);
        self.live_dirs += 1;
        if let Some(e) = exact {
            self.lossy_dirs.push((id, e.into()));
        }
        let hash = key_hash(parent, self.dirs.lower_bytes(name_id));
        let mut table = std::mem::take(&mut self.dir_lookup);
        table.insert(hash, id, &|d| self.dir_key_hash(d));
        self.dir_lookup = table;
        if self.dir_paths.is_some() {
            let full = self.dir_path(id);
            if let Some(p) = self.dir_paths.as_mut() {
                // 番号は、ディレクトリの番号と一致させる（追加順）。
                p.push(&full);
            }
        }
        Some(id)
    }

    /// ディレクトリの絶対パス（元の綴り）。
    #[must_use]
    pub fn dir_path(&self, dir: u32) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut cur = dir;
        for _ in 0..MAX_DIR_DEPTH {
            let Some(&name_id) = self.dir_name.get(cur as usize) else {
                break;
            };
            parts.push(self.dirs.original(name_id));
            match self.dir_parent.get(cur as usize) {
                Some(&p) if p != NO_PARENT => cur = p,
                _ => break,
            }
        }
        parts.reverse();
        // 根は `C:` の節で、`C:\` の形にする。
        let mut out = parts.join("\\");
        if parts.len() == 1 {
            out.push('\\');
        }
        out
    }

    /// ディレクトリの親。 根は `None`。
    #[must_use]
    pub fn dir_parent(&self, dir: u32) -> Option<u32> {
        self.dir_parent
            .get(dir as usize)
            .copied()
            .filter(|&p| p != NO_PARENT)
    }

    /// ディレクトリの節の数（削除済みを含む）。
    #[must_use]
    pub fn dir_slots(&self) -> usize {
        self.dir_parent.len()
    }

    /// 生存するディレクトリか。
    #[must_use]
    pub fn is_dir_alive(&self, dir: u32) -> bool {
        self.dir_is_alive(dir)
    }

    /// ディレクトリの名前（元の綴り）。
    #[must_use]
    pub fn dir_name(&self, dir: u32) -> String {
        self.dir_name
            .get(dir as usize)
            .map(|&n| self.dirs.original(n))
            .unwrap_or_default()
    }

    /// ディレクトリの名前の元の UTF-16（孤立したサロゲートを含む場合）。
    #[must_use]
    pub fn dir_exact(&self, dir: u32) -> Option<&[u16]> {
        side_lookup(&self.lossy_dirs, dir)
    }

    /// `dir` が `ancestor` の配下（自身を含む）か。
    #[must_use]
    pub fn is_under(&self, dir: u32, ancestor: u32) -> bool {
        let mut cur = dir;
        for _ in 0..MAX_DIR_DEPTH {
            if cur == ancestor {
                return true;
            }
            match self.dir_parent.get(cur as usize) {
                Some(&p) if p != NO_PARENT => cur = p,
                _ => return false,
            }
        }
        false
    }

    /// 生存するディレクトリを、親が先になる順に返す。
    #[must_use]
    pub fn dirs_parent_first(&self) -> Vec<u32> {
        let mut with_depth: Vec<(u32, u32)> = (0..self.dir_parent.len() as u32)
            .filter(|&d| self.dir_is_alive(d))
            .map(|d| (self.depth(d), d))
            .collect();
        with_depth.sort_unstable();
        with_depth.into_iter().map(|(_, d)| d).collect()
    }

    fn depth(&self, dir: u32) -> u32 {
        let mut depth = 0;
        let mut cur = dir;
        while let Some(&p) = self.dir_parent.get(cur as usize) {
            if p == NO_PARENT || depth as usize > MAX_DIR_DEPTH {
                break;
            }
            depth += 1;
            cur = p;
        }
        depth
    }

    /// `root` の配下（自身を含む）の、生存するディレクトリの印。
    fn subtree_marks(&self, root: u32) -> Vec<bool> {
        (0..self.dir_parent.len() as u32)
            .map(|d| self.dir_is_alive(d) && self.is_under(d, root))
            .collect()
    }

    /// ディレクトリの節と、配下の節と項目をすべて削除する。 削除した項目の数を返す。
    pub fn remove_dir_tree(&mut self, root: u32) -> u64 {
        let marks = self.subtree_marks(root);
        let mut removed = 0;
        for id in 0..self.item_dir.len() as u32 {
            let dir = self.item_dir.get(id as usize).copied().unwrap_or(NO_PARENT);
            if marks.get(dir as usize).copied().unwrap_or(false) && self.remove_item(id) {
                removed += 1;
            }
        }
        for (d, in_tree) in marks.iter().enumerate() {
            if *in_tree {
                self.dir_alive.set(d, false);
                self.live_dirs = self.live_dirs.saturating_sub(1);
            }
        }
        removed
    }

    /// `root` の節の配下で、`keep` にも項目にも関わらない（`keep` にない、かつ、配下に生存する項目がない）生存ディレクトリの
    /// 節を削除する（`root` 自身は残す）。 列挙の結果にないディレクトリの節が、項目を失った後も残り続けるのを防ぐ。
    /// `keep` の節と、その祖先の節は、残す。 削除した節の数を返す（全体レビュー IDX-12）。
    pub fn retire_unlisted_empty_dirs(&mut self, root: u32, keep: &HashSet<u32>) -> u64 {
        let mut occupied = vec![false; self.dir_parent.len()];
        let mut mark_upward = |data: &Self, start: u32| {
            let mut cur = Some(start);
            while let Some(d) = cur {
                match occupied.get_mut(d as usize) {
                    Some(slot) if !*slot => *slot = true,
                    _ => break,
                }
                cur = data.dir_parent(d);
            }
        };
        for id in self.alive_items() {
            if let Some(d) = self.item_dir(id) {
                mark_upward(self, d);
            }
        }
        for &d in keep {
            mark_upward(self, d);
        }
        let mut retired = 0;
        for d in 0..self.dir_parent.len() as u32 {
            if d != root
                && self.dir_is_alive(d)
                && self.is_under(d, root)
                && !occupied.get(d as usize).copied().unwrap_or(true)
            {
                self.dir_alive.set(d as usize, false);
                self.live_dirs = self.live_dirs.saturating_sub(1);
                retired += 1;
            }
        }
        retired
    }

    /// ディレクトリの名前の変更と移動。 配下の項目は、番号で節を参照するため、更新は節 1 つで済む。
    /// 新しい親の下に同じ名前の節があれば、呼び出し側が先に削除する。
    pub fn rename_dir(
        &mut self,
        dir: u32,
        new_parent: u32,
        new_name: &str,
        exact: Option<&[u16]>,
    ) -> bool {
        let Some(name_id) = self.dirs.push(new_name) else {
            return false;
        };
        if let Some(slot) = self.dir_name.get_mut(dir as usize) {
            *slot = name_id;
        }
        if let Some(slot) = self.dir_parent.get_mut(dir as usize) {
            *slot = new_parent;
        }
        self.lossy_dirs.retain(|(d, _)| *d != dir);
        if let Some(e) = exact {
            self.lossy_dirs.push((dir, e.into()));
            self.lossy_dirs.sort_by_key(|(d, _)| *d);
        }
        let hash = key_hash(new_parent, self.dirs.lower_bytes(name_id));
        let mut table = std::mem::take(&mut self.dir_lookup);
        table.insert(hash, dir, &|d| self.dir_key_hash(d));
        self.dir_lookup = table;
        self.dir_gen += 1;
        self.rebuild_dir_paths();
        true
    }

    /// ディレクトリのパスの領域を、木から作り直す（名前の変更と移動の後）。
    pub fn rebuild_dir_paths(&mut self) {
        if self.dir_paths.is_none() {
            return;
        }
        let mut fresh = NameStore::with_capacity(self.dir_parent.len(), 0);
        for d in 0..self.dir_parent.len() as u32 {
            let text = if self.dir_is_alive(d) {
                self.dir_path(d)
            } else {
                String::new()
            };
            fresh.push(&text);
        }
        self.dir_paths = Some(fresh);
    }

    // ---- 項目 ----

    fn item_is_alive(&self, id: u32) -> bool {
        self.alive.get(id as usize)
    }

    fn item_key_hash(&self, id: u32) -> Option<u64> {
        let dir = *self.item_dir.get(id as usize)?;
        self.item_is_alive(id)
            .then(|| key_hash(dir, self.items.lower_bytes(id)))
    }

    /// ディレクトリと名前から、生存する項目を探す。
    #[must_use]
    pub fn find_item(&self, dir: u32, name: &str) -> Option<u32> {
        let lower = name.to_ascii_lowercase();
        self.find_item_lower(dir, lower.as_bytes())
    }

    fn find_item_lower(&self, dir: u32, lower: &[u8]) -> Option<u32> {
        self.item_lookup.find(key_hash(dir, lower), |i| {
            self.item_is_alive(i)
                && self.item_dir.get(i as usize) == Some(&dir)
                && self.items.lower_bytes(i) == lower
        })
    }

    /// 絶対パスから、生存する項目を探す。
    #[must_use]
    pub fn find_item_by_path(&self, path: &str) -> Option<u32> {
        let (dir_part, name) = split_path(path)?;
        let dir = self.find_dir(dir_part)?;
        self.find_item(dir, name)
    }

    /// 種類と属性の印のない項目を追加する（試験用）。
    #[cfg(test)]
    pub fn add_plain_item(&mut self, dir: u32, name: &str, exact: Option<&[u16]>) -> AddResult {
        self.add_item(dir, name, exact, ItemFlags::default())
    }

    /// 項目を追加する。 同じ (ディレクトリ、名前) が生存していれば、追加しない（印も変えない）。
    pub fn add_item(
        &mut self,
        dir: u32,
        name: &str,
        exact: Option<&[u16]>,
        flags: ItemFlags,
    ) -> AddResult {
        let lower = name.to_ascii_lowercase();
        if let Some(existing) = self.find_item_lower(dir, lower.as_bytes()) {
            return AddResult::Exists(existing);
        }
        let Ok(id) = u32::try_from(self.items.len()) else {
            return AddResult::CapReached;
        };
        if !self.cap.try_acquire() {
            return AddResult::CapReached;
        }
        if self.items.push(name).is_none() {
            self.cap.release(1);
            return AddResult::CapReached;
        }
        self.item_dir.push(dir);
        self.item_flags.push(flags.bits());
        self.alive.push(true);
        self.live_items += 1;
        if let Some(e) = exact {
            self.lossy_items.push((id, e.into()));
        }
        let hash = key_hash(dir, lower.as_bytes());
        let mut table = std::mem::take(&mut self.item_lookup);
        table.insert(hash, id, &|i| self.item_key_hash(i));
        self.item_lookup = table;
        AddResult::Added(id)
    }

    /// 項目を削除する（生存の印を外し、枠を返す）。 生存していなければ `false`。
    pub fn remove_item(&mut self, id: u32) -> bool {
        if !self.item_is_alive(id) {
            return false;
        }
        self.alive.set(id as usize, false);
        self.live_items = self.live_items.saturating_sub(1);
        self.cap.release(1);
        true
    }

    /// 全項目の種類と属性の印（添字は項目の番号。 走査で、1 バイトずつ読む）。
    #[must_use]
    pub fn item_flag_bytes(&self) -> &[u8] {
        &self.item_flags
    }

    /// 項目の種類と属性の印。 番号が範囲外なら、印なし。
    #[must_use]
    pub fn item_flags(&self, id: u32) -> ItemFlags {
        self.item_flags
            .get(id as usize)
            .and_then(|&b| ItemFlags::from_bits(b))
            .unwrap_or_default()
    }

    /// 項目の種類と属性の印を更新する（要再走査と再構築。 `index/9.4`）。 番号が範囲外なら、何もしない。
    /// 印が変わったときは、版（`dir_gen`）を進める。 種類の絞り込みの結果が変わり、前回の結果から絞り込むと、項目が欠けるため
    /// （全体レビュー SRCH-02）。
    pub fn set_item_flags(&mut self, id: u32, flags: ItemFlags) {
        if let Some(slot) = self.item_flags.get_mut(id as usize)
            && *slot != flags.bits()
        {
            *slot = flags.bits();
            self.dir_gen += 1;
        }
    }

    /// 項目の所属ディレクトリ。
    #[must_use]
    pub fn item_dir(&self, id: u32) -> Option<u32> {
        self.item_dir.get(id as usize).copied()
    }

    /// 項目の名前（元の綴り）。
    #[must_use]
    pub fn item_name(&self, id: u32) -> String {
        self.items.original(id)
    }

    /// 項目の名前の元の UTF-16（孤立したサロゲートを含む場合）。
    #[must_use]
    pub fn item_exact(&self, id: u32) -> Option<&[u16]> {
        side_lookup(&self.lossy_items, id)
    }

    /// 項目の絶対パス（元の綴り）。
    #[must_use]
    pub fn item_full_path(&self, id: u32) -> Option<String> {
        let dir = self.item_dir(id)?;
        let mut p = self.dir_path(dir);
        if !p.ends_with('\\') {
            p.push('\\');
        }
        p.push_str(&self.items.original(id));
        Some(p)
    }

    /// 生存する項目の番号。
    pub fn alive_items(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.items.len() as u32).filter(|&i| self.item_is_alive(i))
    }

    /// 項目の側表（孤立したサロゲートを含む名前）の件数。
    #[must_use]
    pub fn lossy_item_count(&self) -> usize {
        self.lossy_items.len()
    }

    /// 復号した側表を設定する（番号の昇順であること。 復号が検証済み）。
    pub(crate) fn set_lossy(
        &mut self,
        mut dirs: Vec<(u32, Box<[u16]>)>,
        mut items: Vec<(u32, Box<[u16]>)>,
    ) {
        dirs.sort_by_key(|(d, _)| *d);
        items.sort_by_key(|(i, _)| *i);
        self.lossy_dirs = dirs;
        self.lossy_items = items;
    }

    /// 余った容量を返す。 作成と圧縮の完了時に呼ぶ。
    pub fn shrink_to_fit(&mut self) {
        self.items.shrink_to_fit();
        self.item_dir.shrink_to_fit();
        self.item_flags.shrink_to_fit();
        self.alive.shrink_to_fit();
        self.dirs.shrink_to_fit();
        self.dir_name.shrink_to_fit();
        self.dir_parent.shrink_to_fit();
        self.dir_alive.shrink_to_fit();
        self.lossy_items.shrink_to_fit();
        self.lossy_dirs.shrink_to_fit();
        if let Some(p) = self.dir_paths.as_mut() {
            p.shrink_to_fit();
        }
    }

    /// 生存しない項目を除いて詰めた、新しいデータを作る。 版は、呼び出し側が進める。
    /// 新しいデータは、上限のない私的な計数を持つ。 差し替えるとき、呼び出し側が `rebind` で、共有の計数に付け替える。
    #[must_use]
    pub fn compacted(&self) -> Self {
        let mut out = Self::with_capacity(
            Arc::new(CapCounter::new(u64::MAX)),
            self.dir_paths.is_some(),
            self.live_items as usize,
            self.live_dirs as usize,
        );
        let mut remap = vec![NO_PARENT; self.dir_parent.len()];
        for d in self.dirs_parent_first() {
            let parent = self
                .dir_parent(d)
                .and_then(|p| remap.get(p as usize).copied())
                .unwrap_or(NO_PARENT);
            let new_id = out.add_dir(parent, &self.dir_name(d), self.dir_exact(d));
            if let (Some(slot), Some(n)) = (remap.get_mut(d as usize), new_id) {
                *slot = n;
            }
        }
        for id in self.alive_items() {
            let dir = self
                .item_dir(id)
                .and_then(|d| remap.get(d as usize).copied())
                .unwrap_or(NO_PARENT);
            out.add_item(
                dir,
                &self.item_name(id),
                self.item_exact(id),
                self.item_flags(id),
            );
        }
        out.dir_gen = self.dir_gen;
        out.shrink_to_fit();
        out
    }

    /// ディレクトリごとの、直下の生存する項目と子ディレクトリの一覧を作る（差分走査用の一時的な構造）。
    #[must_use]
    pub fn child_lists(&self) -> ChildLists {
        let n_dirs = self.dir_parent.len();
        let mut item_counts = vec![0u32; n_dirs + 1];
        for id in self.alive_items() {
            if let Some(d) = self.item_dir(id)
                && let Some(c) = item_counts.get_mut(d as usize + 1)
            {
                *c += 1;
            }
        }
        let mut dir_counts = vec![0u32; n_dirs + 1];
        for d in 0..n_dirs as u32 {
            if self.dir_is_alive(d)
                && let Some(p) = self.dir_parent(d)
                && let Some(c) = dir_counts.get_mut(p as usize + 1)
            {
                *c += 1;
            }
        }
        for i in 0..n_dirs {
            let prev = item_counts.get(i).copied().unwrap_or(0);
            if let Some(c) = item_counts.get_mut(i + 1) {
                *c += prev;
            }
            let prev = dir_counts.get(i).copied().unwrap_or(0);
            if let Some(c) = dir_counts.get_mut(i + 1) {
                *c += prev;
            }
        }
        let mut items = vec![0u32; item_counts.last().copied().unwrap_or(0) as usize];
        let mut cursor = item_counts.clone();
        for id in self.alive_items() {
            if let Some(d) = self.item_dir(id)
                && let Some(pos) = cursor.get_mut(d as usize)
                && let Some(slot) = items.get_mut(*pos as usize)
            {
                *slot = id;
                *pos += 1;
            }
        }
        let mut dirs = vec![0u32; dir_counts.last().copied().unwrap_or(0) as usize];
        let mut dcursor = dir_counts.clone();
        for d in 0..n_dirs as u32 {
            if self.dir_is_alive(d)
                && let Some(p) = self.dir_parent(d)
                && let Some(pos) = dcursor.get_mut(p as usize)
                && let Some(slot) = dirs.get_mut(*pos as usize)
            {
                *slot = d;
                *pos += 1;
            }
        }
        ChildLists {
            item_starts: item_counts,
            items,
            dir_starts: dir_counts,
            dirs,
        }
    }
}

/// 差分走査のための、ディレクトリごとの一覧（計数の整列で作る一時的な構造）。
#[derive(Clone, Debug)]
pub struct ChildLists {
    item_starts: Vec<u32>,
    items: Vec<u32>,
    dir_starts: Vec<u32>,
    dirs: Vec<u32>,
}

impl ChildLists {
    /// 直下の項目の番号。
    #[must_use]
    pub fn items_of(&self, dir: u32) -> &[u32] {
        slice_of(&self.item_starts, &self.items, dir)
    }

    /// 直下の子ディレクトリの番号。
    #[must_use]
    pub fn dirs_of(&self, dir: u32) -> &[u32] {
        slice_of(&self.dir_starts, &self.dirs, dir)
    }
}

fn slice_of<'a>(starts: &[u32], values: &'a [u32], dir: u32) -> &'a [u32] {
    let i = dir as usize;
    match (starts.get(i), starts.get(i + 1)) {
        (Some(&s), Some(&e)) => values.get(s as usize..e as usize).unwrap_or(&[]),
        _ => &[],
    }
}

fn side_lookup(table: &[(u32, Box<[u16]>)], id: u32) -> Option<&[u16]> {
    table
        .binary_search_by_key(&id, |(i, _)| *i)
        .ok()
        .and_then(|pos| table.get(pos))
        .map(|(_, units)| &**units)
}

/// `C:\a\b.txt` を、(`C:\a`、`b.txt`) に分ける。 区切りがなければ `None`。
#[must_use]
pub fn split_path(path: &str) -> Option<(&str, &str)> {
    let trimmed = path.trim_end_matches('\\');
    let idx = trimmed.rfind('\\')?;
    let dir = trimmed.get(..idx)?;
    let name = trimmed.get(idx + 1..)?;
    (!name.is_empty()).then_some((dir, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> IndexData {
        IndexData::new(Arc::new(CapCounter::standard()), false)
    }

    fn add(d: &mut IndexData, path: &str) -> AddResult {
        let (dir, name) = split_path(path).unwrap();
        let dir_id = d.ensure_dir(dir, None).unwrap();
        d.add_plain_item(dir_id, name, None)
    }

    #[test]
    fn index_2_2_same_path_is_registered_once_regardless_of_ascii_case() {
        let mut d = data();
        let AddResult::Added(a) = add(&mut d, "C:\\Docs\\Report.TXT") else {
            panic!()
        };
        assert_eq!(add(&mut d, "c:\\docs\\report.txt"), AddResult::Exists(a));
        assert_eq!(d.live_items(), 1);
        assert_eq!(d.find_item_by_path("C:\\DOCS\\REPORT.txt"), Some(a));
        assert_eq!(d.item_full_path(a).unwrap(), "C:\\Docs\\Report.TXT");
        // 別のディレクトリの同名は、別の項目である。
        assert!(matches!(
            add(&mut d, "C:\\Other\\Report.TXT"),
            AddResult::Added(_)
        ));
        assert_eq!(d.live_items(), 2);
    }

    #[test]
    fn index_2_3_directory_tree_is_shared_between_overlapping_paths() {
        let mut d = data();
        let a = d.ensure_dir("C:\\a", None).unwrap();
        let ab = d.ensure_dir("C:\\a\\b", None).unwrap();
        assert_eq!(d.ensure_dir("C:\\A\\B", None), Some(ab));
        assert_eq!(d.find_dir("c:\\a"), Some(a));
        assert_eq!(d.dir_parent(ab), Some(a));
        assert_eq!(d.dir_path(ab), "C:\\a\\b");
        assert_eq!(d.dir_path(d.find_dir("C:").unwrap()), "C:\\");
        assert_eq!(d.find_dir("C:\\nope"), None);
        assert_eq!(d.live_dirs(), 3);
    }

    #[test]
    fn index_2_4_lone_surrogate_names_keep_the_exact_utf16_in_the_side_table() {
        let mut d = data();
        let dir = d.ensure_dir("C:\\x", None).unwrap();
        let exact: Vec<u16> = vec![0x61, 0xD800, 0x62];
        assert_eq!(d.lossy_item_count(), 0);
        let AddResult::Added(id) = d.add_plain_item(dir, "a\u{FFFD}b", Some(&exact)) else {
            panic!()
        };
        assert_eq!(d.item_exact(id), Some(&exact[..]));
        assert_eq!(d.item_name(id), "a\u{FFFD}b");
        let AddResult::Added(plain) = d.add_plain_item(dir, "plain", None) else {
            panic!()
        };
        assert_eq!(d.item_exact(plain), None);
        assert_eq!(d.lossy_item_count(), 1);
        let dir2 = d.ensure_dir("C:\\y\\\u{FFFD}dir", Some(&[0xDC00])).unwrap();
        assert_eq!(d.dir_exact(dir2), Some(&[0xDC00u16][..]));
    }

    #[test]
    fn index_2_2_empty_and_long_names_are_accepted() {
        let mut d = data();
        let dir = d.ensure_dir("C:\\x", None).unwrap();
        assert!(matches!(
            d.add_plain_item(dir, "", None),
            AddResult::Added(_)
        ));
        let long = "N".repeat(255);
        let AddResult::Added(id) = d.add_plain_item(dir, &long, None) else {
            panic!()
        };
        assert_eq!(d.item_name(id), long);
        let wide = "𠮷".repeat(255);
        let AddResult::Added(id) = d.add_plain_item(dir, &wide, None) else {
            panic!()
        };
        assert_eq!(d.item_name(id), wide);
    }

    #[test]
    fn index_4_8_remove_then_add_again_registers_a_new_item_and_counts_follow() {
        let cap = Arc::new(CapCounter::new(2));
        let mut d = IndexData::new(Arc::clone(&cap), false);
        let AddResult::Added(a) = add(&mut d, "C:\\d\\a") else {
            panic!()
        };
        assert!(matches!(add(&mut d, "C:\\d\\b"), AddResult::Added(_)));
        assert_eq!(add(&mut d, "C:\\d\\c"), AddResult::CapReached);
        assert_eq!(cap.count(), 2);
        assert!(d.remove_item(a));
        assert!(!d.remove_item(a));
        assert_eq!(cap.count(), 1);
        assert_eq!(d.find_item_by_path("C:\\d\\a"), None);
        let AddResult::Added(a2) = add(&mut d, "C:\\d\\a") else {
            panic!()
        };
        assert_ne!(a, a2);
        drop(d);
        assert_eq!(cap.count(), 0, "データの解放で、枠が戻る");
    }

    #[test]
    fn index_4_5_removing_a_directory_removes_its_whole_subtree() {
        let mut d = data();
        for p in [
            "C:\\r\\keep.txt",
            "C:\\r\\sub\\a.txt",
            "C:\\r\\sub\\deep\\b.txt",
            "C:\\r\\other\\c.txt",
        ] {
            add(&mut d, p);
        }
        let sub = d.find_dir("C:\\r\\sub").unwrap();
        assert_eq!(d.remove_dir_tree(sub), 2);
        assert_eq!(d.live_items(), 2);
        assert!(d.find_dir("C:\\r\\sub\\deep").is_none());
        assert!(d.find_item_by_path("C:\\r\\sub\\a.txt").is_none());
        assert!(d.find_item_by_path("C:\\r\\other\\c.txt").is_some());
        assert_eq!(d.live_dirs(), 3);
    }

    #[test]
    fn index_4_4_renaming_a_directory_updates_paths_with_one_node_change() {
        let mut d = IndexData::new(Arc::new(CapCounter::standard()), true);
        add(&mut d, "C:\\r\\old\\f.txt");
        let AddResult::Added(g) = add(&mut d, "C:\\r\\old\\inner\\g.txt") else {
            panic!()
        };
        let before = d.version();
        let old = d.find_dir("C:\\r\\old").unwrap();
        let r = d.find_dir("C:\\r").unwrap();
        assert!(d.rename_dir(old, r, "New", None));
        assert!(d.find_dir("C:\\r\\old").is_none());
        assert!(d.find_item_by_path("C:\\r\\old\\f.txt").is_none());
        assert_eq!(
            d.find_item_by_path("C:\\r\\new\\f.txt").map(|_| ()),
            Some(())
        );
        assert_eq!(d.item_full_path(g).unwrap(), "C:\\r\\New\\inner\\g.txt");
        assert!(d.version().dir_gen > before.dir_gen);
        let paths = d.dir_paths().unwrap();
        let inner = d.find_dir("C:\\r\\new\\inner").unwrap();
        assert_eq!(paths.original(inner), "C:\\r\\New\\inner");
        // 別の親へ移動する。
        let other = d.ensure_dir("C:\\z", None).unwrap();
        assert!(d.rename_dir(old, other, "moved", None));
        assert_eq!(d.item_full_path(g).unwrap(), "C:\\z\\moved\\inner\\g.txt");
    }

    #[test]
    fn index_2_2_compaction_drops_dead_entries_and_keeps_live_ones() {
        let mut d = data();
        let mut ids = Vec::new();
        for i in 0..50 {
            if let AddResult::Added(id) = add(&mut d, &format!("C:\\r\\d{}\\f{i}.txt", i % 5)) {
                ids.push(id);
            }
        }
        for id in ids.iter().step_by(2) {
            d.remove_item(*id);
        }
        let dead = d.find_dir("C:\\r\\d0").unwrap();
        d.remove_dir_tree(dead);
        let live_paths: std::collections::BTreeSet<String> = d
            .alive_items()
            .filter_map(|i| d.item_full_path(i))
            .collect();
        let c = d.compacted();
        assert_eq!(c.item_slots() as u64, c.live_items());
        let compacted_paths: std::collections::BTreeSet<String> = c
            .alive_items()
            .filter_map(|i| c.item_full_path(i))
            .collect();
        assert_eq!(live_paths, compacted_paths);
        assert!(c.item_slots() < d.item_slots());
    }

    #[test]
    fn watcher_scanner_3_1_child_lists_give_direct_children_only() {
        let mut d = data();
        for p in [
            "C:\\r\\a.txt",
            "C:\\r\\b.txt",
            "C:\\r\\s\\c.txt",
            "C:\\r\\s\\t\\e.txt",
        ] {
            add(&mut d, p);
        }
        let lists = d.child_lists();
        let r = d.find_dir("C:\\r").unwrap();
        let names: Vec<String> = lists.items_of(r).iter().map(|&i| d.item_name(i)).collect();
        assert_eq!(names.len(), 2);
        assert_eq!(lists.dirs_of(r).len(), 1);
        let s = d.find_dir("C:\\r\\s").unwrap();
        assert_eq!(lists.items_of(s).len(), 1);
        assert_eq!(lists.dirs_of(s).len(), 1);
    }

    #[test]
    fn index_2_2_many_items_stay_findable_across_table_growth() {
        let mut d = data();
        for i in 0..20_000 {
            add(&mut d, &format!("C:\\r\\d{}\\file{i}.dat", i % 100));
        }
        assert_eq!(d.live_items(), 20_000);
        for i in (0..20_000).step_by(997) {
            assert!(
                d.find_item_by_path(&format!("c:\\R\\D{}\\FILE{i}.DAT", i % 100))
                    .is_some()
            );
        }
    }

    #[test]
    fn index_7_1_release_cap_returns_the_quota_once_before_the_data_is_dropped() {
        let cap = Arc::new(CapCounter::new(10));
        let mut d = IndexData::new(Arc::clone(&cap), false);
        add(&mut d, "C:\\d\\a");
        add(&mut d, "C:\\d\\b");
        d.release_cap();
        assert_eq!(cap.count(), 0);
        drop(d);
        assert_eq!(cap.count(), 0, "解放で、二重に返さない");
    }

    #[test]
    fn index_3_1_only_the_path_target_keeps_directory_paths() {
        assert!(!data().has_dir_paths());
        assert!(IndexData::new(Arc::new(CapCounter::standard()), true).has_dir_paths());
    }

    #[test]
    fn index_4_5_removed_directories_are_not_alive_and_no_directory_is_under_no_parent() {
        let mut d = data();
        let a = d.ensure_dir("C:\\a", None).unwrap();
        let b = d.ensure_dir("C:\\b", None).unwrap();
        d.remove_dir_tree(a);
        assert!(!d.is_dir_alive(a));
        assert!(d.is_dir_alive(b));
        // 根の親（`NO_PARENT`）は、ディレクトリではない。
        assert!(!d.is_under(b, NO_PARENT));
    }

    #[test]
    fn index_4_4_parents_come_first_even_after_a_directory_moves_under_a_newer_one() {
        let mut d = data();
        let a = d.ensure_dir("C:\\a", None).unwrap();
        let b = d.ensure_dir("C:\\b", None).unwrap();
        // `a` は `b` より番号が小さいが、移動で `b` の子になる。
        assert!(d.rename_dir(a, b, "a", None));
        let order = d.dirs_parent_first();
        let pos = |x: u32| order.iter().position(|&o| o == x).unwrap();
        assert!(pos(b) < pos(a), "{order:?}");
    }

    #[test]
    fn index_4_4_a_move_that_makes_a_cycle_still_finishes() {
        // 順序が入れ替わったイベントで、ディレクトリが自分の子の下へ移ると、親の連鎖が循環する。 深さの上限で打ち切る。
        let mut d = data();
        let a = d.ensure_dir("C:\\a", None).unwrap();
        let b = d.ensure_dir("C:\\a\\b", None).unwrap();
        assert!(d.rename_dir(a, b, "a", None));
        let order = d.dirs_parent_first();
        assert!(order.contains(&a) && order.contains(&b), "{order:?}");
    }

    #[test]
    fn index_2_4_renaming_a_directory_replaces_only_its_own_exact_name() {
        let mut d = data();
        let x = d
            .ensure_dir("C:\\\u{FFFD}x", Some(&[0xD800, 0x78]))
            .unwrap();
        let y = d
            .ensure_dir("C:\\\u{FFFD}y", Some(&[0xD801, 0x79]))
            .unwrap();
        let root = d.find_dir("C:").unwrap();
        assert!(d.rename_dir(y, root, "plain", None));
        assert_eq!(d.dir_exact(y), None);
        assert_eq!(d.dir_exact(x), Some(&[0xD800u16, 0x78][..]));
    }

    #[test]
    fn index_2_2_shrink_to_fit_returns_the_estimated_capacity() {
        // 見積もりで確保した容量を、作成の完了時に返す（常駐のメモリを抑える）。
        let mut d = IndexData::with_capacity(Arc::new(CapCounter::standard()), false, 1000, 0);
        add(&mut d, "C:\\d\\a");
        assert!(d.item_dir.capacity() >= 1000);
        d.shrink_to_fit();
        assert!(d.item_dir.capacity() < 1000);
    }

    #[test]
    fn index_9_1_item_flags_are_recorded_updated_and_kept_by_compaction() {
        use super::ItemFlags;
        let mut d = IndexData::new(Arc::new(CapCounter::new(u64::MAX)), false);
        let dir = d.ensure_dir("C:\\r", None).unwrap();
        let sys = ItemFlags::from_bits(ItemFlags::SYSTEM).unwrap();
        let folder = ItemFlags::from_bits(ItemFlags::DIR | ItemFlags::REPARSE).unwrap();
        let AddResult::Added(a) = d.add_item(dir, "a", None, sys) else {
            panic!()
        };
        let AddResult::Added(gone) = d.add_item(dir, "gone", None, folder) else {
            panic!()
        };
        let AddResult::Added(b) = d.add_item(dir, "b", None, folder) else {
            panic!()
        };
        assert_eq!((d.item_flags(a), d.item_flags(b)), (sys, folder));
        // 登録済みの項目の追加は、印を変えない。
        assert_eq!(d.add_item(dir, "A", None, folder), AddResult::Exists(a));
        assert_eq!(d.item_flags(a), sys);
        let before = d.version().dir_gen;
        d.set_item_flags(a, folder);
        assert_eq!(d.item_flags(a), folder);
        assert_eq!(
            d.version().dir_gen,
            before + 1,
            "印が変わったら、版を進める"
        );
        d.set_item_flags(a, folder);
        assert_eq!(d.version().dir_gen, before + 1, "同じ印では、進めない");
        d.set_item_flags(99, sys);
        assert_eq!(d.version().dir_gen, before + 1, "範囲外は、何もしない");
        assert_eq!(d.item_flags(99), ItemFlags::default());
        d.remove_item(gone);
        let c = d.compacted();
        let at = |n: &str| c.item_flags(c.find_item_by_path(&format!("C:\\r\\{n}")).unwrap());
        assert_eq!((at("a"), at("b")), (folder, folder));
        assert_eq!(c.live_items(), 2);
    }

    /// 列挙の結果にない、項目のないディレクトリの節だけを削除する（全体レビュー IDX-12）。
    #[test]
    fn index_4_7_retire_unlisted_empty_dirs_keeps_listed_occupied_and_root_dirs() {
        let mut d = IndexData::new(Arc::new(CapCounter::standard()), true);
        add(&mut d, "C:\\r\\keep\\k.txt");
        add(&mut d, "C:\\r\\gone\\deep\\g.txt");
        add(&mut d, "C:\\r\\event\\new.txt");
        let root = d.find_dir("C:\\r").unwrap();
        let (keep, gone, deep, event) = (
            d.find_dir("C:\\r\\keep").unwrap(),
            d.find_dir("C:\\r\\gone").unwrap(),
            d.find_dir("C:\\r\\gone\\deep").unwrap(),
            d.find_dir("C:\\r\\event").unwrap(),
        );
        // 項目が、先に消えている（列挙の結果にない）。
        let g = d.find_item_by_path("C:\\r\\gone\\deep\\g.txt").unwrap();
        d.remove_item(g);
        let live = d.live_dirs();
        let listed: HashSet<u32> = [root, keep].into_iter().collect();
        assert_eq!(d.retire_unlisted_empty_dirs(root, &listed), 2);
        assert_eq!(d.live_dirs(), live - 2);
        assert!(!d.is_dir_alive(gone) && !d.is_dir_alive(deep));
        assert!(d.is_dir_alive(keep), "列挙の結果にある");
        assert!(
            d.is_dir_alive(event),
            "項目がある（列挙の後に、イベントで加わった）"
        );
        assert!(d.is_dir_alive(root), "範囲の根は、残す");
        assert_eq!(d.retire_unlisted_empty_dirs(root, &listed), 0);
        // 圧縮の後、削除した節は、残らない。
        assert_eq!(d.compacted().live_dirs(), d.live_dirs());
    }
}
