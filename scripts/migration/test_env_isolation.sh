#!/usr/bin/env bash
# F0 (#258): proves the scripts' `app` wrapper cannot see a `.env` in any directory but its own empty run dir.
#
#   APP_BIN=... DATABASE_URL=postgres://.../actaz_f0_<name> scripts/migration/test_env_isolation.sh
#
# It writes a FAKE `.env` (APP_NAME=ENV_LEAK_SENTINEL, no real keys) into a throwaway directory and serves the app twice
# on PORT: (control) from that directory, where the app must load the sentinel (proving that cwd `.env` loading is real
# and that this test can detect a leak); (isolated) from an empty directory with the regenerate.sh wrapper, where it must not.
# It also asserts regenerate.sh refuses to run when ./.env exists. The database must already be migrated.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${APP_BIN:?}" "${DATABASE_URL:?}"
[[ "$DATABASE_URL" =~ /actaz_f0_[a-z0-9_]+(\?|$) ]] || { echo "DATABASE_URL must point at an actaz_f0_* scratch database" >&2; exit 1; }
export PORT="${PORT:-8126}"
curl -s -m 2 -o /dev/null "http://127.0.0.1:${PORT}/up" && { echo "port ${PORT} is already in use; a stale server would invalidate the test" >&2; exit 1; }
base="$(mktemp -d)"; trap '[ "${pid:-0}" = 0 ] || kill "$pid" 2>/dev/null || true; rm -rf "$base"' EXIT
mkdir "$base/with_env" "$base/clean"
printf 'APP_NAME=ENV_LEAK_SENTINEL\n' > "$base/with_env/.env"
source scripts/migration/lib_app.sh
APP_KEY="$(RUN_DIR="$base/clean" app key:generate --show 2>/dev/null | tail -1)"   # throwaway key

serve_name() {  # prints the shared prop `name` seen by an Inertia request to /login
  RUN_DIR="$1" app_start serve --host 127.0.0.1 --port "$PORT" >"$base/serve.log" 2>&1; pid=$APP_PID
  for _ in $(seq 1 30); do curl -sf "http://127.0.0.1:${PORT}/up" >/dev/null && break; sleep 1; done
  curl -s -H 'X-Inertia: true' "http://127.0.0.1:${PORT}/login" | python3 -c 'import json,sys; print(json.load(sys.stdin)["props"]["name"])'
  kill "$pid"; while curl -s -m 1 -o /dev/null "http://127.0.0.1:${PORT}/up"; do sleep 1; done; pid=0
}
control="$(serve_name "$base/with_env")"
isolated="$(serve_name "$base/clean")"
echo "control (cwd has .env): name=$control; isolated (clean cwd): name=$isolated"
[ "$control" = "ENV_LEAK_SENTINEL" ] || { echo "FAIL: control did not load the fake .env, the test cannot detect leaks" >&2; exit 1; }
[ "$isolated" != "ENV_LEAK_SENTINEL" ] || { echo "FAIL: the app saw a .env outside its run dir" >&2; exit 1; }

# regenerate.sh must refuse when ./.env exists in the repo root (a fake empty file, removed on exit).
[ ! -e .env ] || { echo "SKIP guard check: a real ./.env exists here, not touching it" >&2; echo PASS; exit 0; }
trap 'rm -f .env; [ "${pid:-0}" = 0 ] || kill "$pid" 2>/dev/null || true; rm -rf "$base"' EXIT
: > .env
if SCRATCH_DB=actaz_f0_envtest scripts/migration/regenerate.sh >"$base/refusal.log" 2>&1; then echo "FAIL: regenerate.sh ran with ./.env present" >&2; exit 1; fi
grep -q 'refusing to run: ./.env exists' "$base/refusal.log" || { echo "FAIL: wrong refusal message" >&2; cat "$base/refusal.log" >&2; exit 1; }
echo PASS
