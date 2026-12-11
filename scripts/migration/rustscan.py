"""Tiny text-based Rust scanner shared by the F0 (#258) contract extractors. Python stdlib only."""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def mask(text):
    """Blank comments and string/char literal contents (keeps newlines and length) so braces can be counted.

    WHY: a `{` inside a string, comment or char literal would unbalance `find_block`, and positions must stay
    identical to the original text so line numbers and slices still line up."""
    out, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            j = n if j < 0 else j + 2
            out.append(re.sub(r"[^\n]", " ", text[i:j]))
            i = j
        elif c == '"' or (c == "r" and re.match(r'r#*"', text[i:i + 8])):
            j = _string_end(text, i)
            out.append('"' + re.sub(r"[^\n]", " ", text[i + 1:j - 1]) + '"')
            i = j
        elif c == "'" and re.match(r"'(\\.|[^\\'])'", text[i:i + 6]):
            j = text.find("'", i + 3 if text[i + 1] == "\\" else i + 2)
            out.append("'" + " " * (j - i - 1) + "'")
            i = j + 1
        else:
            out.append(c)
            i += 1
    return "".join(out)


def _string_end(text, i):
    m = re.match(r'r(#*)"', text[i:i + 8])
    if m:
        close = '"' + m.group(1)
        j = text.find(close, i + len(m.group(0)))
        return len(text) if j < 0 else j + len(close)
    j = i + 1
    while j < len(text) and text[j] != '"':
        j += 2 if text[j] == "\\" else 1
    return j + 1


def line_of(text, pos):
    return text.count("\n", 0, pos) + 1


def find_block(masked, open_pos):
    """Return the index just past the brace/paren block whose opener is at open_pos."""
    pairs = {"{": "}", "(": ")", "[": "]"}
    stack, i = [], open_pos
    while i < len(masked):
        ch = masked[i]
        if ch in pairs:
            stack.append(pairs[ch])
        elif stack and ch == stack[-1]:
            stack.pop()
            if not stack:
                return i + 1
        i += 1
    return len(masked)


def find_fn(text, masked, name):
    """(start_line, body_text, body_start_pos) of `fn name` or None; body is the original (unmasked) text."""
    m = re.search(r"\bfn\s+" + re.escape(name) + r"\b", masked)
    if not m:
        return None
    brace = masked.find("{", m.end())
    semi = masked.find(";", m.end())
    if brace < 0 or (0 <= semi < brace and "(" not in masked[m.end():brace]):
        return None
    return line_of(text, m.start()), text[m.start():find_block(masked, brace)], m.start()


def rel(path):
    return str(Path(path).resolve().relative_to(ROOT))
