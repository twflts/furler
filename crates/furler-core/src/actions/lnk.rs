//! `.lnk`（ショートカット）のリンク先の読み取り（`actions/5.9`）。
//!
//! 実行の前に、リンク先がないことを知るために、ファイルの `LinkInfo` の `LocalBasePath` だけを読む。 OS の API（COM）を呼ばず、
//! ネットワークにも触れない。 形式は、[MS-SHLLINK] の `ShellLinkHeader`（2.1）、`LinkFlags`（2.1.1）、`LinkTargetIDList`（2.2）、
//! `LinkInfo`（2.3）に従う。 公式の実例（`C:\test\a.txt` への `.lnk`）のオフセットと一致することを確認している。
//!
//! 判定できない場合（`None`）は、従来どおり実行する（OS の画面を許さない）。 次の場合は、判定しない。
//! - `LinkInfo` がない、または無視される（`ForceNoLinkInfo`）。 IDList だけの `.lnk`（シェルの特殊なフォルダー、アプリなど）
//! - `HasDarwinID`（Windows インストーラーの広告ショートカット）、`PreferEnvironmentPath`（環境変数のパスを優先する）
//! - リンク先が `LocalBasePath` に分かれない（`CommonPathSuffix` がある。 ネットワークの共有を含む）
//! - 文字コード（システムの既定のコード ページ）で復号できない、または、ドライブ文字の絶対パスでない
//!
//! 偽の「リンク先なし」を避けるための制限である。 判定が誤っても、呼び出し側は、OS の画面を許して実行するだけで、実行を止めない。
//! （環境変数と既知のフォルダーによる読み替え、移動したリンク先の追跡は、OS が行う。）

/// `.lnk` の先頭から読む最大のバイト数。 `LinkTargetIDList`（最大 64 KiB）の後ろの `LinkInfo` までを含む。
pub const LNK_READ_LIMIT: usize = 128 * 1024;

/// `ShellLinkHeader` の大きさ（`HeaderSize` は、常にこの値）。
const HEADER_SIZE: usize = 0x4C;
/// `LinkFlags` のビット（`A` から数えて、`A` がビット 0）。
const HAS_LINK_TARGET_ID_LIST: u32 = 1 << 0;
const HAS_LINK_INFO: u32 = 1 << 1;
const FORCE_NO_LINK_INFO: u32 = 1 << 8;
const HAS_DARWIN_ID: u32 = 1 << 12;
const PREFER_ENVIRONMENT_PATH: u32 = 1 << 25;
/// `LinkInfoFlags` の `VolumeIDAndLocalBasePath`。
const VOLUME_ID_AND_LOCAL_BASE_PATH: u32 = 1;
/// `LinkInfo` の、必須のヘッダーの大きさ。 これ以上のとき、Unicode のオフセットがある（0x24 以上）。
const LINK_INFO_HEADER_MIN: usize = 0x1C;
const LINK_INFO_HEADER_UNICODE: usize = 0x24;
/// リンク先のパスの長さの上限（バイト）。 Win32 のパスの上限（32,767 文字）より小さい値。
const TARGET_MAX_BYTES: usize = 32_000;

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// `LinkInfo` の中の、NUL で終わる ASCII の文字列。 ASCII 以外を含む場合は `None`（コード ページに依存するため）。
fn ascii_cstr(info: &[u8], offset: u32) -> Option<String> {
    let rest = info.get(usize::try_from(offset).ok()?..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    let bytes = rest.get(..end)?;
    bytes
        .iter()
        .all(|b| (0x20..0x7F).contains(b))
        .then(|| bytes.iter().map(|&b| char::from(b)).collect())
}

/// `LinkInfo` の中の、NUL で終わる UTF-16LE の文字列。
fn utf16_cstr(info: &[u8], offset: u32) -> Option<String> {
    let start = usize::try_from(offset).ok()?;
    let mut units = Vec::new();
    let mut at = start;
    loop {
        let u = le_u16(info, at)?;
        if u == 0 {
            break;
        }
        units.push(u);
        at += 2;
    }
    String::from_utf16(&units).ok()
}

/// ドライブ文字で始まる絶対パスで、確認に使える（制御文字、Windows が許さない文字、`%` を含まない）か。
fn is_plain_drive_path(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3
        && b.len() <= TARGET_MAX_BYTES
        && b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && b.get(2) == Some(&b'\\')
        && !path
            .chars()
            .any(|c| c.is_control() || matches!(c, '%' | '?' | '*' | '<' | '>' | '|' | '"' | '/'))
}

/// `.lnk` のバイト列から、ローカルのドライブ上のリンク先のパスを読む。 判定できないときは `None`。
///
/// ファイルの先頭から、`LinkInfo` までを含む範囲（IDList は最大 64 KiB）を渡す。
#[must_use]
pub fn local_target(bytes: &[u8]) -> Option<String> {
    if le_u32(bytes, 0)? != u32::try_from(HEADER_SIZE).ok()? {
        return None;
    }
    let flags = le_u32(bytes, 0x14)?;
    if flags & HAS_LINK_INFO == 0
        || flags & (FORCE_NO_LINK_INFO | HAS_DARWIN_ID | PREFER_ENVIRONMENT_PATH) != 0
    {
        return None;
    }
    let mut pos = HEADER_SIZE;
    if flags & HAS_LINK_TARGET_ID_LIST != 0 {
        pos = pos
            .checked_add(2)?
            .checked_add(usize::from(le_u16(bytes, pos)?))?;
    }
    let rest = bytes.get(pos..)?;
    let size = usize::try_from(le_u32(rest, 0)?).ok()?;
    let info = rest.get(..size)?;
    let header = usize::try_from(le_u32(info, 4)?).ok()?;
    if size < LINK_INFO_HEADER_MIN || header < LINK_INFO_HEADER_MIN || header > size {
        return None;
    }
    if le_u32(info, 8)? & VOLUME_ID_AND_LOCAL_BASE_PATH == 0 {
        return None;
    }
    let local_offset = le_u32(info, 16)?;
    let suffix_offset = le_u32(info, 24)?;
    let unicode_offset = if header >= LINK_INFO_HEADER_UNICODE {
        le_u32(info, 28)?
    } else {
        0
    };
    let (base, suffix) = if unicode_offset != 0 {
        // Unicode の接尾辞のオフセットが 0 のときは、システムの既定のコード ページの接尾辞（ASCII だけ）を使う。
        let suffix_unicode = le_u32(info, 32)?;
        let suffix = if suffix_unicode != 0 {
            utf16_cstr(info, suffix_unicode)?
        } else {
            ascii_cstr(info, suffix_offset)?
        };
        (utf16_cstr(info, unicode_offset)?, suffix)
    } else {
        (
            ascii_cstr(info, local_offset)?,
            ascii_cstr(info, suffix_offset)?,
        )
    };
    (suffix.is_empty() && is_plain_drive_path(&base)).then_some(base)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 公式の実例（[MS-SHLLINK] 3.1 `Shortcut to a File`）と同じ構成の `.lnk` を作る。
    /// `LinkInfo` は、ヘッダー 0x1C、`VolumeID` 17 バイト、`LocalBasePath`、空の `CommonPathSuffix`。
    pub(crate) fn sample(
        flags: u32,
        id_list: &[u8],
        base: &[u8],
        unicode: Option<&str>,
    ) -> Vec<u8> {
        let mut v = vec![0u8; HEADER_SIZE];
        v[0..4].copy_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
        v[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
        if flags & HAS_LINK_TARGET_ID_LIST != 0 {
            v.extend_from_slice(&(id_list.len() as u16).to_le_bytes());
            v.extend_from_slice(id_list);
        }
        if flags & HAS_LINK_INFO != 0 {
            let header: u32 = if unicode.is_some() { 0x24 } else { 0x1C };
            let volume_id_offset = header;
            // VolumeID: Size(17)、DriveType(3)、Serial、VolumeLabelOffset(0x10)、空のラベル。
            let mut volume = Vec::new();
            volume.extend_from_slice(&17u32.to_le_bytes());
            volume.extend_from_slice(&3u32.to_le_bytes());
            volume.extend_from_slice(&0x307A_8A81u32.to_le_bytes());
            volume.extend_from_slice(&0x10u32.to_le_bytes());
            volume.push(0);
            let local_offset = volume_id_offset + volume.len() as u32;
            let mut strings = Vec::new();
            strings.extend_from_slice(base);
            strings.push(0);
            let suffix_offset = local_offset + strings.len() as u32;
            strings.push(0);
            let mut unicode_part = Vec::new();
            let (uo, so) = if let Some(u) = unicode {
                let start = local_offset + strings.len() as u32;
                for c in u.encode_utf16() {
                    unicode_part.extend_from_slice(&c.to_le_bytes());
                }
                unicode_part.extend_from_slice(&[0, 0]);
                let suffix = start + unicode_part.len() as u32;
                unicode_part.extend_from_slice(&[0, 0]);
                (start, suffix)
            } else {
                (0, 0)
            };
            let total =
                header + volume.len() as u32 + strings.len() as u32 + unicode_part.len() as u32;
            v.extend_from_slice(&total.to_le_bytes());
            v.extend_from_slice(&header.to_le_bytes());
            v.extend_from_slice(&VOLUME_ID_AND_LOCAL_BASE_PATH.to_le_bytes());
            v.extend_from_slice(&volume_id_offset.to_le_bytes());
            v.extend_from_slice(&local_offset.to_le_bytes());
            v.extend_from_slice(&0u32.to_le_bytes());
            v.extend_from_slice(&suffix_offset.to_le_bytes());
            if unicode.is_some() {
                v.extend_from_slice(&uo.to_le_bytes());
                v.extend_from_slice(&so.to_le_bytes());
            }
            v.extend_from_slice(&volume);
            v.extend_from_slice(&strings);
            v.extend_from_slice(&unicode_part);
        }
        v
    }

    pub(crate) const FLAGS: u32 = HAS_LINK_TARGET_ID_LIST | HAS_LINK_INFO;
    pub(crate) const IDLIST: [u8; 8] = [6, 0, 1, 2, 3, 4, 0, 0];

    /// 公式の実例（`C:\test\a.txt`）と同じ配置で、`LocalBasePath` を読める。
    #[test]
    fn actions_5_9_the_local_base_path_is_read_as_in_the_official_example() {
        let b = sample(FLAGS, &IDLIST, b"C:\\test\\a.txt", None);
        assert_eq!(local_target(&b).as_deref(), Some("C:\\test\\a.txt"));
    }

    #[test]
    fn actions_5_9_a_unicode_base_path_is_preferred_over_the_ansi_one() {
        let b = sample(FLAGS, &IDLIST, b"C:\\?\\x", Some("C:\\テスト\\a.txt"));
        assert_eq!(local_target(&b).as_deref(), Some("C:\\テスト\\a.txt"));
    }

    #[test]
    fn actions_5_9_a_link_without_a_link_info_is_not_judged() {
        let b = sample(HAS_LINK_TARGET_ID_LIST, &IDLIST, b"", None);
        assert_eq!(local_target(&b), None);
    }

    #[test]
    fn actions_5_9_links_that_the_shell_resolves_by_other_means_are_not_judged() {
        for flag in [FORCE_NO_LINK_INFO, HAS_DARWIN_ID, PREFER_ENVIRONMENT_PATH] {
            let b = sample(FLAGS | flag, &IDLIST, b"C:\\test\\a.txt", None);
            assert_eq!(local_target(&b), None, "{flag:#x}");
        }
    }

    #[test]
    fn actions_5_9_paths_that_cannot_be_checked_reliably_are_not_judged() {
        // ASCII 以外（システムの既定のコード ページに依存する）、ドライブ文字でないパス、環境変数、ワイルドカード。
        for base in [
            &b"C:\\\x83\x65\\a.txt"[..],
            b"\\\\srv\\share\\a",
            b"a.txt",
            b"C:\\%TEMP%\\a",
            b"C:\\a*b",
        ] {
            let b = sample(FLAGS, &IDLIST, base, None);
            assert_eq!(local_target(&b), None, "{base:?}");
        }
    }

    #[test]
    fn actions_5_9_malformed_input_never_panics_and_is_not_judged() {
        let good = sample(FLAGS, &IDLIST, b"C:\\test\\a.txt", None);
        for n in 0..good.len() {
            let _ = local_target(&good[..n]);
        }
        let mut bad = good.clone();
        bad[HEADER_SIZE + 2 + IDLIST.len()..HEADER_SIZE + 2 + IDLIST.len() + 4]
            .copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(local_target(&bad), None);
        assert_eq!(local_target(&[]), None);
        assert_eq!(local_target(&[0u8; 200]), None);
    }

    #[test]
    fn actions_5_9_a_link_without_an_id_list_is_read() {
        let b = sample(HAS_LINK_INFO, &[], b"C:\\test\\a.txt", None);
        assert_eq!(local_target(&b).as_deref(), Some("C:\\test\\a.txt"));
    }

    /// 接尾辞（`CommonPathSuffix`）が空でないときは、判定しない（ネットワークの共有を含む `.lnk`）。
    #[test]
    fn actions_5_9_a_link_with_a_path_suffix_is_not_judged() {
        let mut b = sample(FLAGS, &IDLIST, b"C:\\base", None);
        let info = HEADER_SIZE + 2 + IDLIST.len();
        // CommonPathSuffixOffset（LinkInfo の +24）を、LocalBasePathOffset（+16）と同じ位置にして、接尾辞を空でなくする。
        let local_offset: [u8; 4] = b[info + 16..info + 20].try_into().unwrap();
        b[info + 24..info + 28].copy_from_slice(&local_offset);
        assert_eq!(local_target(&b), None);
    }

    /// NUL で終わらない文字列は、判定しない。
    #[test]
    fn actions_5_9_a_string_without_a_terminator_is_not_judged() {
        let mut b = sample(FLAGS, &IDLIST, b"C:\\test\\a.txt", None);
        let n = b.len();
        for byte in &mut b[n - 16..] {
            *byte = b'a';
        }
        assert_eq!(local_target(&b), None);
    }

    /// ヘッダーが Unicode 対応の大きさ（0x24）で、Unicode のオフセットが 0 のときは、ANSI の文字列を使う。
    #[test]
    fn actions_5_9_a_zero_unicode_offset_falls_back_to_the_ansi_path() {
        let mut b = sample(FLAGS, &IDLIST, b"C:\\test\\a.txt", Some("C:\\x"));
        let info = HEADER_SIZE + 2 + IDLIST.len();
        // LocalBasePathOffsetUnicode（LinkInfo の +28）を 0 にする。
        b[info + 28..info + 32].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(local_target(&b).as_deref(), Some("C:\\test\\a.txt"));
    }

    /// Unicode の接尾辞（`CommonPathSuffixUnicode`）が空でないときは、ANSI の接尾辞が空でも、判定しない。
    #[test]
    fn actions_5_9_a_non_empty_unicode_suffix_is_not_judged() {
        let mut b = sample(FLAGS, &IDLIST, b"C:\\x", Some("C:\\test\\a.txt"));
        let info = HEADER_SIZE + 2 + IDLIST.len();
        // CommonPathSuffixOffsetUnicode（+32）を、LocalBasePathOffsetUnicode（+28）と同じ位置にして、空でなくする。
        let unicode_offset: [u8; 4] = b[info + 28..info + 32].try_into().unwrap();
        b[info + 32..info + 36].copy_from_slice(&unicode_offset);
        assert_eq!(local_target(&b), None);
    }

    /// フラグが `LinkInfo` なし、または `LocalBasePath` なしと示すときは、バイト列に `LinkInfo` があっても読まない。
    #[test]
    fn actions_5_9_a_link_info_that_the_flags_mark_as_absent_is_not_read() {
        let info = HEADER_SIZE + 2 + IDLIST.len();
        let mut no_link_info = sample(FLAGS, &IDLIST, b"C:\\test\\a.txt", None);
        no_link_info[0x14..0x18].copy_from_slice(&HAS_LINK_TARGET_ID_LIST.to_le_bytes());
        let mut no_local_base = sample(FLAGS, &IDLIST, b"C:\\test\\a.txt", None);
        no_local_base[info + 8..info + 12].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(local_target(&no_link_info), None, "HasLinkInfo なし");
        assert_eq!(
            local_target(&no_local_base),
            None,
            "VolumeIDAndLocalBasePath なし"
        );
    }

    /// `LinkInfoHeaderSize` の境界。 `LinkInfo` の大きさは、必須のヘッダー（0x1C）ちょうどにする。
    /// 文字列は、読み取りで参照しない `VolumeIDOffset` の欄（+12）に置く（ヘッダーの外に置く余地がないため）。
    #[test]
    fn actions_5_9_the_link_info_header_size_must_lie_between_the_minimum_and_the_link_info_size() {
        let minimal = |header: u32| {
            let mut v = vec![0u8; HEADER_SIZE];
            v[0..4].copy_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
            v[0x14..0x18].copy_from_slice(&HAS_LINK_INFO.to_le_bytes());
            v.extend_from_slice(&0x1Cu32.to_le_bytes()); // LinkInfoSize
            v.extend_from_slice(&header.to_le_bytes());
            v.extend_from_slice(&VOLUME_ID_AND_LOCAL_BASE_PATH.to_le_bytes());
            v.extend_from_slice(b"C:\\\0"); // +12: LocalBasePath と、空の接尾辞（+15 の NUL）
            v.extend_from_slice(&12u32.to_le_bytes()); // LocalBasePathOffset
            v.extend_from_slice(&0u32.to_le_bytes());
            v.extend_from_slice(&15u32.to_le_bytes()); // CommonPathSuffixOffset
            v
        };
        for (header, want) in [(0x1C, Some("C:\\")), (0x18, None), (0x1D, None)] {
            assert_eq!(
                local_target(&minimal(header)).as_deref(),
                want,
                "{header:#x}"
            );
        }
    }
}
