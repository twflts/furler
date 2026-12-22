#!/usr/bin/env python3
"""実機の確認のスクリプト（tests/gui/*.ps1）の静的な試験。

PowerShell がない環境で、実行しないと分からない誤りのうち、次の 1 つを検出する。
  PowerShell の変数名は大文字と小文字を区別しないため、スクリプトの本体で `$out` に代入すると、共通の処理
  （verify_ui_lib.ps1）の `$script:Out`（記録のフォルダー）を上書きする。
実行: python3 -m unittest discover -s tests/scripts
"""

import re
import unittest
from pathlib import Path

GUI = Path(__file__).resolve().parents[2] / "tests/gui"
ASSIGN = re.compile(r"(?:^|[;{(])\s*\$(\w+)\s*\+?=(?!=)|foreach\s*\(\s*\$(\w+)\s+in\b")


def shared_names(lib: str) -> set[str]:
    """共通の処理が使う、スクリプトの範囲の変数名（小文字）。"""
    return {name.lower() for name in re.findall(r"\$script:(\w+)", lib)}


def clashes(script: str, shared: set[str]) -> list[tuple[int, str]]:
    """関数の外で、共通の変数と同じ名前に代入している行。 関数は、行頭の `function` から行頭の `}` まで。"""
    found = []
    in_function = False
    for number, line in enumerate(script.splitlines(), 1):
        if in_function:
            in_function = line.rstrip() != "}"
        elif line.startswith("function "):
            in_function = not line.rstrip().endswith("}")
        else:
            for match in ASSIGN.finditer(line):
                name = match[1] or match[2]
                if name.lower() in shared:
                    found.append((number, name))
    return found


class SharedVariableTest(unittest.TestCase):
    def test_detects_a_clash_outside_functions_only(self):
        shared = shared_names("$script:Out = 1; $script:Files.Add(1)")
        script = "\n".join(
            [
                "function A {",
                "  $out = 1",
                "}",
                "function B { $out = 1 }",
                "$script:Out = 2",
                "$outer = 3",
                "try {",
                "  $out = Join-Path $x 'a'",
                "  if ($true) { $files += 1 }",
                "  foreach ($OUT in 1..2) {}",
                "  if ($out -eq 1) {}",
                "}",
            ]
        )
        self.assertEqual(clashes(script, shared), [(8, "out"), (9, "files"), (10, "OUT")])

    def test_scripts_do_not_overwrite_the_shared_variables(self):
        shared = shared_names((GUI / "verify_ui_lib.ps1").read_text(encoding="utf-8-sig"))
        self.assertIn("out", shared)
        checked = 0
        for path in sorted(GUI.glob("*.ps1")):
            script = path.read_text(encoding="utf-8-sig")
            if "verify_ui_lib.ps1')" not in script or path.name == "verify_ui_lib.ps1":
                continue
            checked += 1
            self.assertEqual(clashes(script, shared), [], path.name)
        self.assertGreater(checked, 10)


if __name__ == "__main__":
    unittest.main()
