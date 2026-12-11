#!/usr/bin/env bash
# F0 (#258): deterministic PostgreSQL schema snapshot of the Rust migrations.
# Usage: DATABASE_URL=postgres://.../scratch_db scripts/migration/dump_schema.sh docs/migration/contract/schema.sql
# The database must already be migrated (`app migrate`). Never point this at the `actaz` database.
set -euo pipefail
out="${1:?output path}"
: "${DATABASE_URL:?DATABASE_URL of a scratch database}"
case "$DATABASE_URL" in */actaz | */actaz\?*) echo "refusing to dump the actaz database" >&2; exit 1 ;; esac
pg_dump --schema-only --no-owner --no-privileges --no-comments "$DATABASE_URL" \
  | grep -v '^\\restrict \|^\\unrestrict ' \
  | grep -v '^-- Dumped \(from\|by\)' > "$out"
echo "wrote $out ($(wc -l < "$out") lines)"
