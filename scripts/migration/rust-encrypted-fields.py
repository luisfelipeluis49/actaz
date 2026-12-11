#!/usr/bin/env python3
"""List the struct fields of the Rust app typed Encrypted<..>, for the Go sealed registry test (issue #258, F4b).

Usage: python3 scripts/migration/rust-encrypted-fields.py [src-dir] > support/sealed/testdata/rust_encrypted_fields.txt
Run it against the Rust sources at tag rust-final (the oracle); the output is committed because the Rust tree is
deleted after the port. Tuple types in select_as::<(..)> are queries, not fields, and are skipped.
"""
import pathlib
import re
import sys

FIELD = re.compile(r"^\s*(?:pub(?:\([a-z]+\))?\s+)?([a-z_][a-z0-9_]*)\s*:\s*(?:Option<\s*)?Encrypted<", re.M)

def main() -> None:
    src = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "src")
    names = sorted({m for p in src.rglob("*.rs") for m in FIELD.findall(p.read_text())})
    print("\n".join(names))

main()
