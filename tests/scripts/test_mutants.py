"""scripts/mutants.py の、cargo mutants の引数の組み立ての試験。"""

import argparse
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import mutants  # noqa: E402


def command_for(extra: list[str]) -> list[str]:
    """extra を渡したときの cargo mutants の引数を返す。"""
    args = argparse.Namespace(
        list=False, jobs=None, file=None, re=None, extra=extra
    )
    return mutants.mutants_command(args)


class ExtraArgumentsTest(unittest.TestCase):
    def test_only_the_leading_separator_is_removed(self):
        got = command_for(["--", "--timeout", "30", "--", "--nocapture"])
        self.assertEqual(got[-4:], ["--timeout", "30", "--", "--nocapture"])

    def test_extra_without_a_leading_separator_is_kept(self):
        self.assertEqual(command_for(["--timeout", "30"])[-2:], ["--timeout", "30"])

    def test_no_extra_adds_nothing(self):
        self.assertEqual(command_for([])[:2], ["cargo", "mutants"])
        self.assertNotIn("--", command_for([]))


if __name__ == "__main__":
    unittest.main()
