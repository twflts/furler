//! 最も長く使われていない項目から捨てる、上限つきの表（`ui/3.14`、`12.7`）。
//!
//! アイコンの拡張子の表、パスの表、縮小した画像の表（`IconStore`）が使う。 追加、参照、削除、最も古い項目の
//! 取り出しは O(log n) である（使った順番を、増え続ける番号の `BTreeMap` で持つ）。

use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

/// 上限つきの表。 上限を超えると、最後に使った時期が最も古い項目から捨てる。
#[derive(Debug)]
pub struct LruMap<K, V> {
    entries: HashMap<K, (V, u64)>,
    order: BTreeMap<u64, K>,
    next_tick: u64,
    capacity: usize,
}

impl<K: Hash + Eq + Clone, V> LruMap<K, V> {
    /// 上限 `capacity` の空の表を作る。 0 は 1 として扱う（項目を 1 つも持てない表は、使い道がないため）。
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next_tick: 0,
            capacity: capacity.max(1),
        }
    }

    /// 上限。
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 項目の数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 空か。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn take_tick(&mut self) -> u64 {
        let tick = self.next_tick;
        self.next_tick += 1;
        tick
    }

    /// 値を返し、その項目を最も新しく使ったことにする。
    pub fn get<Q>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let tick = self.take_tick();
        let (_, used) = self.entries.get_mut(key)?;
        let old = std::mem::replace(used, tick);
        if let Some(k) = self.order.remove(&old) {
            self.order.insert(tick, k);
        }
        self.entries.get(key).map(|(v, _)| v)
    }

    /// 値を返す。 使った順番は変えない。
    #[must_use]
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.entries.get(key).map(|(v, _)| v)
    }

    /// 値を書き換えるために返す。 使った順番は変えない。
    pub fn peek_mut(&mut self, key: &K) -> Option<&mut V> {
        self.entries.get_mut(key).map(|(v, _)| v)
    }

    /// 追加する（同じ鍵があれば置き換え、最も新しく使ったことにする）。 上限を超えた分を、古い順に捨てて返す。
    pub fn insert(&mut self, key: K, value: V) -> Vec<(K, V)> {
        let tick = self.take_tick();
        if let Some((_, old)) = self.entries.insert(key.clone(), (value, tick)) {
            self.order.remove(&old);
        }
        self.order.insert(tick, key);
        self.evict_to(self.capacity)
    }

    /// 削除して、値を返す。
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let (v, tick) = self.entries.remove(key)?;
        self.order.remove(&tick);
        Some(v)
    }

    /// 最も古い項目を取り出す。
    pub fn pop_oldest(&mut self) -> Option<(K, V)> {
        let (_, key) = self.order.pop_first()?;
        let (v, _) = self.entries.remove(&key)?;
        Some((key, v))
    }

    /// 上限を変える。 新しい上限を超えた分を、古い順に捨てて返す。
    pub fn set_capacity(&mut self, capacity: usize) -> Vec<(K, V)> {
        self.capacity = capacity.max(1);
        self.evict_to(self.capacity)
    }

    fn evict_to(&mut self, limit: usize) -> Vec<(K, V)> {
        let mut evicted = Vec::new();
        while self.entries.len() > limit {
            match self.pop_oldest() {
                Some(e) => evicted.push(e),
                None => break,
            }
        }
        evicted
    }

    /// 全件を捨てる。
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    /// 最も新しく使った項目から順に返す。
    pub fn iter_recent_first(&self) -> impl Iterator<Item = (&K, &V)> {
        self.order
            .values()
            .rev()
            .filter_map(|k| self.entries.get_key_value(k).map(|(k, (v, _))| (k, v)))
    }
}

#[cfg(test)]
mod tests {
    use super::LruMap;

    fn keys_recent_first(m: &LruMap<u32, char>) -> Vec<u32> {
        m.iter_recent_first().map(|(k, _)| *k).collect()
    }

    #[test]
    fn ui_12_7_the_table_keeps_exactly_the_capacity_and_drops_the_oldest_above_it() {
        let mut m = LruMap::new(3);
        assert!(m.is_empty());
        assert!(m.insert(1, 'a').is_empty());
        assert!(!m.is_empty());
        assert!(m.insert(2, 'b').is_empty());
        assert!(m.insert(3, 'c').is_empty());
        assert_eq!(m.len(), 3);
        assert_eq!(m.insert(4, 'd'), vec![(1, 'a')]);
        assert_eq!(m.len(), 3);
        assert_eq!(keys_recent_first(&m), vec![4, 3, 2]);
    }

    #[test]
    fn ui_12_7_get_makes_the_entry_the_newest_and_peek_does_not() {
        let mut m = LruMap::new(3);
        m.insert(1, 'a');
        m.insert(2, 'b');
        m.insert(3, 'c');
        assert_eq!(m.peek(&1), Some(&'a'));
        *m.peek_mut(&1).unwrap() = 'A';
        assert_eq!(m.peek_mut(&9), None);
        assert_eq!(keys_recent_first(&m), vec![3, 2, 1]);
        assert_eq!(m.get(&1), Some(&'A'));
        assert_eq!(keys_recent_first(&m), vec![1, 3, 2]);
        assert_eq!(m.insert(4, 'd'), vec![(2, 'b')]);
        assert_eq!(m.get(&9), None);
    }

    #[test]
    fn ui_12_7_reinserting_a_key_replaces_the_value_and_refreshes_it() {
        let mut m = LruMap::new(2);
        m.insert(1, 'a');
        m.insert(2, 'b');
        assert!(m.insert(1, 'z').is_empty());
        assert_eq!(m.len(), 2);
        assert_eq!(keys_recent_first(&m), vec![1, 2]);
        assert_eq!(m.peek(&1), Some(&'z'));
        assert_eq!(m.insert(3, 'c'), vec![(2, 'b')]);
    }

    #[test]
    fn ui_12_7_remove_pop_and_clear_keep_the_order_consistent() {
        let mut m = LruMap::new(4);
        for (k, v) in [(1, 'a'), (2, 'b'), (3, 'c')] {
            m.insert(k, v);
        }
        assert_eq!(m.remove(&2), Some('b'));
        assert_eq!(m.remove(&2), None);
        assert_eq!(keys_recent_first(&m), vec![3, 1]);
        assert_eq!(m.pop_oldest(), Some((1, 'a')));
        assert_eq!(m.len(), 1);
        m.clear();
        assert!(m.is_empty());
        assert_eq!(m.pop_oldest(), None);
        assert!(keys_recent_first(&m).is_empty());
    }

    #[test]
    fn ui_12_7_lowering_the_capacity_drops_the_oldest_and_zero_means_one() {
        let mut m = LruMap::new(4);
        for k in 1..=4 {
            m.insert(k, 'x');
        }
        assert_eq!(m.set_capacity(2), vec![(1, 'x'), (2, 'x')]);
        assert_eq!(m.capacity(), 2);
        assert!(m.set_capacity(5).is_empty());
        let mut one = LruMap::new(0);
        assert_eq!(one.capacity(), 1);
        one.insert(1, 'a');
        assert_eq!(one.insert(2, 'b'), vec![(1, 'a')]);
        assert_eq!(keys_recent_first(&one), vec![2]);
    }
}
