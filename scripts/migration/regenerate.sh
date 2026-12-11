#!/usr/bin/env bash
# F0 (#258): regenerate every file under docs/migration/contract/ from the Rust oracle (tag rust-final).
#
#   APP_BIN=/path/to/debug/app SCRATCH_DB=actaz_f0_contract PORT=8123 scripts/migration/regenerate.sh
# test-map.md is hand-owned and is not regenerated (see test_map.py).
#
# Needs: a built `app` binary (cargo build --bin app, with a private CARGO_TARGET_DIR), a local PostgreSQL where the
# `vector` extension is already available (the owner creates it in template1), python3, curl.
# It DROPS and recreates SCRATCH_DB, so it refuses the name `actaz`. It never reads a .env file: the app key is a
# throwaway generated for the run. The server listens on PORT (never 8000) and is stopped on exit.
set -euo pipefail
cd "$(dirname "$0")/../.."
APP_BIN="${APP_BIN:?path to the built app binary}"
DB="${SCRATCH_DB:-actaz_f0_contract}"
PORT="${PORT:-8123}"
OUT=docs/migration/contract
[ "$DB" != "actaz" ] && [ "$PORT" != "8000" ] || { echo "refusing to touch the actaz database or port 8000" >&2; exit 1; }
export PYTHONDONTWRITEBYTECODE=1
export DATABASE_URL="postgres://${USER}@localhost/${DB}?host=/var/run/postgresql"
export APP_ENV=local INERTIA_SSR=false CACHE_STORE=memory APP_URL="http://127.0.0.1:${PORT}"
export APP_KEY="$("$APP_BIN" key:generate --show 2>/dev/null | tail -1)"
tmp="$(mktemp -d)"; trap 'kill "${server:-0}" 2>/dev/null || true; rm -rf "$tmp"' EXIT

psql -h /var/run/postgresql -d postgres -qc "DROP DATABASE IF EXISTS ${DB}" -c "CREATE DATABASE ${DB}"
"$APP_BIN" migrate >/dev/null
"$APP_BIN" db:seed >/dev/null
python3 scripts/migration/seeds_md.py "$OUT/seeds.md"          # before any request touches the data
scripts/migration/dump_schema.sh "$OUT/schema.sql"
python3 scripts/migration/schema_md.py "$OUT/schema.md"
"$APP_BIN" route:list --json | python3 -c 'import json,sys; json.dump(json.load(sys.stdin), sys.stdout, indent=1, sort_keys=True, ensure_ascii=False); print()' > "$OUT/routes.json"
"$APP_BIN" serve --host 127.0.0.1 --port "$PORT" >"$tmp/serve.log" 2>&1 & server=$!
for _ in $(seq 1 30); do curl -sf "http://127.0.0.1:${PORT}/up" >/dev/null && break; sleep 1; done
python3 scripts/migration/capture_inertia.py "http://127.0.0.1:${PORT}" "$OUT/routes.json" "$tmp/capture.json"
python3 scripts/migration/inertia_md.py "$tmp/capture.json" "$OUT/inertia.md"
python3 scripts/migration/routes_md.py "$OUT/routes.json" "$OUT/routes.md"
"$APP_BIN" schedule:list --json 2>/dev/null > "$tmp/schedule.json"
python3 scripts/migration/schedule_md.py "$tmp/schedule.json" "$OUT/schedule.md"
# test-map.md is hand-owned after F0 (the Go target column gets filled in), so it is NOT regenerated here.
# To rebuild it from scratch: python3 scripts/migration/test_map.py docs/migration/contract/test-map.md [cargo-list.txt] --force
echo "done: $(ls "$OUT" | wc -l) files in $OUT"
