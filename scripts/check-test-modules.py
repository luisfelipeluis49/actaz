#!/usr/bin/env python3
"""Fail when a file in tests/ is not a module of the single `integration` test binary.

Cargo.toml sets `autotests = false`, so a tests/*.rs file missing from tests/main.rs would
never compile or run, and CI would stay green. Python stdlib only.
"""
import re
import sys
from pathlib import Path


def main(root: Path) -> int:
    tests = root / "tests"
    declared = set(re.findall(r"^mod (\w+);", (tests / "main.rs").read_text(), re.M))
    files = {p.stem for p in tests.glob("*.rs") if p.name != "main.rs"}
    missing = sorted(files - declared)
    stale = sorted(declared - files)
    for name in missing:
        print(f"FAIL tests/{name}.rs is not declared in tests/main.rs: add `mod {name};`")
    for name in stale:
        print(f"FAIL tests/main.rs declares `mod {name};` but tests/{name}.rs does not exist")
    return 1 if missing or stale else 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(".")))
