#!/usr/bin/env bash
# F0 (#258): regenerate every file under docs/migration/contract/ from the Rust oracle (tag rust-final).
#
#   APP_BIN=/path/to/debug/app SCRATCH_DB=actaz_f0_contract PORT=8123 scripts/migration/regenerate.sh
# test-map.md is hand-owned and is not regenerated (see test_map.py).
#
# Needs: a built `app` binary (cargo build --bin app, with a private CARGO_TARGET_DIR), a local PostgreSQL where the
# `vector` extension is already available (the owner creates it in template1), python3, curl.
# It DROPS and recreates SCRATCH_DB, which must match ^actaz_f0_[a-z0-9_]+$ (so never `actaz`). The server listens on
# PORT (never 8000) and is stopped on exit.
#
# .env safety (AGENTS.md: agents never read a .env): laravel-rust loads `.env` from the current directory. This script
# (1) refuses to run when ./.env exists in the repo root, and (2) runs every app command from an empty temp directory
# with `env -i` and an explicit environment, so no .env and no inherited secret can reach the app. The app key is a
# throwaway generated for the run. scripts/migration/test_env_isolation.sh proves (2).
set -euo pipefail
cd "$(dirname "$0")/../.."
[ ! -e .env ] || { echo "refusing to run: ./.env exists in $(pwd); move it away (this script must never load real keys)" >&2; exit 1; }
APP_BIN="${APP_BIN:?path to the built app binary}"
DB="${SCRATCH_DB:-actaz_f0_contract}"
PORT="${PORT:-8123}"
OUT=docs/migration/contract
[[ "$DB" =~ ^actaz_f0_[a-z0-9_]+$ ]] || { echo "refusing: SCRATCH_DB must match ^actaz_f0_[a-z0-9_]+\$ (got '$DB')" >&2; exit 1; }
[ "$PORT" != "8000" ] || { echo "refusing to use port 8000" >&2; exit 1; }
export PYTHONDONTWRITEBYTECODE=1
export DATABASE_URL="postgres://${USER}@localhost/${DB}?host=/var/run/postgresql"   # also read by the python helpers
tmp="$(mktemp -d)"; run="$tmp/run"; mkdir "$run"; trap '[ "${server:-0}" = 0 ] || kill "$server" 2>/dev/null || true; rm -rf "$tmp"' EXIT
export PORT
source scripts/migration/lib_app.sh
RUN_DIR="$run"   # every `app` call: empty cwd, empty environment except what lib_app.sh lists
APP_KEY="$(app key:generate --show 2>/dev/null | tail -1)"

psql -h /var/run/postgresql -d postgres -qc "DROP DATABASE IF EXISTS ${DB}" -c "CREATE DATABASE ${DB}"
app migrate >/dev/null
app db:seed >/dev/null
python3 scripts/migration/seeds_md.py "$OUT/seeds.md"          # before any request touches the data
scripts/migration/dump_schema.sh "$OUT/schema.sql"
python3 scripts/migration/schema_md.py "$OUT/schema.md"
app route:list --json | python3 -c 'import json,sys; json.dump(json.load(sys.stdin), sys.stdout, indent=1, sort_keys=True, ensure_ascii=False); print()' > "$OUT/routes.json"
app_start serve --host 127.0.0.1 --port "$PORT" >"$tmp/serve.log" 2>&1; server=$APP_PID
for _ in $(seq 1 30); do curl -sf "http://127.0.0.1:${PORT}/up" >/dev/null && break; sleep 1; done
python3 scripts/migration/capture_inertia.py "http://127.0.0.1:${PORT}" "$OUT/routes.json" "$tmp/capture.json"
python3 scripts/migration/inertia_md.py "$tmp/capture.json" "$OUT/inertia.md"
python3 scripts/migration/routes_md.py "$OUT/routes.json" "$OUT/routes.md"
app schedule:list --json 2>/dev/null > "$tmp/schedule.json"
python3 scripts/migration/schedule_md.py "$tmp/schedule.json" "$OUT/schedule.md"
# test-map.md is hand-owned after F0 (the Go target column gets filled in), so it is NOT regenerated here.
# To rebuild it from scratch: python3 scripts/migration/test_map.py docs/migration/contract/test-map.md [cargo-list.txt] --force
echo "done: $(ls "$OUT" | wc -l) files in $OUT"
