#!/usr/bin/env python3
"""F0 (#258): pick N routes with a fixed seed and print the evidence needed to check them against the source by hand.

Usage: python3 scripts/migration/spot_check.py ROUTES.md [N] [SEED]
For every pick it opens the cited registration line and handler line and reports whether the HTTP verb, the path
fragment and the handler name really appear there. Output is a Markdown table; a human then reads the handler.
"""
import random
import re
import sys
from pathlib import Path

import rustscan as rs

ROW = re.compile(r"^\| (\d+) \| ([A-Z/]+) \| `([^`]+)` \| (.*?) \| `([^`]+)` \| `([^`]+)` \|")


def line(ref):
    path, _, number = ref.rpartition(":")
    if not number.isdigit() or not (rs.ROOT / path).exists():
        return ""
    return (rs.ROOT / path).read_text().splitlines()[int(number) - 1]


def main(md, n=10, seed=258):
    rows = [m.groups() for m in map(ROW.match, Path(md).read_text().splitlines()) if m]
    picks = random.Random(int(seed)).sample(rows, int(n))
    print("| # | route | registration line | handler line | verb | path | handler |\n|---|---|---|---|---|---|---|")
    for num, method, uri, _, handler, reg in sorted(picks, key=lambda r: int(r[0])):
        reg_line, handler_line = line(reg), line(handler)
        verb = method.split("/")[0].lower()
        tail = uri.rstrip("/").split("/")[-1]
        name = re.search(r"fn (\w+)", handler_line)
        print(f"| {num} | {method} `{uri}` | `{reg}` | `{handler}` | {'ok' if '.' + verb + '(' in reg_line else 'CHECK'} "
              f"| {'ok' if tail in reg_line or uri == '/' or 'PATH' in reg_line or 'BOARD' in reg_line else 'CHECK'} "
              f"| {'ok (' + name.group(1) + ')' if name else 'CHECK'} |")


main(*sys.argv[1:4])
