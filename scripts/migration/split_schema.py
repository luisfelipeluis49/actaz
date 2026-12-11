#!/usr/bin/env python3
"""F3 (#258): split the F0 schema snapshot into domain migrations.

Usage: python3 scripts/migration/split_schema.py [schema.sql] [out_dir]

Reads docs/migration/contract/schema.sql (a `pg_dump --schema-only`), cuts it into
its per-object blocks, assigns every block to a domain migration and writes one
`.sql` file per migration into database/migrations/sql/. Statement text is copied
byte for byte; only the file a block lands in changes.

Placement rules:
  * extensions and functions get their own first two migrations;
  * a table's sequences, defaults, constraints, indexes and triggers go with the table;
  * a foreign key goes with the later of the two migrations it connects, so its
    target table and primary key already exist;
  * the view goes with the migration that holds its tables;
  * the eight framework tables are NOT written here: the platform migration calls
    the framework helpers (see docs/migration/schema-diff.md).

An unknown table or foreign-key target raises ValueError naming it. CI reruns this
script and fails on any change under database/migrations/sql.
"""
import re
import sys
from pathlib import Path
from typing import Optional

ROOT = Path(__file__).resolve().parents[2]
FRAMEWORK = {"cache", "cache_locks", "failed_jobs", "job_batch_jobs", "job_batches", "jobs", "migrations", "sessions"}

# (migration name, header comment). Tables are listed in DOMAINS below.
MIGRATIONS = [
    ("2026_12_12_000100_create_extensions", "Extensions: pg_trgm, unaccent, vector."),
    ("2026_12_12_000200_create_functions", "All 112 PL/pgSQL functions (trigger bodies and helpers)."),
    ("2026_12_12_000300_create_core_tables", "Core: firms, users, profiles, permissions, activity log, security basics."),
    ("2026_12_12_000400_create_crm_tables", "CRM: contacts, consents, funnel, proposals, conflicts, follow-ups, intake."),
    ("2026_12_12_000500_create_agenda_tables", "Agenda: tasks and appointments."),
    ("2026_12_12_000600_create_law_tables", "Law: cases, deadlines, courts and calendars, publications, hearings, monitoring."),
    ("2026_12_12_000700_create_adm_finance_tables", "ADM finance: ledger, titles, invoices, bank reconciliation, charges, collection."),
    ("2026_12_12_000800_create_adm_fees_tables", "ADM fees: case fees, expenses, timesheets, client funds, taxes."),
    ("2026_12_12_000900_create_documents_tables", "Documents: vault, GED lifecycle, validation, templates, obligations, signatures."),
    ("2026_12_12_001000_create_agents_tables", "Agents: runtime, audit trail, RAG, firm memory, AI usage."),
    ("2026_12_12_001100_create_platform_tables", "Platform: connectors, WhatsApp, client portal, LGPD and security governance, site themes."),
]
EXTENSIONS, FUNCTIONS = MIGRATIONS[0][0], MIGRATIONS[1][0]
DOMAINS = {
    MIGRATIONS[2][0]: "firms users profiles permissions profile_permission firm_user firm_user_practice_areas "
                      "activity_log access_reviews sod_overrides user_two_factor login_attempts member_oab_registrations",
    MIGRATIONS[3][0]: "contacts contact_consents contact_interactions funnel_stages opportunities opportunity_opposing_parties "
                      "follow_ups intake_checklist_items intake_checklist_templates intake_checklists proposals proposal_templates "
                      "seccional_fee_minimums conflict_clearances crm_conflict_records crm_funnel_aggregates "
                      "channel_capture_entries channel_capture_hourly_caps",
    MIGRATIONS[4][0]: "tasks appointments",
    MIGRATIONS[5][0]: "legal_cases case_members sealed_case_views deadlines deadline_reviews courts court_units court_calendar_years "
                      "calendar_entries court_credentials djen_tribunals caderno_runs publications publication_deadlines "
                      "publication_import_runs publication_reviews publication_revisions hearings expert_examinations filing_proofs "
                      "stagnation_alerts stagnation_rules domicilio_clients domicilio_communications domicilio_credentials "
                      "domicilio_openings domicilio_representatives process_monitors process_movements",
    MIGRATIONS[6][0]: "finance_accounts finance_budget_lines finance_budgets finance_categories finance_charge_settlements "
                      "finance_charges finance_contact_documents finance_entries finance_entry_links finance_title_charges "
                      "finance_title_links finance_title_settlements finance_titles finance_account_balances invoice_items invoices "
                      "bank_reconciliation_matches bank_statement_imports bank_statement_lines payment_event_tasks "
                      "payment_provider_connections payment_secret_reveals payment_webhook_inbox collection_outbox "
                      "collection_reminders economic_indices",
    MIGRATIONS[7][0]: "case_billing_configs case_rate_overrides case_expense_opponent_reimbursements case_expense_payment_links "
                      "case_expense_receipt_deletion_outbox case_expense_receipts case_expense_settlement_allocations "
                      "case_expense_title_links case_expenses case_fee_agreements case_fee_destaque_requests case_fee_distributions "
                      "case_fee_event_titles case_fee_event_transitions case_fee_events case_fee_reciprocal_obligations "
                      "sucumbencia_split_agreements client_fund_bank_details client_fund_critical_tasks client_fund_receipt_reversals "
                      "client_fund_receipts client_fund_statement_counters client_fund_statement_expenses "
                      "client_fund_statement_fee_settlements client_fund_statement_items client_fund_statement_reversals "
                      "client_fund_statements fee_retention_authorizations rate_bands time_entries firm_tax_profiles "
                      "tax_period_confirmations",
    MIGRATIONS[8][0]: "vault_access_logs vault_disposal_request_items vault_disposal_requests vault_disposal_terms "
                      "vault_document_lifecycle_logs vault_document_versions vault_documents vault_retention_policies "
                      "document_clause_versions document_clauses document_generations document_obligation_alerts "
                      "document_obligation_events document_obligations document_requirements document_template_publications "
                      "document_template_versions document_templates document_validation_results signature_events "
                      "signature_requests signature_signers",
    MIGRATIONS[9][0]: "agent_messages agent_plan_revisions agent_proposals agent_run_attachments agent_runs agent_sessions "
                      "agent_subtasks agent_tool_call_cases agent_tool_call_sources agent_tool_calls ai_usage_events rag_chunks "
                      "firm_memories",
    MIGRATIONS[10][0]: "connector_audit_logs connector_connections connector_oauth_states whatsapp_connections "
                       "whatsapp_hourly_turn_caps whatsapp_messages whatsapp_threads whatsapp_webhook_events portal_accesses "
                       "portal_audit_logs portal_login_tokens portal_sessions break_glass_requests confidential_access_logs "
                       "data_subject_request_events data_subject_requests export_logs firm_security_policies in_app_notifications "
                       "lgpd_governance_records security_incident_events security_incidents firm_site_themes",
}
RANK = {name: i for i, (name, _) in enumerate(MIGRATIONS)}
TABLE_DOMAIN = {t: m for m, tables in DOMAINS.items() for t in tables.split()}

BLOCK = re.compile(r"^--\n-- Name: (?P<name>.*?); Type: (?P<kind>[A-Z ]+); Schema: [^\n]*\n--\n\n(?P<body>.*?)(?=^--\n-- (?:Name:|PostgreSQL database dump complete))",
                   re.M | re.S)


def owner_table(kind: str, name: str, body: str, seq_owner: dict[str, str]) -> str:
    if kind in ("TABLE", "VIEW"):
        return name
    if kind == "SEQUENCE":
        m = re.match(r"ALTER TABLE public\.(\w+) ALTER COLUMN", body)
        return m.group(1) if m else seq_owner[name]
    if kind == "SEQUENCE OWNED BY":
        return re.search(r"OWNED BY public\.(\w+)\.", body).group(1)
    if kind in ("DEFAULT", "CONSTRAINT", "FK CONSTRAINT"):
        return re.search(r"ALTER TABLE (?:ONLY )?public\.(\w+)", body).group(1)
    if kind in ("INDEX", "TRIGGER"):
        return re.search(r" ON public\.(\w+)", body).group(1)
    raise ValueError(f"unhandled block kind {kind}: {name}")


def seq_owners(text: str) -> dict[str, str]:
    return {m.group(1): m.group(2) for m in re.finditer(r"ALTER SEQUENCE public\.(\w+) OWNED BY public\.(\w+)\.", text)}


def domain_of(table: str, context: str) -> str:
    """The migration that creates `table`; unknown tables are a loud error."""
    try:
        return TABLE_DOMAIN[table]
    except KeyError:
        raise ValueError(
            f"table {table!r} ({context}) is not assigned to a migration: "
            f"add it to DOMAINS in scripts/migration/split_schema.py") from None


def place(kind: str, name: str, body: str, seq_owner: dict[str, str]) -> Optional[str]:
    """Return the migration name for a block, or None for framework tables."""
    if kind == "EXTENSION":
        return EXTENSIONS
    if kind == "FUNCTION":
        return FUNCTIONS
    table = owner_table(kind, name, body, seq_owner)
    if table in FRAMEWORK:
        return None
    target = domain_of(table, f"{kind} {name}")
    if kind == "FK CONSTRAINT":
        ref = re.search(r"REFERENCES public\.(\w+)\(", body).group(1)
        if ref not in FRAMEWORK:
            target = max(target, domain_of(ref, f"FK target of {name}"), key=RANK.get)
    return target


def main() -> None:
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "docs/migration/contract/schema.sql"
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / "database/migrations/sql"
    text = src.read_text()
    owners = seq_owners(text)
    files = {name: [] for name, _ in MIGRATIONS}
    for m in BLOCK.finditer(text):
        target = place(m["kind"], m["name"], m["body"], owners)
        if target:
            files[target].append(f"--\n-- Name: {m['name']}; Type: {m['kind']}\n--\n\n{m['body'].rstrip()}\n")
    out.mkdir(parents=True, exist_ok=True)
    for name, doc in MIGRATIONS:
        head = f"-- {name}\n-- {doc}\n-- Generated by scripts/migration/split_schema.py from docs/migration/contract/schema.sql.\n\n"
        if name == FUNCTIONS:
            head += "SET LOCAL check_function_bodies = false;\n\n"
        (out / f"{name}.sql").write_text(head + "\n".join(files[name]))
        print(f"{name}: {len(files[name])} blocks")


if __name__ == "__main__":
    main()
