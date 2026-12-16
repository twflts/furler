"""scripts/check_requirements.py の、検証区分の検査の試験。"""

import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import check_requirements as c  # noqa: E402
import requirements_overview as o  # noqa: E402


def problems_of(criterion_suffix: str) -> list[str]:
    """受け入れ基準 1 件の要件を書き、検査の問題を返す。"""
    text = (
        "### Requirement 1: 例\n\n#### Acceptance Criteria\n\n"
        f"1. システムは、値を返す{criterion_suffix}\n"
    )
    with tempfile.TemporaryDirectory() as d:
        path = Path(d) / "spec" / "requirements.md"
        path.parent.mkdir()
        path.write_text(text, encoding="utf-8")
        return c.check_requirements(path)[0]


class VerificationClassTest(unittest.TestCase):
    def test_a_single_class_is_accepted(self):
        for v in ("V1", "V2", "V3"):
            self.assertEqual(problems_of(f"（検証: {v}）"), [], v)

    def test_several_classes_joined_by_a_comma_are_accepted(self):
        self.assertEqual(problems_of("（検証: V1、V2）"), [])
        self.assertEqual(problems_of("（検証: V1、V2、V3）"), [])

    def test_a_missing_or_malformed_class_is_reported(self):
        for suffix in ("", "（検証: V4）", "（検証: V1、）", "（検証: V1,V2）", "（検証: V1、V2）。"):
            got = problems_of(suffix)
            self.assertEqual(len(got), 1, (suffix, got))
            self.assertIn("検証区分がない", got[0])


class OverviewTest(unittest.TestCase):
    def test_the_criteria_count_matches_the_checker_for_every_spec(self):
        """複数の区分を持つ基準も、1 件に数える。 区分別の件数の合計は、総数より多くなり得る。"""
        for spec_dir in sorted((ROOT / "docs/specs").iterdir()):
            _, ids = c.check_requirements(spec_dir / "requirements.md")
            counts = o.summarize(spec_dir.name)["requirements"]
            self.assertEqual(sum(k["all"] for _, _, k in counts), len(ids), spec_dir.name)
            self.assertEqual(sum(k["?"] for _, _, k in counts), 0, spec_dir.name)


if __name__ == "__main__":
    unittest.main()
