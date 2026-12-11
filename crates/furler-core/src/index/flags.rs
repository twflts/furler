//! 項目の種類と属性の印（`index/9.1`）。
//!
//! 1 項目 1 バイトで、`IndexData` の列とスナップショットの列 1 に入る。 ビットを加えるときは、予約ビットに割り当て、
//! [`ItemFlags::from_entry`] に足し、スナップショットの形式の版を上げる（設計の「拡張の方法」）。

use super::event::{Attrs, EntryKind};

/// 項目の種類と属性の印。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ItemFlags(u8);

impl ItemFlags {
    /// フォルダー。
    pub const DIR: u8 = 0x01;
    /// 再解析ポイント（ジャンクション、シンボリック リンク）。
    pub const REPARSE: u8 = 0x02;
    /// システム属性。
    pub const SYSTEM: u8 = 0x04;
    /// 内容がローカルにない（クラウド上のファイル）。
    pub const ONLINE_ONLY: u8 = 0x08;
    /// ローカルに常に保持する（ピン留め）。
    pub const PINNED: u8 = 0x10;
    /// 使っているビット。 これ以外のビット（予約）は 0 である。
    pub const KNOWN: u8 = 0x1F;

    /// 印のない値（ファイル、属性なし）。
    pub const EMPTY: Self = Self(0);

    /// 種類と属性から作る。 印を作る処理は、ここだけに置く。
    #[must_use]
    pub fn from_entry(kind: EntryKind, attrs: Attrs) -> Self {
        // 各ビットは重ならないため、和は論理和と同じである。
        let bit = |on: bool, b: u8| if on { b } else { 0 };
        Self(
            bit(kind == EntryKind::Dir, Self::DIR)
                + bit(attrs.reparse, Self::REPARSE)
                + bit(attrs.system, Self::SYSTEM)
                + bit(attrs.online_only, Self::ONLINE_ONLY)
                + bit(attrs.pinned, Self::PINNED),
        )
    }

    /// 保存した値から作る。 予約ビットが 0 でない値は、`None`（壊れた入力として扱う）。
    #[must_use]
    pub fn from_bits(bits: u8) -> Option<Self> {
        (bits & !Self::KNOWN == 0).then_some(Self(bits))
    }

    /// 保存する値。
    #[must_use]
    pub fn bits(self) -> u8 {
        self.0
    }

    /// ビット `b`（`ItemFlags::DIR` など）が立っているか。
    #[must_use]
    pub fn has(self, b: u8) -> bool {
        self.0 & b != 0
    }

    /// 印から属性を作る（名前の変更で、イベントに属性がない場合）。 隠し属性は印にないため、`hidden` を使う。
    #[must_use]
    pub fn attrs(self, hidden: bool) -> Attrs {
        Attrs {
            hidden,
            system: self.has(Self::SYSTEM),
            reparse: self.has(Self::REPARSE),
            online_only: self.has(Self::ONLINE_ONLY),
            pinned: self.has(Self::PINNED),
        }
    }

    /// フォルダーか。
    #[must_use]
    pub fn is_dir(self) -> bool {
        self.has(Self::DIR)
    }
}

#[cfg(test)]
mod tests {
    use super::ItemFlags;
    use crate::index::event::{Attrs, EntryKind};

    #[test]
    fn index_9_1_each_kind_and_attribute_maps_to_one_bit() {
        let none = Attrs::default();
        assert_eq!(ItemFlags::from_entry(EntryKind::File, none).bits(), 0);
        assert_eq!(
            ItemFlags::from_entry(EntryKind::Dir, none).bits(),
            ItemFlags::DIR
        );
        for (attrs, bit) in [
            (
                Attrs {
                    reparse: true,
                    ..none
                },
                ItemFlags::REPARSE,
            ),
            (
                Attrs {
                    system: true,
                    ..none
                },
                ItemFlags::SYSTEM,
            ),
            (
                Attrs {
                    online_only: true,
                    ..none
                },
                ItemFlags::ONLINE_ONLY,
            ),
            (
                Attrs {
                    pinned: true,
                    ..none
                },
                ItemFlags::PINNED,
            ),
            (
                Attrs {
                    hidden: true,
                    ..none
                },
                0,
            ),
        ] {
            assert_eq!(
                ItemFlags::from_entry(EntryKind::File, attrs).bits(),
                bit,
                "{attrs:?}"
            );
        }
        let all = Attrs {
            hidden: true,
            system: true,
            reparse: true,
            online_only: true,
            pinned: true,
        };
        let f = ItemFlags::from_entry(EntryKind::Dir, all);
        assert_eq!(f.bits(), ItemFlags::KNOWN);
        assert!(f.is_dir() && f.has(ItemFlags::REPARSE) && f.has(ItemFlags::PINNED));
        assert!(!ItemFlags::default().is_dir());
    }

    #[test]
    fn index_9_3_reserved_bits_are_rejected_when_loading() {
        assert_eq!(ItemFlags::from_bits(0).map(ItemFlags::bits), Some(0));
        assert_eq!(ItemFlags::from_bits(0x1F).map(ItemFlags::bits), Some(0x1F));
        for b in [0x20, 0x40, 0x80, 0xFF] {
            assert_eq!(ItemFlags::from_bits(b), None, "{b:#x}");
        }
        // 印のビットは、互いに重ならず、使っているビットの全体と一致する。
        let bits = [
            ItemFlags::DIR,
            ItemFlags::REPARSE,
            ItemFlags::SYSTEM,
            ItemFlags::ONLINE_ONLY,
            ItemFlags::PINNED,
        ];
        assert!(bits.iter().all(|b| b.count_ones() == 1));
        assert_eq!(bits.iter().fold(0, |a, b| a | b), ItemFlags::KNOWN);
        assert_eq!(
            bits.iter().map(|b| u32::from(*b)).sum::<u32>(),
            u32::from(ItemFlags::KNOWN)
        );
    }

    #[test]
    fn index_9_1_windows_file_attributes_map_to_attrs() {
        let a = Attrs::from_file_attributes;
        assert_eq!(a(0), Attrs::default());
        assert_eq!(
            a(0x10 | 0x80 | 0x20),
            Attrs::default(),
            "DIRECTORY、NORMAL、ARCHIVE は属性にならない"
        );
        assert!(a(0x2).hidden && a(0x4).system && a(0x400).reparse);
        assert!(a(0x0040_0000).online_only && a(0x1000).online_only);
        assert!(a(0x0008_0000).pinned);
        assert_eq!(
            a(0x0004_0000),
            Attrs::default(),
            "RECALL_ON_OPEN（EA と同じ値）は使わない"
        );
        assert_eq!(a(0x0010_0000), Attrs::default(), "UNPINNED は記録しない");
        let all = a(0x2 | 0x4 | 0x400 | 0x1000 | 0x0008_0000);
        assert!(all.hidden && all.system && all.reparse && all.online_only && all.pinned);
    }
}
