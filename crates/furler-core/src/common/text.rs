//! UTF-16 のファイル名から、検索と表示に使う名前への変換（`nfr/1.6`、`nfr/7.1`）。
//!
//! 孤立したサロゲートは、U+FFFD に置換し、元と同一でないことを示す。 元の UTF-16 を保持して実行に使う責務は、
//! `index`（側表）が持つ。 どのような入力でも、異常終了しない。

/// 変換の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameConv {
    /// UTF-8 の名前。 孤立したサロゲートは、U+FFFD。
    pub text: String,
    /// 元の UTF-16 に損失なく戻せるとき `true`（孤立したサロゲートがなかった）。
    pub lossless: bool,
}

/// UTF-16 の符号単位の列を、名前に変換する。
#[must_use]
pub fn name_from_utf16(units: &[u16]) -> NameConv {
    let mut text = String::with_capacity(units.len());
    let mut lossless = true;
    for r in char::decode_utf16(units.iter().copied()) {
        match r {
            Ok(c) => text.push(c),
            Err(_) => {
                text.push(char::REPLACEMENT_CHARACTER);
                lossless = false;
            }
        }
    }
    NameConv { text, lossless }
}

/// 名前を UTF-16 に戻す。 `lossless` が真の名前の復元にだけ使う。
#[must_use]
pub fn name_to_utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfr_7_1_lone_high_surrogate_is_replaced_and_marked_lossy() {
        let r = name_from_utf16(&[0x61, 0xD800, 0x62]);
        assert_eq!(r.text, "a\u{FFFD}b");
        assert!(!r.lossless);
    }

    #[test]
    fn nfr_7_1_lone_low_surrogate_and_trailing_high_are_replaced() {
        assert!(!name_from_utf16(&[0xDC00]).lossless);
        assert!(!name_from_utf16(&[0x61, 0xD83D]).lossless);
        assert_eq!(name_from_utf16(&[0xDC00, 0xD800]).text, "\u{FFFD}\u{FFFD}");
    }

    #[test]
    fn nfr_1_6_surrogate_pair_becomes_one_char_and_roundtrips() {
        let units = [0xD83D, 0xDE00, 0x3042];
        let r = name_from_utf16(&units);
        assert_eq!(r.text, "😀あ");
        assert!(r.lossless);
        assert_eq!(name_to_utf16(&r.text), units);
    }

    #[test]
    fn nfr_7_1_empty_and_nul_and_max_length_do_not_panic() {
        assert_eq!(
            name_from_utf16(&[]),
            NameConv {
                text: String::new(),
                lossless: true
            }
        );
        assert_eq!(name_from_utf16(&[0x61, 0, 0x62]).text, "a\0b");
        let long = vec![0x3042u16; 32_767];
        let r = name_from_utf16(&long);
        assert_eq!(r.text.chars().count(), 32_767);
        let broken: Vec<u16> = (0..32_767)
            .map(|i| if i % 2 == 0 { 0xD800 } else { 0x61 })
            .collect();
        assert!(!name_from_utf16(&broken).lossless);
    }

    #[test]
    fn nfr_1_6_legit_replacement_char_is_lossless() {
        let r = name_from_utf16(&[0xFFFD]);
        assert!(r.lossless);
    }

    #[test]
    fn nfr_1_6_other_languages_roundtrip() {
        for s in [
            "日本語.txt",
            "Ünïcödé",
            "한국어",
            "עברית",
            "ไทย",
            "e\u{301}.txt",
        ] {
            let r = name_from_utf16(&name_to_utf16(s));
            assert_eq!(r.text, s);
            assert!(r.lossless);
        }
    }
}
