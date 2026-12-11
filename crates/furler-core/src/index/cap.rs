//! 全インデックスの登録件数の上限（`index/7.1`）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// 登録できる項目の件数の上限（全インデックスの合計）。
pub const ITEM_CAP: u64 = 1_000_000;

/// 登録件数の計数。 複数のインデックスと、更新のスレッドで共有する。
#[derive(Debug)]
pub struct CapCounter {
    count: AtomicU64,
    limit: u64,
    warned: AtomicBool,
}

impl CapCounter {
    /// 上限を指定して作る。
    #[must_use]
    pub fn new(limit: u64) -> Self {
        Self {
            count: AtomicU64::new(0),
            limit,
            warned: AtomicBool::new(false),
        }
    }

    /// 製品の上限（100 万件）で作る。
    #[must_use]
    pub fn standard() -> Self {
        Self::new(ITEM_CAP)
    }

    /// 1 件分の枠を確保する。 上限に達していれば、確保せずに `false`。
    pub fn try_acquire(&self) -> bool {
        self.count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |c| {
                (c < self.limit).then_some(c + 1)
            })
            .is_ok()
    }

    /// 枠を返す。 件数が上限を下回ったら、警告の印を戻す（次に上限へ達したときに、また 1 回警告する。 全体レビュー I22）。
    pub fn release(&self, n: u64) {
        let after = self
            .count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |c| {
                Some(c.saturating_sub(n))
            })
            .map_or(u64::MAX, |before| before.saturating_sub(n));
        if after < self.limit {
            self.reset_warning();
        }
    }

    /// 上限を確認せずに、枠を加える（作成済みのデータの差し替えで使う）。
    pub fn add_unchecked(&self, n: u64) {
        self.count.fetch_add(n, Ordering::AcqRel);
    }

    /// 現在の登録件数。
    #[must_use]
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Acquire)
    }

    /// 上限の値。
    #[must_use]
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// 上限に達した警告を、まだ出していなければ、出す印を立てて `true` を返す（1 回だけ `true`）。
    pub fn take_warning(&self) -> bool {
        !self.warned.swap(true, Ordering::AcqRel)
    }

    /// 警告の印を戻す。
    fn reset_warning(&self) {
        self.warned.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_7_1_acquire_stops_at_the_limit_and_release_returns_slots() {
        let c = CapCounter::new(3);
        assert!(c.try_acquire() && c.try_acquire() && c.try_acquire());
        assert!(!c.try_acquire());
        assert_eq!(c.count(), 3);
        c.release(1);
        assert!(c.try_acquire());
        c.release(10);
        assert_eq!(c.count(), 0);
    }

    #[test]
    fn index_7_1_warning_is_taken_once() {
        let c = CapCounter::new(1);
        assert!(c.take_warning());
        assert!(!c.take_warning());
        // 枠が埋まったままの間は、印を戻さない。 返して、上限を下回ったら戻す。
        assert!(c.try_acquire());
        c.release(0);
        assert!(!c.take_warning());
        c.release(1);
        assert!(
            c.take_warning(),
            "余裕が戻ったので、次の到達で、また警告する"
        );
    }

    #[test]
    fn index_7_1_standard_limit_is_one_million() {
        assert_eq!(CapCounter::standard().limit(), 1_000_000);
    }
}
