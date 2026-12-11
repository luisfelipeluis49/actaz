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

It migrates a fresh database with the Go app (`migrate --force`, from an empty directory under `env -i`, so no `.env` is read), replays `schema.sql` into a second database with `psql`, runs `pg_dump --schema-only` (`dump_schema.sh`) on both and diffs the dumps. The scratch name must match `^actaz_[a-z0-9_]+$` and not be `actaz`. Exit 0 means the dumps are identical.

## Result

**Empty diff** between the Go migrations and the snapshot replayed through PostgreSQL 16.15 (20023 lines each).

## Documented exceptions

1. **Expression deparse (the only difference against the raw file).** `diff schema.sql <Go dump>` shows 136 changed lines, all in `CHECK` constraints, partial-index `WHERE` clauses and one trigger `WHEN`. PostgreSQL printed `= ANY ((ARRAY['a'::character varying, ...])::text[])` when the Rust migrations created these, and prints `= ANY (ARRAY[('a'::character varying)::text, ...])` once the same expression is parsed again from the dump text; a few `AND` lists also lose a pair of parentheses. The expressions are equivalent and the Go migrations carry the snapshot text unchanged. Comparing against the replayed snapshot removes the artefact; the diff is empty.
2. **Framework tables.** `cache`, `cache_locks`, `failed_jobs`, `job_batch_jobs`, `job_batches`, `jobs`, `migrations` and `sessions` are created by the Go framework helpers and the migrator, not by SQL cut from the snapshot. Their dumped definitions are identical to the snapshot, so there is no diff to excuse; the list stays here because they are the tables whose shape follows the framework, not this repository, on a framework upgrade.
3. **Ordering.** None: `pg_dump` sorts by type and name, so file layout across migrations does not show.
4. **Data.** `pg_dump --schema-only` carries no rows. The `migrations` table holds 14 Go rows; Rust history is not replayed.

## Rust migration behaviour with no Go equivalent

- **Rows written by migrations.** Some Rust migrations also inserted or rewrote rows: permission keys and their `profile_permission` grants (`create_agent_runtime`, `agent_audit_trail`, `create_document_validation`, `create_document_templates`, `add_ged_lifecycle_versioning_retention`), per-firm backfills (funnel stages, finance categories, rate bands, tax profiles, opportunities, vault document versions) and re-encryption backfills. The Go migrations are schema only: a fresh database has no firms, and the per-firm rows come from the same triggers when a firm is created. Permission keys and grants belong to the seeders (`seeds.md`); the seeder wave must cover them.
- **Existing databases.** A database migrated by the Rust app already has these tables, so the Go migrator would fail on `CREATE TABLE`. Cutover needs a decision: insert the 14 Go names into `migrations` after verifying the schema with `schema_diff.sh`, or restore into a fresh database. The Rust `migrations` rows (103 names) are not recognized by Go and should be cleared in that step.
- **Down migrations.** Neither side has them; the Go migrator is forward-only too.
