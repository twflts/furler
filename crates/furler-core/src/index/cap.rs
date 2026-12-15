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

    /// 枠の差し替え: `old` 件の枠を返し、`new` 件の枠を加える。 結果が上限を超えるなら、何も変えずに `false`。
    /// 確認と更新は、1 回の比較交換で行う（確認の後に別のスレッドが枠を取ると、上限を超えるため。 全体レビュー IDX-08）。
    pub fn try_replace(&self, old: u64, new: u64) -> bool {
        let result = self
            .count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |c| {
                let after = c.saturating_sub(old).saturating_add(new);
                (after <= self.limit).then_some(after)
            });
        if let Ok(before) = result
            && before.saturating_sub(old).saturating_add(new) < self.limit
        {
            self.reset_warning();
        }
        result.is_ok()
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

    /// 差し替えは、上限を超えるなら、何も変えない（全体レビュー IDX-08）。
    #[test]
    fn index_7_1_try_replace_checks_and_updates_in_one_step() {
        let c = CapCounter::new(10);
        c.add_unchecked(8);
        assert!(
            c.try_replace(8, 10),
            "自分の 8 件を返して、10 件を加える: 上限ちょうど"
        );
        assert_eq!(c.count(), 10);
        assert!(!c.try_replace(10, 11), "上限を超える");
        assert_eq!(c.count(), 10, "変えない");
        assert!(c.try_replace(10, 3));
        assert_eq!(c.count(), 3);
        // 他のインデックスの枠がある場合。
        c.add_unchecked(6); // 合計 9
        assert!(!c.try_replace(3, 5), "9 - 3 + 5 = 11");
        assert!(c.try_replace(3, 4), "9 - 3 + 4 = 10");
    }

    /// 差し替えで、件数が上限を下回ったら、警告の印を戻す（ちょうど上限なら、戻さない）。
    #[test]
    fn index_7_1_try_replace_resets_the_warning_only_below_the_limit() {
        let c = CapCounter::new(3);
        c.add_unchecked(3);
        assert!(c.take_warning());
        assert!(c.try_replace(3, 3));
        assert!(!c.take_warning(), "上限ちょうど: 戻さない");
        assert!(c.try_replace(3, 2));
        assert!(c.take_warning(), "上限を下回った: 戻す");
    }
}
