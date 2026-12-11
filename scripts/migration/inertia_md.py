#!/usr/bin/env python3
"""F0 (#258): render docs/migration/contract/inertia.md.

Usage: python3 scripts/migration/inertia_md.py CAPTURE.json OUT.md
Combines (1) every page under resources/js/pages, (2) every `inertia::render(...)` call in src/, (3) the
TypeScript `Props` declaration of each page and (4) live page objects captured by capture_inertia.py.
"""
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

import rustscan as rs

PAGES = rs.ROOT / "resources/js/pages"
RENDER = re.compile(r'inertia::render\(\s*"([^"]+)"\s*,\s*')


def rust_renders():
    sites = defaultdict(list)
    for path in sorted((rs.ROOT / "src").rglob("*.rs")):
        text = path.read_text()
        masked = rs.mask(text)
        for m in RENDER.finditer(text):
            end = rs.find_block(masked, text.rfind("(", 0, m.end()))
            sites[m.group(1)].append({"where": f"{rs.rel(path)}:{rs.line_of(text, m.start())}",
                                      "keys": prop_keys(text, masked, m.end(), end),
                                      "no_ssr": ".without_ssr()" in text[end:end + 40]})
    return sites


def literal_refs(files, sites):
    """Pages with no direct render call: where their name is passed as a string (helpers, error_page)."""
    refs = defaultdict(list)
    for path in sorted((rs.ROOT / "src").rglob("*.rs")):
        text = path.read_text()
        for comp in files:
            if comp in sites:
                continue
            for m in re.finditer(r'"' + re.escape(comp) + r'"', text):
                refs[comp].append({"where": f"{rs.rel(path)}:{rs.line_of(text, m.start())}",
                                   "keys": "set by a render helper (see the referenced function)", "no_ssr": False, "helper": True})
    return refs


def prop_keys(text, masked, start, end):
    arg = masked[start:end - 1].strip()
    if not arg.startswith("props!"):
        return "expr `" + re.sub(r"\s+", " ", text[start:end - 1].strip())[:50] + "`"
    open_at = masked.find("{", start)
    close = rs.find_block(masked, open_at)
    inner, keys, depth, token = masked[open_at + 1:close - 1], [], 0, ""
    for ch in inner + ",":
        depth += ch in "({[" and 1 or (ch in ")}]" and -1 or 0)
        if ch == "," and depth == 0:
            name = re.match(r"\s*(\.\.|[A-Za-z_]\w*)", token)
            if name:
                keys.append(name.group(1))
            token = ""
        else:
            token += ch
    return keys


def ts_props(text):
    m = re.search(r"\b(?:interface\s+Props\b[^{]*|type\s+Props\s*=\s*[^{;]*?)\{", text)
    if not m:
        sig = re.search(r"export default function \w+\(([^)]*)\)", text, re.S)
        return ("signature: " + re.sub(r"\s+", " ", sig.group(1))[:200]) if sig else None
    start = m.end() - 1
    depth, i = 0, start
    while i < len(text):
        depth += (text[i] == "{") - (text[i] == "}")
        i += 1
        if depth == 0:
            break
    block = text[m.start():i]
    lines = block.splitlines()
    return "\n".join(lines[:45] + (["    // ... %d more lines" % (len(lines) - 45)] if len(lines) > 45 else []))


def shape(v, depth=0):
    if v is None:
        return "null"
    if isinstance(v, bool):
        return "boolean"
    if isinstance(v, (int, float)):
        return "number"
    if isinstance(v, str):
        return "string"
    if isinstance(v, list):
        return "[] (empty in sample)" if not v else f"array<{shape(v[0], depth + 1)}>"
    inner = ", ".join(f"{k}: {shape(x, depth + 1)}" for k, x in list(v.items())[:12]) if depth < 2 else "..."
    return "{" + inner + (", ..." if len(v) > 12 and depth < 2 else "") + "}"


def page_section(comp, sites, cap):
    path = PAGES / (comp + ".tsx")
    lines = [f"### `{comp}`", "", f"- Page file: `{rs.rel(path)}`" if path.exists() else "- Page file: **missing**"]
    for s in sites.get(comp, []):
        keys = ", ".join(f"`{k}`" for k in s["keys"]) if isinstance(s["keys"], list) else s["keys"]
        kind = "name passed as a string here" if s.get("helper") else ("client-only, `.without_ssr()`" if s["no_ssr"] else "SSR-eligible")
        lines.append(f"- Rendered at `{s['where']}` ({kind}); props: {keys or '(none)'}")
    if not sites.get(comp):
        lines.append("- Rendered by: no `inertia::render` call with this literal name (see cross-check).")
    for url, entry in cap:
        lines += ["", f"Live sample (`GET {url}`, demo admin, scratch DB):", "", "| prop | JSON shape in sample |", "|---|---|"]
        lines += [f"| `{k}` | `{shape(v)}` |" for k, v in entry["page"]["props"].items() if k not in SHARED]
    ts = ts_props(path.read_text()) if path.exists() else None
    if ts:
        lines += ["", "```ts", ts, "```"]
    return lines + [""]


SHARED = {"errors", "siteIdentity", "supervisor_name", "notifications", "copyrightYear", "name", "status", "auth", "head"}


def build_inertia_doc(capture_path):
    with open(capture_path) as fh:
        cap = json.load(fh)
    sites = rust_renders()
    files = sorted(str(p.relative_to(PAGES))[:-4] for p in PAGES.rglob("*.tsx"))
    helper_sites = literal_refs(files, sites)
    for comp, refs in helper_sites.items():
        sites[comp] = refs
    by_comp = defaultdict(list)
    for url, entry in cap["pages"].items():
        if "page" in entry:
            by_comp[entry["page"]["component"]].append((url, entry))
    sample = cap["pages"]["/erp"]["page"]
    probes = cap["probes"]
    head = ["# Inertia contract (Rust, tag `rust-final`)", "",
            "Generated by `scripts/migration/inertia_md.py` from `resources/js/pages/**`, every `inertia::render` call in `src/`, "
            "and live page objects captured by `scripts/migration/capture_inertia.py` against the scratch database.", "",
            "## Totals", "",
            f"- Page components (`resources/js/pages/**/*.tsx`): **{len(files)}**.",
            f"- Direct `inertia::render(\"...\")` call sites: **{sum(len(v) for k, v in sites.items() if k not in helper_sites)}** for **{len(sites) - len(helper_sites)}** component names; "
            f"{len(helper_sites)} more pages are rendered through helpers that receive the name as a string (listed per page).",
            f"- Components with a live sample: {len(by_comp)} (parameter-free GET routes only; pages behind `{{id}}` routes need seeded data and are described statically).",
            "- **Authority:** the TypeScript `Props` declarations in `resources/js/pages/**` and the Rust `inertia::render` sites are authoritative; the live samples come from a nearly empty database, so empty arrays and `null` in them are not reliable shapes.",
            f"- Components rendered but with no page file: {sorted(set(sites) - set(files)) or 'none'}.",
            f"- Pages with no reference to their name anywhere in `src/`: {sorted(set(files) - set(sites)) or 'none'}.", "",
            "## Page object envelope", "",
            "Every Inertia response (header `X-Inertia: true`) is JSON: `component`, `props`, `url`, `version` (empty string: no Vite manifest "
            "in the scratch run; production sends the manifest hash), `sharedProps` (names of the shared keys), and, once signed in, `encryptHistory`. "
            "`vary: X-Inertia`. A normal browser GET gets the HTML shell with the same object in `data-page`. Shape from the captured `/erp` page:", "",
            "```json", json.dumps({k: (v if k != "props" else "...") for k, v in sample.items()}, ensure_ascii=False, indent=1), "```", "",
            "## Shared props (`HandleInertiaRequests`, `src/http/middleware/handle_inertia_requests.rs:20-107`)", "",
            "Sent on every page. `errors` is the validation bag (below); `head` is the framework's head-tag array (`<title data-inertia=\"title\">`).", "",
            "| prop | source | JSON shape (signed-in admin on `/erp`) |", "|---|---|---|"]
    srcs = {"siteIdentity": "`{missing: [...]}` for site-identity administrators on `/erp*` and `/adm/*`, else `null`",
            "supervisor_name": "supervisor's name for supervised members on `/erp/crm/*`, else `null`",
            "notifications": "up to 10 unread `InAppNotification` rows (newest first) on `/erp*`, `/adm/*`; else `[]`",
            "copyrightYear": "current year in `America/Sao_Paulo`", "name": "`app.name` config (`APP_NAME`)",
            "status": "session key `status` set by `Redirect::to(..).with(\"status\", ..)` (about 178 call sites)",
            "auth": "`{user, permissions[], can_receive_follow_ups, is_administrator}`; `user` is `null` for guests; `permissions` are the profile's permission keys",
            "errors": "validation errors (see below); `{}` when none", "head": "framework, array of HTML strings"}
    for k, v in sample["props"].items():
        head.append(f"| `{k}` | {srcs.get(k, '')} | `{shape(v)}` |")
    fl = probes["flash_status"]
    head += ["", "`auth.user` shape, signed in (values omitted; `password` and other hidden columns are not serialized):", "", "```json", json.dumps({k: shape(v) for k, v in sample["props"]["auth"]["user"].items()}, indent=1), "```", "",
             "## Flash, validation and pagination", "",
             f"- **Flash message:** `Redirect::to(url).with(\"status\", \"text\")` stores session key `status`; the next page exposes it as shared prop `status` "
             f"(probe: `PATCH /adm/lead-distribution` answered **{fl['write_status']}** then `/adm/users` carried `status = \"{fl['status_prop']}\"`). "
             "Two call sites use the framework's `inertia::flash(key, value)` instead (`toast`, `intake_pending_items`), which the laravel-rust docs (`docs/inertia.md`, \"Flash data\") say is delivered in the page object's `flash` field rather than in props. No probe here observed it (neither call site is on a parameter-free GET).",
             f"- **Redirect codes observed:** `PATCH` answered `{fl['write_status']}` (Inertia needs 303 after PUT/PATCH/DELETE); a failed `POST /login` answered `{cap['login_failure']['status']}`.",
             "- **Validation, Inertia request:** the handler redirects back (302/303) and flashes `errors`; the next page has "
             f"`props.errors = {{field: \"first message\"}}` (a single string per field, not an array). Probe: `{json.dumps(probes['validation_inertia']['errors_prop'], ensure_ascii=False)}`.",
             f"- **Validation, JSON/API request** (`Accept: application/json`, no `X-Inertia`): `422` with `{json.dumps(probes['validation_json']['body'], ensure_ascii=False)}` "
             "(`errors` values are arrays). Messages from `invalid!(field => \"...\")` and `field_error(..)` are pt-BR; framework-generated ones (`required`, `email`) are English. Port decision needed (see README).",
             "- **CSRF failure:** `403` JSON `{\"message\": \"CSRF token mismatch.\"}` plus header `x-csrf-error: token-mismatch`. The token is read from the `XSRF-TOKEN` cookie "
             "(encrypted) echoed in `X-XSRF-TOKEN`.",
             f"- **Failed login:** `POST /login` -> {cap['login_failure']['status']} to `/login`, then `errors.email = \"{cap['login_failure']['followed']['props']['errors'].get('email')}\"`.",
             "- **Pagination:** see the pagination section at the end of this file (derived from the handlers and live samples).", "",
             "## Cross-check: Rust renders vs pages", ""]
    head += [f"- `{c}`: rendered at {', '.join('`' + s['where'] + '`' for s in sites[c])} but no `resources/js/pages/{c}.tsx`." for c in sorted(set(sites) - set(files))] or ["- Every rendered component has a page file."]
    head += [f"- `{c}`: page file exists but its name is not referenced in `src/`." for c in sorted(set(files) - set(sites))]
    body = ["", "## Pages", ""]
    for comp in files:
        body += page_section(comp, sites, by_comp.get(comp, []))
    return "\n".join(head + body + pagination_section(cap)) + "\n"


def pagination_section(cap):
    hits, full = [], []
    for url, entry in cap["pages"].items():
        for k, v in (entry.get("page", {}).get("props", {}) or {}).items():
            if isinstance(v, dict) and ({"current_page", "last_page", "per_page", "total", "links", "meta"} & set(v)):
                hits.append(f"- `{url}` prop `{k}`: `{shape(v)}`")
                if "current_page" in v and not full:
                    full = ["", f"Full paginator object (from `{url}` prop `{k}`): keys `{list(v)}`; "
                            f"`links[0]` = `{json.dumps(v['links'][0]) if v.get('links') else 'n/a'}`; `per_page` = {v.get('per_page')}.", ""]
    return ["", "## Pagination shapes", "",
            "Framework `paginate` objects found in the live samples:" if hits else "No framework paginator object appears in the live samples (demo data is small).", ""] + hits + full



def main(capture_path, out):
    Path(out).write_text(build_inertia_doc(capture_path))


main(sys.argv[1], sys.argv[2])
