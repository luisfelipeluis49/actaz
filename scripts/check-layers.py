#!/usr/bin/env python3
"""Fail when a lower layer of src/ uses a higher one (docs/adr/0089-layers-and-crates.md).

LAYERS lists the layers from the lowest to the highest. Code may use its own layer and every layer
below it. The layers become crates later, and Cargo does not allow circles between crates.

Every `crate::`, `super::` and `self::` path counts: in `use` lines (groups included), in code, in macros
and attributes, and in strings that hold only a path (`#[serde(with = "crate::...")]`). Comments do not.
A file or folder directly in src/ without a layer fails too, so a new one has to be placed first. There
is no list of exceptions: move the shared code down, or the caller up.

Two more checks belong to the crate line. The modules of crates/core/src/lib.rs are exactly the layers up
to CORE_TOP. A `#[job]` needs a `name`: without one its name in the queue is the path of the function,
which changes when the file or the crate does, and the jobs already in the queue are lost. Python stdlib only.
"""
import re
import sys
from pathlib import Path
from typing import Iterator, NamedTuple

LAYERS = [
    {"support", "config"},
    {"models"},
    {"events", "mail"},
    {"services"},
    {"jobs", "listeners"},
    {"http"},
    {"routes", "console", "seeders", "app", "testing", "lib", "main"},
]
RANK = {name: rank for rank, names in enumerate(LAYERS) for name in names}
TOP = len(LAYERS) - 1
# The highest layer of the crate `actaz-core`. Every layer above it is in the crate `app`.
CORE_TOP = RANK["services"]
CORE_ROOT = "crates/core/src/lib.rs"
# The only Rust files outside src/. Many guards and tests read src/ alone and would miss code in crates/.
CRATE_FILES = {CORE_ROOT, "crates/cli/main.rs"}

TOKEN = re.compile(
    r"""(?P<skip>\s+|//[^\n]*)
      | (?P<block>/\*)
      | (?P<raw>[bc]?r(?P<hashes>\#*)"(?P<rawtext>.*?)"(?P=hashes))
      | (?P<string>[bc]?"(?P<text>(?:\\.|[^"\\])*)")
      | (?P<char>b?'(?:\\(?:u\{[^}]*\}|x..|.)|[^\\'])')
      | (?P<word>(?:r\#)?\w+)
      | (?P<punct>::|.)""",
    re.S | re.X,
)
PATH_TEXT = re.compile(r"(?:crate|super|self)(?:::\w+)+")
ROOTS = ("crate", "super", "self")
CORE_MODULE = re.compile(r'^#\[path = "\.\./\.\./\.\./src/(\w+)/mod\.rs"\]\s+pub mod (\w+);', re.M)


class Token(NamedTuple):
    text: str
    line: int


class Link(NamedTuple):
    line: int
    path: tuple[str, ...]


def comment_end(source: str, start: int) -> int:
    """The end of the block comment at `start`. Rust block comments nest."""
    depth = 0
    for mark in re.compile(r"/\*|\*/").finditer(source, start):
        depth += 1 if mark.group() == "/*" else -1
        if depth == 0:
            return mark.end()
    return len(source)


def tokens(source: str) -> list[Token]:
    found, at, line = [], 0, 1
    while at < len(source):
        match = TOKEN.match(source, at)
        end = comment_end(source, at) if match.lastgroup == "block" else match.end()
        if match.lastgroup in ("word", "punct"):
            found.append(Token(match.group().removeprefix("r#"), line))
        else:
            text = match.group("text") or match.group("rawtext") or ""
            if PATH_TEXT.fullmatch(text):
                found += [Token(part, line) for part in re.findall(r"::|\w+", text)]
            # Keep the tokens around a string apart.
            found += [Token('"', line)] if match.lastgroup in ("raw", "string", "char") else []
        line += source.count("\n", at, end)
        at = end
    return found


class Scanner:
    """Reads the paths of one file as full module paths from the crate root."""

    def __init__(self, source: str, module: tuple[str, ...]):
        self.tokens = tokens(source)
        self.modules = [module]
        self.braces: list[bool] = []  # for each open brace: does it open an inline module?
        self.at = 0

    def text(self, ahead: int = 0) -> str:
        index = self.at + ahead
        return self.tokens[index].text if 0 <= index < len(self.tokens) else ""

    def links(self) -> Iterator[Link]:
        while self.at < len(self.tokens):
            text = self.text()
            if text == "mod" and self.text(2) == "{":
                self.modules.append((*self.modules[-1], self.text(1)))
                self.braces.append(True)
                self.at += 3
            elif text in ROOTS and self.text(-1) != "::" and self.starts_path():
                yield from self.tree(None)
            else:
                self.track_brace(text)
                self.at += 1

    def starts_path(self) -> bool:
        """A root also counts alone in `use super as root`; `pub(crate)` and `self.field` are no paths."""
        return self.text(1) in ("::", "as")

    def track_brace(self, text: str) -> None:
        if text == "{":
            self.braces.append(False)
        elif text == "}" and self.braces and self.braces.pop():
            self.modules.pop()

    def tree(self, prefix: tuple[str, ...] | None) -> Iterator[Link]:
        """One path, or each path of a `{...}` group, joined to `prefix`. `None` is no prefix; `()` is the crate root."""
        line = self.tokens[self.at].line
        path = prefix
        while True:
            text = self.text()
            if text == "{":
                yield from self.group(path)
                return
            line = self.tokens[self.at].line if self.at < len(self.tokens) else line
            path = self.join(path, text)
            self.at += 1
            if self.text() != "::" or not re.match(r"[\w{*]", self.text(1)):
                yield Link(line, path)
                return
            self.at += 1

    def group(self, path: tuple[str, ...]) -> Iterator[Link]:
        self.at += 1
        while self.text() not in ("}", ""):
            if self.text() == "as":
                self.at += 2
            elif self.text() == ",":
                self.at += 1
            else:
                yield from self.tree(path)
        self.at += 1

    def join(self, path: tuple[str, ...] | None, text: str) -> tuple[str, ...]:
        if text == "crate":
            return ()
        if text == "self":
            return self.modules[-1] if path is None else path
        if text == "super":
            return (self.modules[-1] if path is None else path)[:-1]
        return (*(path or ()), text)


def module_of(file: Path, src: Path) -> tuple[str, ...]:
    parts = file.relative_to(src).with_suffix("").parts
    return parts[:-1] if parts[-1] == "mod" else parts


def file_failures(file: Path, name: str, module: tuple[str, ...]) -> list[str]:
    own = module[0]
    if RANK[own] == TOP:
        return []
    failures = []
    for link in Scanner(file.read_text(), module).links():
        # Whatever is no layer of its own is an item of the crate root, which belongs to the top layer.
        target = link.path[0] if link.path else "the crate root"
        if RANK.get(target, TOP) > RANK[own]:
            failures.append(f"FAIL {name}:{link.line}: `{own}` uses the higher layer `{'::'.join(('crate', *link.path))}`")
    return failures


def unnamed_jobs(source: str) -> list[int]:
    """The lines of the `#[job]` attributes without `name = `, by whatever path the attribute is written."""
    texts, lines = tokens(source) if re.search(r"\bjob\s*[\](]", source) else [], []
    for at, token in enumerate(texts):
        if token.text != "#" or [t.text for t in texts[at + 1 : at + 2]] != ["["]:
            continue
        end = next((i for i in range(at, len(texts)) if texts[i].text == "]"), len(texts))
        words = [t.text for t in texts[at + 2 : end]]
        path = words[: words.index("(")] if "(" in words else words
        named = any(pair == ("name", "=") for pair in zip(words, words[1:]))
        if path[-1:] == ["job"] and not named:
            lines.append(token.line)
    return lines


def job_failures(file: Path, name: str) -> list[str]:
    return [
        f"FAIL {name}:{line}: this `#[job]` has no `name`. Give it one that stays when the file moves"
        for line in unnamed_jobs(file.read_text())
    ]


def self_alias_failures(file: Path, name: str) -> list[str]:
    """`extern crate self as root;` gives the crate a second name, and `root::http::x` is no path that Scanner reads."""
    texts = tokens(file.read_text())
    return [
        f"FAIL {name}:{first.line}: `extern crate self` hides links to higher layers. Write `crate::` instead"
        for first, second, third in zip(texts, texts[1:], texts[2:])
        if (first.text, second.text, third.text) == ("extern", "crate", "self")
    ]


def core_failures(root: Path) -> list[str]:
    file = root / CORE_ROOT
    modules = CORE_MODULE.findall(file.read_text()) if file.is_file() else []
    expected = {name for name, rank in RANK.items() if rank <= CORE_TOP}
    found = {name for folder, name in modules if folder == name}
    extra = sorted({f.relative_to(root).as_posix() for f in (root / "crates").rglob("*.rs")} - CRATE_FILES)
    failures = [f"FAIL {name}:1: code belongs in src/, where every guard reads it" for name in extra]
    for name in sorted(CRATE_FILES):
        failures += self_alias_failures(root / name, name) if (root / name).is_file() else []
    if found == expected and len(modules) == len(expected):
        return failures
    return failures + [f"FAIL {CORE_ROOT}:1: has the modules {sorted(found)}, but the layers up to `services` are {sorted(expected)}"]


def main(root: Path) -> int:
    src = root / "src"
    files = sorted(src.rglob("*.rs"))
    if not files:
        print("FAIL src/: found no Rust file to check")
        return 1
    failures = core_failures(root) + [
        f"FAIL src/{entry.name}:1: no layer. Add it to LAYERS in scripts/check-layers.py and to the ADR"
        for entry in sorted(src.iterdir())
        if (entry.is_dir() or entry.suffix == ".rs") and entry.stem not in RANK
    ]
    for file in files:
        module, name = module_of(file, src), file.relative_to(root).as_posix()
        failures += job_failures(file, name) + self_alias_failures(file, name)
        if module[0] in RANK:
            failures += file_failures(file, name, module)
    print("\n".join(failures), end="\n" if failures else "")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(".")))
