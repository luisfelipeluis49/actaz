#!/usr/bin/env python3
"""F0 (#258): one row per Rust test, written to docs/migration/contract/test-map.md.

Usage: python3 scripts/migration/test_map.py OUT.md [CARGO_LIST.txt] [--force]
Not part of regenerate.sh: once the Go target column is filled the file is hand-owned, so an existing OUT.md is only overwritten with --force.
Finds every `#[laravel::test]`, `#[test]` and `#[tokio::test]` function under tests/, src/ and database/.
Module comes from the explicit MODULES table below (an unmapped file is an error, so nothing is silently lost).
Kind is read from the assertions in the body, priority RBAC 403 > IDOR > 422 > contract > domain; `also` lists the
other kinds the body matches. The optional CARGO_LIST.txt (`cargo test -- --list` output) is compared with the count.
"""
import re
import sys
from collections import Counter
from pathlib import Path

import rustscan as rs

ATTR = re.compile(r"^[ \t]*#\[(laravel::test|test|tokio::test)\b[^\]]*\]", re.M)

MODULES = {
    "SITE": ["tests/site.rs", "tests/site_identity.rs", "tests/site_seo.rs", "tests/site_theme.rs", "src/http/handlers/site.rs",
             "src/services/site_theme.rs"],
    "CRM": ["tests/channel_capture.rs", "tests/client_portal.rs", "tests/contact_consent_migration.rs", "tests/contact_key_rotation.rs",
            "tests/crm_", "tests/follow_ups.rs", "src/services/crm_conflicts/"],
    "AGENDA": ["tests/agenda.rs"],
    "LAW-CASES": ["tests/calculators.rs", "tests/court_credentials.rs", "tests/jurimetrics.rs", "tests/legal_cases.rs",
                  "tests/sealed_cases.rs", "tests/strict_secrecy.rs", "tests/stagnation_", "src/services/calculators/",
                  "src/services/jurimetrics.rs", "src/support/cnj.rs"],
    "LAW-DEADLINES": ["tests/court_calendar", "tests/deadline", "tests/hearings.rs", "tests/stall_periods.rs",
                      "tests/tjsp_calendar_import.rs", "src/models/deadline_workflow.rs", "src/services/stall_periods.rs",
                      "src/support/civil_periods.rs"],
    "LAW-PUBS": ["tests/caderno_reconciliation.rs", "tests/djen_source.rs", "tests/domicilio.rs", "tests/process_monitoring.rs",
                 "tests/publication", "tests/sealed_publications.rs", "tests/tribunal_freshness.rs", "src/jobs/import_publications.rs",
                 "src/services/domicilio/", "src/services/process_monitoring/", "src/services/publications/", "src/support/tribunals.rs"],
    "ADM-FINANCE": ["tests/finance_books.rs", "tests/finance_cashflow.rs", "tests/finance_client_funds.rs", "tests/finance_core.rs",
                    "tests/finance_expenses.rs", "tests/finance_payables.rs", "tests/finance_reason_migration.rs",
                    "tests/finance_reconciliation.rs", "tests/reports.rs", "tests/taxes.rs"],
    "ADM-BILLING": ["tests/finance_charges.rs", "tests/finance_invoicing.rs", "tests/timesheets.rs", "src/services/invoicing.rs",
                    "src/services/timesheets.rs"],
    "ADM-FEES": ["tests/finance_case_fees.rs"],
    "DOCS": ["tests/document_obligations.rs", "tests/document_templates.rs", "tests/document_validation.rs", "tests/ged_lifecycle.rs",
             "tests/signatures.rs", "tests/vault.rs", "src/http/handlers/law/vault.rs", "src/http/handlers/signature_webhooks.rs",
             "src/services/document_templates/", "src/services/document_validation.rs", "src/services/signing/"],
    "AGENTS": ["tests/agent_", "tests/connectors.rs", "tests/llm_", "tests/multimodal_input.rs", "tests/pii_", "tests/rag_memory.rs",
               "tests/whatsapp_assistant.rs", "src/services/rag/"],
    "PLATFORM": ["tests/api.rs", "tests/column_encryption_binding.rs", "tests/confidentiality_lgpd.rs", "tests/db_role_check.rs",
                 "tests/erasure.rs", "tests/lgpd_requests.rs", "tests/oab_registrations.rs", "tests/retention.rs",
                 "tests/tenancy_and_rbac.rs", "tests/user_lifecycle.rs", "src/config/", "src/http/middleware/",
                 "src/services/db_role_check.rs", "src/services/retention.rs", "src/support/br_", "src/support/money.rs",
                 "src/support/oab.rs"],
}
KINDS = [("RBAC 403", r"assert_forbidden|assert_status\(\s*(?:StatusCode::FORBIDDEN|403)"),
         ("IDOR", r"assert_not_found|assert_status\(\s*(?:StatusCode::NOT_FOUND|404)"),
         ("422", r"assert_invalid|assert_unprocessable|assert_redirect_back_with_errors|assert_status\(\s*(?:StatusCode::UNPROCESSABLE_ENTITY|422)"),
         ("contract", r"assert_inertia|assert_json|assert_header|assert_download|assert_redirect_to|assert_see")]
HTTP = re.compile(r"\.(?:get|post|put|patch|delete)\(|assert_(?:ok|status|redirect|inertia)")


def module_of(rel):
    for module, prefixes in MODULES.items():
        if any(rel.startswith(p) for p in prefixes):
            return module
    raise SystemExit(f"unmapped test file: {rel} (add it to MODULES in test_map.py)")


def classify(body):
    hits = [name for name, rx in KINDS if re.search(rx, body)]
    if not hits:
        return ("contract", []) if HTTP.search(body) else ("domain", [])
    return hits[0], hits[1:]


def scan(path):
    text = path.read_text()
    masked = rs.mask(text)
    rel = rs.rel(path)
    rows = []
    for m in ATTR.finditer(masked):
        fn = re.compile(r"(?:pub\s+)?(?:async\s+)?fn\s+(\w+)").search(masked, m.end())
        brace = masked.find("{", fn.end())
        body = text[fn.start():rs.find_block(masked, brace)]
        kind, also = classify(body)
        attr = re.match(r"[ \t]*#\[([\w:]+)", m.group(0)).group(1)
        rows.append({"file": rel, "line": rs.line_of(text, fn.start()), "name": fn.group(1), "attr": attr,
                     "module": module_of(rel), "kind": kind, "also": also})
    return rows


def build_test_map(list_path=None):
    rows = []
    for sub in ("tests", "src", "database"):
        for path in sorted((rs.ROOT / sub).rglob("*.rs")):
            rows += scan(path)
    rows.sort(key=lambda r: (r["file"], r["line"]))
    by_mod, by_kind, by_attr = Counter(r["module"] for r in rows), Counter(r["kind"] for r in rows), Counter(r["attr"] for r in rows)
    listed = ""
    if list_path:
        lines = [x for x in Path(list_path).read_text().splitlines() if x.endswith(": test")]
        docs = sum(1 for x in lines if " (line " in x)
        n = len(lines) - docs
        listed = (f"- Cross-check: `cargo test -- --list` reports {len(lines)} tests, of which {docs} is a doc-test; the other **{n}** "
                  f"{'equal' if n == len(rows) else 'DIFFER FROM'} the **{len(rows)}** found by this scanner.\n")
    head = ["# Rust test to Go test map (tag `rust-final`)", "",
            "Generated by `scripts/migration/test_map.py`. One row per `#[laravel::test]`, `#[test]` or `#[tokio::test]` function; "
            "the **Go target** column is blank on purpose: each port wave fills it with the Go test that replaces the row.", "",
            "## Totals", "", f"- **{len(rows)} tests** in {len({r['file'] for r in rows})} files.", listed.rstrip(),
            "- By attribute: " + ", ".join(f"`#[{a}]` {n}" for a, n in sorted(by_attr.items())) + ".",
            "- Node tests (`tests/*.test.mjs`, 6 files) are frontend logic tests and are not in this table.", "",
            "| module | tests |", "|---|---|"] + [f"| {m} | {by_mod[m]} |" for m in MODULES] + ["",
            "| kind | tests | meaning |", "|---|---|---|"] + [f"| {k} | {by_kind[k]} | {d} |" for k, d in (
                ("RBAC 403", "asserts a 403 / `assert_forbidden`"), ("IDOR", "asserts a 404 / `assert_not_found` (cross-tenant uniform 404)"),
                ("422", "asserts validation failure"), ("contract", "HTTP test asserting Inertia props, JSON, headers or redirects"),
                ("domain", "no HTTP: engines, services, migrations, helpers"))] + ["",
            "Kind uses the first match of RBAC 403, IDOR, 422, contract; `also` lists the other kinds in the body. "
            "A test with 403 and 404 assertions is counted once, as RBAC 403.", "",
            "| file | line | test | module | kind | also | Go target |", "|---|---|---|---|---|---|---|"]
    body = [f"| `{r['file']}` | {r['line']} | `{r['name']}` | {r['module']} | {r['kind']} | {', '.join(r['also'])} | |" for r in rows]
    print(len(rows), dict(by_mod), dict(by_kind))
    return "\n".join(head + body) + "\n"


def main(out, list_path=None):
    Path(out).write_text(build_test_map(list_path))


args = [a for a in sys.argv[1:] if a != "--force"]
if Path(args[0]).exists() and "--force" not in sys.argv:
    raise SystemExit(f"{args[0]} exists and is hand-owned (Go target column); pass --force to overwrite it")
main(*args[:2])
