#!/usr/bin/env python3
"""Fail when a lower layer of src/ uses a higher one (docs/adr/0089-layers-and-crates.md).

LAYERS lists the layers from the lowest to the highest. Code may use its own layer and every layer
below it. The layers become crates later, and Cargo does not allow circles between crates.

Every `crate::`, `super::` and `self::` path counts: in `use` lines (groups included), in code, in macros
and attributes, and in strings that hold only a path (`#[serde(with = "crate::...")]`). Comments do not.
A file or folder directly in src/ without a layer fails too, so a new one has to be placed first. There
is no list of exceptions: move the shared code down, or the caller up. Python stdlib only.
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
            elif text in ROOTS and self.text(-1) != "::" and self.starts_path(text):
                yield from self.tree(())
            else:
                self.track_brace(text)
                self.at += 1

    def starts_path(self, text: str) -> bool:
        """`crate` also counts alone in `use crate as root`; `pub(crate)` and `self.field` are no paths."""
        return self.text(1) == "::" or (text == "crate" and self.text(1) == "as")

    def track_brace(self, text: str) -> None:
        if text == "{":
            self.braces.append(False)
        elif text == "}" and self.braces and self.braces.pop():
            self.modules.pop()

    def tree(self, prefix: tuple[str, ...]) -> Iterator[Link]:
        """One path, or each path of a `{...}` group, joined to `prefix`."""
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

    def join(self, path: tuple[str, ...], text: str) -> tuple[str, ...]:
        if text == "crate":
            return ()
        if text == "self":
            return path or self.modules[-1]
        if text == "super":
            return (path or self.modules[-1])[:-1]
        return (*path, text)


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


def main(root: Path) -> int:
    src = root / "src"
    failures = [
        f"FAIL src/{entry.name}:1: no layer. Add it to LAYERS in scripts/check-layers.py and to the ADR"
        for entry in sorted(src.iterdir())
        if (entry.is_dir() or entry.suffix == ".rs") and entry.stem not in RANK
    ]
    for file in sorted(src.rglob("*.rs")):
        module = module_of(file, src)
        if module[0] in RANK:
            failures += file_failures(file, file.relative_to(root).as_posix(), module)
    print("\n".join(failures), end="\n" if failures else "")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(".")))
