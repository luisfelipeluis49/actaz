# Schema diff: Go migrations vs the F0 snapshot (issue #258, F3)

The Go app builds the schema from 14 forward-only migrations in `database/migrations/`. This page records how that schema is compared with `docs/migration/contract/schema.sql` and every exception.

## Migrations

`database/migrations/sql/*.sql` are cut from `schema.sql` by `scripts/migration/split_schema.py` (statement text is copied unchanged; only the file a statement lands in changes). Each `.sql` file is embedded with `//go:embed` (`sql.go`) and registered in `migrations.go`. The Go code is registration only; the SQL files are generated data. Names use unique timestamp prefixes from `2026_12_12_000100`, sorted in run order.

| migration | holds |
|---|---|
| `000100_create_extensions` | `pg_trgm`, `unaccent`, `vector` (3) |
| `000200_create_functions` | all 112 PL/pgSQL functions, created with `SET LOCAL check_function_bodies = false` since bodies name tables that come later |
| `000300_create_core_tables` | firms, users, profiles, permissions, firm membership, activity log, access reviews, SoD, 2FA, login attempts, OAB registrations |
| `000400_create_crm_tables` | contacts, consents, funnel, opportunities, proposals, conflicts, follow-ups, intake checklists, channel capture |
| `000500_create_agenda_tables` | tasks, appointments |
| `000600_create_law_tables` | cases, deadlines, courts and calendars, publications, hearings, expert examinations, stagnation, Domicilio, process monitoring |
| `000700_create_adm_finance_tables` | ledger, titles, invoices, bank reconciliation, payment charges, collection, the `finance_account_balances` view |
| `000800_create_adm_fees_tables` | case fees, expenses, timesheets, client funds, taxes |
| `000900_create_documents_tables` | vault, GED lifecycle, validation, templates, obligations, signatures |
| `001000_create_agents_tables` | agent runtime, audit trail, RAG chunks, firm memory, AI usage |
| `001100_create_platform_tables` | connectors, WhatsApp, client portal, LGPD and security governance, site themes |
| `001200_create_cache_tables`, `001300_create_queue_tables`, `001400_create_session_table` | the framework helpers `cache.CreateTables`, `queue.CreateTables`, `session.CreateTable` |

Placement: a table's sequences, defaults, constraints, indexes and triggers travel with it; a foreign key goes with the later of the two migrations it joins; triggers are created after all functions exist. The `migrations` table is the migrator's own.

All of it runs in the migrator's transaction (one per migration, PostgreSQL), so a failed migration leaves nothing behind. `NoTransaction` is not used. The raw SQL goes through `Unprepared`, which skips `?` rebinding and allows several statements. If `vector` cannot be created (it needs a superuser; locally the owner creates it in `template1`), the first migration fails with a message that names the extension and the fix.

The Rust build is unaffected: `migrations!` includes only the `.rs` files of `database/migrations` and skips subdirectories. `laravel schema:dump --prune` would delete every migration file in that directory except `migrations.go` and `_test.go` files, `sql.go` included, so do not prune this baseline. The diff was run on PostgreSQL 16.15 (CI runs the pgvector pg18 image; the Go tests assert counts and trigger messages only).

### What CI enforces

The Go job reruns `scripts/migration/split_schema.py` and fails when anything under `database/migrations/sql/` changes or appears. That pins, against `docs/migration/contract/schema.sql`: the `MIGRATIONS` names, order and header text, the `DOMAINS` table-to-migration map, the `FRAMEWORK` set (tables left to the framework helpers) and the `SET LOCAL check_function_bodies = false` line. The script raises `ValueError` naming the table when a table or foreign-key target is missing from `DOMAINS`. `scripts/test_split_schema.py` (Stylus job) tests `place()` and the block parser. `migrations.go` must list the same names as the files; the migration tests fail on a missing or misspelled one, since the embedded read errors. `schema_diff.sh` is not in CI.

## Counts

| object | snapshot | Go migrations |
|---|---|---|
| base tables | 185 | 185 (177 application + 8 framework) |
| views | 1 | 1 |
| triggers | 148 | 148 |
| PL/pgSQL functions | 112 | 112 |
| foreign keys | 501 | 501 |

`database/migrations/migrations_test.go` asserts these counts on a fresh private database, that `Fresh` twice and `Migrate` again are idempotent, and `invariants_test.go` fires three triggers (per-firm seeding, terminal funnel stages, append-only access reviews).

## How to run the diff

```sh
scripts/migration/schema_diff.sh            # scratch databases actaz_diff_f3_go and actaz_diff_f3_ref, dropped on exit
```

It migrates a fresh database with the Go app (`migrate --force`, from an empty directory under `env -i`, so no `.env` is read), replays `schema.sql` into a second database with `psql`, runs `pg_dump --schema-only` (`dump_schema.sh`) on both and diffs the dumps. The scratch name must match `^actaz_[a-z0-9_]+$` and not be `actaz`. Exit 0 means the dumps are identical. `make schema-diff` runs it.

**Who and when.** `schema_diff.sh` is run by hand, not in CI: by whoever prepares the CUTOVER PR (the Shippo step) as a gate, and by anyone who edits a migration or `split_schema.py` and wants proof beyond the counts (for example a swapped trigger or a changed default, which the count tests cannot see). Its result goes in the PR body.

## Result

**Empty diff** between the Go migrations and the snapshot replayed through PostgreSQL 16.15 (20023 lines each).

## Documented exceptions

1. **Expression deparse (the only difference against the raw file).** `diff schema.sql <Go dump>` shows 136 changed lines, all in `CHECK` constraints, partial-index `WHERE` clauses and one trigger `WHEN`. PostgreSQL printed `= ANY ((ARRAY['a'::character varying, ...])::text[])` when the Rust migrations created these, and prints `= ANY (ARRAY[('a'::character varying)::text, ...])` once the same expression is parsed again from the dump text; a few `AND` lists also lose a pair of parentheses. The expressions are equivalent and the Go migrations carry the snapshot text unchanged. Comparing against the replayed snapshot removes the artefact; the diff is empty.
2. **Framework tables.** `cache`, `cache_locks`, `failed_jobs`, `job_batch_jobs`, `job_batches`, `jobs`, `migrations` and `sessions` are created by the Go framework helpers and the migrator, not by SQL cut from the snapshot. Their dumped definitions are identical to the snapshot, so there is no diff to excuse; the list stays here because they are the tables whose shape follows the framework, not this repository, on a framework upgrade.
3. **Ordering.** None: `pg_dump` sorts by type and name, so file layout across migrations does not show.
4. **Data.** `pg_dump --schema-only` carries no rows. The `migrations` table holds 14 Go rows; Rust history is not replayed.

## Rust migration behaviour with no Go equivalent

- **Rows written by migrations.** 26 Rust migrations insert or update rows (full list in the F4 checklist below): permission keys and their `profile_permission` grants (`create_agent_runtime`, `agent_audit_trail`, `create_document_validation`, `create_document_templates`, `add_ged_lifecycle_versioning_retention`), per-firm backfills (funnel stages, finance categories, rate bands, tax profiles, opportunities, vault document versions) and re-encryption backfills. The Go migrations are schema only: a fresh database has no firms, and the per-firm rows come from the same triggers when a firm is created. Permission keys and grants belong to the seeders (`seeds.md`); the seeder wave must cover them.
- **Existing databases.** A database migrated by the Rust app already has these tables, so the Go migrator would fail on `CREATE TABLE`. The cutover steps are in the F4 checklist below.
- **Down migrations.** Neither side has them; the Go migrator is forward-only too.

## F4 checklist: what seeders and cutover must cover

### Rust migrations that write rows (26)

Found with `grep -liE "insert into|update [a-z_]+ set|delete from" database/migrations/*.rs`; the Go migrations are schema only, so each of these needs an owner. "Fresh DB" means a database with no firms and no rows, which is what the Go migrations produce.

| class | Rust migration | what it writes | what the port needs |
|---|---|---|---|
| permission keys and grants | `2026_12_05_000485_create_agent_runtime` | `permissions` (`agentes.usar`), `profile_permission` | seeder: key and grants |
| | `2026_12_05_000510_agent_audit_trail` | `permissions` (`agentes.auditar`), grants | seeder |
| | `2026_12_06_000700_create_document_validation` | `permissions` (`documentos.validar`), grants | seeder |
| | `2026_12_06_001800_create_document_templates` | `permissions` (`modelos.gerir`, `modelos.usar`), grants | seeder |
| | `2026_12_06_001700_add_ged_lifecycle_versioning_retention` | `permissions` (`documentos.gerir_ciclo`, `documentos.descartar`), grants; also backfills `vault_document_versions` | seeder; backfill is data conversion |
| per-firm rows | `2026_12_04_000700_create_crm_funnel` | `funnel_stages` for each firm, `opportunities` updates | trigger `firms_seed_funnel` covers new firms |
| | `2026_12_04_001350_create_finance_core` | `finance_categories` | trigger `firms_seed_finance_categories` |
| | `2026_12_05_000010_create_case_fees` | `finance_categories` (3 inserts) | trigger `firms_seed_case_fee_categories` |
| | `2026_12_05_000100_create_payment_charges` | `finance_categories` (2 inserts) | triggers `firms_seed_payment_fee_category` |
| | `2026_12_04_001400_create_timesheets` | `rate_bands`, `firm_user.rate_band_id` | trigger `firms_seed_rate_bands`; membership default is app code |
| | `2026_12_09_002400_create_taxes` | `firm_tax_profiles` | trigger `firms_seed_tax_profile` |
| data conversion of existing rows (no-op on a fresh DB; matters only for an existing database) | `2026_12_03_000100_add_registry_fields_to_legal_cases_table`, `2026_12_03_000800_add_deadline_workflow_and_filing_proofs`, `2026_12_04_000101_add_time_zone_to_courts`, `2026_12_04_000500_create_contact_consents`, `2026_12_04_000710_link_and_backfill_opportunities`, `2026_12_04_001340_add_crm_supervision`, `2026_12_04_001400_create_finance_titles`, `2026_12_04_001420_create_bank_reconciliation`, `2026_12_04_001430_harden_finance_invoicing`, `2026_12_05_000440_bill_case_expenses_on_invoices`, `2026_12_05_000450_guard_invoice_client_fund_expense_exclusivity`, `2026_12_06_001600_add_confidentiality_and_lgpd_controls`, `2026_12_10_002600_add_signature_signer_retention` | backfills and status updates on existing rows | none for a fresh DB; for a migrated database see the cutover steps |
| re-encryption | `2026_12_05_000482_encrypt_finance_reasons_and_references`, `2026_12_06_000800_m4_review_agents_hardening` | encrypts existing `finance_*`, `invoices`, `client_fund_statements`, `fee_retention_authorizations` and `firm_memories` values | Go reads both formats (contract finding 4); an existing database is converted by the Rust app before cutover |

Checklist for the seeder wave (F4):

- [ ] The seeder creates the 58 permission keys of `seeds.md`, including the seven above, and the 119 grants.
- [ ] A new firm gets funnel stages, finance categories, rate bands and a tax profile from the triggers; a seeder test creates a firm and counts them.
- [ ] Demo firm, profiles, users and reference data as in `seeds.md` (additive, never updates).

### Cutover steps for a database the Rust app already migrated

- [ ] Run Rust to completion first (data conversions and re-encryption above must have run).
- [ ] Restore it to a scratch database and run `make schema-diff` logic against it (`pg_dump --schema-only` vs the snapshot) to confirm the schema is the snapshot.
- [ ] Replace the Rust history: delete the 103 Rust rows from `migrations` and insert the 14 Go names in one batch, because the Go migrator would otherwise fail on `CREATE TABLE`. Never run `migrate:fresh` on it.
- [ ] Drain the Rust queue and force re-login (sessions, jobs): see contract README, open question 8.
