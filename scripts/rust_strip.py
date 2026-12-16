"""Rust のソースから、コメントを除く（check_win_api.py、check_actions_safety.py、check_pattern_sharing.py が使う）。

目的: 行ごとの簡易な除去（`"` の数え上げ）は、文字リテラル `'"'`、raw string、入れ子のブロック コメントを誤る。
      本モジュールは、字句を順に読み、コメントだけを空白に替える。 文字列と文字リテラルの中身は、そのまま残す。
      改行は残すため、行番号は変わらない。
使い方: from rust_strip import strip_comments
依存: Python 3 の標準ライブラリだけ。
"""

import re

# `r"..."`、`r#"..."#`、`br"..."`。 直前が識別子の文字なら、raw string の接頭辞ではない。
_RAW_OPEN = re.compile(r'b?r(#*)"')
# 文字リテラル（`'a'`、`'"'`、`'\n'`、`'\''`、`'\u{1F600}'`）。 ライフタイム（`'a`）には一致しない。
_CHAR = re.compile(r"'(?:\\[^']*|[^\\'])'")


def _is_identifier_char(c: str) -> bool:
    return c.isalnum() or c == "_"


def strip_comments(text: str, blank_strings: bool = False) -> str:
    """コメントを空白に替える（改行は残す）。

    Args:
        text: Rust のソース全体。
        blank_strings: 真なら、文字列と文字リテラルの中身も、空白（改行は残す）に替える。 長さは、偽のときと同じ。

    Returns:
        コメントを除いたソース。 文字列と文字リテラルの中は、変えない。
    """
    out: list[str] = []
    i = 0
    n = len(text)

    def literal(piece: str) -> str:
        if not blank_strings:
            return piece
        return re.sub(r"[^\n]", " ", piece)

    while i < n:
        c = text[i]
        if text.startswith("//", i):
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif text.startswith("/*", i):
            depth = 0
            while i < n:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                    if depth == 0:
                        break
                else:
                    if text[i] == "\n":
                        out.append("\n")
                    i += 1
            out.append(" ")
        elif c in "br" and (i == 0 or not _is_identifier_char(text[i - 1])) and (m := _RAW_OPEN.match(text, i)):
            closing = '"' + m.group(1)
            end = text.find(closing, m.end())
            end = n if end < 0 else end + len(closing)
            out.append(literal(text[i:end]))
            i = end
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            out.append(literal(text[i : j + 1]))
            i = j + 1
        elif c == "'" and (m := _CHAR.match(text, i)):
            out.append(literal(m.group(0)))
            i = m.end()
        else:
            out.append(c)
            i += 1
    return "".join(out)


def production_code(text: str) -> str:
    """コメントと、試験の節を除いた本文を返す。

    試験の節は、コードの中の最初の `#[cfg(test)]` 以降である。 文字列とコメントの中の同じ語は、数えない。
    """
    code = strip_comments(text)
    marker = strip_comments(text, blank_strings=True).find("#[cfg(test)]")
    return code if marker < 0 else code[:marker]
