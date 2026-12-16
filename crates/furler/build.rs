//! マニフェスト、アイコン、バージョン情報を、実行ファイルに埋め込む（`nfr/1.2`、`nfr/7.3`、`ui/7.2`）。
//!
//! リソース コンパイラ（mingw-w64 の windres）がない環境（Linux の型検査など）では、警告だけにして続行する。
//! リリースのビルドでは、埋め込めないことを、失敗にする（マニフェストがない実行ファイルを作らないため）。

use std::env;
use std::fs;
use std::path::Path;

fn rc_text(manifest: &str, icon: Option<&str>, version: &str) -> String {
    // 先頭の 3 つの数値だけを使う（`0.1.2-rc.1` や `0.1.2+build` の接尾辞で、パッチ番号を 0 にしない）。
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u16>().unwrap_or(0));
    let (a, b, c) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let mut s = String::new();
    s.push_str(&format!("1 24 \"{manifest}\"\n"));
    if let Some(i) = icon {
        s.push_str(&format!("1 ICON \"{i}\"\n"));
    }
    s.push_str(&format!(
        "1 VERSIONINFO\nFILEVERSION {a},{b},{c},0\nPRODUCTVERSION {a},{b},{c},0\nFILEOS 0x40004\nFILETYPE 1\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n      VALUE \"FileDescription\", \"Furler\"\n      VALUE \"ProductName\", \"Furler\"\n      VALUE \"FileVersion\", \"{version}\"\n      VALUE \"ProductVersion\", \"{version}\"\n      VALUE \"LegalCopyright\", \"MIT License\"\n      VALUE \"OriginalFilename\", \"furler.exe\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x0409, 1200\n  END\nEND\n"
    ));
    s
}

fn main() {
    println!("cargo::rerun-if-changed=res/furler.manifest");
    println!("cargo::rerun-if-changed=res/furler.ico");
    println!("cargo::rerun-if-changed=build.rs");
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let out_dir = env::var("OUT_DIR").unwrap_or_default();
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let slash = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let manifest = slash(&Path::new(&manifest_dir).join("res").join("furler.manifest"));
    let icon_path = Path::new(&manifest_dir).join("res").join("furler.ico");
    let icon = icon_path.exists().then(|| slash(&icon_path));
    let rc = Path::new(&out_dir).join("furler.rc");
    let release = env::var("PROFILE").is_ok_and(|p| p == "release");
    if let Err(e) = fs::write(&rc, rc_text(&manifest, icon.as_deref(), &version)) {
        // リリースでは、マニフェストのない実行ファイルを作らない（冒頭のコメント）。
        assert!(!release, "リソース定義を書けない: {e}");
        println!("cargo::warning=リソース定義を書けない: {e}");
        return;
    }
    let result = embed_resource::compile(&rc, embed_resource::NONE);
    match result {
        embed_resource::CompilationResult::Ok | embed_resource::CompilationResult::NotWindows => {}
        embed_resource::CompilationResult::NotAttempted(why) if !release => {
            println!(
                "cargo::warning=リソースを埋め込まなかった（リリースでは、失敗にする）: {why}"
            );
        }
        other => {
            // リリースで、埋め込めない（ツールがない、コンパイルに失敗）場合は、ビルドを失敗にする。
            other
                .manifest_required()
                .expect("リソースの埋め込みに失敗した");
        }
    }
}
