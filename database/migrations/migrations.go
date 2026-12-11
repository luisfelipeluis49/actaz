// Package migrations lists the Go migrations. The baseline is the F0 schema
// snapshot (docs/migration/contract/schema.sql) cut into domain migrations by
// scripts/migration/split_schema.py; the Rust *.rs files in this directory are
// read-only until the cutover.
package migrations

import (
	"go.laravel.com/cache"
	"go.laravel.com/db"
	"go.laravel.com/queue"
	"go.laravel.com/session"
)

// All lists the migrations in order. Migrations only run forward.
var All = []db.Migration{
	{Name: "2026_12_12_000100_create_extensions", Run: createExtensions},
	{Name: "2026_12_12_000200_create_functions", Run: runSQL("2026_12_12_000200_create_functions")},
	{Name: "2026_12_12_000300_create_core_tables", Run: runSQL("2026_12_12_000300_create_core_tables")},
	{Name: "2026_12_12_000400_create_crm_tables", Run: runSQL("2026_12_12_000400_create_crm_tables")},
	{Name: "2026_12_12_000500_create_agenda_tables", Run: runSQL("2026_12_12_000500_create_agenda_tables")},
	{Name: "2026_12_12_000600_create_law_tables", Run: runSQL("2026_12_12_000600_create_law_tables")},
	{Name: "2026_12_12_000700_create_adm_finance_tables", Run: runSQL("2026_12_12_000700_create_adm_finance_tables")},
	{Name: "2026_12_12_000800_create_adm_fees_tables", Run: runSQL("2026_12_12_000800_create_adm_fees_tables")},
	{Name: "2026_12_12_000900_create_documents_tables", Run: runSQL("2026_12_12_000900_create_documents_tables")},
	{Name: "2026_12_12_001000_create_agents_tables", Run: runSQL("2026_12_12_001000_create_agents_tables")},
	{Name: "2026_12_12_001100_create_platform_tables", Run: runSQL("2026_12_12_001100_create_platform_tables")},
	{Name: "2026_12_12_001200_create_cache_tables", Run: cache.CreateTables},
	{Name: "2026_12_12_001300_create_queue_tables", Run: queue.CreateTables},
	{Name: "2026_12_12_001400_create_session_table", Run: session.CreateTable},
}
