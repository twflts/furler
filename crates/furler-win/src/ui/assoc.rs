//! 拡張子の種類の判定（`ui/3.14`）。 レジストリだけを読み、候補のファイルを読まない。
//!
//! 手順は、`ui` の設計の「種類の判定」のとおり。 PoC-14 で、実機の関連付けで、拡張子ごとと判定した種類に、パスごとの
//! 添字との食い違いがないことを確かめた。 結果の分類は、core の `classify_type`（純粋な関数）が決める。

use furler_core::ui::iconkind::{RegLookup, TypeDecision, classify_type, lookup_status};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, KEY_READ, RegCloseKey, RegOpenKeyExW,
};
use windows_sys::Win32::UI::Shell::{
    ASSOCF_NOTRUNCATE, ASSOCSTR, ASSOCSTR_DEFAULTICON, ASSOCSTR_PROGID, AssocQueryStringW,
};

/// `E_POINTER`（バッファーが足りない）。
const E_POINTER: i32 = 0x8000_4003_u32 as i32;
/// 値の長さの上限（UTF-16 の単位）。 超える値は、判定できない失敗として扱う。
const MAX_VALUE_UNITS: u32 = 32_767;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `AssocQueryStringW` の結果。 成功なら値、失敗なら HRESULT の分類。
fn assoc_string(kind: ASSOCSTR, ext: &str) -> RegLookup<String> {
    let assoc = wide(&format!(".{ext}"));
    let mut buf = vec![0u16; 260];
    // バッファーが足りない場合は、返された長さで 1 回だけ取り直す。
    for _ in 0..2 {
        let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `assoc` は NUL で終わる。 `buf` と `len` は、呼び出しの間、有効で、`len` は `buf` の長さ。
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NOTRUNCATE,
                kind,
                assoc.as_ptr(),
                std::ptr::null(),
                buf.as_mut_ptr(),
                &raw mut len,
            )
        };
        if hr == E_POINTER && (len as usize) > buf.len() && len <= MAX_VALUE_UNITS {
            buf = vec![0u16; len as usize];
            continue;
        }
        return match lookup_status(hr) {
            RegLookup::Found(()) => {
                let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
                RegLookup::Found(String::from_utf16_lossy(buf.get(..end).unwrap_or_default()))
            }
            RegLookup::Missing => RegLookup::Missing,
            RegLookup::Failed => RegLookup::Failed,
        };
    }
    RegLookup::Failed
}

/// `HKEY_CLASSES_ROOT` の下のキーを開けるか（値は読まない）。
fn key_lookup(sub: &str) -> RegLookup<()> {
    let name = wide(sub);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `name` は NUL で終わる。 出力先は書き込み可能。
    let err = unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, name.as_ptr(), 0, KEY_READ, &raw mut key) };
    if err == 0 {
        // SAFETY: 直前に開けたキー。 1 回だけ閉じる。
        unsafe { RegCloseKey(key) };
    }
    lookup_status(i32::try_from(err).unwrap_or(i32::MAX))
}

/// アイコン ハンドラーの有無。 ProgID の下と、拡張子と `SystemFileAssociations` の下を調べる（登録の場所の揺れに備える）。
fn handler_lookup(ext: &str) -> RegLookup<()> {
    let mut parts = vec![
        key_lookup(&format!(".{ext}\\ShellEx\\IconHandler")),
        key_lookup(&format!(
            "SystemFileAssociations\\.{ext}\\ShellEx\\IconHandler"
        )),
    ];
    match assoc_string(ASSOCSTR_PROGID, ext) {
        RegLookup::Found(progid) if !progid.is_empty() => {
            parts.push(key_lookup(&format!("{progid}\\ShellEx\\IconHandler")));
        }
        RegLookup::Failed => parts.push(RegLookup::Failed),
        _ => {}
    }
    if parts.contains(&RegLookup::Found(())) {
        RegLookup::Found(())
    } else if parts.contains(&RegLookup::Failed) {
        RegLookup::Failed
    } else {
        RegLookup::Missing
    }
}

/// 拡張子（小文字、空でない）の種類を判定する。 シェルの呼び出しの前提として、呼び出し側のスレッドで COM を初期化しておく。
#[must_use]
pub fn classify_extension(ext: &str) -> TypeDecision {
    let default_icon = assoc_string(ASSOCSTR_DEFAULTICON, ext);
    let default_icon = match &default_icon {
        RegLookup::Found(v) => RegLookup::Found(v.as_str()),
        RegLookup::Missing => RegLookup::Missing,
        RegLookup::Failed => RegLookup::Failed,
    };
    classify_type(default_icon, handler_lookup(ext))
}
