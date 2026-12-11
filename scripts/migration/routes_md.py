#!/usr/bin/env python3
"""F0 (#258): render docs/migration/contract/routes.md from `app route:list --json` plus static source scanning.

Usage: python3 scripts/migration/routes_md.py ROUTES.json OUT.md
Method, path, handler and middleware come from the framework route table (authoritative). Registration site,
policy/permission, Inertia component and `.without_ssr()` come from scanning the handler source (one helper hop
inside the same file); anything not found is printed as `-`/`unresolved`, never guessed.
"""
import json
import re
import sys
from collections import Counter
from pathlib import Path

import policies
import rustscan as rs

HANDLERS = rs.ROOT / "src/http/handlers"
GLOBAL_MW = {"EncryptCookies", "StartSession", "PreventRequestForgery", "HandleInertiaRequests", "ensure_active_membership"}
ROUTE_RE = re.compile(r'\.(get|post|put|patch|delete)\(\s*(?:"([^"]+)"|([A-Z][A-Z0-9_]+))\s*,\s*([\w:]+|\|[^|]*\|)')
AUTH_RE = re.compile(r"\.authorize\(\s*([A-Z]\w*Policy::\w+)")
PERM_RE = re.compile(r'(?:require_permission|user_has_permission|has_permission)\(\s*(?:[^,"()]+,\s*)*"([^"]+)"')
RENDER_RE = re.compile(r'inertia::render\(\s*"([^"]+)"')
AREAS = [("/portal", "Client portal"), ("/webhooks", "Provider webhooks"), ("/erp/crm", "ERP CRM"),
         ("/erp/juridico", "ERP Law (Jurídico)"), ("/erp/adm", "ERP ADM"), ("/erp", "ERP shared (dashboard, agenda, financeiro, horas, relatórios)"), ("/adm", "ADM"),
         ("/seguranca", "Account security"), ("/login", "Auth"), ("/logout", "Auth"), ("/convites", "Invites")]


def consts():
    out = {}
    for path in (rs.ROOT / "src").rglob("*.rs"):
        for m in re.finditer(r'const\s+([A-Z][A-Z0-9_]+)\s*:\s*&str\s*=\s*"([^"]+)"', path.read_text()):
            out[m.group(1)] = m.group(2)
    return out


def registrations(const_map):
    found = []
    for path in sorted((rs.ROOT / "src").rglob("*.rs")):
        text = path.read_text()
        local = {m.group(1): m.group(2) for m in re.finditer(r'const\s+([A-Z][A-Z0-9_]+)\s*:\s*&str\s*=\s*"([^"]+)"', text)}
        for m in ROUTE_RE.finditer(text):
            line = rs.line_of(text, m.start())
            if text.splitlines()[line - 1].lstrip().startswith("//"):
                continue
            uri = m.group(2) or local.get(m.group(3)) or const_map.get(m.group(3))
            found.append({"method": m.group(1).upper(), "uri": uri, "handler": "||" if m.group(4) in ("async", "move") else m.group(4).split("::")[-1],
                          "full": m.group(4), "where": f"{rs.rel(path)}:{line}",
                          "snippet": text[m.start():text.find(";", m.start())]})
    return found


def match_registration(route, regs):
    method = next(m for m in route["methods"] if m != "HEAD") if route["methods"] != ["HEAD"] else "GET"
    tail = route["handler"].split("::")[-1]
    closure = tail == "{{closure}}"
    same = [r for r in regs if r["method"] == method and (r["handler"].startswith("|") if closure else r["handler"] == tail)]
    hits = [r for r in same if r["uri"] and route["uri"].endswith(r["uri"].rstrip("/") if r["uri"] != "/" else "/")]
    hits.sort(key=lambda r: -len(r["uri"]))
    if not hits and not closure:
        hits = [r for r in same if "::" in r["full"] and route["handler"].endswith(r["full"])]
        hits = hits if len(hits) == 1 else (same if len(same) == 1 else [])
    return hits[0] if hits else None


def handler_file(handler):
    parts = handler.split("::")
    if parts[:3] != ["app", "http", "handlers"] or len(parts) < 5:
        return None, None
    mods, name = parts[3:-1], parts[-1]
    for cand in (HANDLERS.joinpath(*mods).with_suffix(".rs"), HANDLERS.joinpath(*mods, "mod.rs")):
        if cand.exists():
            return cand, name
    return None, name


def analyze_body(text, masked, body):
    info = {"policies": AUTH_RE.findall(body), "perms": PERM_RE.findall(body), "renders": [], "via": []}
    for m in RENDER_RE.finditer(body):
        close = rs.find_block(rs.mask(body), body.rfind("(", 0, m.end()))
        info["renders"].append((m.group(1), ".without_ssr()" in body[close:close + 40]))
    info["json"] = bool(re.search(r"\bJson\(|json_response", body))
    info["redirect"] = bool(re.search(r"Redirect::|\.back\(|redirect", body))
    info["other"] = bool(re.search(r"\.download|Response::|into_response|attachment|stream|text/csv|\.csv", body))
    return info


GUARD_RE = re.compile(r"\b((?:require|authorized|ensure|authorize|check|assert)_\w+)\s*\(")
PERM_KEYS = policies.permission_keys()


def guard_info(name, text, masked, path, consts_local):
    sub = rs.find_fn(text, masked, name)
    if not sub:
        return None
    body = sub[1]
    keys = {k for k in re.findall(r'"([a-z_.]+)"', body) if k in PERM_KEYS}
    keys |= {consts_local[c] for c in re.findall(r"\b([A-Z][A-Z0-9_]+)\b", body) if consts_local.get(c) in PERM_KEYS}
    note = ["Administrator profile"] if re.search(r"Administrator|is_admin|is_administrator", body) else []
    return {"name": name, "where": f"{rs.rel(path)}:{sub[0]}", "keys": sorted(keys), "note": note}


def find_guards(body, text, masked, path):
    local = {m.group(1): m.group(2) for m in re.finditer(r'const\s+([A-Z][A-Z0-9_]+)\s*:\s*&str\s*=\s*"([^"]+)"', text)}
    out = []
    for name in dict.fromkeys(GUARD_RE.findall(rs.mask(body))):
        g = guard_info(name, text, masked, path, local)
        if g and g["name"] != "authorize":
            out.append(g)
    return out


def analyze_handler(handler):
    path, name = handler_file(handler)
    if not path:
        return None
    text = path.read_text()
    masked = rs.mask(text)
    found = rs.find_fn(text, masked, name)
    if not found:
        return {"where": f"{rs.rel(path)}:?", "unresolved": True}
    line, body, _ = found
    info = analyze_body(text, masked, body)
    ret = re.search(r"->\s*([^{]+?)\s*(?:where\b|\{)", body[:600], re.S)
    info["ret"] = re.sub(r"\s+", " ", ret.group(1)).replace("laravel::Result<", "").rstrip(">") if ret else ""
    info["where"] = f"{rs.rel(path)}:{line}"
    info["guards"] = find_guards(body, text, masked, path)
    if not (info["policies"] or info["perms"] or info["guards"]):
        info = add_helper_hop(info, text, masked, body, name, path)
    return info


def add_helper_hop(info, text, masked, body, name, path):
    for callee in dict.fromkeys(re.findall(r"\b([a-z_][a-z0-9_]*)\s*\(", rs.mask(body)[len(name) + 3:])):
        if callee == name or callee in ("authorize", "render", "from", "into", "ok", "some"):
            continue
        sub = rs.find_fn(text, masked, callee)
        if not sub:
            continue
        sinfo = analyze_body(text, masked, sub[1])
        sinfo["guards"] = find_guards(sub[1], text, masked, path)
        if sinfo["policies"] or sinfo["perms"] or sinfo["guards"]:
            info["guards"] = info.get("guards", []) + sinfo["guards"]
            info["policies"] += sinfo["policies"]
            info["perms"] += sinfo["perms"]
            info["via"].append(f"{callee} ({rs.rel(path)}:{sub[0]})")
        if not info["renders"] and sinfo["renders"]:
            info["renders"] = sinfo["renders"]
    return info


def short_mw(mw):
    names = [m.split("::")[-1] for m in mw]
    names = [n for n in names if n not in GLOBAL_MW]
    return [{"Authenticate": "auth", "RedirectIfAuthenticated": "guest"}.get(n, n) for n in names]


def area(uri):
    for prefix, label in AREAS:
        if uri == prefix or uri.startswith(prefix + "/"):
            return label
    return "Public site and system"


FRAMEWORK = {"/broadcasting/auth": "laravel broadcasting auth", "/_workflow/resume": "laravel workflow resume",
             "/api/{fallback}": "framework 404", "/{fallback}": "framework 404 (route.fallback, src/routes/web.rs)"}


def describe_closure(route, reg):
    if reg is None:
        return "-", "-", FRAMEWORK.get(route["uri"], "framework"), "-"
    snippet = reg["snippet"]
    if route["uri"] == "/api/version":
        return reg["where"], "-", "JSON `{laravel: VERSION}`", "-"
    if "module_placeholder" in snippet:
        return reg["where"], "-", "Inertia `Erp/ModulePlaceholder`", "without_ssr"
    redirect = re.search(r'Redirect::to\("([^"]+)"\)', snippet)
    if redirect:
        return reg["where"], "-", f"redirect `{redirect.group(1)}`", "-"
    return reg["where"], "-", FRAMEWORK.get(route["uri"], "framework"), "-"


def describe(route, info, table, reg):
    if info is None:
        return describe_closure(route, reg)
    if info.get("unresolved"):
        return info["where"], "unresolved", "-", "-"
    pol = []
    for p in dict.fromkeys(info["policies"]):
        keys = sorted(policies.resolve(table, p))
        where = table.get(p, {}).get("where", "?")
        pol.append(f"`{p}` ({where})" + (f" -> {', '.join('`' + k + '`' for k in keys)}" if keys else ""))
    pol += [f"perm `{k}`" for k in dict.fromkeys(info["perms"])]
    for g in info.get("guards", []):
        extra = [f"`{k}`" for k in g["keys"]] + g["note"]
        pol.append(f"guard `{g['name']}` ({g['where']})" + (f" -> {', '.join(extra)}" if extra else ""))
    auth = "; ".join(pol) + (f" via {', '.join(info['via'])}" if info["via"] and pol else "")
    resp = [f"Inertia `{c}`" + ("" if ssr else " (SSR)") for c, ssr in dict.fromkeys(info["renders"])]
    ssr = ", ".join("without_ssr" if s else "SSR" for _, s in dict.fromkeys(info["renders"])) or "-"
    for flag, label in (("json", "JSON"), ("redirect", "redirect"), ("other", "file/other")):
        if info[flag]:
            resp.append(label)
    if not resp and info.get("ret"):
        resp.append("Inertia page (component chosen in a helper outside the handler)" if info["ret"] == "Page" else f"returns `{info['ret']}`")
    return info["where"], auth or "-", ", ".join(resp) or "-", ssr


def row(i, route, reg, desc):
    methods = "/".join(m for m in route["methods"] if m != "HEAD") or "HEAD"
    mw = ", ".join(short_mw(route["middleware"])) or "-"
    where, auth, resp, ssr = desc
    return f"| {i} | {methods} | `{route['uri']}` | {mw} | `{where}` | `{reg}` | {auth} | {resp} | {ssr} |"


def classify_routes(routes):
    """Walk the route table once: per-area table rows, the unchecked-route list and the counters."""
    const_map, table = consts(), policies.load()
    regs = registrations(const_map)
    sections, stats, unchecked = {}, Counter(), []
    for i, route in enumerate(routes, 1):
        reg = match_registration(route, regs)
        desc = describe(route, analyze_handler(route["handler"]), table, reg)
        where = reg["where"] if reg else "-"
        stats["no_registration"] += reg is None
        undetected = desc[1] == "-" and "auth" in short_mw(route["middleware"])
        stats["no_auth_detected"] += undetected
        if undetected:
            unchecked.append(f"- #{i} {'/'.join(m for m in route['methods'] if m != 'HEAD')} `{route['uri']}` -> `{desc[0]}`")
        stats["inertia"] += "Inertia" in desc[2]
        sections.setdefault(area(route["uri"]), []).append(row(i, route, where, desc))
    return sections, stats, unchecked


def build_header(routes, stats):
    return ["# Route table (Rust, tag `rust-final`)", "",
            f"Generated by `scripts/migration/routes_md.py` from `routes.json` (`app route:list --json`). **{len(routes)} routes.**", "",
            f"- Authenticated (`auth` middleware): {sum('auth' in short_mw(r['middleware']) for r in routes)}; guest-only: "
            f"{sum('guest' in short_mw(r['middleware']) for r in routes)}.",
            f"- Routes rendering an Inertia component (found in the handler or one same-file helper): {stats['inertia']}.",
            f"- Authenticated routes where no `authorize`/permission call was found in the handler or its helper: "
            f"{stats['no_auth_detected']} (see \"Reading this file\").", f"- Routes whose registration line was not matched: {stats['no_registration']}.", "",
            "## Reading this file", "",
            "- **Global stack** on every web route (hidden from the Middleware column): `EncryptCookies`, `StartSession`, "
            "`PreventRequestForgery` (CSRF, `X-XSRF-TOKEN`), `HandleInertiaRequests` (shared props, `inertia.md`) and "
            "`ensure_active_membership` (`src/http/middleware/active_membership.rs`). App-wide layers in `src/app.rs:48-61`: "
            "`cache_build_assets`, response compression, and the CSRF exemptions listed below.",
            "- CSRF exempt paths (`src/app.rs:52-61`): `/erp/juridico/documentos`, `/erp/juridico/prazos/*/protocolo`, "
            "`/adm/site-identity/*/theme/logo`, `/adm/site-identity/*/theme/favicon`, `/adm/lgpd/governanca/ripd`, "
            "`/portal/solicitacoes/*/upload`, `/webhooks/whatsapp`, `/webhooks/assinaturas/zapsign`. Upload routes use `secure_upload_csrf` instead.",
            "- Method column omits `HEAD` (the framework adds it to every GET). `/up` is the health route registered by `routing.health(\"/up\")`; "
            "it is not in the table. The final `route.fallback` answers 404 for unknown paths.",
            "- `auth` = `laravel::auth::Authenticate`; `guest` = `RedirectIfAuthenticated`. Public routes have neither.",
            "- **Handler** is `file:line` of the handler `fn`; **Reg.** is the line that registers the route. `-` = not found statically.",
            "- **Policy / permission** lists each `user.authorize(Policy::method, ...)` call in the handler body (or one helper in the same file), "
            "with the policy method's `file:line` and the seeded permission keys it requires (following delegated policies up to 4 levels). "
            "A policy with no key is not a pure permission check (supervision, case membership, sealed-case rules...); read the policy. "
            "Authorization hidden deeper than one helper, or in extractors/middleware, shows `-`: those are the open items for the port.",
            "- Cross-tenant and forbidden resources return a uniform 404 (AGENTS.md section 10); `tenancy_and_rbac.rs` documents the matrix.",
            "- Inertia pages render with `.without_ssr()` everywhere except the public `Site/*` pages (`INERTIA_SSR=true` server-renders only those).", ""]


def build_routes_doc(routes):
    """The whole routes.md text for the given `route:list --json` rows."""
    sections, stats, unchecked = classify_routes(routes)
    body = []
    for label in [a for _, a in AREAS] + ["Public site and system"]:
        rows = sections.pop(label, None)
        if rows and f"## {label} (" not in "".join(body):
            body += [f"## {label} ({len(rows)})", "",
                     "| # | Method | Path | Middleware | Handler | Reg. | Policy / permission | Response | SSR |",
                     "|---|---|---|---|---|---|---|---|---|"] + rows + [""]
    tail = ["## Authenticated routes with no check found by the scanner", "",
            "Only `Authenticate` (any signed-in member) is certain here. The handler may check ownership in a helper "
            "(`find_*`, SQL scoping) or need no permission (own account, own notification). Read these before porting.", ""] + unchecked
    return "\n".join(build_header(routes, stats) + body + tail) + "\n"


def main(src, out):
    with open(src) as fh:
        routes = json.load(fh)
    Path(out).write_text(build_routes_doc(routes))


main(sys.argv[1], sys.argv[2])
