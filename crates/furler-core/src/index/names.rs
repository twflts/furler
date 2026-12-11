//! 名前の領域と、生存の印の部品（`index/2.2`〜`2.4`）。
//!
//! 名前は、ASCII の大文字を小文字にした UTF-8 の列を連結して持つ。 元の綴りの複製は持たず、
//! 大文字だった位置を 1 ビットで印づける。 元の綴りは、表示と実行のときだけ、小文字の列と印から作る。

/// ビットの列。 生存の印に使う。
#[derive(Clone, Debug, Default)]
pub struct Bitmap {
    words: Vec<u64>,
    len: usize,
}

impl Bitmap {
    /// 空の列。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 末尾に追加する。
    pub fn push(&mut self, value: bool) {
        if self.len.is_multiple_of(64) {
            self.words.push(0);
        }
        let i = self.len;
        self.len += 1;
        self.set(i, value);
    }

    /// ビットを設定する。 範囲外は無視する。
    pub fn set(&mut self, index: usize, value: bool) {
        if index >= self.len {
            return;
        }
        if let Some(w) = self.words.get_mut(index / 64) {
            let bit = 1u64 << (index % 64);
            if value {
                *w |= bit;
            } else {
                *w &= !bit;
            }
        }
    }

    /// ビットを読む。 範囲外は偽。
    #[must_use]
    pub fn get(&self, index: usize) -> bool {
        index < self.len
            && self
                .words
                .get(index / 64)
                .is_some_and(|w| w & (1u64 << (index % 64)) != 0)
    }

    /// ビットの数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// 空か。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 立っているビットの数。
    #[must_use]
    pub fn count_ones(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// 余った容量を返す。
    pub fn shrink_to_fit(&mut self) {
        self.words.shrink_to_fit();
    }

    /// 容量を確保する。
    pub fn reserve(&mut self, additional_bits: usize) {
        self.words.reserve(additional_bits.div_ceil(64));
    }
}

/// 小文字化した名前の領域。 名前の番号は、追加した順の 0 から始まる連番である。
#[derive(Clone, Debug)]
pub struct NameStore {
    lower: Vec<u8>,
    starts: Vec<u32>,
    mask: Vec<u64>,
}

impl Default for NameStore {
    fn default() -> Self {
        Self::new()
    }
}

impl NameStore {
    /// 空の領域。
    #[must_use]
    pub fn new() -> Self {
        Self {
            lower: Vec::new(),
            starts: vec![0],
            mask: Vec::new(),
        }
    }

    /// 容量を見積もって作る。
    #[must_use]
    pub fn with_capacity(names: usize, bytes: usize) -> Self {
        let mut s = Self::new();
        s.lower.reserve(bytes);
        s.starts.reserve(names);
        s.mask.reserve(bytes.div_ceil(64));
        s
    }

    /// 名前の数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.starts.len() - 1
    }

    /// 空か。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 名前の領域の全体の長さ（バイト）。
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.lower.len()
    }

    /// 名前を追加し、番号を返す。 領域の大きさが 32 ビットに収まらないとき `None`。
    pub fn push(&mut self, name: &str) -> Option<u32> {
        let id = u32::try_from(self.len()).ok()?;
        let end = u32::try_from(self.lower.len() + name.len()).ok()?;
        let base = self.lower.len();
        self.lower
            .extend(name.bytes().map(|b| b.to_ascii_lowercase()));
        self.mask.resize(self.lower.len().div_ceil(64), 0);
        for (i, b) in name.bytes().enumerate() {
            if b.is_ascii_uppercase() {
                let pos = base + i;
                if let Some(w) = self.mask.get_mut(pos / 64) {
                    *w |= 1u64 << (pos % 64);
                }
            }
        }
        self.starts.push(end);
        Some(id)
    }

    /// 小文字化した名前のバイト列。 範囲外は空。
    #[must_use]
    pub fn lower_bytes(&self, id: u32) -> &[u8] {
        let i = id as usize;
        match (self.starts.get(i), self.starts.get(i + 1)) {
            (Some(&s), Some(&e)) => self.lower.get(s as usize..e as usize).unwrap_or(&[]),
            _ => &[],
        }
    }

    /// 小文字化した名前。
    #[must_use]
    pub fn lower_str(&self, id: u32) -> &str {
        std::str::from_utf8(self.lower_bytes(id)).unwrap_or("")
    }

    /// 名前の開始位置の表（項目数 + 1 個）。 `search` が、領域の全体の走査で、境界を調べるために使う。
    #[must_use]
    pub fn starts(&self) -> &[u32] {
        &self.starts
    }

    /// 小文字化した名前の領域の全体。
    #[must_use]
    pub fn lower_all(&self) -> &[u8] {
        &self.lower
    }

    /// 大文字の位置の印の列。
    #[must_use]
    pub fn upper_mask(&self) -> &[u64] {
        &self.mask
    }

    /// 元の綴りの名前を、小文字の列と大文字の印から作る。
    #[must_use]
    pub fn original(&self, id: u32) -> String {
        let i = id as usize;
        let (Some(&s), Some(&e)) = (self.starts.get(i), self.starts.get(i + 1)) else {
            return String::new();
        };
        let bytes: Vec<u8> = (s as usize..e as usize)
            .map(|pos| {
                let b = self.lower.get(pos).copied().unwrap_or(b'?');
                let upper = self
                    .mask
                    .get(pos / 64)
                    .is_some_and(|w| w & (1u64 << (pos % 64)) != 0);
                if upper { b.to_ascii_uppercase() } else { b }
            })
            .collect();
        String::from_utf8(bytes).unwrap_or_default()
    }

    /// 余った容量を返す。
    pub fn shrink_to_fit(&mut self) {
        self.lower.shrink_to_fit();
        self.starts.shrink_to_fit();
        self.mask.shrink_to_fit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_2_2_bitmap_push_set_get_count() {
        let mut b = Bitmap::new();
        for i in 0..130 {
            b.push(i % 3 == 0);
        }
        assert_eq!(b.len(), 130);
        assert!(b.get(0) && !b.get(1) && b.get(129));
        assert_eq!(b.count_ones(), 44);
        b.set(0, false);
        b.set(1, true);
        assert!(!b.get(0) && b.get(1));
        assert!(!b.get(130));
        b.set(500, true);
        assert_eq!(b.len(), 130);
    }

    #[test]
    fn index_2_3_names_keep_lowercase_and_reconstruct_the_original_spelling() {
        let mut s = NameStore::new();
        let names = [
            "ReadMe.TXT",
            "日本語.Docx",
            "",
            "ÉCOLE.exe",
            "a",
            &"X".repeat(130),
        ];
        let ids: Vec<u32> = names.iter().map(|n| s.push(n).unwrap()).collect();
        for (id, n) in ids.iter().zip(names) {
            assert_eq!(s.original(*id), n);
            assert_eq!(s.lower_str(*id), n.to_ascii_lowercase());
        }
        // ASCII 以外は小文字にしない（`É` はそのまま）。
        assert_eq!(s.lower_str(ids[3]), "École.exe");
        assert_eq!(s.len(), 6);
    }

    #[test]
    fn index_2_3_empty_state_byte_length_and_upper_mask_follow_the_pushed_names() {
        let mut b = Bitmap::new();
        assert!(b.is_empty());
        b.push(false);
        assert!(!b.is_empty());
        let mut s = NameStore::new();
        assert!(s.is_empty());
        assert_eq!(s.byte_len(), 0);
        s.push("aB");
        s.push("cde");
        assert!(!s.is_empty());
        assert_eq!(s.byte_len(), 5);
        // 大文字は 2 バイト目（位置 1）だけである。
        assert_eq!(s.upper_mask(), &[0b10]);
    }

    #[test]
    fn index_2_2_capacity_is_reserved_up_front_and_returned_by_shrink_to_fit() {
        // 見積もりの容量を先に確保し、作成の完了時に余りを返す（復元での倍増を避け、常駐のメモリを抑える）。
        let mut b = Bitmap::new();
        b.reserve(64 * 100);
        assert!(b.words.capacity() >= 100);
        b.push(true);
        b.shrink_to_fit();
        assert!(b.words.capacity() < 100);
        let mut s = NameStore::with_capacity(10, 1000);
        assert!(s.lower.capacity() >= 1000);
        s.push("a");
        s.shrink_to_fit();
        assert!(s.lower.capacity() < 1000);
    }
}
