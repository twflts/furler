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
#[derive(Clone, Debug, Default)]
pub struct ImeState {
    composing: bool,
    live: bool,
    /// 検索に使った最後の入力欄の文字列（変換の開始時と、更新したとき）。 変換の終了時に、変わったかを見る。
    searched: String,
}

impl ImeState {
    /// `live` は、設定 `ime_live`。
    #[must_use]
    pub fn new(live: bool) -> Self {
        Self {
            composing: false,
            live,
            searched: String::new(),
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

    /// `WM_IME_STARTCOMPOSITION`。 `text` は、入力欄の現在の文字列（検索に使った文字列）。
    pub fn on_start(&mut self, text: &str) {
        self.composing = true;
        self.searched = text.to_string();
    }

    /// `WM_IME_ENDCOMPOSITION`。 開始の通知がなくても、変換中でない状態にする。 `text` は、確定後の入力欄の文字列。
    /// 検索に使った文字列から変わったときだけ更新する（取り消しと、変換中に更新済みの確定では、選択の位置を保つ。
    /// 全体レビュー UIR-15）。
    #[must_use]
    pub fn on_end(&mut self, text: &str) -> UpdateDecision {
        self.composing = false;
        self.on_composition_committed(text)
    }

    /// 入力欄の変更の通知（`EN_CHANGE`）。 `text` は、変更後の入力欄の文字列。 更新するとき、検索に使う文字列として覚える。
    #[must_use]
    pub fn on_text_changed(&mut self, text: &str) -> UpdateDecision {
        if self.composing && !self.live {
            UpdateDecision::Skip
        } else {
            self.searched = text.to_string();
            UpdateDecision::Update
        }
    }

    /// 変換の確定後の更新。 確定した文字列（`text`）が、検索に使った文字列と違うとき、1 回、更新する。
    #[must_use]
    pub fn on_composition_committed(&mut self, text: &str) -> UpdateDecision {
        if self.searched == text {
            UpdateDecision::Skip
        } else {
            self.searched = text.to_string();
            UpdateDecision::Update
        }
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
            s.on_text_changed("a"),
            Update,
            "変換していない入力は、更新する"
        );
        s.on_start("a");
        assert!(s.is_composing());
        assert_eq!(s.on_text_changed("aに"), Skip);
        assert_eq!(s.on_text_changed("aにほ"), Skip);
        assert_eq!(
            s.on_end("a日本"),
            Update,
            "確定した文字列で、1 回、更新する"
        );
        assert!(!s.is_composing());
        assert_eq!(s.on_text_changed("a日本語"), Update);
    }

    /// 変換を取り消して、文字列が変わらないとき、検索を更新しない（選択の位置が、先頭へ戻らない。 全体レビュー UIR-15）。
    #[test]
    fn ui_2_2_a_cancelled_composition_does_not_update() {
        let mut s = ImeState::new(false);
        let _ = s.on_text_changed("abc");
        s.on_start("abc");
        assert_eq!(s.on_text_changed("abcに"), Skip);
        assert_eq!(s.on_end("abc"), Skip, "取り消して、元の文字列に戻った");
        // 変換中に何も変わらなかった場合も、同じ。
        s.on_start("abc");
        assert_eq!(s.on_end("abc"), Skip);
        // 次の確定は、更新する。
        s.on_start("abc");
        assert_eq!(s.on_end("abcd"), Update);
        s.on_start("abcd");
        assert_eq!(s.on_end("abcd"), Skip, "更新の後は、その文字列が基準");
    }

    #[test]
    fn ui_2_2_ime_live_updates_during_composition_and_the_commit_does_not_search_again() {
        let mut s = ImeState::new(true);
        s.on_start("");
        assert_eq!(s.on_text_changed("に"), Update);
        assert_eq!(s.on_text_changed("日本"), Update);
        assert_eq!(s.on_end("日本"), Skip, "変換中に、同じ文字列で更新済み");
        let mut s = ImeState::new(false);
        s.on_start("");
        s.set_live(true);
        assert_eq!(s.on_text_changed("に"), Update);
    }

    #[test]
    fn ui_2_2_an_end_without_a_start_leaves_a_consistent_state() {
        let mut s = ImeState::new(false);
        assert_eq!(
            s.on_end("x"),
            Update,
            "開始がなければ、文字列が変わったとみなす"
        );
        assert!(!s.is_composing());
        assert_eq!(s.on_text_changed("x"), Update);
    }

    #[test]
    fn ui_2_2_consecutive_compositions_each_skip_inside_and_update_at_the_end() {
        let mut s = ImeState::new(false);
        let mut text = String::new();
        for i in 0..3 {
            s.on_start(&text);
            assert_eq!(s.on_text_changed("途中"), Skip);
            text.push_str(&i.to_string());
            assert_eq!(s.on_end(&text), Update);
            assert_eq!(s.on_text_changed(&text), Update);
        }
        // 開始が重なっても、終了の 1 回で、変換中でなくなる。
        s.on_start(&text);
        s.on_start(&text);
        assert_eq!(s.on_text_changed("x"), Skip);
        let _ = s.on_end(&text);
        assert!(!s.is_composing());
    }
}
