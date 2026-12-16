#!/usr/bin/env python3
"""配布用の zip を作る（要件 nfr/10.1, 9.6）。

使い方: python3 scripts/package_release.py [--version X.Y.Z] [--exe PATH] [--out PATH]
  既定の入力: dist/bin/furler.exe と dist/bin/tools/*.exe（build/podman_build.sh release の出力）、LICENSE、dist/THIRD_PARTY_LICENSES.txt、README.md、README_ja.md
  既定の出力: dist/release/Furler-<版>.zip（版は、ルートの Cargo.toml の [workspace.package] の version。 zip の直下に Furler/ を置く）
依存: Python 3.9 以降の標準ライブラリだけ。 一時ファイルに作り、scripts/check_release.py の検査に通ったときだけ置き換える。 入力が欠けていれば、何も作らず終了コード 1。
"""

import argparse
import re
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from check_release import REQUIRED_TOOLS  # noqa: E402  配布するツールの一覧は、検査と同じ定義を使う


def crate_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    return m.group(1) if m else "0.0.0"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", default=crate_version())
    ap.add_argument("--exe", default=str(ROOT / "dist/bin/furler.exe"))
    ap.add_argument("--tools-dir", default=str(ROOT / "dist/bin/tools"))
    ap.add_argument("--out", default="")
    a = ap.parse_args()
    out = Path(a.out) if a.out else ROOT / f"dist/release/Furler-{a.version}.zip"
    files = [
        (Path(a.exe), "furler.exe"),
        (ROOT / "LICENSE", "LICENSE"),
        (ROOT / "dist/THIRD_PARTY_LICENSES.txt", "THIRD_PARTY_LICENSES.txt"),
        (ROOT / "README.md", "README.md"),
        (ROOT / "README_ja.md", "README_ja.md"),
        # README の先頭の画像（相対パスで参照している）。
        (ROOT / "assets/app1.png", "assets/app1.png"),
        (ROOT / "assets/app2.png", "assets/app2.png"),
    ]
    files += [(Path(a.tools_dir) / t, f"tools/{t}") for t in REQUIRED_TOOLS]
    missing = [str(src) for src, _ in files if not src.is_file()]
    if missing:
        print("入力がない: " + ", ".join(missing), file=sys.stderr)
        return 1
    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = out.with_suffix(".zip.tmp")
    try:
        with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as z:
            for src, name in files:
                z.write(src, f"Furler/{name}")
        # 検査に通ったときだけ、置き換える（不合格の zip を、配布の場所に残さない。 全体レビュー D19）。
        checked = subprocess.call(
            [sys.executable, str(ROOT / "scripts/check_release.py"), "zip", str(tmp)]
        )
        if checked != 0:
            return checked
        tmp.replace(out)
    finally:
        tmp.unlink(missing_ok=True)
    print(f"作成: {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
