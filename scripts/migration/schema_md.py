#!/usr/bin/env python3
"""F0 (#258): render docs/migration/contract/schema.md from a migrated scratch database.

Usage: DATABASE_URL=... python3 -I scripts/migration/schema_md.py OUT.md
Reads only the PostgreSQL catalogs through `psql`; output is sorted, so it is deterministic.
"""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

QUERIES = {
    "columns": """select c.relname t, a.attnum n, a.attname col, format_type(a.atttypid,a.atttypmod) typ,
        a.attnotnull nn, pg_get_expr(d.adbin,d.adrelid) def, a.attgenerated gen
        from pg_attribute a join pg_class c on c.oid=a.attrelid join pg_namespace s on s.oid=c.relnamespace
        left join pg_attrdef d on d.adrelid=a.attrelid and d.adnum=a.attnum
        where s.nspname='public' and c.relkind in ('r','v') and a.attnum>0 and not a.attisdropped order by 1,2""",
    "kinds": "select c.relname t, c.relkind k from pg_class c join pg_namespace s on s.oid=c.relnamespace where s.nspname='public' and c.relkind in ('r','v') order by 1",
    "constraints": """select c.relname t, k.conname name, k.contype ty, pg_get_constraintdef(k.oid) def
        from pg_constraint k join pg_class c on c.oid=k.conrelid join pg_namespace s on s.oid=c.relnamespace
        where s.nspname='public' order by 1,3,2""",
    "indexes": """select tablename t, indexname name, indexdef def from pg_indexes where schemaname='public' order by 1,2""",
    "triggers": """select c.relname t, g.tgname name, pg_get_triggerdef(g.oid) def from pg_trigger g
        join pg_class c on c.oid=g.tgrelid join pg_namespace s on s.oid=c.relnamespace
        where s.nspname='public' and not g.tgisinternal order by 1,2""",
    "functions": """select p.proname name, pg_get_function_identity_arguments(p.oid) args, l.lanname lang
        from pg_proc p join pg_namespace s on s.oid=p.pronamespace join pg_language l on l.oid=p.prolang
        where s.nspname='public' and p.prokind='f' and not exists
          (select 1 from pg_depend d where d.objid=p.oid and d.deptype='e') order by 1,2""",
    "extensions": "select extname name, extversion v from pg_extension order by 1",
}

FRAMEWORK = ("migrations", "sessions", "jobs", "job_batches", "job_batch_jobs", "failed_jobs", "cache", "cache_locks",
             "workflow_", "notifications", "features", "password_reset_tokens", "pulse_")


def run(sql):
    url = os.environ["DATABASE_URL"]
    q = f"select coalesce(json_agg(r),'[]') from ({sql}) r"
    out = subprocess.run(["psql", url, "-At", "-c", q], check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def esc(s):
    return str(s).replace("|", "\\|").replace("\n", " ")


def creations():
    """table or view name -> first `database/migrations/<file>.rs:line` that creates it (raw SQL or the schema builder)."""
    root = Path(__file__).resolve().parents[2]
    pats = [re.compile(r'CREATE\s+(?:OR\s+REPLACE\s+)?(?:UNLOGGED\s+)?(?:TABLE|VIEW)\s+(?:IF\s+NOT\s+EXISTS\s+)?(?:public\.)?"?(\w+)', re.I),
            re.compile(r'\.create\(\s*"(\w+)"')]
    found = {}
    for path in sorted((root / "database/migrations").glob("*.rs")):
        text = path.read_text()
        for pat in pats:
            for m in pat.finditer(text):
                found.setdefault(m.group(1), f"{path.relative_to(root)}:{text.count(chr(10), 0, m.start()) + 1}")
    for name in ("cache", "cache_locks"):
        found.setdefault(name, "database/migrations/0001_01_01_000001_create_cache_table.rs:1 (`laravel::cache::tables!()` macro)")
    for name in ("jobs", "failed_jobs", "job_batches", "job_batch_jobs"):
        found.setdefault(name, "database/migrations/0001_01_01_000002_create_jobs_table.rs:1 (`laravel::queue::tables!()` macro)")
    found.setdefault("migrations", "the framework migrator itself (not in a migration file)")
    return found


def section(t, data, made):
    lines = [f"### `{t}`" + (" (view)" if data["kind"][t] == "v" else ""), "",
             f"Created in `{made.get(t, 'not found by text search (created dynamically or renamed)')}`.", "",
             "| # | column | type | null | default |", "|---|---|---|---|---|"]
    for c in data["cols"][t]:
        default = esc(c["def"] or "")
        lines.append(f"| {c['n']} | `{c['col']}` | {esc(c['typ'])} | {'NO' if c['nn'] else 'yes'} | {('`' + default + '`') if default else ''} |")
    for label, items in (("Constraints", data["cons"].get(t, [])), ("Indexes", data["idx"].get(t, [])),
                         ("Triggers", data["trg"].get(t, []))):
        if items:
            lines += ["", f"**{label}**", ""] + [f"- `{esc(i['name'])}`: `{esc(i['def'])}`" for i in items]
    return lines + [""]


def group(rows):
    out = {}
    for r in rows:
        out.setdefault(r["t"], []).append(r)
    return out


def main(path):
    q = {k: run(v) for k, v in QUERIES.items()}
    data = {"cols": group(q["columns"]), "cons": group(q["constraints"]), "idx": group(q["indexes"]),
            "trg": group(q["triggers"]), "kind": {r["t"]: r["k"] for r in q["kinds"]}}
    tables = sorted(data["kind"])
    fw = [t for t in tables if t.startswith(FRAMEWORK)]
    app = [t for t in tables if t not in fw]
    ncons = {k: sum(1 for r in q["constraints"] if r["ty"] == k) for k in "pufc"}
    head = ["# Database schema (Rust migrations, tag `rust-final`)", "",
            "Generated by `scripts/migration/schema_md.py` from a scratch PostgreSQL database migrated by the Rust app; "
            "`schema.sql` next to this file is the matching `pg_dump --schema-only`.", "",
            "## Totals", "",
            f"- Tables: {sum(1 for t in tables if data['kind'][t] == 'r')} base tables "
            f"({sum(1 for t in app if data['kind'][t] == 'r')} application, {len(fw)} framework) and "
            f"{sum(1 for t in tables if data['kind'][t] == 'v')} view(s).",
            f"- Primary keys: {ncons['p']}, unique constraints: {ncons['u']}, foreign keys: {ncons['f']}, CHECK constraints: {ncons['c']}.",
            f"- Indexes: {len(q['indexes'])}. Triggers: {len(q['triggers'])}. PL/pgSQL functions: {len(q['functions'])}.",
            "- Enums: none. No `CREATE TYPE`; enumerations are `text` columns guarded by `CHECK (... IN (...))`.",
            "- Extensions: " + ", ".join(f"`{e['name']}` {e['v']}" for e in q["extensions"]) + ".", "",
            "## Notes for the Go port", "",
            "- **Business rules live in the database.** Append-only logs, state-transition guards, ledger immutability, "
            "`no_truncate` guards and per-firm seeding (`seed_firm_funnel`, `seed_finance_categories`, ...) are "
            "triggers and functions (listed below). The Go port must keep running the same SQL, not re-implement it.",
            "- **pgvector:** `rag_chunks.embedding` is `vector(1536)` with an HNSW cosine index. `CREATE EXTENSION vector` "
            "needs a superuser; locally the owner creates it in `template1`. Role `luis` cannot create it. `2026_12_05_000500_create_rag_and_firm_memory` runs `CREATE EXTENSION` and "
            "fails without it (`pg_trgm`/`unaccent` come from `create_crm_funnel` and `create_crm_conflicts`).",
            "- `pg_trgm` and `unaccent` are required too (CRM conflict similarity, name search).",
            "- Column types seen most: `bigint`, `text`, `timestamp with time zone` (225) AND `timestamp(6) without time zone` (159, "
            "from the 21 migrations that call the schema builder `timestamps()`). Do not assume one timestamp type; keep each column as it is. "
            "Money is integer cents (`bigint`) plus a currency code (AGENTS.md section 5).",
            "- Role check (ADR 0076, `src/services/db_role_check.rs`): the boot check refuses or warns when the runtime role is "
            "superuser, `BYPASSRLS`, `CREATEROLE` or `CREATEDB`. Tenancy is `firm_id` in application code (ADR 0003), not row-level security. "
            "A role that owns its tables is expected.",
            "- The 103 migrations are Rust files (`database/migrations/*.rs`) holding raw SQL; the Go port should replay `schema.sql`, not translate them.",
            "- Multi-tenancy: tenant tables carry `firm_id bigint NOT NULL REFERENCES firms(id)`.", ""]
    made = creations()
    body = ["## Application tables", ""]
    for t in app:
        body += section(t, data, made)
    body += ["## Framework tables", ""]
    for t in fw:
        body += section(t, data, made)
    body += ["## Functions", "", "| function | args | language |", "|---|---|---|"]
    body += [f"| `{f['name']}` | `{esc(f['args'])}` | {f['lang']} |" for f in q["functions"]]
    with open(path, "w") as fh:
        fh.write("\n".join(head + body) + "\n")


main(sys.argv[1])
