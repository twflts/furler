//! アイコンの問い合わせの単位（拡張子ごとか、パスごとか）の決定（`ui/3.14`）。
//!
//! アイコン ハンドラーを持つ種類は、`DefaultIcon` が `"%1"` で、ProgID の下に `ShellEx\IconHandler` がある
//! （Microsoft Learn の "How to Create Icon Handlers"）。 どちらもない種類は、ファイルによらず同じアイコンなので、
//! 拡張子ごとに 1 回だけ、ファイルを読まずに問い合わせる。 判定に迷う場合は、パスごとにする（誤ると、ファイルごとの
//! アイコンが、汎用のアイコンで表示されるため）。

use crate::index::flags::ItemFlags;

/// 既定でパスごとに問い合わせる拡張子（小文字）。 ファイルごとのアイコンが既知で、ランチャーで多く表示される種類である。
/// レジストリの判定が誤っても、これらは汎用のアイコンにならない。
pub const PER_PATH_EXTENSIONS: [&str; 4] = ["exe", "lnk", "url", "ico"];

/// 拡張子として扱う最大の文字数。 これより長い場合は、シェルの解釈との食い違いを避けて、パスごとにする。
pub const MAX_EXTENSION_CHARS: usize = 16;

/// 問い合わせの単位。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum IconKey {
    /// パスごとに問い合わせる。
    PerPath,
    /// 拡張子（小文字）ごとに、種類の判定に従う。 空は、汎用のファイルのアイコン（内容がローカルにない、拡張子のない名前）。
    Type(String),
}

/// 候補の名前と、インデックスが記録した種類と属性の印から、問い合わせの単位を決める。
///
/// 規則（上から順に、最初に当たったもの）:
/// 1. フォルダー: パスごと（`desktop.ini` による個別のアイコンを表示するため）
/// 2. 内容がローカルにないファイル: 拡張子ごと（ファイルを読むと、ダウンロードを起こし得るため。 Explorer も、オフラインの
///    ファイルを個別のアイコンのために読まない）。 拡張子が使えない名前は、汎用のファイル（空の拡張子）
/// 3. 再解析ポイントとシステム属性: パスごと（リンク先や属性で、アイコンが変わり得るため）
/// 4. 拡張子のない名前、使えない拡張子、既定でパスごとの拡張子: パスごと（PoC-14 で、システムの属性を持つ拡張子のない
///    ファイルが、汎用のファイルと異なるアイコンで表示された）
/// 5. それ以外: 拡張子ごと
///
/// 拡張子は、名前の最後の `.` より後ろである（`a.tar.gz` は `gz`、`.bashrc` は `bashrc`）。
#[must_use]
pub fn icon_key(name: &str, flags: ItemFlags) -> IconKey {
    if flags.is_dir() {
        return IconKey::PerPath;
    }
    let ext = usable_extension(name);
    if flags.has(ItemFlags::ONLINE_ONLY) {
        return IconKey::Type(ext.unwrap_or_default());
    }
    if flags.has(ItemFlags::REPARSE) || flags.has(ItemFlags::SYSTEM) {
        return IconKey::PerPath;
    }
    match ext {
        Some(e) if !PER_PATH_EXTENSIONS.contains(&e.as_str()) => IconKey::Type(e),
        _ => IconKey::PerPath,
    }
}

/// 名前の拡張子（小文字）。 拡張子がない、または使えない文字か長さの場合は `None`。
fn usable_extension(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    let usable = !ext.is_empty()
        && ext.len() <= MAX_EXTENSION_CHARS
        && ext
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'~'));
    usable.then(|| ext.to_ascii_lowercase())
}

/// レジストリの問い合わせの結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegLookup<T> {
    /// 値またはキーがあった。
    Found(T),
    /// 関連付けか、キーがなかった。
    Missing,
    /// それ以外の失敗（判定できない）。
    Failed,
}

/// `HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION)`（1155）。
const HR_NO_ASSOCIATION: i32 = 0x8007_0483_u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`（2）。
const HR_FILE_NOT_FOUND: i32 = 0x8007_0002_u32 as i32;
/// `ERROR_FILE_NOT_FOUND`（`RegOpenKeyExW` は、HRESULT でなく Win32 のエラー番号を返す）。
const WIN32_FILE_NOT_FOUND: i32 = 2;
/// `ERROR_NO_ASSOCIATION`。
const WIN32_NO_ASSOCIATION: i32 = 1155;

/// `AssocQueryStringW` の HRESULT か、`RegOpenKeyExW` のエラー番号を、問い合わせの結果に分ける。
/// 0（`S_OK`、`ERROR_SUCCESS`）は見つかった、関連付けがない・キーがないは `Missing`、それ以外は `Failed`。
#[must_use]
pub fn lookup_status(code: i32) -> RegLookup<()> {
    match code {
        0 => RegLookup::Found(()),
        HR_NO_ASSOCIATION | HR_FILE_NOT_FOUND | WIN32_FILE_NOT_FOUND | WIN32_NO_ASSOCIATION => {
            RegLookup::Missing
        }
        _ => RegLookup::Failed,
    }
}

/// 種類の判定の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeDecision {
    /// 拡張子ごとに 1 回、ファイルを読まずに問い合わせてよい。
    PerType,
    /// パスごとに問い合わせる。
    PerPath,
}

/// 拡張子の種類を判定する。
///
/// `default_icon` は `ASSOCSTR_DEFAULTICON` の値、`handler` は、ProgID などの下の `ShellEx\IconHandler` の有無で
/// ある。 `DefaultIcon` が `%1` を含む、ハンドラーがある、どちらかの問い合わせが判定できない失敗の場合は、パスごとにする。
#[must_use]
pub fn classify_type(default_icon: RegLookup<&str>, handler: RegLookup<()>) -> TypeDecision {
    let per_file_icon = match default_icon {
        RegLookup::Found(value) => value.contains("%1"),
        RegLookup::Missing => false,
        RegLookup::Failed => true,
    };
    if per_file_icon || handler != RegLookup::Missing {
        TypeDecision::PerPath
    } else {
        TypeDecision::PerType
    }
}

#[cfg(test)]
mod tests {
    use super::{
        IconKey, ItemFlags, MAX_EXTENSION_CHARS, PER_PATH_EXTENSIONS, RegLookup, TypeDecision,
        classify_type, icon_key, lookup_status,
    };

    fn ty(s: &str) -> IconKey {
        IconKey::Type(s.to_string())
    }

    const NONE: ItemFlags = ItemFlags::EMPTY;

    fn fl(bits: u8) -> ItemFlags {
        ItemFlags::from_bits(bits).unwrap()
    }

    #[test]
    fn ui_3_14_folders_and_names_without_a_usable_extension() {
        let dir = fl(ItemFlags::DIR);
        assert_eq!(icon_key("docs", dir), IconKey::PerPath);
        assert_eq!(icon_key("docs.txt", dir), IconKey::PerPath);
        assert_eq!(icon_key("Python3.12", dir), IconKey::PerPath);
        assert_eq!(icon_key("Makefile", NONE), IconKey::PerPath);
        assert_eq!(icon_key("name.", NONE), IconKey::PerPath);
        assert_eq!(icon_key(".", NONE), IconKey::PerPath);
        assert_eq!(icon_key(".bashrc", NONE), ty("bashrc"));
        assert_eq!(icon_key("a.tar.gz", NONE), ty("gz"));
    }

    #[test]
    fn ui_3_14_extensions_are_lowercased_and_the_character_rules_apply() {
        assert_eq!(icon_key("A.TXT", NONE), ty("txt"));
        assert_eq!(icon_key("a.Txt", NONE), icon_key("b.txt", NONE));
        assert_eq!(icon_key("a.c++", NONE), ty("c++"));
        assert_eq!(icon_key("a.x_y-z~1", NONE), ty("x_y-z~1"));
        assert_eq!(icon_key("a.t xt", NONE), IconKey::PerPath);
        assert_eq!(icon_key("a.tx!", NONE), IconKey::PerPath);
        assert_eq!(icon_key("a.ｔｘｔ", NONE), IconKey::PerPath);
        let ok = "e".repeat(MAX_EXTENSION_CHARS);
        assert_eq!(icon_key(&format!("a.{ok}"), NONE), ty(&ok));
        let long = "e".repeat(MAX_EXTENSION_CHARS + 1);
        assert_eq!(icon_key(&format!("a.{long}"), NONE), IconKey::PerPath);
    }

    #[test]
    fn ui_3_14_known_per_file_types_are_asked_per_path() {
        for ext in PER_PATH_EXTENSIONS {
            assert_eq!(
                icon_key(&format!("x.{ext}"), NONE),
                IconKey::PerPath,
                "{ext}"
            );
            let upper = ext.to_ascii_uppercase();
            assert_eq!(
                icon_key(&format!("x.{upper}"), NONE),
                IconKey::PerPath,
                "{upper}"
            );
        }
        assert_eq!(icon_key("x.exe.txt", NONE), ty("txt"));
        assert_eq!(icon_key("x.txt.lnk", NONE), IconKey::PerPath);
    }

    #[test]
    fn ui_3_14_links_and_system_files_are_asked_per_path() {
        for b in [
            ItemFlags::REPARSE,
            ItemFlags::SYSTEM,
            ItemFlags::REPARSE | ItemFlags::PINNED,
        ] {
            assert_eq!(icon_key("a.txt", fl(b)), IconKey::PerPath, "{b:#x}");
        }
        // ピン留めだけでは、変わらない。
        assert_eq!(icon_key("a.txt", fl(ItemFlags::PINNED)), ty("txt"));
    }

    #[test]
    fn ui_3_14_online_only_files_are_never_read_and_folders_stay_per_path() {
        let cloud = fl(ItemFlags::ONLINE_ONLY);
        assert_eq!(icon_key("setup.exe", cloud), ty("exe"));
        assert_eq!(icon_key("Link.LNK", cloud), ty("lnk"));
        assert_eq!(icon_key("a.txt", cloud), ty("txt"));
        assert_eq!(icon_key("Makefile", cloud), ty(""));
        assert_eq!(icon_key("a.t xt", cloud), ty(""));
        let cloud_sys_link = fl(ItemFlags::ONLINE_ONLY | ItemFlags::SYSTEM | ItemFlags::REPARSE);
        assert_eq!(icon_key("a.exe", cloud_sys_link), ty("exe"));
        assert_eq!(
            icon_key("Box", fl(ItemFlags::ONLINE_ONLY | ItemFlags::DIR)),
            IconKey::PerPath
        );
    }

    #[test]
    fn ui_3_14_lookup_codes_are_found_missing_or_failed() {
        assert_eq!(lookup_status(0), RegLookup::Found(()));
        for missing in [0x8007_0483_u32 as i32, 0x8007_0002_u32 as i32, 2, 1155] {
            assert_eq!(lookup_status(missing), RegLookup::Missing, "{missing:#x}");
        }
        for failed in [5, 0x8000_4003_u32 as i32, 0x8007_0005_u32 as i32, 1] {
            assert_eq!(lookup_status(failed), RegLookup::Failed, "{failed:#x}");
        }
    }

    #[test]
    fn ui_3_14_only_types_without_percent_one_and_handler_are_per_type() {
        use RegLookup::{Failed, Found, Missing};
        let icon = r"C:\Windows\notepad.exe,0";
        assert_eq!(classify_type(Found(icon), Missing), TypeDecision::PerType);
        assert_eq!(classify_type(Missing, Missing), TypeDecision::PerType);
        assert_eq!(classify_type(Found("%1"), Missing), TypeDecision::PerPath);
        assert_eq!(
            classify_type(Found("\"%1\",0"), Missing),
            TypeDecision::PerPath
        );
        assert_eq!(classify_type(Failed, Missing), TypeDecision::PerPath);
        assert_eq!(classify_type(Found(icon), Found(())), TypeDecision::PerPath);
        assert_eq!(classify_type(Missing, Found(())), TypeDecision::PerPath);
        assert_eq!(classify_type(Found(icon), Failed), TypeDecision::PerPath);
    }
}
