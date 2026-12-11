#!/usr/bin/env bash
# F3 (#258): diff the schema the Go migrations build against the F0 snapshot.
#
# Usage: scripts/migration/schema_diff.sh [prefix]     (default prefix: actaz_diff_f3)
# Env:   PGHOST (default /var/run/postgresql), PGUSER (default: current user),
#        APP_BIN (a built app; default: go build of this repo into a temp dir).
#
# 1. creates two scratch databases `<prefix>_go` and `<prefix>_ref` (refuses any
#    name that is not ^actaz_[a-z0-9_]+$ or is `actaz`; dropped on exit);
# 2. `<prefix>_go`: the Go app's `migrate --force`, run from an empty temp dir
#    under `env -i`, so no .env is read and the shell's DATABASE_URL is explicit;
# 3. `<prefix>_ref`: docs/migration/contract/schema.sql replayed with psql;
# 4. pg_dump --schema-only both (scripts/migration/dump_schema.sh) and diff.
#
# Run by hand (make schema-diff) before CUTOVER; see docs/migration/schema-diff.md.
# Exit 0 only when the two dumps are identical. The raw diff against schema.sql
# itself is printed as a count: it holds only CHECK/WHERE expressions that
# PostgreSQL deparses differently after a round trip (docs/migration/schema-diff.md).
set -euo pipefail
cd "$(dirname "$0")/../.."
prefix="${1:-actaz_diff_f3}"
[[ "$prefix" =~ ^actaz_[a-z0-9_]+$ && "$prefix" != actaz ]] || { echo "bad scratch prefix: $prefix" >&2; exit 1; }
host="${PGHOST:-/var/run/postgresql}"
work="$(mktemp -d)"
go_db="${prefix}_go" ref_db="${prefix}_ref"
url() { echo "postgres://${PGUSER:-$(id -un)}@localhost/$1?host=$host"; }
cleanup() {
  for d in "$go_db" "$ref_db"; do dropdb -h "$host" --if-exists "$d" 2>/dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT

for d in "$go_db" "$ref_db"; do dropdb -h "$host" --if-exists "$d"; createdb -h "$host" "$d"; done

app="${APP_BIN:-}"
if [ -z "$app" ]; then go build -o "$work/actaz" . && app="$work/actaz"; fi
mkdir "$work/run"
app_key="base64:$(head -c32 /dev/urandom | base64)"
(
  cd "$work/run"
  env -i HOME="$HOME" PATH="$PATH" APP_ENV=local OTEL_SDK_DISABLED=true \
    APP_KEY="$app_key" DATABASE_URL="$(url "$go_db")" \
    "$app" migrate --force
) >"$work/migrate.log"
tail -1 "$work/migrate.log"

psql -h "$host" -d "$ref_db" -X -q -v ON_ERROR_STOP=1 -f docs/migration/contract/schema.sql >/dev/null
DATABASE_URL="$(url "$go_db")" scripts/migration/dump_schema.sh "$work/go.sql"
DATABASE_URL="$(url "$ref_db")" scripts/migration/dump_schema.sh "$work/ref.sql"

# diff exits 1 when the files differ and grep -c exits 1 on zero matches; both are
# fine, any other status (2: trouble) stops the script.
rc=0; diff docs/migration/contract/schema.sql "$work/go.sql" >"$work/raw.diff" || rc=$?
[ "$rc" -le 1 ] || { echo "diff failed ($rc)" >&2; exit "$rc"; }
rc=0; raw=$(grep -c '^[<>]' "$work/raw.diff") || rc=$?
[ "$rc" -le 1 ] || { echo "grep failed ($rc)" >&2; exit "$rc"; }
echo "raw diff schema.sql vs Go dump: $raw changed lines (deparse-only, see docs/migration/schema-diff.md)"
if diff -u "$work/ref.sql" "$work/go.sql" >"$work/final.diff"; then
  echo "schema diff: EMPTY (snapshot replayed through PostgreSQL == Go migrations)"
else
  cat "$work/final.diff"; echo "schema diff: NOT EMPTY" >&2; exit 1
fi
