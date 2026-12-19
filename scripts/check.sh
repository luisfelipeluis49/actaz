#!/usr/bin/env bash
# Fast, self-contained verification for CI and cloud sessions (fresh clone, Ubuntu).
# Runs the cheap checks only: Python guards, JS lint/types/tests, cargo fmt. Target: under ~2 min.
# NOT covered here (still in CI / `make check`): Cranelift clippy, full Rust integration tests,
# `npm run build` and `npm run build:ssr`.
# Collects every failure, prints a summary, exits non-zero if any step failed.
set -u
cd "$(dirname "$0")/.."

# Prefer Node 24 when nvm is present.
export NVM_DIR="${NVM_DIR:-$HOME/.nvm}"
if [ -s "$NVM_DIR/nvm.sh" ]; then
    # shellcheck disable=SC1091
    . "$NVM_DIR/nvm.sh" >/dev/null 2>&1
    nvm use 24 >/dev/null 2>&1 || true
fi
if [ -d "$NVM_DIR/versions/node/v24.15.0/bin" ]; then
    export PATH="$NVM_DIR/versions/node/v24.15.0/bin:$PATH"
fi

failed=()

run() {
    local name="$1"
    shift
    echo "==> $name"
    if ! "$@"; then
        echo "!! FAILED: $name" >&2
        failed+=("$name")
    fi
}

run "stylus-guard" python3 scripts/stylus-guard.py
run "check-test-modules" python3 scripts/check-test-modules.py
run "python unittest" python3 -m unittest discover -s scripts -p 'test_*.py'

if [ ! -d node_modules ]; then
    run "npm ci" npm ci
fi
run "npm run check" npm run check
run "npm run types:check" npm run types:check
run "npm run test:js" npm run test:js

run "cargo fmt --check" cargo fmt --check

echo
if [ ${#failed[@]} -gt 0 ]; then
    echo "check.sh: ${#failed[@]} step(s) FAILED:" >&2
    printf '  - %s\n' "${failed[@]}" >&2
    exit 1
fi
echo "check.sh: all steps passed"
