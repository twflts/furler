//! 検索モードの配列と状態（`search/2.1`、`3.1`、`3.2`、`3.4`）。

/// 検索モード。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// 部分一致（既定）。
    Substring,
    /// ワイルドカード（全体の一致）。
    Wildcard,
    /// 正規表現（一部の一致）。
    Regex,
}

impl Mode {
    /// 設定の名前。
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Substring => "substring",
            Self::Wildcard => "wildcard",
            Self::Regex => "regex",
        }
    }

    /// 設定の名前から。 大文字小文字を区別しない。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        [Self::Substring, Self::Wildcard, Self::Regex]
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(s.trim()))
    }

    /// 既定の配列（部分一致、ワイルドカード、正規表現）。
    #[must_use]
    pub fn default_order() -> Vec<Self> {
        vec![Self::Substring, Self::Wildcard, Self::Regex]
    }
}

/// 種類の絞り込み（`search/6.1`）。 種類は、インデックスの印のフォルダーのビットで決める（ジャンクションはフォルダー、
/// ファイルのシンボリック リンクはファイル）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KindFilter {
    /// すべて（既定）。
    #[default]
    All,
    /// ファイルだけ。
    Files,
    /// フォルダーだけ。
    Folders,
}

impl KindFilter {
    /// 印のバイト（`ItemFlags` の値）の項目を含めるか。
    #[must_use]
    pub fn accepts(self, flag_bits: u8) -> bool {
        let is_dir = flag_bits & crate::index::flags::ItemFlags::DIR != 0;
        match self {
            Self::All => true,
            Self::Files => !is_dir,
            Self::Folders => is_dir,
        }
    }

    /// 切り替えの次の値（すべて → ファイル → フォルダー → すべて。 `keybindings-modes/3.9`）。
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Files,
            Self::Files => Self::Folders,
            Self::Folders => Self::All,
        }
    }
}

/// モードの配列と、現在のモード。
#[derive(Clone, Debug)]
pub struct ModeState {
    modes: Vec<Mode>,
    pos: usize,
}

impl ModeState {
    /// 配列から作る。 先頭が現在のモード。 空なら、既定の配列にする。
    #[must_use]
    pub fn new(modes: &[Mode]) -> Self {
        let modes = if modes.is_empty() {
            Mode::default_order()
        } else {
            modes.to_vec()
        };
        Self { modes, pos: 0 }
    }

    /// 現在のモード。
    #[must_use]
    pub fn current(&self) -> Mode {
        self.modes.get(self.pos).copied().unwrap_or(Mode::Substring)
    }

    /// 次のモード（循環）。 要素が 1 つなら、変わらない。
    pub fn advance(&mut self) -> Mode {
        if self.modes.len() > 1 {
            self.pos = (self.pos + 1) % self.modes.len();
        }
        self.current()
    }

    /// 現在のモードを指定する。 配列にないモードは、変えずに `false`。
    pub fn set(&mut self, m: Mode) -> bool {
        match self.modes.iter().position(|&x| x == m) {
            Some(p) => {
                self.pos = p;
                true
            }
            None => false,
        }
    }

    /// 先頭のモードに戻す（ウィンドウの表示のとき）。
    pub fn reset(&mut self) {
        self.pos = 0;
    }

    /// 配列。
    #[must_use]
    pub fn modes(&self) -> &[Mode] {
        &self.modes
    }

    /// 切り替えられるか（要素が 2 つ以上）。
    #[must_use]
    pub fn can_switch(&self) -> bool {
        self.modes.len() > 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_2_1_names_round_trip() {
        for m in Mode::default_order() {
            assert_eq!(Mode::from_name(m.name()), Some(m));
        }
        assert_eq!(Mode::from_name(" Regex "), Some(Mode::Regex));
        assert_eq!(Mode::from_name("glob"), None);
    }

    #[test]
    fn search_3_1_first_element_is_the_default_and_next_cycles() {
        let mut s = ModeState::new(&[Mode::Regex, Mode::Substring]);
        assert_eq!(s.current(), Mode::Regex);
        assert_eq!(s.advance(), Mode::Substring);
        assert_eq!(s.advance(), Mode::Regex);
        s.advance();
        s.reset();
        assert_eq!(s.current(), Mode::Regex);
    }

    #[test]
    fn search_3_2_any_order_and_any_subset_work() {
        let all = Mode::default_order();
        for a in &all {
            for b in &all {
                if a != b {
                    let mut s = ModeState::new(&[*a, *b]);
                    assert_eq!(s.current(), *a);
                    assert_eq!(s.advance(), *b);
                    assert_eq!(s.advance(), *a);
                }
            }
            assert_eq!(ModeState::new(&[*a]).current(), *a);
        }
        assert_eq!(
            ModeState::new(&[Mode::Wildcard, Mode::Regex, Mode::Substring])
                .modes()
                .len(),
            3
        );
    }

    #[test]
    fn search_3_4_a_single_element_stays_fixed_and_unknown_modes_are_refused() {
        let mut s = ModeState::new(&[Mode::Wildcard]);
        assert!(!s.can_switch());
        assert_eq!(s.advance(), Mode::Wildcard);
        assert!(!s.set(Mode::Regex));
        assert_eq!(s.current(), Mode::Wildcard);
        let mut t = ModeState::new(&[Mode::Substring, Mode::Regex]);
        assert!(t.set(Mode::Regex) && t.current() == Mode::Regex);
        assert!(!t.set(Mode::Wildcard));
        assert_eq!(ModeState::new(&[]).modes().len(), 3);
    }
}
