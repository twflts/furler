//! CRC-32（IEEE 802.3、反転した多項式 0xEDB88320）。 `index` のスナップショットと `history-ranking` の
//! 履歴が、破損の検出に共有する（`nfr/4.7`）。 悪意のある改ざんの検出には使えない。

const POLY: u32 = 0xEDB8_8320;

/// slicing-by-8 の 8 つの表（1 つ目は、バイトごとの標準の表）。 添字は、ループの範囲に限られ、配列の長さと一致する。
#[allow(clippy::indexing_slicing)]
const fn make_tables() -> [[u32; 256]; 8] {
    let mut tables = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { POLY ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        tables[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut c = tables[0][i];
        let mut t = 1;
        while t < 8 {
            c = tables[0][(c & 0xFF) as usize] ^ (c >> 8);
            tables[t][i] = c;
            t += 1;
        }
        i += 1;
    }
    tables
}

static TABLES: [[u32; 256]; 8] = make_tables();

fn lookup(table: usize, index: u32) -> u32 {
    TABLES
        .get(table)
        .and_then(|t| t.get((index & 0xFF) as usize))
        .copied()
        .unwrap_or(0)
}

/// 逐次に計算する CRC-32。
#[derive(Clone, Copy, Debug)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    /// 初期状態。
    #[must_use]
    pub const fn new() -> Self {
        Self(0xFFFF_FFFF)
    }

    /// データを加える。 8 バイトずつ処理する（slicing-by-8。 スナップショットの 20〜40 MB の検査を速くする）。
    pub fn update(&mut self, data: &[u8]) {
        let mut c = self.0;
        let (blocks, rest) = data.as_chunks::<8>();
        for [b0, b1, b2, b3, b4, b5, b6, b7] in blocks.iter().copied() {
            let lo = u32::from_le_bytes([b0, b1, b2, b3]) ^ c;
            let hi = u32::from_le_bytes([b4, b5, b6, b7]);
            c = lookup(7, lo)
                ^ lookup(6, lo >> 8)
                ^ lookup(5, lo >> 16)
                ^ lookup(4, lo >> 24)
                ^ lookup(3, hi)
                ^ lookup(2, hi >> 8)
                ^ lookup(1, hi >> 16)
                ^ lookup(0, hi >> 24);
        }
        for &b in rest {
            c = lookup(0, (c ^ u32::from(b)) & 0xFF) ^ (c >> 8);
        }
        self.0 = c;
    }

    /// 結果。
    #[must_use]
    pub const fn finish(self) -> u32 {
        !self.0
    }
}

/// データ全体の CRC-32。
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc32::new();
    c.update(data);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfr_4_7_matches_standard_test_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"a"), 0xE8B7_BE43);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }

    /// バイトごとの定義どおりの計算と、全長（8 の倍数でない長さを含む）で一致する。
    #[test]
    fn nfr_4_7_slicing_by_8_equals_the_bytewise_definition_for_every_length() {
        fn bytewise(data: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &b in data {
                c ^= u32::from(b);
                for _ in 0..8 {
                    c = if c & 1 != 0 { POLY ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        }
        let data: Vec<u8> = (0..300u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        for len in 0..data.len() {
            assert_eq!(crc32(&data[..len]), bytewise(&data[..len]), "len {len}");
        }
    }

    #[test]
    fn nfr_4_7_incremental_equals_one_shot_and_detects_a_bit_flip() {
        let data: Vec<u8> = (0..=255u8).cycle().take(10_000).collect();
        let mut c = Crc32::new();
        for chunk in data.chunks(7) {
            c.update(chunk);
        }
        assert_eq!(c.finish(), crc32(&data));
        let mut flipped = data.clone();
        flipped[5000] ^= 1;
        assert_ne!(crc32(&flipped), crc32(&data));
    }
}
