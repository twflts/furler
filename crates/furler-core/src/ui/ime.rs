//! IME の状態と、検索を更新する条件（`ui/2.2`）。
//!
//! 変換中（`WM_IME_STARTCOMPOSITION` から `WM_IME_ENDCOMPOSITION` まで）は、入力欄の変更の通知を無視し、
//! 変換が終わったとき、確定した文字列で、1 回、更新する。 `ime_live` が真なら、変換中も更新する。

/// 検索を更新するか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateDecision {
    /// 更新する。
    Update,
    /// 更新しない。
    Skip,
}

/// IME の変換の状態。
#[derive(Clone, Copy, Debug, Default)]
pub struct ImeState {
    composing: bool,
    live: bool,
}

impl ImeState {
    /// `live` は、設定 `ime_live`。
    #[must_use]
    pub fn new(live: bool) -> Self {
        Self {
            composing: false,
            live,
        }
    }

    /// 設定の再読み込みで、`ime_live` を変える。
    pub fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    /// 変換中か。
    #[must_use]
    pub fn is_composing(&self) -> bool {
        self.composing
    }

    /// `WM_IME_STARTCOMPOSITION`。
    pub fn on_start(&mut self) {
        self.composing = true;
    }

    /// `WM_IME_ENDCOMPOSITION`。 開始の通知がなくても、変換中でない状態にする。 確定後の更新を返す。
    pub fn on_end(&mut self) -> UpdateDecision {
        self.composing = false;
        self.on_composition_committed()
    }

    /// 入力欄の変更の通知（`EN_CHANGE`）。
    #[must_use]
    pub fn on_text_changed(&self) -> UpdateDecision {
        if self.composing && !self.live {
            UpdateDecision::Skip
        } else {
            UpdateDecision::Update
        }
    }

    /// 変換の確定後の更新。 確定した文字列で、1 回、更新する。
    #[must_use]
    pub fn on_composition_committed(&self) -> UpdateDecision {
        UpdateDecision::Update
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use UpdateDecision::{Skip, Update};

    #[test]
    fn ui_2_2_changes_during_composition_are_ignored_and_the_commit_updates_once() {
        let mut s = ImeState::new(false);
        assert_eq!(
            s.on_text_changed(),
            Update,
            "変換していない入力は、更新する"
        );
        s.on_start();
        assert!(s.is_composing());
        assert_eq!(s.on_text_changed(), Skip);
        assert_eq!(s.on_text_changed(), Skip);
        assert_eq!(s.on_end(), Update);
        assert!(!s.is_composing());
        assert_eq!(s.on_text_changed(), Update);
    }

    #[test]
    fn ui_2_2_ime_live_updates_during_composition() {
        let mut s = ImeState::new(true);
        s.on_start();
        assert_eq!(s.on_text_changed(), Update);
        assert_eq!(s.on_end(), Update);
        let mut s = ImeState::new(false);
        s.on_start();
        s.set_live(true);
        assert_eq!(s.on_text_changed(), Update);
    }

    #[test]
    fn ui_2_2_an_end_without_a_start_leaves_a_consistent_state() {
        let mut s = ImeState::new(false);
        assert_eq!(s.on_end(), Update);
        assert!(!s.is_composing());
        assert_eq!(s.on_text_changed(), Update);
    }

    #[test]
    fn ui_2_2_consecutive_compositions_each_skip_inside_and_update_at_the_end() {
        let mut s = ImeState::new(false);
        for _ in 0..3 {
            s.on_start();
            assert_eq!(s.on_text_changed(), Skip);
            assert_eq!(s.on_end(), Update);
            assert_eq!(s.on_text_changed(), Update);
        }
        // 開始が重なっても、終了の 1 回で、変換中でなくなる。
        s.on_start();
        s.on_start();
        assert_eq!(s.on_text_changed(), Skip);
        s.on_end();
        assert!(!s.is_composing());
    }
}
