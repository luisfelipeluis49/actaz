"""Index of `#[policy] impl XPolicy` methods: file:line plus the permission keys each one (transitively) requires."""
import re
from pathlib import Path

import rustscan as rs

KEY_RE = re.compile(r'"([a-z_]+(?:\.[a-z_]+)+|[a-z_]+\.[a-z_]+)"')
DELEGATE_RE = re.compile(r"\b([A-Z]\w*Policy)::(\w+)")
SEEDER_KEY_RE = re.compile(r'\(\s*"([a-z_.]+)",\s*"(?:crm|law|adm|shared|finance)"', re.S)


def permission_keys():
    text = (rs.ROOT / "database/seeders/mod.rs").read_text()
    return set(SEEDER_KEY_RE.findall(text))


CONST_RE = re.compile(r'const\s+([A-Z][A-Z0-9_]+)\s*:\s*&(?:\'static\s+)?str\s*=\s*"([^"]+)"')


def key_consts(keys):
    """`const NAME: &str = "perm.key"` anywhere in src, so policies that name a permission through a constant resolve."""
    out = {}
    for path in (rs.ROOT / "src").rglob("*.rs"):
        out.update({n: v for n, v in CONST_RE.findall(path.read_text()) if v in keys})
    return out


def load():
    keys, table = permission_keys(), {}
    consts = key_consts(keys)
    for path in sorted((rs.ROOT / "src").rglob("*.rs")):
        text = path.read_text()
        for m in re.finditer(r"#\[policy\]\s*impl\s+(\w+)", text):
            _index_impl(table, keys | set(consts), consts, path, text, m.group(1), m.end())
    return table


def _index_impl(table, keys, consts, path, text, owner, pos):
    masked = rs.mask(text)
    start = masked.find("{", pos)
    end = rs.find_block(masked, start)
    for fm in re.finditer(r"\bfn\s+(\w+)", masked[start:end]):
        at = start + fm.start()
        body_end = rs.find_block(masked, masked.find("{", at))
        body = text[at:body_end]
        table[f"{owner}::{fm.group(1)}"] = {
            "where": f"{rs.rel(path)}:{rs.line_of(text, at)}",
            "keys": sorted({consts.get(k, k) for k in KEY_RE.findall(body) + re.findall(r"\b([A-Z][A-Z0-9_]{3,})\b", body) if k in keys}),
            "calls": sorted({f"{a}::{b}" for a, b in DELEGATE_RE.findall(body)} - {f"{owner}::{fm.group(1)}"}),
            "self_calls": sorted({f"{owner}::{n}" for n in re.findall(r"Self::(\w+)", body)}),
        }


def resolve(table, name, depth=4, seen=None):
    """Permission keys required by policy method `name`, following delegated policy calls.

    WHY: many policies only delegate (`OpportunityPolicy::view_any` -> `ContactPolicy::view_any`), so the key a route
    needs is only visible at the end of the chain; `seen` and `depth` stop cycles between mutually calling policies."""
    seen = seen or set()
    entry = table.get(name)
    if not entry or name in seen or depth == 0:
        return set()
    seen.add(name)
    found = set(entry["keys"])
    for callee in entry["calls"] + entry["self_calls"]:
        found |= resolve(table, callee, depth - 1, seen)
    return found
