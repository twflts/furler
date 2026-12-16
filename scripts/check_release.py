#!/usr/bin/env python3
"""配布物の検査（要件 nfr/9.5, 9.6, 10.1, 10.3）。

使い方:
  python3 scripts/check_release.py readme [README.md]   README の必須 3 項目の語を検査する（引数なしは、README.md と README_ja.md の両方）
  python3 scripts/check_release.py dlls EXE             実行ファイルの静的インポートが、許可した DLL だけか検査する
  python3 scripts/check_release.py zip ZIP              zip の構成（必須ファイル、混入禁止のファイル）を検査する
  python3 scripts/check_release.py all [ZIP]            README と、ZIP があれば zip と中の実行ファイルを検査する
  python3 scripts/check_release.py --self-test          自己試験（一時ディレクトリだけを使う）
依存: Python 3.9 以降の標準ライブラリだけ。 終了コード: 0 = 問題なし、1 = 違反あり、2 = 使い方の誤り。
"""

import io
import struct
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# zip に必須のファイル。 実行ファイルは単独で動く（nfr/10.1）。
# README の先頭の画像（`assets/app1.png`、`assets/app2.png`）も入れる。 入れないと、同梱の README の画像が表示されない。
REQUIRED_IN_ZIP = ("furler.exe", "LICENSE", "THIRD_PARTY_LICENSES.txt", "README.md", "README_ja.md",
                   "assets/app1.png", "assets/app2.png")

# zip の tools フォルダーに必須のファイル（nfr/10.4）。 いずれも実行ファイルで、furler.exe と同じ静的インポートの検査を行う。
REQUIRED_TOOLS = ("furler-inspect.exe", "furler-report.exe", "furler-hooktrace.exe")
ALLOWED_IN_ZIP = frozenset(REQUIRED_IN_ZIP) | {f"tools/{t}" for t in REQUIRED_TOOLS}

# 配布物に含めないもの（nfr/9.5）。 DLL、デバッグ情報、記録のファイル。 そのほかは、下の許可の一覧で照合する。
FORBIDDEN_SUFFIXES = (".dll", ".pdb", ".csv", ".log")

# README の必須 3 項目（nfr/10.3）。 項目ごとに、すべての語を含むこと（見出しの有無は、検査しない）。
# README.md は英語、README_ja.md は日本語である。 どちらにも、3 項目が必要である。
README_ALL_OF_JA = {  # 項目ごとに、すべて含むべき語
    "スタートアップへの登録の手順": ("スタートアップ",),
    "署名のない実行ファイルの警告の対処": ("SmartScreen", "Smart App Control"),
    "NTFS 以外の保証なし": ("NTFS", "FAT32", "exFAT", "ReFS"),
}
README_ALL_OF_EN = {
    "the steps to register at startup": ("Startup",),
    "how to handle the warnings about the unsigned executable": ("SmartScreen", "Smart App Control"),
    "no guarantee other than NTFS": ("NTFS", "FAT32", "exFAT", "ReFS"),
}
README_ALL_OF_BY_FILE = {"README.md": README_ALL_OF_EN, "README_ja.md": README_ALL_OF_JA}

# 静的インポートしてよい DLL（小文字）。 静的インポートは、main の SetDefaultDllDirectories より前に解決されるため、
# 実行ファイルのフォルダーを先に探さないものに限る（nfr 1.7。 OS 標準の DLL でも、KnownDLLs でなければ、置き換えられる）。
# 次は、利用者の実機の確認（tests/gui/verify_dll_search.ps1、2026-12-08）で KnownDLLs だったものと、
# 実行ファイルのフォルダーに複製を置いても System32 から読み込まれたもの（ntdll、bcryptprimitives、kernelbase）、
# 並列アセンブリで解決する comctl32 である。 ほかの DLL は、System32 を指定して実行時に読み込む（furler-win の sysdll.rs）。
# api-ms-win-* と ext-ms-win-* は、API セットのため、接頭辞で許可する。
OS_DLLS = frozenset(
    """advapi32.dll clbcatq.dll combase.dll gdi32.dll imm32.dll kernel32.dll msctf.dll msvcrt.dll ole32.dll
    oleaut32.dll rpcrt4.dll sechost.dll shcore.dll shell32.dll shlwapi.dll user32.dll
    ntdll.dll bcryptprimitives.dll kernelbase.dll
    comctl32.dll""".split()
)
OS_DLL_PREFIXES = ("api-ms-win-", "ext-ms-win-")


def check_readme(text: str, name: str = "README_ja.md") -> list[str]:
    """README に必須 3 項目の語がそろっているかを検査し、違反の一覧を返す。 `name` は、ファイル名（言語を決める）。"""
    problems = []
    for item, words in README_ALL_OF_BY_FILE[name].items():
        missing = [w for w in words if w not in text]
        if missing:
            problems.append(f"{name} に「{item}」がない（不足した語: {', '.join(missing)}）")
    return problems


def import_dlls(data: bytes) -> list[str]:
    """PE ファイルの取り込みテーブル（通常と遅延）から、DLL 名の一覧を返す。 PE でなければ ValueError。"""
    if data[:2] != b"MZ" or len(data) < 0x40:
        raise ValueError("not a PE file")
    (pe_off,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe_off:pe_off + 4] != b"PE\0\0":
        raise ValueError("PE signature not found")
    num_sections, = struct.unpack_from("<H", data, pe_off + 6)
    opt_size, = struct.unpack_from("<H", data, pe_off + 20)
    opt = pe_off + 24
    magic, = struct.unpack_from("<H", data, opt)
    dir_base = opt + (112 if magic == 0x20B else 96)
    sec_off = opt + opt_size
    sections = []
    for i in range(num_sections):
        s = sec_off + 40 * i
        vsize, va, rawsize, rawptr = struct.unpack_from("<IIII", data, s + 8)
        sections.append((va, max(vsize, rawsize), rawptr))

    def rva_to_off(rva: int) -> int:
        for va, size, raw in sections:
            if va <= rva < va + size:
                return raw + (rva - va)
        raise ValueError(f"RVA {rva:#x} is outside sections")

    def cstr(off: int) -> str:
        end = data.index(b"\0", off)
        return data[off:end].decode("ascii", "replace")

    names: list[str] = []
    # 1 = 取り込み（Import）、13 = 遅延取り込み（Delay Import）
    for index, name_field, stride in ((1, 12, 20), (13, 4, 32)):
        rva, size = struct.unpack_from("<II", data, dir_base + 8 * index)
        if rva == 0:
            continue
        off = rva_to_off(rva)
        while off + stride <= len(data):
            entry = data[off:off + stride]
            if entry == b"\0" * stride:
                break
            (name_rva,) = struct.unpack_from("<I", entry, name_field)
            if name_rva == 0:
                break
            names.append(cstr(rva_to_off(name_rva)))
            off += stride
    return names


def check_dlls(data: bytes) -> list[str]:
    """静的インポートが許可されていない DLL を、違反の一覧にする。"""
    try:
        names = import_dlls(data)
    except (ValueError, struct.error) as e:
        return [f"取り込む DLL を読めない: {e}"]
    problems = []
    for n in names:
        low = n.lower()
        if low not in OS_DLLS and not low.startswith(OS_DLL_PREFIXES):
            problems.append(f"静的インポートが許可されていない DLL を取り込んでいる: {n}")
    return problems


def relative_in_zip(name: str) -> str:
    """zip の中の名前から、単一の最上位のフォルダー（Furler/）を除いた相対の名前にする。 最上位が `tools` か `assets` なら、そのまま。

    最上位のフォルダーは、1 階層だけ除く。 深い階層の同名のファイル（`a/b/furler.exe`）は、`b/furler.exe` になり、許可しない
    （全体レビュー BLD-02）。
    """
    parts = name.split("/")
    if parts[0] in ("tools", "assets") or len(parts) == 1:
        return name
    return "/".join(parts[1:])


def check_zip_names(names: list[str]) -> list[str]:
    """zip の中のファイル名の構成を検査する。 すべて、単一のフォルダー直下（tools/ はその下）または zip の直下に置く。"""
    problems = []
    rels = {relative_in_zip(n) for n in names if not n.endswith("/")}
    for req in sorted(ALLOWED_IN_ZIP):
        if req not in rels:
            problems.append(f"zip に必須のファイルがない: {req}")
    for n in names:
        low = n.lower()
        if low.endswith(FORBIDDEN_SUFFIXES):
            problems.append(f"zip に含めないファイル: {n}")
        elif not n.endswith("/") and relative_in_zip(n) not in ALLOWED_IN_ZIP:
            # 禁止の一覧だけでは、想定外のファイルの混入を見逃す。 許可の一覧で照合する（全体レビュー D20）。
            problems.append(f"zip に許可していないファイル: {n}")
    return problems


def check_zip(path: Path) -> list[str]:
    """zip を検査する。 構成、中の furler.exe の取り込む DLL、README の記載。"""
    problems = []
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        problems += check_zip_names(names)
        for n in names:
            base = n.rsplit("/", 1)[-1]
            if relative_in_zip(n) in ALLOWED_IN_ZIP and base.endswith(".exe"):
                problems += [f"{n}: {p}" for p in check_dlls(z.read(n))]
            elif base in README_ALL_OF_BY_FILE:
                problems += check_readme(z.read(n).decode("utf-8", "replace"), base)
    return problems


def report(label: str, problems: list[str]) -> int:
    if problems:
        for p in problems:
            print(f"NG [{label}] {p}")
        return 1
    print(f"OK [{label}]")
    return 0


# ---- 自己試験 ----

def _fake_pe(dlls: list[str]) -> bytes:
    """試験用の最小の PE32+（取り込みテーブルだけ持つ）。"""
    sect_va, sect_raw = 0x1000, 0x400
    desc_size = 20 * (len(dlls) + 1)
    names_off = desc_size
    blob = bytearray(desc_size)
    pos = names_off
    for i, d in enumerate(dlls):
        struct.pack_into("<I", blob, 20 * i + 12, sect_va + pos)
        raw = d.encode() + b"\0"
        blob += raw
        pos += len(raw)
    hdr = bytearray(sect_raw)
    hdr[0:2] = b"MZ"
    struct.pack_into("<I", hdr, 0x3C, 0x80)
    pe = 0x80
    hdr[pe:pe + 4] = b"PE\0\0"
    struct.pack_into("<H", hdr, pe + 6, 1)           # セクション数
    struct.pack_into("<H", hdr, pe + 20, 240)        # オプション ヘッダーの大きさ
    opt = pe + 24
    struct.pack_into("<H", hdr, opt, 0x20B)
    struct.pack_into("<II", hdr, opt + 112 + 8, sect_va, desc_size)
    s = opt + 240
    hdr[s:s + 8] = b".idata\0\0"
    struct.pack_into("<IIII", hdr, s + 8, len(blob), sect_va, len(blob), sect_raw)
    return bytes(hdr) + bytes(blob)


def self_test() -> int:
    fails = []

    def expect(cond: bool, msg: str) -> None:
        if not cond:
            fails.append(msg)

    expect(import_dlls(_fake_pe(["KERNEL32.dll", "user32.dll"])) == ["KERNEL32.dll", "user32.dll"], "PE の取り込みの読み取り")
    expect(check_dlls(_fake_pe(["KERNEL32.dll", "api-ms-win-core-synch-l1-2-0.dll"])) == [], "OS 標準だけなら違反なし")
    for late in ("msimg32.dll", "UXTHEME.dll", "dwmapi.dll", "version.dll"):
        expect(len(check_dlls(_fake_pe([late]))) == 1, "KnownDLLs でない DLL の静的インポートは違反: " + late)
    expect(len(check_dlls(_fake_pe(["KERNEL32.dll", "libwinpthread-1.dll"]))) == 1, "libwinpthread は違反")
    expect(len(check_dlls(b"not a pe")) == 1, "PE でないものは違反")
    full = "スタートアップ SmartScreen Smart App Control NTFS FAT32 exFAT ReFS"
    full_en = "Startup SmartScreen Smart App Control NTFS FAT32 exFAT ReFS"
    expect(check_readme(full) == [], "README_ja.md の 3 項目がそろえば違反なし")
    expect(len(check_readme("スタートアップ NTFS FAT32 exFAT ReFS")) == 1, "署名の項目の欠落")
    expect(len(check_readme("")) == 3, "空の README は 3 項目とも違反")
    expect(check_readme(full_en, "README.md") == [], "README.md の 3 項目がそろえば違反なし")
    expect(len(check_readme(full, "README.md")) == 1, "README.md に、日本語の「スタートアップ」だけでは、スタートアップの項目が違反（英語の README に、英語の語が要る）")
    expect(len(check_readme(full_en, "README_ja.md")) == 1, "README_ja.md に、英語の Startup だけでは、スタートアップの項目が違反")
    ok = list(REQUIRED_IN_ZIP) + [f"tools/{t}" for t in REQUIRED_TOOLS]
    expect(check_zip_names(ok) == [], "必須のファイルがそろえば違反なし")
    expect(check_zip_names(["Furler/" + n for n in ok]) == [], "単一のフォルダーの下でも可")
    expect(len(check_zip_names(ok[1:])) == 1, "必須のファイルの欠落")
    expect(len(check_zip_names(ok[:-1])) == 1, "tools の必須のファイルの欠落")
    expect(len(check_zip_names(ok + ["tools/other.exe"])) == 1, "tools の許可していないファイル")
    expect(len(check_zip_names(ok + ["Furler/tools/x.dll"])) == 1, "tools の DLL")
    expect(check_zip_names(["Furler/" + n for n in ok]) == [], "tools も、単一のフォルダーの下に置ける")
    expect(len(check_zip_names([n for n in ok if n != "furler.exe"] + ["tools/furler.exe"])) == 2, "furler.exe を tools に置いても、最上位の欠落と混入になる")
    expect(len(check_zip_names(ok + ["notes/readme.txt"])) == 1, "許可していないファイルの混入")
    expect(len(check_zip_names(ok + ["a/b/furler.exe"])) == 1, "深い階層の同名のファイルは、許可しない（BLD-02）")
    expect(len(check_zip_names(ok + ["Furler/docs/README.md"])) == 1, "最上位のフォルダーの下の、深い階層の同名のファイルは、許可しない（BLD-02）")
    expect(len(check_zip_names([n for n in ok if n != "assets/app1.png"])) == 1, "README の画像の欠落")
    expect(len(check_zip_names(ok + ["libgcc_s_seh-1.dll"])) == 1, "DLL の同梱")
    expect(len(check_zip_names(ok + ["Furler/notes.txt"])) == 1, "許可していないファイルの混入")
    with tempfile.TemporaryDirectory() as d:
        zp = Path(d) / "t.zip"
        def write_zip(main_dlls: list[str], tool_dlls: list[str], readme: str, readme_en: str = full_en) -> None:
            with zipfile.ZipFile(zp, "w") as z:
                z.writestr("furler.exe", _fake_pe(main_dlls))
                z.writestr("LICENSE", "x")
                z.writestr("THIRD_PARTY_LICENSES.txt", "x")
                z.writestr("README.md", readme_en)
                z.writestr("README_ja.md", readme)
                z.writestr("assets/app1.png", "x")
                z.writestr("assets/app2.png", "x")
                for t in REQUIRED_TOOLS:
                    z.writestr(f"tools/{t}", _fake_pe(tool_dlls))

        write_zip(["KERNEL32.dll"], ["KERNEL32.dll"], full)
        expect(check_zip(zp) == [], "zip 全体の検査（正常）")
        write_zip(["KERNEL32.dll", "foo.dll"], ["KERNEL32.dll"], "")
        expect(len(check_zip(zp)) == 4, "zip 全体の検査（foo.dll と README_ja.md の 3 項目）")
        write_zip(["KERNEL32.dll"], ["KERNEL32.dll"], full, "")
        expect(len(check_zip(zp)) == 3, "zip 全体の検査（README.md の 3 項目）")
        write_zip(["KERNEL32.dll"], ["KERNEL32.dll", "bar.dll"], full)
        problems = check_zip(zp)
        expect(len(problems) == len(REQUIRED_TOOLS) and all("tools/" in p for p in problems), "tools の実行ファイルの静的インポートも検査する")
    for f in fails:
        print(f"自己試験の失敗: {f}")
    print("自己試験:", "失敗" if fails else "成功")
    return 1 if fails else 0


def main(argv: list[str]) -> int:
    if argv[:1] == ["--self-test"]:
        return self_test()
    if not argv:
        print(__doc__)
        return 2
    cmd, args = argv[0], argv[1:]
    if cmd == "readme":
        if args:
            path = Path(args[0])
            return report("readme", check_readme(path.read_text(encoding="utf-8"), path.name if path.name in README_ALL_OF_BY_FILE else "README_ja.md"))
        rc = 0
        for name in README_ALL_OF_BY_FILE:
            rc |= report(name, check_readme((ROOT / name).read_text(encoding="utf-8"), name))
        return rc
    if cmd == "dlls" and len(args) == 1:
        return report("dlls", check_dlls(Path(args[0]).read_bytes()))
    if cmd == "zip" and len(args) == 1:
        return report("zip", check_zip(Path(args[0])))
    if cmd == "all":
        rc = 0
        for name in README_ALL_OF_BY_FILE:
            rc |= report(name, check_readme((ROOT / name).read_text(encoding="utf-8"), name))
        if args:
            rc |= report("zip", check_zip(Path(args[0])))
        return rc
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
