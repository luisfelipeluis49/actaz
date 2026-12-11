#!/usr/bin/env python3
"""Stylus guard: file-size and function-length ratchet (AGENTS.md section 9).

Usage:
    python3 scripts/stylus-guard.py            check (used by `make check` and CI)
    python3 scripts/stylus-guard.py --update   lower baseline entries after a refactor

Scope: src, tests, database (*.rs), resources/js (*.ts, *.tsx) and every Go file
(*.go) in the repo outside node_modules, target, vendor and .git. Python stdlib
only, nothing is compiled. Limits: a file has at most 500 lines; a function has
at most 20 lines. Existing violations are recorded in .stylus-baseline.json and
may only shrink; new code must comply.

Counting method (deterministic, text based, not a parser):
  * Lines: number of newline-separated lines of the file (like `wc -l`).
  * Masking: before measuring, comments, string literals and char literals are
    blanked out (newlines kept), so braces inside them are ignored. Rust: `//`,
    nested `/* */`, "..." and b"..." strings, raw strings r#"..."#, char literals
    (lifetimes are left alone). TS/TSX: `//`, `/* */`, '...' and "..." strings
    (an unterminated quote ends at the line end, so JSX text apostrophes are
    harmless) and template literals (nested templates and regex literals are
    not understood).
  * Go: `//`, `/* */` (not nested), "..." and raw `...` strings, rune literals.
  * Go functions: every `func` declaration at the start of a line (methods
    included) with a body. The body starts at the first `{` outside `()` and
    `[]` that does not follow `struct` or `interface`; function literals are
    part of their enclosing function. Test functions are counted like any other.
  * Rust functions: every `fn name` with a body. The body starts at the first
    `{` outside `()` and `[]`; a `;` first means a declaration, which is skipped.
  * TS/TSX functions: `function` declarations and expressions, and
    `const|let|var name = [async] (...) =>` or `name =>` arrows whose body starts
    with `{` or `(`. Object or class methods and expression-bodied arrows that do
    not start with `(` or `{` are not measured.
  * Function length: lines from the `fn`/`function`/`const` line through the
    closing brace, inclusive; more than 20 is "long". Closures are part of
    their enclosing function. A nested named function is counted on its own and
    its lines also count toward the enclosing function.
  * Test functions under tests/ are counted like any other function. They are
    only ratcheted: counts may not grow and new files must comply.

Baseline (.stylus-baseline.json):
  files:      path -> {"max_lines": N, "long_fns": M}. `max_lines` is present only
              for files over 500 lines. A file not listed has caps 500 and 0.
  exemptions: path or glob -> reason. Exempt files are skipped entirely.

Failures: a file exceeds its line cap or long-function cap, a new file passes 500
lines, a new file has a long function, or the baseline is stale (a file shrank,
lost long functions, or was deleted but its entry was not lowered or removed).
`--update` only lowers or removes entries; it never raises a cap and never adds
an entry. Raising a cap by hand is not allowed: split the code instead.
"""
import argparse
import fnmatch
import json
import os
import re
import sys
from itertools import chain
from pathlib import Path

MAX_LINES = 500
MAX_FN_LINES = 20
BASELINE_NAME = ".stylus-baseline.json"
ROOTS = {"src": (".rs",), "tests": (".rs",), "database": (".rs",),
         "resources/js": (".ts", ".tsx")}

RUST_TOKENS = re.compile(r"""
    (?P<c>//[^\n]*)
  | (?P<block>/\*)
  | (?P<raw>(?<!\w)b?r(?P<h>\#*)".*?"(?P=h))
  | (?P<s>b?"[^"\\]*(?:\\.[^"\\]*)*")
  | (?P<ch>'(?:\\(?:u\{[^}\n]*\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])')
""", re.X | re.S)
TS_TOKENS = re.compile(r"""
    (?P<c>//[^\n]*|/\*.*?\*/)
  | (?P<s1>'[^'\\\n]*(?:\\.[^'\\\n]*)*')
  | (?P<s2>"[^"\\\n]*(?:\\.[^"\\\n]*)*")
  | (?P<t>`[^`\\]*(?:\\.[^`\\]*)*`)
""", re.X | re.S)
GO_TOKENS = re.compile(r"""
    (?P<c>//[^\n]*|/\*.*?\*/)
  | (?P<raw>`[^`]*`)
  | (?P<s>"[^"\\\n]*(?:\\.[^"\\\n]*)*")
  | (?P<ch>'(?:\\(?:u[0-9a-fA-F]{4}|U[0-9a-fA-F]{8}|x[0-9a-fA-F]{2}|[0-7]{3}|.)|[^\\'\n])')
""", re.X | re.S)
GO_SKIP_DIRS = {"node_modules", "target", "vendor", ".git"}
PAIRS = {"{": re.compile(r"[{}]"), "(": re.compile(r"[()]"), "/*": re.compile(r"/\*|\*/")}
_WS = re.compile(r"\s*")
RUST_FN = re.compile(r"\bfn\s+\w+")
RUST_STOP = re.compile(r"[()\[\]{};]")
GO_FN = re.compile(r"^func\b", re.M)
GO_STOP = re.compile(r"[()\[\]{};]")
GO_TYPE_BRACE = re.compile(r"\b(?:struct|interface)\s*$")
TS_FN = re.compile(r"\bfunction\b[^(){};]*\(")
TS_ARROW = re.compile(r"\b(?:const|let|var)\s+\w+\s*(?::[^;]*?)?=(?!>)\s*"
                      r"(?:async\s+)?(\w+\s*=>|\()")
ARROW_TAIL = re.compile(r"\s*(?::[^;=]*)?=>")
BODY_STOP = re.compile(r"[{;]")
TYPE_BRACE_PREV = ":<,|&("


def blank(segment):
    return re.sub(r"[^\n]", " ", segment)


def mask(text, tokens):
    """Blank out comments and literals, keeping offsets and newlines."""
    out, pos = [], 0
    while True:
        m = tokens.search(text, pos)
        if not m:
            break
        end = m.end()
        if m.groupdict().get("block"):
            end = match_close(text, m.start(), "/*")
        out += [text[pos:m.start()], blank(text[m.start():end])]
        pos = end
    out.append(text[pos:])
    return "".join(out)


def match_close(text, i, open_char):
    """Offset just after the bracket that closes text[i] (or end of text)."""
    depth = 0
    for m in PAIRS[open_char].finditer(text, i):
        depth += 1 if m.group() == open_char else -1
        if depth == 0:
            return m.end()
    return len(text)


def rust_body_start(text, i):
    depth = 0
    for m in RUST_STOP.finditer(text, i):
        c = m.group()
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif depth == 0:
            return m.start() if c == "{" else None
    return None


def go_body_start(text, i):
    depth, pos = 0, i
    while True:
        m = GO_STOP.search(text, pos)
        if not m:
            return None
        c, pos = m.group(), m.end()
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif depth == 0 and c == "{":
            if not GO_TYPE_BRACE.search(text, i, m.start()):
                return m.start()
            pos = match_close(text, m.start(), "{")
        elif depth == 0 and c == ";":
            return None


def prev_char(text, i):
    i -= 1
    while i >= 0 and text[i].isspace():
        i -= 1
    return text[i] if i >= 0 else ""


def ts_body_start(text, i):
    while True:
        m = BODY_STOP.search(text, i)
        if not m or m.group() == ";":
            return None
        if prev_char(text, m.start()) not in TYPE_BRACE_PREV:
            return m.start()
        i = match_close(text, m.start(), "{")


def rust_spans(text):
    for m in RUST_FN.finditer(text):
        body = rust_body_start(text, m.end())
        if body is not None:
            yield m.start(), match_close(text, body, "{")


def go_spans(text):
    for m in GO_FN.finditer(text):
        body = go_body_start(text, m.end())
        if body is not None:
            yield m.start(), match_close(text, body, "{")


def ts_function_spans(text):
    for m in TS_FN.finditer(text):
        close = match_close(text, m.end() - 1, "(")
        body = ts_body_start(text, close)
        if body is not None:
            yield m.start(), match_close(text, body, "{")


def arrow_body_span(text, m):
    tail = m.end()
    if not m.group(1).endswith("=>"):
        close = match_close(text, m.end() - 1, "(")
        t = ARROW_TAIL.match(text, close)
        if not t:
            return None
        tail = t.end()
    start = _WS.match(text, tail).end()
    if text[start:start + 1] not in ("{", "("):
        return None
    return m.start(), match_close(text, start, text[start])


def ts_arrow_spans(text):
    for m in TS_ARROW.finditer(text):
        span = arrow_body_span(text, m)
        if span:
            yield span


def count_lines(text):
    return text.count("\n") + (0 if text.endswith("\n") or not text else 1)


def mask_and_spans(text, ext):
    if ext == ".rs":
        masked = mask(text, RUST_TOKENS)
        return masked, rust_spans(masked)
    if ext == ".go":
        masked = mask(text, GO_TOKENS)
        return masked, go_spans(masked)
    masked = mask(text, TS_TOKENS)
    return masked, chain(ts_function_spans(masked), ts_arrow_spans(masked))


def count_long_functions(text, ext):
    masked, spans = mask_and_spans(text, ext)
    long_count = 0
    for start, end in spans:
        length = masked.count("\n", start, end - 1) + 1
        long_count += length > MAX_FN_LINES
    return long_count


def analyse(path):
    text = path.read_text(encoding="utf-8", errors="replace")
    return count_lines(text), count_long_functions(text, path.suffix)


def go_files(root):
    """Every *.go file under root, pruning dependency and build directories."""
    for here, dirs, names in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in GO_SKIP_DIRS)
        for name in sorted(names):
            if name.endswith(".go"):
                yield Path(here) / name


def scan_repo(root):
    """Map repo-relative path -> (lines, long_fns) for every scanned file."""
    result = {}
    for sub, exts in ROOTS.items():
        for path in sorted((root / sub).rglob("*")):
            if path.suffix in exts and path.is_file():
                result[path.relative_to(root).as_posix()] = analyse(path)
    for path in go_files(root):
        result[path.relative_to(root).as_posix()] = analyse(path)
    return result


def is_exempt(path, exemptions):
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in exemptions)


def lower_entry(entry, lines, long_fns):
    lowered = {}
    if "max_lines" in entry and lines > MAX_LINES:
        lowered["max_lines"] = min(entry["max_lines"], lines)
    if entry.get("long_fns", 0) and long_fns:
        lowered["long_fns"] = min(entry["long_fns"], long_fns)
    return lowered


def lower_baseline(baseline, scan):
    """Only ever lowers or removes entries; never raises, never adds."""
    files = {}
    for path, entry in baseline["files"].items():
        if path in scan:
            lowered = lower_entry(entry, *scan[path])
            if lowered:
                files[path] = lowered
    return {**baseline, "files": files}


def file_violations(path, lines, long_fns, entry):
    cap, fn_cap = entry.get("max_lines", MAX_LINES), entry.get("long_fns", 0)
    problems = []
    if lines > cap:
        problems.append(f"FAIL {path}: {lines} lines, cap is {cap}. Split the file "
                        "into modules (AGENTS.md section 9); never raise the cap.")
    if long_fns > fn_cap:
        problems.append(f"FAIL {path}: {long_fns} functions over {MAX_FN_LINES} lines, "
                        f"allowed {fn_cap}. Split the new or grown function.")
    return problems


def stale_violations(path, lines, long_fns, entry):
    problems = []
    if "max_lines" in entry and lines <= MAX_LINES:
        problems.append(f"STALE {path}: now {lines} lines (<= {MAX_LINES}); drop max_lines.")
    elif "max_lines" in entry and entry["max_lines"] > lines:
        problems.append(f"STALE {path}: now {lines} lines, baseline says {entry['max_lines']}.")
    if entry.get("long_fns", 0) > long_fns:
        problems.append(f"STALE {path}: {long_fns} long functions, "
                        f"baseline says {entry['long_fns']}.")
    return problems


def check(scan, baseline):
    exempt, files = baseline["exemptions"], baseline["files"]
    problems = []
    for path, (lines, long_fns) in sorted(scan.items()):
        if is_exempt(path, exempt):
            continue
        entry = files.get(path, {})
        problems += file_violations(path, lines, long_fns, entry)
        problems += stale_violations(path, lines, long_fns, entry)
    for path in sorted(set(files) - set(scan)):
        problems.append(f"STALE {path}: file no longer exists.")
    return problems


def inline_object(entry):
    return "{ " + ", ".join(f"{json.dumps(k)}: {json.dumps(v)}" for k, v in entry.items()) + " }"


def format_section(name, mapping, render):
    items = [f"        {json.dumps(k)}: {render(v)}" for k, v in mapping]
    return [f'    "{name}": {{', ",\n".join(items), "    }"]


def format_baseline(baseline):
    """Layout matches the repo formatter (4 spaces, inline objects)."""
    lines = ["{", '    "_comment": "Managed by scripts/stylus-guard.py; only --update lowers it.",']
    lines += format_section("exemptions", baseline["exemptions"].items(), json.dumps)
    lines[-1] += ","
    lines += format_section("files", sorted(baseline["files"].items()), inline_object)
    return "\n".join(lines + ["}"]) + "\n"


def load_baseline(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    return {"exemptions": data.get("exemptions", {}), "files": data.get("files", {})}


def parse_args(argv):
    parser = argparse.ArgumentParser(description="Stylus file-size and function-length ratchet.")
    parser.add_argument("--root", default=str(Path(__file__).resolve().parent.parent))
    parser.add_argument("--update", action="store_true", help="lower baseline entries only")
    return parser.parse_args(argv)


def report(problems):
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        print("Stylus guard failed. Fix FAIL lines by refactoring; for STALE lines run "
              "`python3 scripts/stylus-guard.py --update` and commit the baseline.",
              file=sys.stderr)
    return 1 if problems else 0


def run(args):
    root = Path(args.root)
    path = root / BASELINE_NAME
    scan = scan_repo(root)
    baseline = load_baseline(path)
    if args.update:
        baseline = lower_baseline(baseline, scan)
        path.write_text(format_baseline(baseline), encoding="utf-8")
    return report(check(scan, baseline))


def main(argv=None):
    return run(parse_args(argv))


if __name__ == "__main__":
    sys.exit(main())
