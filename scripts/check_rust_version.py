#!/usr/bin/env python3
"""Rust の版の記載の一致を検査する（全体レビュー D9）。

目的: 版の正本は build/Containerfile の `FROM .../rust:X.Y.Z-...` だけである。 手で変える他の 2 か所
      （rust-toolchain.toml の channel と、Cargo.toml の rust-version）が、正本と一致していることを確かめる。
      また、ビルドのスクリプト（build/、scripts/）に、イメージ名の版を直接書いていないことを確かめる。
使い方: python3 scripts/check_rust_version.py   終了コード 0 = 一致、1 = 不一致
        python3 scripts/check_rust_version.py --self-test   版の抽出の自己試験
依存: Python 3.11 以降の標準ライブラリだけ（tomllib）。 読み取りだけ。
"""
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
# イメージ名に版を直接書いた記述（`rust1.99.1-trixie` など）。 版は Containerfile から読む。
HARDCODED_IMAGE = re.compile(r"furler-build:rust\d")


def containerfile_version(text: str) -> str | None:
    """`FROM docker.io/library/rust:1.99.1-trixie` から `1.99.1` を取り出す。"""
    m = re.search(r"^FROM\s+\S*/rust:(\d+\.\d+\.\d+)", text, re.MULTILINE)
    return m.group(1) if m else None


def minor_of(version: str) -> str:
    """`1.99.1` から `1.99`。"""
    return ".".join(version.split(".")[:2])


def check(root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    version = containerfile_version((root / "build" / "Containerfile").read_text(encoding="utf-8"))
    if version is None:
        return ["build/Containerfile から Rust の版を読めない"]
    toolchain = tomllib.loads((root / "rust-toolchain.toml").read_text(encoding="utf-8"))
    channel = toolchain.get("toolchain", {}).get("channel")
    if channel != version:
        errors.append(f"rust-toolchain.toml の channel（{channel}）が、Containerfile の版（{version}）と異なる")
    cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    msrv = cargo.get("workspace", {}).get("package", {}).get("rust-version")
    if msrv != minor_of(version):
        errors.append(f"Cargo.toml の rust-version（{msrv}）が、Containerfile の版の先頭 2 桁（{minor_of(version)}）と異なる")
    for sub in ("build", "scripts"):
        for path in sorted((root / sub).rglob("*")):
            if not path.is_file() or path.suffix not in {".sh", ".ps1", ".py"} or path == pathlib.Path(__file__):
                continue
            for n, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
                if HARDCODED_IMAGE.search(line):
                    errors.append(f"{path.relative_to(root)}:{n}: イメージ名に版を直接書いている（Containerfile から読む）")
    return errors


def self_test() -> None:
    assert containerfile_version("FROM docker.io/library/rust:1.99.1-trixie\n") == "1.99.1"
    assert containerfile_version("# FROM x\nFROM rust:1.2\n") is None
    assert minor_of("1.99.1") == "1.99"
    assert HARDCODED_IMAGE.search("IMAGE=furler-build:rust1.99.1-trixie")
    assert not HARDCODED_IMAGE.search("IMAGE=furler-build:rust${TAG}")
    print("自己試験: 成功")


def main() -> int:
    if "--self-test" in sys.argv:
        self_test()
        return 0
    errors = check(ROOT)
    for e in errors:
        print(f"ERROR {e}")
    print(f"検査した: Containerfile、rust-toolchain.toml、Cargo.toml、build/ と scripts/（違反 {len(errors)} 件）")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
