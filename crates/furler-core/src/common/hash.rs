//! ファイル名と識別子に使う、固定のハッシュ（暗号の用途には使わない）。

/// FNV-1a（64 bit）。 部品の境界を区別する。
#[must_use]
pub fn fnv1a64(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in *p {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // 部品の境界を区別する。
        h ^= 0xff;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 値は、スナップショットのファイル名とインスタンスの名前に使うため、版が変わっても同じでなければならない。
    #[test]
    fn command_line_3_3_the_hash_is_stable_and_separates_parts() {
        assert_eq!(fnv1a64(&[]), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(&[b"a"]), 0x089b_c907_b544_c769);
        assert_ne!(fnv1a64(&[b"ab", b"c"]), fnv1a64(&[b"a", b"bc"]));
    }
}
