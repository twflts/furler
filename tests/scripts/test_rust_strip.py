"""scripts/rust_strip.py と、それを使う検査の、コメントと文字列の読み分けの試験（BLD-15）。"""

import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from rust_strip import strip_comments  # noqa: E402
import check_actions_safety  # noqa: E402


class StripCommentsTest(unittest.TestCase):
    def test_line_comment_is_removed_and_the_newline_is_kept(self):
        self.assertEqual(strip_comments("a // c\nb"), "a \nb")

    def test_slashes_inside_a_string_are_kept(self):
        self.assertEqual(strip_comments('x("https://a") // c'), 'x("https://a") ')

    def test_a_double_quote_char_literal_does_not_start_a_string(self):
        self.assertEqual(strip_comments("let q = '\"'; // c \"\nnext"), "let q = '\"'; \nnext")

    def test_an_escaped_quote_char_literal_and_a_lifetime(self):
        got = strip_comments("let e = '\\''; let l: &'a str = s; // c")
        self.assertEqual(got, "let e = '\\''; let l: &'a str = s; ")

    def test_raw_string_contents_are_kept(self):
        self.assertEqual(strip_comments('let d = r#"a "q" // not"#; // c'), 'let d = r#"a "q" // not"#; ')

    def test_block_comments_nest_and_keep_line_count(self):
        got = strip_comments("a /* x /* y */\n z */ b\nc")
        self.assertEqual(got.count("\n"), 2)
        self.assertNotIn("x", got)
        self.assertNotIn("z", got)
        self.assertTrue(got.endswith(" b\nc"))

    def test_a_block_comment_opener_in_a_string_is_not_a_comment(self):
        self.assertEqual(strip_comments('let s = "/*"; let t = 1; // c'), 'let s = "/*"; let t = 1; ')


class CodeOnlyTest(unittest.TestCase):
    def test_a_cfg_test_inside_a_string_does_not_hide_the_code_after_it(self):
        text = 'let s = "#[cfg(test)]";\nlet cmd = "cmd.exe";\n'
        self.assertIn("cmd.exe", check_actions_safety.code_only(text))

    def test_the_test_section_is_removed(self):
        text = 'let a = 1;\n#[cfg(test)]\nmod t { let c = "cmd.exe"; }\n'
        self.assertNotIn("cmd.exe", check_actions_safety.code_only(text))

    def test_a_commented_cfg_test_does_not_cut_the_code(self):
        text = '// #[cfg(test)]\nlet c = "cmd.exe";\n'
        self.assertIn("cmd.exe", check_actions_safety.code_only(text))


if __name__ == "__main__":
    unittest.main()
