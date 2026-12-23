#!/usr/bin/env python3
"""Fail when a file in tests/ is not a module of the `integration` test binary and of one area program.

Cargo.toml sets `autotests = false`, so a tests/*.rs file missing from tests/main.rs would
never compile or run, and CI would stay green. The area programs in tests/areas/ hold the same
modules for quick local builds; CI does not build them, so this checks that they stay complete.
Python stdlib only.
"""
import re
import sys
from collections import Counter
from pathlib import Path

MODULE = re.compile(r"^mod (\w+);", re.M)


def area_failures(areas: Path, modules: set[str]) -> list[str]:
    listed = Counter(name for file in areas.glob("*.rs") for name in MODULE.findall(file.read_text()))
    del listed["common"]
    failures = [f"FAIL tests/{name} is in no file of tests/areas/" for name in sorted(modules - set(listed))]
    failures += [f"FAIL tests/areas/ lists `mod {name};` but tests/main.rs does not" for name in sorted(set(listed) - modules)]
    failures += [f"FAIL `mod {name};` is in {count} files of tests/areas/" for name, count in sorted(listed.items()) if count > 1]
    return failures


def main(root: Path) -> int:
    tests = root / "tests"
    declared = set(MODULE.findall((tests / "main.rs").read_text()))
    files = {p.stem for p in tests.glob("*.rs") if p.name != "main.rs"}
    files |= {p.parent.name for p in tests.glob("*/mod.rs")}  # a test file split into a module directory
    failures = [f"FAIL tests/{name}.rs is not declared in tests/main.rs: add `mod {name};`" for name in sorted(files - declared)]
    failures += [
        f"FAIL tests/main.rs declares `mod {name};` but neither tests/{name}.rs nor tests/{name}/mod.rs exists"
        for name in sorted(declared - files)
    ]
    if not files:
        failures.append("FAIL tests/: found no test file to check")
    failures += area_failures(tests / "areas", declared - {"common"})
    print("\n".join(failures), end="\n" if failures else "")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(".")))
