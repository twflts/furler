//! 開番地法のハッシュ表（`index/2.2`）。
//!
//! スロットは、項目またはディレクトリの番号（`u32`）だけを持つ。 キーは、番号から再計算する
//! （標準の `HashMap` より、メモリが小さい）。 削除は、呼び出し側が持つ生存の印で表し、表からは消さない。

const EMPTY: u32 = u32::MAX;

/// FNV-1a 64 ビット。 `(親の番号、小文字化した名前)` のキーに使う。
#[must_use]
pub fn key_hash(parent: u32, lower_name: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in parent.to_le_bytes().iter().chain(lower_name) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 番号の表。 負荷率は 0.5 以下に保つ。
#[derive(Clone, Debug, Default)]
pub struct Lookup {
    slots: Vec<u32>,
    used: usize,
}

/// 添字に使う前に、ハッシュの上位のビットを下位へ撹拌する（fmix64）。 FNV-1a の下位のビットは、入力の下位のビットだけに
/// 依存するため、連番の名前などで衝突が偏る（全体レビュー I24）。
fn mix(hash: u64) -> u64 {
    let mut h = hash;
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^ (h >> 33)
}

impl Lookup {
    /// 空の表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `n` 件を入れられる大きさで作る。
    #[must_use]
    pub fn with_capacity(n: usize) -> Self {
        let size = (n.max(8) * 2).next_power_of_two();
        Self {
            slots: vec![EMPTY; size],
            used: 0,
        }
    }

    /// ハッシュが同じ位置から順に調べ、`matches` が真になる番号を返す。
    pub fn find(&self, hash: u64, mut matches: impl FnMut(u32) -> bool) -> Option<u32> {
        let size = self.slots.len();
        if size == 0 {
            return None;
        }
        let mut i = (mix(hash) as usize) & (size - 1);
        for _ in 0..size {
            let id = *self.slots.get(i)?;
            if id == EMPTY {
                return None;
            }
            if matches(id) {
                return Some(id);
            }
            i = (i + 1) & (size - 1);
        }
        None
    }

    /// 番号を加える。 負荷率が上限を超えるときは、`live_hash` が `Some` を返す番号だけで、表を作り直す。
    pub fn insert(&mut self, hash: u64, id: u32, live_hash: &dyn Fn(u32) -> Option<u64>) {
        if (self.used + 1) * 2 > self.slots.len() {
            self.grow(live_hash);
        }
        self.place(hash, id);
    }

    fn place(&mut self, hash: u64, id: u32) {
        let size = self.slots.len();
        if size == 0 {
            return;
        }
        let mut i = (mix(hash) as usize) & (size - 1);
        while self.slots.get(i).is_some_and(|&s| s != EMPTY) {
            i = (i + 1) & (size - 1);
        }
        if let Some(slot) = self.slots.get_mut(i) {
            *slot = id;
            self.used += 1;
        }
    }

    fn grow(&mut self, live_hash: &dyn Fn(u32) -> Option<u64>) {
        let live: Vec<(u64, u32)> = self
            .slots
            .iter()
            .filter(|&&id| id != EMPTY)
            .filter_map(|&id| live_hash(id).map(|h| (h, id)))
            .collect();
        // 作り直しの後の負荷率は、0.25 から 0.5（スロット数は、件数の 2 倍以上の 2 のべき乗。 全体レビュー I15）。
        let size = ((live.len() + 1).max(8) * 2).next_power_of_two();
        self.slots = vec![EMPTY; size];
        self.used = 0;
        let mut seen = std::collections::HashSet::new();
        for (h, id) in live {
            // 名前の変更で、同じ番号が複数のスロットに残ることがある。 作り直しで 1 つにする。
            if seen.insert(id) {
                self.place(h, id);
            }
        }
    }

    /// スロット数（試験用）。
    #[must_use]
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_2_2_insert_find_and_grow_keep_every_live_entry() {
        let names: Vec<String> = (0..5000).map(|i| format!("name{i}")).collect();
        let hash_of = |id: u32| key_hash(7, names[id as usize].as_bytes());
        let mut t = Lookup::new();
        for id in 0..5000u32 {
            t.insert(hash_of(id), id, &|i| Some(hash_of(i)));
        }
        for id in 0..5000u32 {
            let found = t.find(hash_of(id), |c| names[c as usize] == names[id as usize]);
            assert_eq!(found, Some(id));
        }
        assert!(t.find(key_hash(7, b"zzz"), |_| false).is_none());
        // 負荷率は 0.5 以下である。
        assert!(t.slot_count() >= 10_000);
    }

    #[test]
    fn index_2_2_grow_drops_entries_that_are_no_longer_live() {
        let mut t = Lookup::new();
        for id in 0..100u32 {
            t.insert(u64::from(id) * 7919, id, &|i| {
                (i % 2 == 0).then(|| u64::from(i) * 7919)
            });
        }
        // 奇数の番号は、作り直しで落ちるが、偶数は残る。
        assert!(t.find(98 * 7919, |c| c == 98).is_some());
    }

    #[test]
    fn index_2_2_key_hash_depends_on_parent_and_name() {
        assert_ne!(key_hash(1, b"a"), key_hash(2, b"a"));
        assert_ne!(key_hash(1, b"a"), key_hash(1, b"b"));
        assert_eq!(key_hash(1, b"a"), key_hash(1, b"a"));
    }

    #[test]
    fn index_2_2_with_capacity_holds_n_entries_without_growing() {
        // 復元では、件数を見積もって作り、追加による作り直しを起こさない。
        let mut t = Lookup::with_capacity(100);
        let before = t.slot_count();
        for id in 0..100u32 {
            t.insert(u64::from(id), id, &|i| Some(u64::from(i)));
        }
        assert_eq!(t.slot_count(), before);
    }

    #[test]
    fn index_2_2_the_table_is_rebuilt_only_when_the_load_factor_would_exceed_one_half() {
        // 作り直しは、生存しない番号を落とす。 番号 0 が残っているかで、作り直しの有無を見る。
        let live = |i: u32| (i != 0).then_some(u64::from(i));
        let mut t = Lookup::with_capacity(8);
        let half = u32::try_from(t.slot_count() / 2).unwrap();
        for id in 0..half {
            t.insert(u64::from(id), id, &live);
        }
        assert_eq!(
            t.find(0, |c| c == 0),
            Some(0),
            "ちょうど 0.5 では作り直さない"
        );
        t.insert(u64::from(half), half, &live);
        assert_eq!(t.find(0, |c| c == 0), None, "0.5 を超えるとき作り直す");
    }

    #[test]
    fn index_2_2_load_factor_stays_at_or_below_one_half_after_every_insert() {
        let mut t = Lookup::new();
        for id in 0..40u32 {
            t.insert(u64::from(id), id, &|i| Some(u64::from(i)));
            assert!(t.used * 2 <= t.slot_count(), "id = {id}");
        }
    }
}
